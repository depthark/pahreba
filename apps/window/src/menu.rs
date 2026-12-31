//! The menu of the program and of the tray icon: Open, New session, sessions that wait, Quit.

use pahreba_window::{
    text::{Texts, texts},
    waiting::Waiter,
};
use tauri::{
    AppHandle, Manager,
    image::Image,
    menu::{IsMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu},
    tray::TrayIconBuilder,
};

use crate::{log, shell, shell::Shell};

const TRAY: &str = "tray";
const WAIT: &str = "wait:";

fn item(app: &AppHandle, id: &str, text: &str, key: Option<&str>) -> tauri::Result<MenuItem<tauri::Wry>> {
    MenuItem::with_id(app, id, text, true, key)
}

/// A single `&` would mark the next letter as a shortcut and vanish.
pub fn label(name: &str) -> String {
    name.replace('&', "&&")
}

fn waiting(app: &AppHandle, t: &Texts, waiting: &[Waiter]) -> tauri::Result<Submenu<tauri::Wry>> {
    let menu = Submenu::new(app, t.waiting, true)?;
    for waiter in waiting {
        menu.append(&item(app, &format!("{WAIT}{}", waiter.id), &label(&waiter.name), None)?)?;
    }
    if waiting.is_empty() {
        menu.append(&MenuItem::new(app, t.none_waiting, false, None::<&str>)?)?;
    }
    Ok(menu)
}

/// The entries both menus share.
fn own(app: &AppHandle, t: &Texts, list: &[Waiter]) -> tauri::Result<Vec<Box<dyn IsMenuItem<tauri::Wry>>>> {
    Ok(vec![
        Box::new(item(app, "open", t.open, Some("CmdOrCtrl+O"))?),
        Box::new(item(app, "new", t.new_session, Some("CmdOrCtrl+N"))?),
        Box::new(waiting(app, t, list)?),
        Box::new(PredefinedMenuItem::separator(app)?),
        Box::new(item(app, "quit", t.quit, Some("CmdOrCtrl+Q"))?),
    ])
}

fn references(items: &[Box<dyn IsMenuItem<tauri::Wry>>]) -> Vec<&dyn IsMenuItem<tauri::Wry>> {
    items.iter().map(AsRef::as_ref).collect()
}

/// The menu bar. Without the entries for editing, copy and paste would not work on macOS.
fn bar(app: &AppHandle, t: &Texts, list: &[Waiter]) -> tauri::Result<Menu<tauri::Wry>> {
    let mut sessions = own(app, t, list)?;
    let menu = Menu::new(app)?;
    #[cfg(target_os = "macos")]
    {
        let quit = sessions.pop();
        sessions.pop();
        let first = Submenu::with_items(
            app,
            "Pahreba",
            true,
            &[
                &PredefinedMenuItem::about(app, Some(t.about), None)?,
                &PredefinedMenuItem::separator(app)?,
                &PredefinedMenuItem::hide(app, Some(t.hide))?,
                &PredefinedMenuItem::hide_others(app, Some(t.hide_others))?,
                &PredefinedMenuItem::show_all(app, Some(t.show_all))?,
                &PredefinedMenuItem::separator(app)?,
            ],
        )?;
        if let Some(quit) = quit {
            first.append(quit.as_ref())?;
        }
        menu.append(&first)?;
    }
    menu.append(&Submenu::with_items(app, t.sessions_menu, true, &references(&sessions))?)?;
    menu.append(&Submenu::with_items(
        app,
        t.edit,
        true,
        &[
            &PredefinedMenuItem::undo(app, Some(t.undo))?,
            &PredefinedMenuItem::redo(app, Some(t.redo))?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::cut(app, Some(t.cut))?,
            &PredefinedMenuItem::copy(app, Some(t.copy))?,
            &PredefinedMenuItem::paste(app, Some(t.paste))?,
            &PredefinedMenuItem::select_all(app, Some(t.select_all))?,
        ],
    )?)?;
    menu.append(&Submenu::with_items(
        app,
        t.view,
        true,
        &[
            &item(app, "zoom-in", t.zoom_in, Some("CmdOrCtrl+="))?,
            &item(app, "zoom-out", t.zoom_out, Some("CmdOrCtrl+-"))?,
            &item(app, "zoom-reset", t.actual_size, Some("CmdOrCtrl+0"))?,
        ],
    )?)?;
    menu.append(&Submenu::with_items(
        app,
        t.window,
        true,
        &[
            &PredefinedMenuItem::minimize(app, Some(t.minimize))?,
            &PredefinedMenuItem::maximize(app, Some(t.zoom))?,
            &PredefinedMenuItem::close_window(app, Some(t.close_window))?,
        ],
    )?)?;
    Ok(menu)
}

pub fn install(app: &AppHandle) -> tauri::Result<()> {
    let t = texts(app.state::<Shell>().lang);
    app.set_menu(bar(app, &t, &[])?)?;
    let tray = Menu::with_items(app, &references(&own(app, &t, &[])?))?;
    // A missing tray, as on some Linux desktops, is not a reason not to start.
    let built = TrayIconBuilder::with_id(TRAY)
        .icon_templated(Image::from_bytes(include_bytes!("../icons/tray.png"))?)
        .tooltip("Pahreba")
        .menu(&tray)
        .build(app);
    if built.is_err() {
        log("no tray icon");
    }
    Ok(())
}

/// Puts the sessions that wait into both menus and their number on the icon.
pub fn update(app: &AppHandle, list: &[Waiter]) {
    let t = texts(app.state::<Shell>().lang);
    let count = i64::try_from(list.len()).ok().filter(|count| *count > 0);
    let done = (|| -> tauri::Result<()> {
        app.set_menu(bar(app, &t, list)?)?;
        if let Some(tray) = app.tray_by_id(TRAY) {
            tray.set_menu(Some(Menu::with_items(app, &references(&own(app, &t, list)?))?))?;
            #[cfg(target_os = "macos")]
            tray.set_title(Some(count.map(|count| count.to_string()).unwrap_or_default()))?;
        }
        if let Some(window) = shell::window(app) {
            // Windows has no number on the icon; there the call says so.
            drop(window.set_badge_count(count));
        }
        Ok(())
    })();
    if done.is_err() {
        log("cannot update the menu");
    }
}

pub fn chosen(app: &AppHandle, id: &str) {
    match id {
        "open" => shell::show(app),
        "new" => shell::command(app, "new", "Alt+Shift+KeyN"),
        // The list of questions, where the person reads and decides. Nothing is decided here.
        id if id.starts_with(WAIT) => shell::command(app, "approvals", "Alt+Shift+KeyA"),
        // Ends this program only. The gateway and the sessions are processes of their own.
        "quit" => app.exit(0),
        "zoom-in" => zoom(app, |old| old * 1.2),
        "zoom-out" => zoom(app, |old| old / 1.2),
        "zoom-reset" => zoom(app, |_| 1.0),
        _ => {}
    }
}

fn zoom(app: &AppHandle, change: impl Fn(f64) -> f64) {
    let shell = app.state::<Shell>();
    let mut zoom = shell.zoom.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    *zoom = change(*zoom).clamp(0.5, 3.0);
    if shell::window(app).is_some_and(|window| window.set_zoom(*zoom).is_err()) {
        log("cannot zoom");
    }
}
