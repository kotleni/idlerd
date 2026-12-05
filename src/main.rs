mod command;
mod gamepad;
mod idle;
mod inhibit;

use std::os::fd::AsRawFd;
use wayland_client::protocol::wl_buffer::WlBuffer;
use wayland_client::protocol::wl_compositor::WlCompositor;
use wayland_client::protocol::wl_registry;
use wayland_client::protocol::wl_seat::WlSeat;
use wayland_client::protocol::wl_shm::WlShm;
use wayland_client::protocol::wl_shm_pool::WlShmPool;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::Connection;
use wayland_client::Dispatch;
use wayland_client::Proxy;
use wayland_client::QueueHandle;
use wayland_protocols::ext::idle_notify::v1::client::ext_idle_notification_v1;
use wayland_protocols::ext::idle_notify::v1::client::ext_idle_notification_v1::ExtIdleNotificationV1;
use wayland_protocols::ext::idle_notify::v1::client::ext_idle_notifier_v1::ExtIdleNotifierV1;
use wayland_protocols::wp::idle_inhibit::zv1::client::zwp_idle_inhibit_manager_v1::ZwpIdleInhibitManagerV1;
use wayland_protocols::wp::idle_inhibit::zv1::client::zwp_idle_inhibitor_v1::ZwpIdleInhibitorV1;

pub struct App {
    comp: Option<WlCompositor>,
    shm: Option<WlShm>,
    idle: idle::State,
    inhibit: inhibit::State,
    gamepad: gamepad::State,
}

macro_rules! ignore {
    ($t:ty) => {
        impl Dispatch<$t, ()> for App {
            fn event(
                _: &mut Self,
                _: &$t,
                _: <$t as Proxy>::Event,
                _: &(),
                _: &Connection,
                _: &QueueHandle<Self>,
            ) {
            }
        }
    };
}

ignore!(WlSeat);
ignore!(WlCompositor);
ignore!(WlShm);
ignore!(WlShmPool);
ignore!(WlBuffer);
ignore!(WlSurface);
ignore!(ExtIdleNotifierV1);
ignore!(ZwpIdleInhibitManagerV1);
ignore!(ZwpIdleInhibitorV1);

impl Dispatch<wl_registry::WlRegistry, ()> for App {
    fn event(
        state: &mut Self,
        proxy: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = event
        {
            if interface.as_str() == "wl_seat" {
                let seat = proxy.bind::<WlSeat, _, _>(name, 1, qh, ());
                println!("[bind] wl_seat bound (v{version})");
                state.idle.seat = Some(seat);
            } else if interface.as_str() == "ext_idle_notifier_v1" {
                let n = proxy.bind::<ExtIdleNotifierV1, _, _>(name, 1, qh, ());
                println!("[bind] ext_idle_notifier_v1 bound (v{version})");
                state.idle.notifier = Some(n);
            } else if interface.as_str() == "zwp_idle_inhibit_manager_v1" {
                let m = proxy.bind::<ZwpIdleInhibitManagerV1, _, _>(name, 1, qh, ());
                println!("[bind] zwp_idle_inhibit_manager_v1 bound (v{version})");
                state.inhibit.manager = Some(m);
            } else if interface.as_str() == "wl_compositor" {
                let c = proxy.bind::<WlCompositor, _, _>(name, 4.min(version), qh, ());
                state.comp = Some(c);
            } else if interface.as_str() == "wl_shm" {
                let s = proxy.bind::<WlShm, _, _>(name, 1, qh, ());
                state.shm = Some(s);
            }
        }
    }
}

impl Dispatch<ExtIdleNotificationV1, usize> for App {
    fn event(
        state: &mut Self,
        _: &ExtIdleNotificationV1,
        event: ext_idle_notification_v1::Event,
        data: &usize,
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        match event {
            ext_idle_notification_v1::Event::Idled => {
                let last = state.gamepad.last;
                state.idle.on_idled(*data, qh, last);
            }
            ext_idle_notification_v1::Event::Resumed => {
                state.idle.on_resumed();
            }
            _ => {}
        }
    }
}

