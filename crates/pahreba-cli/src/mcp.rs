//! MCP servers that the person added (decision 0018). They are kept in one private file in
//! `~/.pahreba`, which no model, command or server can write. A project's own settings are not read.

use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{ErrorKind, Read as _, Write as _},
    path::{Path, PathBuf},
};

use pahreba_contracts::{Approver, Exit, Grade};
use pahreba_guard::{StopFlag, check_settings};
use pahreba_guests::AgentEntry;
use pahreba_mcp::{Launch, LeftOut, Problem, StartError, Timings, Toolbox, Why};
use serde_json::json;

use crate::{App, lang::Arg, safe::safe, session_guest::plain_variables, task::BUILT_IN};

const FILE: &str = "mcp.json";
const MAX_FILE: u64 = 256 * 1024;
/// Names of tools begin with it, and models take at most 64 characters.
const MAX_NAME: usize = 32;
/// Left out tools that are named one by one.
const NAMED: usize = 5;

type Servers = BTreeMap<String, AgentEntry>;

fn path(app: &App) -> Result<PathBuf, String> {
    Ok(app.home.as_ref().ok_or_else(|| app.lang.t("no-home"))?.join(FILE))
}

fn is_name(name: &str) -> bool {
    name.len() <= MAX_NAME
        && name.starts_with(|first: char| first.is_ascii_alphanumeric())
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// All servers. A file that cannot be read as written stops here: guessing would start something.
fn read(app: &App) -> Result<Servers, String> {
    let path = path(app)?;
    let damaged = || app.lang.about("mcp-damaged", "file", &path.to_string_lossy());
    match fs::symlink_metadata(&path) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Servers::new()),
        Ok(meta) if meta.is_file() && meta.len() <= MAX_FILE => {}
        _ => return Err(damaged()),
    }
    let mut text = String::new();
    let file = File::open(&path).map_err(|_| damaged())?;
    file.take(MAX_FILE).read_to_string(&mut text).map_err(|_| damaged())?;
    let all: Servers = serde_json::from_str(&text).map_err(|_| damaged())?;
    let sound = |(name, entry): (&String, &AgentEntry)| is_name(name) && entry.name == *name && entry.check().is_ok();
    if all.iter().all(sound) { Ok(all) } else { Err(damaged()) }
}

/// Written aside and renamed, readable by the person only.
fn write(app: &App, all: &Servers) -> Result<(), String> {
    let path = path(app)?;
    let why = |error: &dyn std::fmt::Display| format!("{}: {error}", safe(&path.to_string_lossy(), false));
    let folder = path.parent().ok_or_else(|| app.lang.t("no-home"))?;
    pahreba_host::private_folder(folder).map_err(|error| why(&error))?;
    let text = serde_json::to_string_pretty(all).map_err(|error| why(&error))?;
    let mut new = tempfile::NamedTempFile::new_in(folder).map_err(|error| why(&error))?;
    new.write_all(text.as_bytes()).and_then(|()| new.as_file().sync_all()).map_err(|error| why(&error))?;
    new.persist(&path).map(drop).map_err(|error| why(&error))
}

fn finished(app: &App, result: Result<(), String>) -> Exit {
    match result {
        Ok(()) => Exit::Done,
        Err(message) => {
            app.screen.lock().failure(&message);
            Exit::Error
        }
    }
}

/// `pahreba mcp add`.
pub fn add(app: &App, name: String, hosts: Vec<String>, settings: Vec<String>, command: &[String]) -> Exit {
    finished(app, added(app, name, hosts, settings, command))
}

fn added(app: &App, name: String, hosts: Vec<String>, settings: Vec<String>, command: &[String]) -> Result<(), String> {
    let lang = &app.lang;
    if !is_name(&name) {
        return Err(lang.about("mcp-bad-name", "name", &name));
    }
    let Some((program, args)) = command.split_first() else { return Err(lang.t("mcp-needs-program")) };
    let entry = AgentEntry {
        name: name.clone(),
        program: program.clone(),
        args: args.to_vec(),
        hosts,
        settings,
        ..AgentEntry::default()
    };
    entry.check().map_err(|why| lang.about("mcp-bad-entry", "why", why))?;
    if let Some(reason) = entry.settings.iter().find_map(|folder| check_settings(folder).err()) {
        return Err(lang.about("mcp-bad-entry", "why", &lang.deny(reason)));
    }
    let mut all = read(app)?;
    if all.contains_key(&name) {
        return Err(lang.about("mcp-exists", "name", &name));
    }
    all.insert(name.clone(), entry);
    write(app, &all)?;
    app.screen.lock().say(&lang.about("mcp-added", "name", &name));
    Ok(())
}

