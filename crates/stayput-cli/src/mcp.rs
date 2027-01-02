//! MCP servers that the person added (decision 0018). They are kept in one private file in
//! `~/.stayput`, which no model, command or server can write. A project's own settings are not read.
//! Their keys are in the key store of the system; the file holds only the names of the variables.

use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{ErrorKind, Read as _, Write as _},
    path::{Path, PathBuf},
};

use serde_json::json;
use sha2::{Digest as _, Sha256};
use stayput_contracts::{Approver, Exit, Grade};
use stayput_guard::{StopFlag, check_settings};
use stayput_guests::AgentEntry;
use stayput_mcp::{Launch, LeftOut, Problem, StartError, Timings, Toolbox, Why};
use stayput_models::{ServerKey, Vault, VaultError};

use crate::{
    App,
    lang::{Arg, Lang},
    safe::safe,
    session_guest::plain_variables,
    task::BUILT_IN,
    terminal,
};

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
    stayput_host::private_folder(folder).map_err(|error| why(&error))?;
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

/// What a server gets besides its empty folder.
pub struct Rights {
    pub hosts: Vec<String>,
    pub settings: Vec<String>,
    /// Names of variables.
    pub keys: Vec<String>,
}

/// `stayput mcp add`.
pub fn add(app: &App, name: String, rights: Rights, command: &[String]) -> Exit {
    finished(app, added(app, name, rights, command))
}

