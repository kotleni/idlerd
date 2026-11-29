use std::ffi::CString;
use std::os::raw::c_void;

pub const GAMEPAD_TIMEOUT: u64 = 10;
pub const MAX_GAMEPADS: usize = 8;

pub struct Item {
    pub fd: i32,
    pub num: i32,
    pub name: String,
}

pub struct State {
    pub items: Vec<Item>,
    pub last: Option<std::time::Instant>,
    pub inotify_fd: i32,
}

fn is_gamepad(fd: i32) -> bool {
    let mut bits = [0u8; 128];
    let req: libc::c_ulong = 0x80804521;
    let ret = unsafe { libc::ioctl(fd, req, bits.as_mut_ptr()) };
    if ret < 0 {
        return false;
    }
    let has = |bit: usize| bits[bit / 8] & (1 << (bit % 8)) != 0;
    has(0x130) || has(0x120)
}

fn device_name(fd: i32) -> String {
    let mut buf = [0u8; 64];
    let req: libc::c_ulong = 0x80404506;
    let ret = unsafe { libc::ioctl(fd, req, buf.as_mut_ptr()) };
    if ret < 0 {
        return "Unknown".to_string();
    }
    let len = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    String::from_utf8_lossy(&buf[..len]).into_owned()
}

impl State {
    pub fn new() -> Self {
        Self {
            items: Vec::new(),
            last: None,
            inotify_fd: -1,
        }
    }

    pub fn scan(&mut self) {
        let dir = match std::fs::read_dir("/dev/input") {
            Ok(d) => d,
            Err(_) => return,
        };
        for entry in dir.flatten() {
            let s = entry.file_name().to_string_lossy().into_owned();
            if !s.starts_with("event") {
                continue;
            }
            let num: i32 = match s[5..].parse() {
                Ok(n) => n,
                Err(_) => continue,
            };
            if self.items.iter().any(|g| g.num == num) {
                continue;
            }
            let path = format!("/dev/input/{s}");
            let cpath = match CString::new(path.clone()) {
                Ok(p) => p,
                Err(_) => continue,
            };
            let fd =
                unsafe { libc::open(cpath.as_ptr(), libc::O_RDONLY | libc::O_NONBLOCK) };
            if fd < 0 {
                continue;
            }
            if !is_gamepad(fd) {
                unsafe {
                    libc::close(fd);
                }
                continue;
            }
            let name = device_name(fd);
            if self.items.len() < MAX_GAMEPADS {
                println!("[gamepad] found: {path} ({name})");
                self.items.push(Item {
                    fd,
                    num,
                    name,
                });
            } else {
                eprintln!("[warn] max gamepads reached, ignoring {path}");
                unsafe {
                    libc::close(fd);
                }
            }
        }
    }

    pub fn remove(&mut self, index: usize) {
        if index >= self.items.len() {
            return;
        }
        let g = self.items.remove(index);
        println!("[gamepad] removed: {} (event{})", g.name, g.num);
        unsafe {
            libc::close(g.fd);
        }
    }

    pub fn read_events(&mut self, index: usize) {
        if index >= self.items.len() {
            return;
        }
        let fd = self.items[index].fd;
        let mut buf = [0u8; 24];
        loop {
            let n =
                unsafe { libc::read(fd, buf.as_mut_ptr() as *mut c_void, buf.len()) };
            if n != buf.len() as isize {
                break;
            }
            self.last = Some(std::time::Instant::now());
        }
    }

    pub fn init_inotify(&mut self) {
        let fd = unsafe { libc::inotify_init1(libc::IN_NONBLOCK) };
        if fd >= 0 {
            if let Ok(p) = CString::new("/dev/input") {
                unsafe {
                    libc::inotify_add_watch(
                        fd,
                        p.as_ptr(),
                        (libc::IN_CREATE | libc::IN_DELETE) as u32,
                    );
                }
            }
        }
        self.inotify_fd = fd;
    }

    pub fn handle_inotify(&mut self) {
        let mut buf = [0u8; 4096];
        loop {
            let n = unsafe {
                libc::read(
                    self.inotify_fd,
                    buf.as_mut_ptr() as *mut c_void,
                    buf.len(),
                )
            };
            if n <= 0 {
                break;
            }
        }
        let mut i = self.items.len();
        while i > 0 {
            i -= 1;
            let path = format!("/sys/class/input/event{}", self.items[i].num);
            if std::fs::metadata(&path).is_err() {
                self.remove(i);
            }
        }
        unsafe {
            libc::usleep(50000);
        }
        self.scan();
    }

    pub fn cleanup(&mut self) {
        for g in self.items.drain(..) {
            unsafe {
                libc::close(g.fd);
            }
        }
        if self.inotify_fd >= 0 {
            unsafe {
                libc::close(self.inotify_fd);
            }
            self.inotify_fd = -1;
        }
    }
}
