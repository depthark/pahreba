//! Looks at the sessions itself, not through the page.

use std::{thread, time::Duration};

use pahreba_window::{text::texts, waiting::Waiting};
use tauri::{AppHandle, Manager};

use crate::{log, menu, notify, shell, shell::Shell};

/// At most this many notifications at once; the number on the icon tells the rest.
const AT_ONCE: usize = 3;

pub fn start(app: AppHandle) {
    let Ok(folder) = pahreba_host::default_folder() else { return log("no home folder; sessions are not watched") };
    thread::spawn(move || {
        let mut watcher = pahreba_host::watch(&folder);
        let mut waiting = Waiting::default();
        loop {
            match watcher.next(Duration::from_secs(60)) {
                Ok(Some(sessions)) => tell(&app, &mut waiting, &sessions),
                Ok(None) => {}
                // Perhaps for a moment only.
                Err(_) => thread::sleep(Duration::from_secs(5)),
            }
        }
    });
}

fn tell(app: &AppHandle, waiting: &mut Waiting, sessions: &[pahreba_contracts::session::SessionInfo]) {
    let change = waiting.update(sessions);
    let shell = app.state::<Shell>();
    if shell.current().waiting != change.all {
        shell.current().waiting.clone_from(&change.all);
        log(&format!("sessions that wait: {}", change.all.len()));
        menu::update(app, &change.all);
    }
    let t = texts(shell.lang);
    for waiter in change.new.iter().take(AT_ONCE) {
        log("notifying");
        let app = app.clone();
        notify::send(format!("{} {}", waiter.name, t.waits), move || shell::show(&app));
    }
}