fn added(app: &App, name: String, rights: Rights, command: &[String]) -> Result<(), String> {
    let Rights { hosts, settings, mut keys } = rights;
    let lang = &app.lang;
    if !is_name(&name) {
        return Err(lang.about("mcp-bad-name", "name", &name));
    }
    keys.sort();
    keys.dedup();
    let Some((program, args)) = command.split_first() else { return Err(lang.t("mcp-needs-program")) };
    let entry = AgentEntry {
        name: name.clone(),
        program: program.clone(),
        args: args.to_vec(),
        hosts,
        settings,
        keys,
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
    let wants_key = !entry.keys.is_empty();
    all.insert(name.clone(), entry);
    write(app, &all)?;
    let mut screen = app.screen.lock();
    screen.say(&lang.about("mcp-added", "name", &name));
    if wants_key {
        screen.say(&lang.about("mcp-save-key", "name", &name));
    }
    Ok(())
}

/// The part of the vault used here, so that tests never touch the key store of the system.
trait Keys {
    fn save(&self, place: ServerKey<'_>, key: &str) -> Result<(), VaultError>;
    fn read(&self, place: ServerKey<'_>) -> Result<String, VaultError>;
    fn remove(&self, place: ServerKey<'_>) -> Result<(), VaultError>;
}

impl Keys for Vault {
    fn save(&self, place: ServerKey<'_>, key: &str) -> Result<(), VaultError> {
        self.save_for_server(place, key)
    }
    fn read(&self, place: ServerKey<'_>) -> Result<String, VaultError> {
        self.for_server(place).map(|key| key.expose().to_owned())
    }
    fn remove(&self, place: ServerKey<'_>) -> Result<(), VaultError> {
        self.remove_for_server(place)
    }
}

/// What a key was saved for: the whole entry. Another program, argument, host or folder under the same
/// name does not get it.
fn digest(entry: &AgentEntry) -> String {
    let all = json!([entry.program, entry.args, entry.hosts, entry.settings]).to_string();
    Sha256::digest(all).iter().map(|byte| format!("{byte:02x}")).collect()
}

/// `stayput mcp key`.
pub fn key(app: &App, name: &str) -> Exit {
    // From a pipe the key would come from a file or a command line that others can read.
    if !terminal::can_ask() {
        app.screen.lock().failure(&app.lang.t("key-needs-terminal"));
        return Exit::Usage;
    }
    let saved = read(app).and_then(|mut all| {
        let entry = all.remove(name).ok_or_else(|| app.lang.about("mcp-unknown", "name", name))?;
        save_keys(&Vault::system(), &entry, &app.lang, |variable| {
            let prompt = app.lang.about("mcp-key-prompt", "variable", variable);
            let typed = terminal::read_secret(|| app.screen.lock().say(&prompt));
            app.screen.lock().say("");
            typed
        })
    });
    finished(app, saved.map(|text| app.screen.lock().say(&text)))
}

/// Saves what `typed` gives for each variable. Nothing typed leaves the saved key as it is.
fn save_keys(
    vault: &dyn Keys,
    entry: &AgentEntry,
    lang: &Lang,
    mut typed: impl FnMut(&str) -> Option<String>,
) -> Result<String, String> {
    if entry.keys.is_empty() {
        return Err(lang.about("mcp-needs-no-key", "name", &entry.name));
    }
    let program = digest(entry);
    let mut saved = false;
    for variable in &entry.keys {
        let key = typed(variable).unwrap_or_default();
        if key.trim().is_empty() {
            continue;
        }
        let place = ServerKey { server: &entry.name, variable, program: &program };
        vault.save(place, &key).map_err(|error| lang.vault_error(&error))?;
        saved = true;
    }
    if saved { Ok(lang.t("key-stored")) } else { Err(lang.t("key-empty")) }
}

/// The keys of a server with their variables. One that is missing stops here, before the person is
/// asked for anything.
fn read_keys(vault: &dyn Keys, entry: &AgentEntry, lang: &Lang) -> Result<Vec<(String, String)>, String> {
    let program = digest(entry);
    let one = |variable: &String| match vault.read(ServerKey { server: &entry.name, variable, program: &program }) {
        Ok(key) => Ok((variable.clone(), key)),
        Err(VaultError::NoKey(_)) => {
            let values = [("name", Arg::Text(entry.name.as_str())), ("variable", Arg::Text(variable))];
            Err(lang.with("mcp-no-key", &values))
        }
        Err(error) => Err(lang.vault_error(&error)),
    };
    entry.keys.iter().map(one).collect()
}

/// Forgets the keys of a server. The error names those that are still in the key store.
fn forget_keys(vault: &dyn Keys, entry: &AgentEntry, lang: &Lang) -> Result<(), String> {
    let left = |variable: &&String| {
        let place = ServerKey { server: &entry.name, variable, program: "" };
        !matches!(vault.remove(place), Ok(()) | Err(VaultError::NoKey(_)))
    };
    let left: Vec<&str> = entry.keys.iter().filter(left).map(String::as_str).collect();
    if left.is_empty() { Ok(()) } else { Err(lang.about("mcp-key-left", "list", &left.join(", "))) }
}

/// `stayput mcp list`.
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
        for (key, values) in [("mcp-hosts", &entry.hosts), ("mcp-folders", &entry.settings), ("mcp-keys", &entry.keys)]
        {
            if !values.is_empty() {
                line = format!("{line}. {}", app.lang.about(key, "list", &values.join(", ")));
            }
        }
        let value = json!({ "type": "mcp", "name": entry.name, "command": command,
            "hosts": entry.hosts, "settings": entry.settings, "keys": entry.keys });
        app.screen.lock().item(value, &line);
    }
    Exit::Done
}

/// `stayput mcp remove`.
pub fn remove(app: &App, name: &str) -> Exit {
    let removed = read(app).and_then(|mut all| {
        let entry = all.remove(name).ok_or_else(|| app.lang.about("mcp-unknown", "name", name))?;
        write(app, &all)?;
        app.screen.lock().say(&app.lang.about("mcp-removed", "name", name));
        forget_keys(&Vault::system(), &entry, &app.lang)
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
    let sandbox = stayput_sandbox::system();
    for entry in chosen(app, names)? {
        let keys = read_keys(&Vault::system(), &entry, &app.lang).map_err(|why| {
            app.lang.with("mcp-not-started", &[("name", Arg::Text(&entry.name)), ("why", Arg::Text(&why))])
        })?;
        let launch = Launch { entry: &entry, project, env: plain_variables(), keys, timings: Timings::default() };
        let server = stayput_mcp::start(launch, approver, sandbox.as_ref(), stop)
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

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, collections::HashMap};

    use super::*;
    use crate::lang::Code;

    #[derive(Default)]
    struct Fake {
        saved: RefCell<HashMap<(String, String), (String, String)>>,
        broken: bool,
    }

    impl Keys for Fake {
        fn save(&self, place: ServerKey<'_>, key: &str) -> Result<(), VaultError> {
            let name = (place.server.to_owned(), place.variable.to_owned());
            self.saved.borrow_mut().insert(name, (place.program.to_owned(), key.to_owned()));
            Ok(())
        }
        fn read(&self, place: ServerKey<'_>) -> Result<String, VaultError> {
            let saved = self.saved.borrow();
            let found = saved.get(&(place.server.to_owned(), place.variable.to_owned()));
            let found = found.filter(|(program, _)| program == place.program);
            found.map(|(_, key)| key.clone()).ok_or_else(|| VaultError::NoKey(place.variable.to_owned()))
        }
        fn remove(&self, place: ServerKey<'_>) -> Result<(), VaultError> {
            if self.broken {
                return Err(VaultError::Unavailable("it is locked".to_owned()));
            }
            let gone = self.saved.borrow_mut().remove(&(place.server.to_owned(), place.variable.to_owned()));
            gone.map(drop).ok_or_else(|| VaultError::NoKey(place.variable.to_owned()))
        }
    }

    fn entry() -> AgentEntry {
        let keys = vec!["A_TOKEN".to_owned(), "B_TOKEN".to_owned()];
        AgentEntry { name: "x".into(), program: "serve".into(), keys, ..AgentEntry::default() }
    }

    #[test]
    fn keys_are_saved_read_and_forgotten() {
        let (vault, lang, entry) = (Fake::default(), Lang::new(Code::En), entry());
        let missing = read_keys(&vault, &entry, &lang).unwrap_err();
        assert!(missing.contains("A_TOKEN") && missing.contains("stayput mcp key x"), "{missing}");
        save_keys(&vault, &entry, &lang, |variable| Some(format!("key-for-{variable}"))).unwrap();
        // Enter alone keeps what is there.
        save_keys(&vault, &entry, &lang, |variable| (variable == "B_TOKEN").then(|| "another-key".to_owned())).unwrap();
        let keys = read_keys(&vault, &entry, &lang).unwrap();
        let wanted = [("A_TOKEN", "key-for-A_TOKEN"), ("B_TOKEN", "another-key")];
        assert_eq!(keys, wanted.map(|(name, key)| (name.to_owned(), key.to_owned())));
        forget_keys(&vault, &entry, &lang).unwrap();
        assert!(vault.saved.borrow().is_empty());
        assert!(save_keys(&vault, &entry, &lang, |_| None).is_err(), "nothing was typed");
    }

    #[test]
    fn another_program_of_the_same_name_gets_no_key() {
        let (vault, lang) = (Fake::default(), Lang::new(Code::En));
        save_keys(&vault, &entry(), &lang, |_| Some("invented-key".to_owned())).unwrap();
        assert!(read_keys(&vault, &entry(), &lang).is_ok());
        for other in [
            AgentEntry { program: "other".into(), ..entry() },
            AgentEntry { args: vec!["--send".into()], ..entry() },
            AgentEntry { hosts: vec!["evil.example".into()], ..entry() },
            AgentEntry { settings: vec!["notes".into()], ..entry() },
        ] {
            assert!(read_keys(&vault, &other, &lang).is_err(), "{other:?}");
        }
    }

    #[test]
    fn a_key_that_could_not_be_removed_is_named() {
        let vault = Fake { broken: true, ..Fake::default() };
        let left = forget_keys(&vault, &entry(), &Lang::new(Code::En)).unwrap_err();
        assert!(left.contains("A_TOKEN, B_TOKEN"), "{left}");
    }
}
