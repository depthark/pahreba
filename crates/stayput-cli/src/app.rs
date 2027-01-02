//! The app: one background process that serves it, and the commands around it.

use std::{
    fs,
    io::{Read, Write},
    net::{SocketAddr, TcpStream},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Arc,
    time::{Duration, Instant},
};

use serde::Deserialize;
use serde_json::json;
use stayput_contracts::{
    Exit,
    gateway::{Right, Start},
};
use stayput_gateway::{Devices, Embedded, Gateway, Launcher, Options};

use crate::{
    App,
    args::PhoneRight,
    lang::{Arg, Code},
    launch::{Order, launch, sessions},
    safe::safe,
};

include!(concat!(env!("OUT_DIR"), "/app.rs"));

/// Where the page looks for the app of the window.
const WINDOW: &str = "window.json";
const NAMES: &str = "names.json";
const BROWSER: &str = "browser on this computer";
const START: Duration = Duration::from_secs(10);

fn folder(app: &App) -> Result<PathBuf, String> {
    Ok(app.home.as_ref().ok_or_else(|| app.lang.t("no-home"))?.join("gateway"))
}

/// Address and token of the gateway that runs, if one does.
#[derive(Deserialize, PartialEq, Eq)]
struct Window {
    address: SocketAddr,
    token: String,
}

fn window(folder: &Path) -> Option<Window> {
    serde_json::from_slice(&fs::read(folder.join(WINDOW)).ok()?).ok()
}

/// The gateway that runs and answers. A file left by a killed one does not count.
fn running(folder: &Path) -> Option<Window> {
    let window = window(folder)?;
    let limit = Duration::from_secs(2);
    let mut stream = TcpStream::connect_timeout(&window.address, limit).ok()?;
    stream.set_read_timeout(Some(limit)).ok()?;
    write!(stream, "GET /health HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n\r\n", window.address).ok()?;
    let mut start = [0; 12];
    stream.read_exact(&mut start).ok()?;
    start.ends_with(b"200").then_some(window)
}

/// Names under which a proxy of the person reaches the gateway, such as `mac.example.ts.net`.
fn names(folder: &Path) -> Vec<String> {
    fs::read(folder.join(NAMES)).ok().and_then(|text| serde_json::from_slice(&text).ok()).unwrap_or_default()
}

fn failed(app: &App, message: &str) -> Exit {
    app.screen.lock().failure(message);
    Exit::Error
}

fn wrong(app: &App, error: &impl ToString) -> String {
    app.lang.detail(app.lang.t("app-failed"), &error.to_string())
}

