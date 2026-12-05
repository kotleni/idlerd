use std::ffi::CString;
use std::os::fd::AsFd;
use std::os::fd::FromRawFd;
use wayland_client::protocol::wl_buffer::WlBuffer;
use wayland_client::protocol::wl_compositor::WlCompositor;
use wayland_client::protocol::wl_shm::Format;
use wayland_client::protocol::wl_shm::WlShm;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::QueueHandle;
use wayland_protocols::wp::idle_inhibit::zv1::client::zwp_idle_inhibit_manager_v1::ZwpIdleInhibitManagerV1;
use wayland_protocols::wp::idle_inhibit::zv1::client::zwp_idle_inhibitor_v1::ZwpIdleInhibitorV1;

pub struct State {
    pub manager: Option<ZwpIdleInhibitManagerV1>,
    pub surface: Option<WlSurface>,
    pub buffer: Option<WlBuffer>,
    pub inhibitor: Option<ZwpIdleInhibitorV1>,
    pub active: bool,
}

impl State {
    pub fn new() -> Self {
        Self {
            manager: None,
            surface: None,
            buffer: None,
            inhibitor: None,
            active: false,
        }
    }

    pub fn init(
        &mut self,
        qh: &QueueHandle<crate::App>,
        comp: Option<WlCompositor>,
        shm: Option<WlShm>,
    ) {
        let (c, s) = match (comp, shm) {
            (Some(c), Some(s)) => (c, s),
            _ => return,
        };
        if self.manager.is_none() {
            return;
        }
        let surface = c.create_surface(qh, ());
        let size: i32 = 4;
        let name = match CString::new("idlerd-shm") {
            Ok(n) => n,
            Err(_) => return,
        };
        let fd = unsafe { libc::memfd_create(name.as_ptr(), 0) };
        if fd < 0 {
            return;
        }
        if unsafe { libc::ftruncate(fd, size as libc::off_t) } < 0 {
            unsafe {
                libc::close(fd);
            }
            return;
        }
        let file = unsafe { std::fs::File::from_raw_fd(fd) };
        let pool = s.create_pool(file.as_fd(), size, qh, ());
        let buf = pool.create_buffer(0, 1, 1, 4, Format::Argb8888, qh, ());
        pool.destroy();
        surface.attach(Some(&buf), 0, 0);
        surface.commit();
        println!("[init] idle inhibit surface created");
        self.surface = Some(surface);
        self.buffer = Some(buf);
    }

    pub fn set(&mut self, qh: &QueueHandle<crate::App>, enable: bool) {
        if self.manager.is_none() || self.surface.is_none() {
            return;
        }
        if enable && !self.active {
            let inhibitor = self.manager.as_ref().unwrap().create_inhibitor(
                self.surface.as_ref().unwrap(),
                qh,
                (),
            );
            self.inhibitor = Some(inhibitor);
            self.active = true;
            println!("[inhibit] compositor idle inhibited");
        } else if !enable && self.active {
            if let Some(i) = self.inhibitor.take() {
                i.destroy();
            }
            self.active = false;
            println!("[inhibit] compositor idle uninhibited");
        }
    }

    pub fn cleanup(&mut self) {
        if let Some(i) = self.inhibitor.take() {
            i.destroy();
        }
        self.active = false;
        if let Some(s) = self.surface.take() {
            s.destroy();
        }
        self.buffer.take();
        if let Some(m) = self.manager.take() {
            m.destroy();
        }
    }
}
