//! A system notification without any button. A click opens the window and decides nothing.

#[cfg(target_os = "macos")]
mod system {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use mac_notification_sys::{Notification, NotificationResponse, send_notification, set_application};

    /// Each notification that waits for a click holds a thread.
    const CLICKS: usize = 4;
    static WAITING: AtomicUsize = AtomicUsize::new(0);

    pub fn prepare(identifier: &str) {
        // Fails outside a bundle. Calling it anyway stops the library from asking other programs
        // for a name to borrow.
        if set_application(identifier).is_err() {
            crate::log("not installed as a program; notifications may not be shown");
        }
    }

    pub fn send(body: &str, clicked: impl FnOnce()) {
        let wait = WAITING.fetch_add(1, Ordering::SeqCst) < CLICKS;
        let mut options = Notification::new();
        options.wait_for_click(wait).asynchronous(!wait);
        match send_notification("Stayput", None, body, Some(&options)) {
            Ok(NotificationResponse::Click) => clicked(),
            Ok(_) => {}
            Err(_) => crate::log("cannot notify"),
        }
        WAITING.fetch_sub(1, Ordering::SeqCst);
    }
}

#[cfg(not(target_os = "macos"))]
mod system {
    pub fn prepare(_: &str) {}

    pub fn send(body: &str, clicked: impl FnOnce()) {
        let mut notification = notify_rust::Notification::new();
        // Some Linux desktops read markup in the body.
        let body = if cfg!(windows) { body.to_owned() } else { super::plain(body) };
        notification.summary("Stayput").body(&body);
        #[cfg(not(windows))]
        {
            // "default" is the click on the notification itself, not a button.
            notification.action("default", "Stayput");
            match notification.show() {
                Ok(shown) => shown.wait_for_action(|action| {
                    if action == "default" {
                        clicked();
                    }
                }),
                Err(_) => crate::log("cannot notify"),
            }
        }
        #[cfg(windows)]
        {
            let _ = clicked;
            if notification.show().is_err() {
                crate::log("cannot notify");
            }
        }
    }
}

pub use system::prepare;

#[cfg(any(test, not(any(target_os = "macos", windows))))]
pub fn plain(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// Sends from a thread of its own, because waiting for the click blocks.
pub fn send(body: String, clicked: impl FnOnce() + Send + 'static) {
    std::thread::spawn(move || system::send(&body, clicked));
}
