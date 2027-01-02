//! The window of Stayput: shows the app that `stayput app` serves, and says when a session waits.
//!
//! The page shows foreign text, so it gets nothing of this program: no capability, no command.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(debug_assertions)]
mod check;
mod menu;
mod notify;
mod shell;
#[cfg(test)]
mod tests;
mod watch;

use std::io::Write;

use stayput_window::text::Lang;
use tauri::{Manager, RunEvent, WindowEvent};
use tauri_plugin_window_state::StateFlags;

/// Lines for whoever started the program in a terminal. Never a link, a token or a session's text.
fn log(line: &str) {
    let _ = writeln!(std::io::stderr(), "stayput-window: {line}");
}

/// The language of the system; `STAYPUT_LANG` wins, as in the `stayput` program.
fn language() -> Lang {
    let tag = std::env::var("STAYPUT_LANG").ok().or_else(sys_locale::get_locale);
    Lang::from_tag(&tag.unwrap_or_default())
}

/// The configuration and icons, read at build time. Only one place may expand this.
fn context<R: tauri::Runtime>() -> tauri::Context<R> {
    tauri::generate_context!()
}

fn main() {
    let state = StateFlags::SIZE | StateFlags::POSITION | StateFlags::MAXIMIZED;
    let builder = tauri::Builder::default()
        // First, so that a second start does nothing but show the window that exists.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| shell::show(app)))
        .plugin(tauri_plugin_window_state::Builder::new().with_state_flags(state).build())
        .register_uri_scheme_protocol(stayput_window::address::OWN_SCHEME, |context, request| {
            shell::own_page(context.app_handle(), request.uri().path())
        })
        .setup(|app| {
            let lang = language();
            app.manage(shell::Shell::new(lang));
            menu::install(app.handle())?;
            shell::build(app.handle())?;
            notify::prepare(&app.config().identifier);
            watch::start(app.handle().clone());
            shell::connect(app.handle());
            #[cfg(debug_assertions)]
            check::start(app.handle().clone());
            Ok(())
        })
        .on_menu_event(|app, event| menu::chosen(app, event.id().as_ref()))
        .on_window_event(|window, event| {
            // On macOS the window only hides, so that the program can go on to notify.
            if let WindowEvent::CloseRequested { api, .. } = event
                && cfg!(target_os = "macos")
            {
                api.prevent_close();
                if window.hide().is_err() {
                    log("cannot hide the window");
                }
            }
        });
    let run = builder.build(context()).map(|app| {
        app.run(|app, event| {
            #[cfg(target_os = "macos")]
            if let RunEvent::Reopen { .. } = event {
                shell::show(app);
            }
            #[cfg(not(target_os = "macos"))]
            let _: (&tauri::AppHandle, RunEvent) = (app, event);
        });
    });
    if let Err(error) = run {
        log(&format!("cannot start: {error}"));
        std::process::exit(1);
    }
}
