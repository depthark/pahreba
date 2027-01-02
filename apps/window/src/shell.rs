//! The one window: what it shows and what it refuses.

use std::{
    ffi::OsString,
    fs,
    net::{SocketAddr, TcpStream},
    path::PathBuf,
    process::{Command, Stdio},
    sync::{Mutex, MutexGuard, PoisonError},
    thread,
    time::{Duration, Instant},
};

use stayput_window::{
    address::{self, Decision},
    link,
    page::{self, Problem},
    program,
    text::{Lang, texts},
    waiting::Waiter,
};
use tauri::{
    AppHandle, Manager, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
    http::{Response, header},
    webview::NewWindowResponse,
};

use crate::log;

const WINDOW: &str = "main";
/// After a question about a link, the next one waits this long, so that a page cannot nag.
const QUIET: Duration = Duration::from_secs(5);

#[derive(Default)]
pub struct Current {
    /// The link in use. Only its origin may load.
    pub gateway: Option<Url>,
    pub problem: Option<Problem>,
    /// `window.json` of the gateway as it was when we got the link. A new gateway writes another.
    stamp: Vec<u8>,
    connecting: bool,
    asking: bool,
    asked: Option<Instant>,
    pub waiting: Vec<Waiter>,
}

pub struct Shell {
    pub lang: Lang,
    current: Mutex<Current>,
    pub zoom: Mutex<f64>,
}

impl Shell {
    pub fn new(lang: Lang) -> Self {
        Self { lang, current: Mutex::default(), zoom: Mutex::new(1.0) }
    }

