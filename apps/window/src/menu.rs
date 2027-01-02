//! The menu of the program and of the tray icon: Open, New session, sessions that wait, Quit.

use stayput_window::{text, waiting::Waiter};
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

fn waiting(app: &AppHandle, waiting: &[Waiter]) -> tauri::Result<Submenu<tauri::Wry>> {
    let menu = Submenu::new(app, text::WAITING, true)?;
    for waiter in waiting {
        menu.append(&item(app, &format!("{WAIT}{}", waiter.id), &label(&waiter.name), None)?)?;
    }
    if waiting.is_empty() {
        menu.append(&MenuItem::new(app, text::NONE_WAITING, false, None::<&str>)?)?;
    }
    Ok(menu)
}

/// The entries both menus share.
fn own(app: &AppHandle, list: &[Waiter]) -> tauri::Result<Vec<Box<dyn IsMenuItem<tauri::Wry>>>> {
    Ok(vec![
        Box::new(item(app, "open", text::OPEN, Some("CmdOrCtrl+O"))?),
        Box::new(item(app, "new", text::NEW_SESSION, Some("CmdOrCtrl+N"))?),
        Box::new(waiting(app, list)?),
        Box::new(PredefinedMenuItem::separator(app)?),
        Box::new(item(app, "quit", text::QUIT, Some("CmdOrCtrl+Q"))?),
    ])
}

fn references(items: &[Box<dyn IsMenuItem<tauri::Wry>>]) -> Vec<&dyn IsMenuItem<tauri::Wry>> {
    items.iter().map(AsRef::as_ref).collect()
}

/// The menu bar. Without the entries for editing, copy and paste would not work on macOS.
fn bar(app: &AppHandle, list: &[Waiter]) -> tauri::Result<Menu<tauri::Wry>> {
    let mut sessions = own(app, list)?;
    let menu = Menu::new(app)?;
    #[cfg(target_os = "macos")]
    {
        let quit = sessions.pop();
        sessions.pop();
        let first = Submenu::with_items(
            app,
            "Stayput",
            true,
            &[
                &PredefinedMenuItem::about(app, Some(text::ABOUT), None)?,
                &PredefinedMenuItem::separator(app)?,
                &PredefinedMenuItem::hide(app, Some(text::HIDE))?,
                &PredefinedMenuItem::hide_others(app, Some(text::HIDE_OTHERS))?,
                &PredefinedMenuItem::show_all(app, Some(text::SHOW_ALL))?,
                &PredefinedMenuItem::separator(app)?,
            ],
        )?;
        if let Some(quit) = quit {
            first.append(quit.as_ref())?;
        }
        menu.append(&first)?;
    }
    menu.append(&Submenu::with_items(app, text::SESSIONS_MENU, true, &references(&sessions))?)?;
    menu.append(&Submenu::with_items(
        app,
        text::EDIT,
        true,
        &[
            &PredefinedMenuItem::undo(app, Some(text::UNDO))?,
            &PredefinedMenuItem::redo(app, Some(text::REDO))?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::cut(app, Some(text::CUT))?,
            &PredefinedMenuItem::copy(app, Some(text::COPY))?,
            &PredefinedMenuItem::paste(app, Some(text::PASTE))?,
            &PredefinedMenuItem::select_all(app, Some(text::SELECT_ALL))?,
        ],
    )?)?;
    menu.append(&Submenu::with_items(
        app,
        text::VIEW,
        true,
        &[
            &item(app, "zoom-in", text::ZOOM_IN, Some("CmdOrCtrl+="))?,
            &item(app, "zoom-out", text::ZOOM_OUT, Some("CmdOrCtrl+-"))?,
            &item(app, "zoom-reset", text::ACTUAL_SIZE, Some("CmdOrCtrl+0"))?,
        ],
    )?)?;
    menu.append(&Submenu::with_items(
        app,
        text::WINDOW,
        true,
        &[
            &PredefinedMenuItem::minimize(app, Some(text::MINIMIZE))?,
            &PredefinedMenuItem::maximize(app, Some(text::ZOOM))?,
            &PredefinedMenuItem::close_window(app, Some(text::CLOSE_WINDOW))?,
        ],
    )?)?;
    Ok(menu)
}

pub fn install(app: &AppHandle) -> tauri::Result<()> {
    app.set_menu(bar(app, &[])?)?;
    let tray = Menu::with_items(app, &references(&own(app, &[])?))?;
    // A missing tray, as on some Linux desktops, is not a reason not to start.
    let built = TrayIconBuilder::with_id(TRAY)
        .icon_templated(Image::from_bytes(include_bytes!("../icons/tray.png"))?)
        .tooltip("Stayput")
        .menu(&tray)
        .build(app);
    if built.is_err() {
        log("no tray icon");
    }
    Ok(())
}

/// Puts the sessions that wait into both menus and their number on the icon.
pub fn update(app: &AppHandle, list: &[Waiter]) {
    let count = i64::try_from(list.len()).ok().filter(|count| *count > 0);
    let done = (|| -> tauri::Result<()> {
        app.set_menu(bar(app, list)?)?;
        if let Some(tray) = app.tray_by_id(TRAY) {
            tray.set_menu(Some(Menu::with_items(app, &references(&own(app, list)?))?))?;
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