/// `pahreba mcp list`.
pub fn list(app: &App) -> Exit {
    let all = match read(app) {
        Ok(all) => all,
        Err(message) => return finished(app, Err(message)),
    };
    if all.is_empty() {
        app.screen.lock().say(&app.lang.t("mcp-none"));
    }
    for entry in all.values() {
        let command: Vec<&str> =
            std::iter::once(entry.program.as_str()).chain(entry.args.iter().map(String::as_str)).collect();
        let mut line = format!("{}: {}", entry.name, safe(&command.join(" "), false));
        for (key, values) in [("mcp-hosts", &entry.hosts), ("mcp-folders", &entry.settings)] {
            if !values.is_empty() {
                line = format!("{line}. {}", app.lang.about(key, "list", &values.join(", ")));
            }
        }
        let value = json!({ "type": "mcp", "name": entry.name, "command": command,
            "hosts": entry.hosts, "settings": entry.settings });
        app.screen.lock().item(value, &line);
    }
    Exit::Done
}

/// `pahreba mcp remove`.
pub fn remove(app: &App, name: &str) -> Exit {
    let removed = read(app).and_then(|mut all| {
        all.remove(name).ok_or_else(|| app.lang.about("mcp-unknown", "name", name))?;
        write(app, &all)?;
        app.screen.lock().say(&app.lang.about("mcp-removed", "name", name));
        Ok(())
    });
    finished(app, removed)
}

/// The servers that were named for a task, each once.
pub fn chosen(app: &App, names: &[String]) -> Result<Vec<AgentEntry>, String> {
    if names.is_empty() {
        return Ok(Vec::new());
    }
    let mut all = read(app)?;
    let mut chosen: Vec<AgentEntry> = Vec::new();
    for name in names {
        if chosen.iter().any(|entry| entry.name == *name) {
            continue;
        }
        chosen.push(all.remove(name).ok_or_else(|| app.lang.about("mcp-unknown", "name", name))?);
    }
    Ok(chosen)
}

/// Starts the named servers, asking for each. The error is a translated sentence; `said` gets what
/// the person should know about tools that are not used.
pub fn start(
    app: &App,
    names: &[String],
    grade: Grade,
    project: &Path,
    approver: &mut dyn Approver,
    stop: &StopFlag,
    said: &mut dyn FnMut(String),
) -> Result<Toolbox, String> {
    let mut toolbox = Toolbox::new(&BUILT_IN);
    // The Guard would deny every call, so the person is not asked to start a server for nothing.
    if !names.is_empty() && grade != Grade::A {
        return Err(app.lang.t("mcp-grade"));
    }
    let sandbox = pahreba_sandbox::system();
    for entry in chosen(app, names)? {
        let launch = Launch { entry: &entry, project, env: plain_variables(), timings: Timings::default() };
        let server = pahreba_mcp::start(launch, approver, sandbox.as_ref(), stop)
            .map_err(|error| not_started(app, &entry.name, &error))?;
        let left = toolbox.add(server);
        if !left.is_empty() {
            said(left_out(app, &entry.name, &left));
        }
    }
    Ok(toolbox)
}

fn not_started(app: &App, name: &str, error: &StartError) -> String {
    let lang = &app.lang;
    let refused = |refusal| format!("{}. {}", lang.refusal(refusal), lang.t("run-doctor"));
    let why = match error {
        StartError::NoSandbox(refusal) | StartError::Sandbox(refusal) => refused(refusal),
        StartError::Missing(program) => lang.about("guest-missing", "name", program),
        StartError::InProject => lang.t("mcp-in-project"),
        StartError::SeesProject => lang.t("mcp-sees-project"),
        StartError::Refused => lang.t("mcp-refused"),
        StartError::Unavailable => lang.t("mcp-nobody"),
        StartError::Denied(reason) => lang.deny(*reason),
        StartError::Failed(error) => lang.detail(lang.t("failure-internal-short"), &error.to_string()),
        StartError::Server(problem) => match problem {
            Problem::TooSlow => lang.t("mcp-slow"),
            Problem::Ended => lang.t("mcp-ended"),
            Problem::Stopped => lang.t("mcp-stopped"),
            Problem::Version => lang.t("mcp-version"),
            Problem::Refused(why) => lang.about("mcp-error", "why", why),
            Problem::TooLong | Problem::Flood | Problem::Nonsense => lang.t("mcp-protocol"),
        },
    };
    lang.with("mcp-not-started", &[("name", Arg::Text(name)), ("why", Arg::Text(&why))])
}

/// Which tools of a server the model does not get, and why.
fn left_out(app: &App, name: &str, left: &[LeftOut]) -> String {
    let lang = &app.lang;
    let one = |out: &LeftOut| {
        let why = lang.t(match out.why {
            Why::Name => "mcp-why-name",
            Why::Clash => "mcp-why-clash",
            Why::TooMany => "mcp-why-many",
            Why::TooBig => "mcp-why-big",
        });
        // Without a name: the server has more tools than are taken at all.
        if out.tool.is_empty() { why } else { format!("{} ({why})", safe(&out.tool, false)) }
    };
    let mut tools: Vec<String> = left.iter().take(NAMED).map(one).collect();
    if left.len() > NAMED {
        tools.push(lang.with("mcp-more", &[("n", Arg::Number((left.len() - NAMED) as u64))]));
    }
    lang.with("mcp-left-out", &[("name", Arg::Text(name)), ("tools", Arg::Text(&tools.join(", ")))])
}