fn usage(prog: &str) {
    eprintln!("Usage: {prog} [options]");
    eprintln!("  -t, --timeout <seconds> <command>   Run command after seconds of inactivity (repeatable)");
    eprintln!("  -r, --resume <command>               Run command when user becomes active");
    eprintln!("  -h, --help                           Print this help");
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let prog = args
        .first()
        .cloned()
        .unwrap_or_else(|| "idlerd".to_string());
    let mut app = App {
        comp: None,
        shm: None,
        idle: idle::State::new(),
        inhibit: inhibit::State::new(),
        gamepad: gamepad::State::new(),
    };
    let mut i = 1;
    while i < args.len() {
        let a = args[i].as_str();
        if a == "-t" || a == "--timeout" {
            if i + 2 >= args.len() {
                eprintln!("[error] --timeout requires two arguments: <seconds> <command>");
                std::process::exit(1);
            }
            let seconds: u32 = args[i + 1].parse().unwrap_or(0);
            let cmd = args[i + 2].clone();
            app.idle.rules.push(idle::Rule {
                seconds,
                command: cmd,
                notification: None,
            });
            i += 3;
        } else if a == "-r" || a == "--resume" {
            if i + 1 >= args.len() {
                eprintln!("[error] --resume requires an argument: <command>");
                std::process::exit(1);
            }
            app.idle.resume = Some(args[i + 1].clone());
            i += 2;
        } else if a == "-h" || a == "--help" {
            usage(&prog);
            return;
        } else {
            usage(&prog);
            std::process::exit(1);
        }
    }
    if app.idle.rules.is_empty() {
        eprintln!("[error] no --timeout rules given, nothing to do");
        std::process::exit(1);
    }
    for r in app.idle.rules.iter() {
        println!("[config] after {}s -> `{}`", r.seconds, r.command);
    }
    if let Some(cmd) = app.idle.resume.clone() {
        println!("[config] on resume -> `{cmd}`");
    }
    println!(
        "[config] gamepad idle threshold: {}s",
        gamepad::GAMEPAD_TIMEOUT
    );
    let conn = match Connection::connect_to_env() {
        Ok(c) => c,
        Err(_) => {
            eprintln!("[error] failed to connect to wayland display");
            std::process::exit(1);
        }
    };
    let mut queue = conn.new_event_queue();
    let qh = queue.handle();
    let registry = conn.display().get_registry(&qh, ());
    let _ = queue.roundtrip(&mut app);
    drop(registry);
    if app.idle.notifier.is_none() {
        eprintln!("[error] compositor does not support ext-idle-notify-v1");
        std::process::exit(1);
    }
    if app.idle.seat.is_none() {
        eprintln!("[error] no wl_seat found");
        std::process::exit(1);
    }
    let comp = app.comp.clone();
    let shm = app.shm.clone();
    app.inhibit.init(&qh, comp, shm);
    app.idle.register(&qh);
    app.gamepad.scan();
    app.gamepad.init_inotify();
    println!("[init] listening for idle/resume events... (Ctrl+C to quit)");
    let wl_fd = conn.backend().poll_fd().as_raw_fd();
    loop {
        if queue.flush().is_err() {
            break;
        }
        if queue.dispatch_pending(&mut app).is_err() {
            break;
        }
        let guard = match queue.prepare_read() {
            Some(g) => g,
            None => continue,
        };
        let npad = app.gamepad.items.len();
        let mut fds: Vec<libc::pollfd> = Vec::new();
        fds.push(libc::pollfd {
            fd: wl_fd,
            events: libc::POLLIN,
            revents: 0,
        });
        for g in app.gamepad.items.iter() {
            fds.push(libc::pollfd {
                fd: g.fd,
                events: libc::POLLIN,
                revents: 0,
            });
        }
        let has_inotify = app.gamepad.inotify_fd >= 0;
        if has_inotify {
            fds.push(libc::pollfd {
                fd: app.gamepad.inotify_fd,
                events: libc::POLLIN,
                revents: 0,
            });
        }
        let poll_timeout: libc::c_int = match (app.inhibit.active, app.gamepad.last) {
            (true, Some(t)) => {
                let elapsed = t.elapsed().as_secs();
                if elapsed >= gamepad::GAMEPAD_TIMEOUT {
                    app.inhibit.set(&qh, false);
                    -1
                } else {
                    ((gamepad::GAMEPAD_TIMEOUT - elapsed) * 1000).max(100) as libc::c_int
                }
            }
            _ => -1,
        };
        unsafe {
            libc::poll(
                fds.as_mut_ptr(),
                fds.len() as libc::nfds_t,
                poll_timeout,
            );
        }
        if fds[0].revents & libc::POLLIN != 0 {
            if guard.read().is_err() {
                break;
            }
        } else {
            drop(guard);
        }
        if queue.dispatch_pending(&mut app).is_err() {
            break;
        }
        let mut live: Vec<usize> = Vec::new();
        let mut dead: Vec<usize> = Vec::new();
        for idx in 0..npad {
            if idx >= fds.len() {
                break;
            }
            let r = fds[1 + idx].revents;
            if r & (libc::POLLERR | libc::POLLHUP) != 0 {
                dead.push(idx);
            } else if r & libc::POLLIN != 0 {
                live.push(idx);
            }
        }
        for idx in live {
            if idx >= app.gamepad.items.len() {
                continue;
            }
            app.gamepad.read_events(idx);
            app.inhibit.set(&qh, true);
            if app.idle.idle {
                app.idle.reregister(&qh);
            }
        }
        for idx in dead.into_iter().rev() {
            app.gamepad.remove(idx);
        }
        if has_inotify && fds.len() > 1 + npad && fds[1 + npad].revents & libc::POLLIN != 0
        {
            app.gamepad.handle_inotify();
        }
    }
    eprintln!("[error] wayland display disconnected");
    app.idle.cleanup();
    app.gamepad.cleanup();
    app.inhibit.cleanup();
}
