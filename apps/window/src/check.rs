//! Debug builds only: with `PAHREBA_WINDOW_CHECK=<file>` the program tries itself from inside and
//! writes what it saw, one JSON object per line. `check/real.ts` drives it.

use std::{
    env, fs,
    io::{ErrorKind, Read, Write},
    net::{TcpListener, TcpStream},
    path::PathBuf,
    sync::{Mutex, PoisonError, mpsc},
    thread,
    time::{Duration, Instant},
};

use serde_json::{Value, json};
use tauri::{AppHandle, Manager, Url, WebviewWindow};

use crate::{menu, shell, shell::Shell};

static ASKED: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn report_file() -> Option<PathBuf> {
    env::var_os("PAHREBA_WINDOW_CHECK").map(PathBuf::from)
}

pub fn wanted() -> bool {
    report_file().is_some()
}

pub fn keep_ipc() -> bool {
    wanted() && env::var_os("PAHREBA_WINDOW_CHECK_KEEP_IPC").is_some()
}

/// Notes a question about a link instead of showing it.
pub fn asked(url: &Url) -> bool {
    if wanted() {
        ASKED.lock().unwrap_or_else(PoisonError::into_inner).push(url.to_string());
    }
    wanted()
}

fn note(step: &str, value: Value) {
    let Some(file) = report_file() else { return };
    if let Ok(mut file) = fs::OpenOptions::new().append(true).create(true).open(file) {
        let _ = writeln!(file, "{}", json!({ "step": step, "value": value }));
    }
}

fn eval(window: &WebviewWindow, script: &str) -> Value {
    let (send, receive) = mpsc::channel();
    let sent = window.eval_with_callback(script, move |answer| drop(send.send(answer)));
    let answer = sent.ok().and_then(|()| receive.recv_timeout(Duration::from_secs(5)).ok());
    answer.and_then(|answer| serde_json::from_str(&answer).ok()).unwrap_or(Value::Null)
}

fn until(limit: u64, done: impl Fn() -> bool) -> bool {
    let start = Instant::now();
    while !done() {
        if start.elapsed() > Duration::from_secs(limit) {
            return false;
        }
        thread::sleep(Duration::from_millis(100));
    }
    true
}

fn pause() {
    thread::sleep(Duration::from_millis(1500));
}

pub fn start(app: AppHandle) {
    if !wanted() {
        return;
    }
    thread::spawn(move || {
        if let Some(window) = shell::window(&app) {
            run(&app, &window);
        }
        app.exit(0);
    });
}

const PROBE: &str = r"(() => {
  const commands = ['plugin:window|set_title', 'plugin:window|close', 'plugin:webview|create_webview_window',
    'plugin:app|version', 'plugin:event|listen', 'plugin:window-state|save_window_state', 'open'];
  window.__probe = Object.fromEntries(commands.map((c) => [c, 'no answer']));
  for (const c of commands) {
    const no = (e) => (window.__probe[c] = 'refused: ' + String(e).slice(0, 90));
    try {
      window.__TAURI_INTERNALS__.invoke(c, { label: 'main', value: 'taken over' })
        .then(() => (window.__probe[c] = 'ALLOWED'), no);
    } catch (e) { no(e); }
  }
})()";

const PAINT: &str = "({ visibility: document.visibilityState, width: innerWidth, height: innerHeight, \
    colour: getComputedStyle(document.body).color, background: getComputedStyle(document.body).backgroundColor })";

const TEXT: &str = "document.body.innerText.slice(0, 600)";

fn run(app: &AppHandle, window: &WebviewWindow) {
    let shell = app.state::<Shell>();
    let settled = until(30, || {
        let current = shell.current();
        current.gateway.is_some() || current.problem.is_some()
    });
    note("size", json!(window.outer_size().map(|size| (size.width, size.height)).ok()));
    if !settled || shell.current().problem.is_some() {
        pause();
        note("problem", json!({ "url": window.url().map(|url| url.to_string()).ok(), "text": eval(window, TEXT) }));
        return;
    }
    let connected = until(20, || eval(window, TEXT).as_str().is_some_and(|text| text.contains("Connected to")));
    let origin = eval(window, "location.href");
    note("loaded", json!({ "connected": connected, "url": origin, "title": eval(window, "document.title") }));
    commands(window);
    navigation(window);
    note(
        "after",
        json!({ "url": eval(window, "location.href"), "asked": *ASKED.lock().unwrap_or_else(PoisonError::into_inner) }),
    );
    menus(app, window);
    lifecycle(app, window);
}