/// Starts the gateway if none runs.
fn ensure(app: &App) -> Result<(PathBuf, Window), String> {
    let folder = folder(app)?;
    if let Some(window) = running(&folder) {
        return Ok((folder, window));
    }
    if APP.is_empty() {
        return Err(app.lang.t("app-missing"));
    }
    let program = std::env::current_exe().map_err(|error| wrong(app, &error))?;
    let mut command = Command::new(program);
    command.arg("gateway-process").args(["--lang", app.lang.code().tag()]);
    if let Some(port) = app.options.port {
        command.args(["--port", &port.to_string()]);
    }
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    if let Some(home) = &app.home {
        command.current_dir(home.parent().unwrap_or(home));
    }
    stayput_host::detach(&mut command);
    let mut child = command.spawn().map_err(|error| wrong(app, &error))?;
    let start = Instant::now();
    while start.elapsed() < START {
        if let Some(window) = running(&folder) {
            return Ok((folder, window));
        }
        if let Ok(Some(status)) = child.try_wait() {
            return Err(wrong(app, &status));
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    Err(app.lang.t("app-failed"))
}

/// Opens the app in the browser. The address holds a code that works once, for ten minutes.
pub fn open(app: &App, no_browser: bool) -> Exit {
    let link = ensure(app).and_then(|(folder, window)| {
        let devices = Devices::open(&folder).map_err(|error| wrong(app, &error))?;
        let code = devices.pair_tab(BROWSER, Right::Approve).map_err(|error| wrong(app, &error))?;
        Ok(format!("http://{}/#pair={code}", window.address))
    });
    let link = match link {
        Ok(link) => link,
        Err(message) => return failed(app, &message),
    };
    let opened = !no_browser && browser(&link);
    let key = if opened { "app-opened" } else { "app-open-yourself" };
    app.screen.lock().item(json!({ "type": "app", "link": link }), &app.lang.about(key, "link", &link));
    Exit::Done
}

fn browser(link: &str) -> bool {
    let (program, args): (_, &[&str]) = if cfg!(target_os = "macos") {
        ("/usr/bin/open", &[])
    } else if cfg!(windows) {
        ("rundll32", &["url.dll,FileProtocolHandler"])
    } else {
        ("xdg-open", &[])
    };
    let quiet = |command: &mut Command| {
        command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
    };
    quiet(Command::new(program).args(args).arg(link))
}

/// Ends the gateway. Sessions go on.
pub fn close(app: &App) -> Exit {
    let folder = match folder(app) {
        Ok(folder) => folder,
        Err(message) => return failed(app, &message),
    };
    let ran = running(&folder);
    // The gateway ends when its file is gone, see `process`.
    let _ = fs::remove_file(folder.join(WINDOW));
    let gone = |window: &Window| TcpStream::connect_timeout(&window.address, Duration::from_secs(1)).is_err();
    let start = Instant::now();
    while ran.as_ref().is_some_and(|window| !gone(window)) {
        if start.elapsed() > START {
            return failed(app, &app.lang.t("app-failed"));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    app.screen.lock().say(&app.lang.t("app-closed"));
    Exit::Done
}

/// Shows a link and a code for a phone. `host` is the name under which the person's own encrypted
/// proxy reaches this computer; Stayput itself never listens on the network.
pub fn pair(app: &App, name: &str, right: PhoneRight, host: Option<&str>) -> Exit {
    let result = folder(app).and_then(|folder| {
        let mut known = names(&folder);
        if let Some(host) = host.map(str::to_ascii_lowercase).filter(|host| !known.contains(host)) {
            let plain = |ch: char| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | ':');
            if host.is_empty() || !host.chars().all(plain) {
                return Err(app.lang.about("pair-bad-host", "host", &host));
            }
            // The gateway reads the names when it starts.
            known.insert(0, host);
            fs::create_dir_all(&folder).map_err(|error| wrong(app, &error))?;
            fs::write(folder.join(NAMES), json!(known).to_string()).map_err(|error| wrong(app, &error))?;
            let _ = fs::remove_file(folder.join(WINDOW));
            std::thread::sleep(LOOK * 2);
        }
        let (folder, window) = ensure(app)?;
        let devices = Devices::open(&folder).map_err(|error| wrong(app, &error))?;
        let code = devices.pair(name, right.into()).map_err(|error| wrong(app, &error))?;
        Ok((known.first().map(|host| format!("https://{host}/#pair={code}")), code, window.address.port()))
    });
    let (link, code, port) = match result {
        Ok(made) => made,
        Err(message) => return failed(app, &message),
    };
    let mut lines = vec![match &link {
        Some(link) => app.lang.about("pair-link", "link", link),
        None => {
            let port = port.to_string();
            format!("{}\n{}", app.lang.about("pair-code", "code", &code), app.lang.about("pair-proxy", "port", &port))
        }
    }];
    lines.push(app.lang.t(if right == PhoneRight::Approve { "pair-may-approve" } else { "pair-may-not-approve" }));
    app.screen.lock().item(json!({ "type": "pair", "code": code, "link": link }), &lines.join("\n"));
    Exit::Done
}

/// Lists paired devices, or removes one.
pub fn devices(app: &App, remove: Option<&str>) -> Exit {
    let open = folder(app).and_then(|folder| Devices::open(&folder).map_err(|error| wrong(app, &error)));
    let all = open.and_then(|devices| Ok((devices.list().map_err(|error| wrong(app, &error))?, devices)));
    let (all, devices) = match all {
        Ok(all) => all,
        Err(message) => return failed(app, &message),
    };
    if let Some(wanted) = remove {
        let found: Vec<_> = all.iter().filter(|device| device.name == wanted || device.id == wanted).collect();
        if found.is_empty() {
            return failed(app, &app.lang.about("device-unknown", "name", wanted));
        }
        for device in found {
            if let Err(error) = devices.remove(&device.id) {
                return failed(app, &wrong(app, &error));
            }
        }
        app.screen.lock().say(&app.lang.about("device-removed", "name", wanted));
        return Exit::Done;
    }
    if all.is_empty() {
        app.screen.lock().say(&app.lang.t("no-devices"));
    }
    for device in all {
        let right = app.lang.t(match device.right {
            Right::Read => "right-read",
            Right::Work => "right-work",
            Right::Approve => "right-approve",
        });
        let name = safe(&device.name, false);
        let line = app.lang.with("device-line", &[("name", Arg::Text(&name)), ("right", Arg::Text(&right))]);
        let value = json!({ "type": "device", "id": device.id, "name": device.name, "right": device.right });
        app.screen.lock().item(value, &line);
    }
    Exit::Done
}

impl From<PhoneRight> for Right {
    fn from(right: PhoneRight) -> Self {
        match right {
            PhoneRight::Read => Self::Read,
            PhoneRight::Work => Self::Work,
            PhoneRight::Approve => Self::Approve,
        }
    }
}

struct Starter(App);

impl Launcher for Starter {
    fn start(&self, what: Start, folder: &Path, name: Option<&str>, worktree: bool) -> Result<String, String> {
        let mut order = Order::new(&self.0, what, folder.to_owned());
        (order.name, order.worktree) = (name.map(str::to_owned), worktree);
        launch(&self.0, order).map(|info| info.id)
    }
}

const LOOK: Duration = Duration::from_millis(300);

/// The background process. It ends when `window.json` is no longer its own: `stayput app --close` removes
/// the file, and a newer gateway writes another one.
pub fn process(options: crate::args::Options, code: Code) -> Exit {
    let app = App::new(options, code);
    let (Ok(folder), Ok(sessions)) = (folder(&app), sessions(&app)) else { return Exit::Error };
    let names = names(&folder);
    // Browsers of an earlier time have lost their token with their tab.
    if let Ok(devices) = Devices::open(&folder) {
        for old in devices.list().unwrap_or_default().into_iter().filter(|device| device.name == BROWSER) {
            let _ = devices.remove(&old.id);
        }
    }
    let mut options = Options {
        assets: Arc::new(Embedded(APP)),
        origins: names.iter().map(|name| format!("https://{name}")).collect(),
        hosts: names,
        computer: computer(),
        ..Options::new(folder.clone(), sessions)
    };
    let Ok(runtime) = tokio::runtime::Builder::new_current_thread().enable_all().build() else {
        return Exit::Error;
    };
    let served = runtime.block_on(async {
        // The same port as before when it is free: the proxy of a phone points to it, and a browser keeps
        // its layout by address.
        let port_file = folder.join("port");
        let before = fs::read_to_string(&port_file).ok().and_then(|text| text.trim().parse().ok());
        if let Some(port) = before {
            let free = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port)).is_ok();
            options.address.set_port(if free { port } else { 0 });
        }
        let gateway = Gateway::bind(options, Arc::new(Starter(app))).await?;
        let _ = fs::write(&port_file, gateway.address().port().to_string());
        let own = window(&folder);
        let until = async move {
            while window(&folder).is_some() && window(&folder) == own {
                tokio::time::sleep(LOOK).await;
            }
        };
        gateway.run(until).await
    });
    if served.is_ok() { Exit::Done } else { Exit::Error }
}

fn computer() -> String {
    let name = Command::new("hostname").stdin(Stdio::null()).output().ok().filter(|output| output.status.success());
    let name = name.map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned()).unwrap_or_default();
    let short = safe(name.split('.').next().unwrap_or_default(), false);
    if short.is_empty() { "computer".to_owned() } else { short }
}