    pub fn current(&self) -> MutexGuard<'_, Current> {
        self.current.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub fn home() -> Option<PathBuf> {
    let home: Option<OsString> = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
    home.filter(|home| !home.is_empty()).map(PathBuf::from)
}

pub fn window(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window(WINDOW)
}

pub fn build(app: &AppHandle) -> tauri::Result<()> {
    let start = WebviewUrl::CustomProtocol(page::STARTING.parse().map_err(tauri::Error::InvalidUrl)?);
    let (navigation, popup) = (app.clone(), app.clone());
    let builder = WebviewWindowBuilder::new(app, WINDOW, start)
        .title("Stayput")
        .inner_size(1200.0, 800.0)
        .min_inner_size(360.0, 480.0)
        // The page moves its panes by drag and drop. A dropped file would navigate, which is refused.
        .disable_drag_drop_handler()
        .on_navigation(move |url| may_load(&navigation, url))
        .on_new_window(move |url, _| {
            if address::decide(&url, None) == Decision::AskBrowser {
                ask_browser(&popup, url);
            }
            NewWindowResponse::Deny
        })
        .on_download(|_, _| false);
    #[cfg(debug_assertions)]
    let builder = builder.incognito(crate::check::wanted());
    let window = builder.build()?;
    cut_ipc(&window);
    Ok(())
}

/// No command is allowed to the page anyway (no capability). On macOS the channel it would use is
/// removed too, so that a fault in that check would still have nothing to reach.
fn cut_ipc(window: &WebviewWindow) {
    #[cfg(debug_assertions)]
    if crate::check::keep_ipc() {
        return;
    }
    #[cfg(target_os = "macos")]
    {
        #[allow(unsafe_code, reason = "WebKit is reached only through Objective-C")]
        let cut = window.with_webview(|webview| {
            let controller = webview.controller().cast::<objc2_web_kit::WKUserContentController>();
            // SAFETY: Tauri gives the controller of this webview, alive for the whole call, and
            // calls us on the main thread, which WebKit requires.
            if let Some(controller) = unsafe { controller.as_ref() } {
                unsafe { controller.removeScriptMessageHandlerForName(objc2_foundation::ns_string!("ipc")) };
            }
        });
        if cut.is_err() {
            log("cannot remove the message handler");
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = window;
}

pub fn own_page(app: &AppHandle, path: &str) -> Response<Vec<u8>> {
    let shell = app.state::<Shell>();
    let problem = shell.current().problem.clone().filter(|_| path != "/starting");
    let mut response = Response::new(page::html(shell.lang, problem.as_ref()).into_bytes());
    for (name, value) in
        [(header::CONTENT_TYPE, "text/html; charset=utf-8"), (header::CONTENT_SECURITY_POLICY, page::CSP)]
    {
        response.headers_mut().insert(name, header::HeaderValue::from_static(value));
    }
    response
}

fn may_load(app: &AppHandle, url: &Url) -> bool {
    let shell = app.state::<Shell>();
    let (gateway, problem) = {
        let current = shell.current();
        (current.gateway.clone(), current.problem.is_some())
    };
    if address::is_own_page(url) && url.path() == page::RETRY {
        if problem {
            connect(app);
        }
        return false;
    }
    match address::decide(url, gateway.as_ref()) {
        Decision::Load => true,
        Decision::AskBrowser => {
            ask_browser(app, url.clone());
            false
        }
        Decision::Block => false,
    }
}

/// The page cannot open anything by itself: the person answers a question of the system first.
fn ask_browser(app: &AppHandle, url: Url) {
    {
        let shell = app.state::<Shell>();
        let mut current = shell.current();
        if current.asking || current.asked.is_some_and(|at| at.elapsed() < QUIET) {
            return;
        }
        current.asking = true;
    }
    let app = app.clone();
    thread::spawn(move || {
        if question(&app, &url) {
            open_in_browser(&url);
        }
        let shell = app.state::<Shell>();
        let mut current = shell.current();
        (current.asking, current.asked) = (false, Some(Instant::now()));
    });
}

fn question(app: &AppHandle, url: &Url) -> bool {
    #[cfg(debug_assertions)]
    if crate::check::asked(url) {
        return false;
    }
    let t = texts(app.state::<Shell>().lang);
    let mut dialog = rfd::MessageDialog::new()
        .set_title(t.ask_title)
        .set_description(format!("{}\n\n{}", t.ask_body, address::shown(url)))
        // Cancel comes first, so that the Return key does not open anything.
        .set_buttons(rfd::MessageButtons::OkCancelCustom(t.ask_cancel.into(), t.ask_open.into()));
    if let Some(window) = window(app) {
        dialog = dialog.set_parent(&window);
    }
    dialog.show() == rfd::MessageDialogResult::Custom(t.ask_open.into())
}

fn open_in_browser(url: &Url) {
    let (program, args): (_, &[&str]) = if cfg!(target_os = "macos") {
        ("/usr/bin/open", &[])
    } else if cfg!(windows) {
        ("rundll32", &["url.dll,FileProtocolHandler"])
    } else {
        ("xdg-open", &[])
    };
    let mut command = Command::new(program);
    command.args(args).arg(url.as_str()).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    if !command.status().is_ok_and(|status| status.success()) {
        log("cannot open the browser");
    }
}

fn stamp() -> Vec<u8> {
    home().and_then(|home| fs::read(home.join(".stayput/gateway/window.json")).ok()).unwrap_or_default()
}

/// Is the gateway we got the link from gone or replaced?
fn stale(gateway: &Url, then: &[u8]) -> bool {
    let answers = gateway.port().is_some_and(|port| {
        let address = SocketAddr::from(([127, 0, 0, 1], port));
        TcpStream::connect_timeout(&address, Duration::from_millis(500)).is_ok()
    });
    !answers || stamp() != then
}

fn go(app: &AppHandle, url: &str) {
    let done = window(app).zip(Url::parse(url).ok()).map(|(window, url)| window.navigate(url));
    if !matches!(done, Some(Ok(()))) {
        log("cannot show the page");
    }
}

/// Finds the program, asks it for the link and shows that, or says what is missing.
pub fn connect(app: &AppHandle) {
    let shell = app.state::<Shell>();
    {
        let mut current = shell.current();
        if current.connecting {
            return;
        }
        current.connecting = true;
        (current.gateway, current.problem) = (None, None);
    }
    let (app, lang) = (app.clone(), shell.lang);
    thread::spawn(move || {
        go(&app, page::STARTING);
        let own = std::env::current_exe().ok();
        let path = program::person_path(std::env::var_os("PATH"), std::env::var_os("SHELL").as_deref());
        let found = program::find(own.as_deref().and_then(|file| file.parent()), path.as_deref());
        let answer = match found {
            None => Err(Problem::Missing),
            Some(program) => {
                link::ask(&program, lang.tag(), home().as_deref(), path.as_deref()).map_err(Problem::Failed)
            }
        };
        let next = {
            let shell = app.state::<Shell>();
            let mut current = shell.current();
            current.connecting = false;
            match answer {
                Ok(link) => {
                    (current.gateway, current.stamp) = (Some(link.clone()), stamp());
                    log("the app is shown");
                    link.to_string()
                }
                Err(problem) => {
                    log("the app cannot be shown");
                    current.problem = Some(problem);
                    page::PROBLEM.to_owned()
                }
            }
        };
        go(&app, &next);
    });
}

/// Brings the window back, with a new link when the gateway is not the one we know.
pub fn show(app: &AppHandle) {
    let Some(window) = window(app) else { return };
    let shown = window.show().and_then(|()| window.unminimize()).and_then(|()| window.set_focus());
    if shown.is_err() {
        log("cannot show the window");
    }
    let (gateway, then, problem) = {
        let shell = app.state::<Shell>();
        let current = shell.current();
        (current.gateway.clone(), current.stamp.clone(), current.problem.is_some())
    };
    if problem || gateway.is_some_and(|gateway| stale(&gateway, &then)) {
        connect(app);
    }
}

/// Presses the app's own shortcut for a command, which the person may have changed. One way only:
/// the script is ours and nothing comes back.
pub fn command(app: &AppHandle, name: &str, fallback: &str) {
    show(app);
    let Some(window) = window(app) else { return };
    if app.state::<Shell>().current().gateway.is_none() {
        return;
    }
    if window.eval(press(name, fallback)).is_err() {
        log("cannot reach the page");
    }
}

/// `name` and `fallback` are constants of this program.
fn press(name: &str, fallback: &str) -> String {
    format!(
        "(() => {{ let keys; try {{ keys = JSON.parse(localStorage.getItem('stayput.settings')).shortcuts.{name} }} catch {{}} \
         const parts = (typeof keys === 'string' ? keys : '{fallback}').split('+'); const code = parts.pop(); \
         const mac = /Mac/.test(navigator.platform); const has = (part) => parts.includes(part); \
         window.dispatchEvent(new KeyboardEvent('keydown', {{ code, altKey: has('Alt'), shiftKey: has('Shift'), \
         metaKey: mac ? has('Mod') : has('Meta'), ctrlKey: mac ? has('Ctrl') : has('Mod'), bubbles: true, cancelable: true }})) }})()"
    )
}