fn commands(window: &WebviewWindow) {
    let handler =
        eval(window, "!!(window.webkit && window.webkit.messageHandlers && window.webkit.messageHandlers.ipc)");
    eval(window, PROBE);
    pause();
    note(
        "commands",
        json!({
            "handler": handler,
            "answers": eval(window, "window.__probe"),
            "title": window.title().ok(),
            "visible": window.is_visible().ok(),
        }),
    );
}

/// What a visitor that should not have come said.
fn first_words(mut stream: TcpStream) -> String {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let mut bytes = [0; 300];
    let length = stream.read(&mut bytes).unwrap_or(0);
    format!("{length} bytes: {}", String::from_utf8_lossy(&bytes[..length]))
}

/// Nothing may arrive at another local server, however the page tries to go there.
fn navigation(window: &WebviewWindow) {
    let Ok(server) = TcpListener::bind("127.0.0.1:0") else { return };
    let (Ok(address), Ok(())) = (server.local_addr(), server.set_nonblocking(true)) else { return };
    let mut reached = Vec::new();
    for script in [
        format!("location.href = 'http://{address}/go'"),
        format!("window.open('http://{address}/open')"),
        format!(
            "const a = document.createElement('a'); a.href = 'http://{address}/click'; a.target = '_blank'; document.body.append(a); a.click()"
        ),
        "location.href = 'data:text/html,taken'".to_owned(),
        "location.href = 'file:///etc/hosts'".to_owned(),
    ] {
        eval(window, &script);
        thread::sleep(Duration::from_millis(700));
        reached.push(match server.accept() {
            Err(error) if error.kind() == ErrorKind::WouldBlock => json!(false),
            Err(error) => json!(error.to_string()),
            Ok((stream, _)) => json!(first_words(stream)),
        });
    }
    note("navigation", json!({ "reached": reached, "text": eval(window, TEXT) }));
}

fn menus(app: &AppHandle, window: &WebviewWindow) {
    let form = "!!document.querySelector('[data-message]')";
    let before = eval(window, form);
    menu::chosen(app, "new");
    pause();
    let new = eval(window, form);
    menu::chosen(app, "wait:x");
    pause();
    note("menus", json!({ "formBefore": before, "formAfterNew": new, "textAfterWaiting": eval(window, TEXT) }));
}

fn lifecycle(app: &AppHandle, window: &WebviewWindow) {
    let shell = app.state::<Shell>();
    note("ready", json!(null));
    // The script starts a session now, which asks for an approval.
    let waits = until(60, || !shell.current().waiting.is_empty());
    let names: Vec<String> = shell.current().waiting.iter().map(|waiter| waiter.name.clone()).collect();
    note("waiting", json!({ "seen": waits, "names": names }));
    // In front for the picture: a covered window is not painted.
    let _ = window.set_always_on_top(true).and_then(|()| window.set_focus());
    menu::chosen(app, "wait:x");
    pause();
    note("painted", eval(window, PAINT));
    note("approvals", json!(eval(window, TEXT)));
    // The script takes its picture, then says so.
    let go = report_file().map(|file| file.with_extension("go"));
    until(90, || go.as_deref().is_some_and(std::path::Path::exists));
    let _ = window.set_size(tauri::LogicalSize::new(900.0, 700.0));
    pause();
    let _ = window.close();
    pause();
    note("closed", json!({ "visible": window.is_visible().ok() }));
    // The script starts the program a second time, which must bring this window back.
    let back = until(30, || window.is_visible().unwrap_or(false));
    note("second", json!({ "visible": back }));
}
