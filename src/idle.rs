use wayland_client::protocol::wl_seat::WlSeat;
use wayland_client::QueueHandle;
use wayland_protocols::ext::idle_notify::v1::client::ext_idle_notification_v1::ExtIdleNotificationV1;
use wayland_protocols::ext::idle_notify::v1::client::ext_idle_notifier_v1::ExtIdleNotifierV1;

use crate::command;
use crate::gamepad;

pub struct Rule {
    pub seconds: u32,
    pub command: String,
    pub notification: Option<ExtIdleNotificationV1>,
}

pub struct State {
    pub rules: Vec<Rule>,
    pub resume: Option<String>,
    pub idle: bool,
    pub notifier: Option<ExtIdleNotifierV1>,
    pub seat: Option<WlSeat>,
}

impl State {
    pub fn new() -> Self {
        Self {
            rules: Vec::new(),
            resume: None,
            idle: false,
            notifier: None,
            seat: None,
        }
    }

    pub fn register(&mut self, qh: &QueueHandle<crate::App>) {
        if let (Some(n), Some(s)) = (self.notifier.clone(), self.seat.clone()) {
            for (i, r) in self.rules.iter_mut().enumerate() {
                let ms = r.seconds * 1000;
                println!("[init] registering timeout: {ms}ms -> `{}`", r.command);
                r.notification = Some(n.get_idle_notification(ms, &s, qh, i));
            }
        }
    }

    pub fn reregister(&mut self, qh: &QueueHandle<crate::App>) {
        self.idle = false;
        if let Some(cmd) = self.resume.clone() {
            println!("[event] WAKE -> running: {cmd}");
            command::run(&cmd);
        }
        if let (Some(n), Some(s)) = (self.notifier.clone(), self.seat.clone()) {
            for (i, r) in self.rules.iter_mut().enumerate() {
                if let Some(old) = r.notification.take() {
                    old.destroy();
                }
                let ms = r.seconds * 1000;
                r.notification = Some(n.get_idle_notification(ms, &s, qh, i));
            }
        }
        println!(
            "[gamepad] re-registered {} notifications",
            self.rules.len()
        );
    }

    pub fn on_idled(
        &mut self,
        idx: usize,
        qh: &QueueHandle<crate::App>,
        last: Option<std::time::Instant>,
    ) {
        if idx >= self.rules.len() {
            return;
        }
        if let Some(t) = last {
            let elapsed = t.elapsed().as_secs();
            if elapsed < gamepad::GAMEPAD_TIMEOUT {
                println!(
                    "[event] IDLED but gamepad active {elapsed}s ago, skipping: {}",
                    self.rules[idx].command
                );
                if let (Some(n), Some(s)) = (self.notifier.clone(), self.seat.clone())
                {
                    if let Some(old) = self.rules[idx].notification.take() {
                        old.destroy();
                    }
                    let ms = self.rules[idx].seconds * 1000;
                    self.rules[idx].notification =
                        Some(n.get_idle_notification(ms, &s, qh, idx));
                }
                return;
            }
        }
        println!("[event] IDLED -> running: {}", self.rules[idx].command);
        self.idle = true;
        let cmd = self.rules[idx].command.clone();
        command::run(&cmd);
    }

    pub fn on_resumed(&mut self) {
        if self.idle {
            println!("[event] RESUMED");
            self.idle = false;
            if let Some(cmd) = self.resume.clone() {
                println!("[event] RESUMED -> running: {cmd}");
                command::run(&cmd);
            }
        }
    }

    pub fn cleanup(&mut self) {
        for r in self.rules.iter_mut() {
            if let Some(n) = r.notification.take() {
                n.destroy();
            }
        }
        self.notifier.take();
        self.seat.take();
    }
}
