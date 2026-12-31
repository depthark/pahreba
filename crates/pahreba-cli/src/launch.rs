//! Starting a session: this program writes an order, starts itself in the background and leaves.

use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};

use pahreba_contracts::{Body, Exit, SessionInfo, SessionKind, gateway::Start};
use pahreba_core::without_secrets;
use pahreba_host::{Options as Session, new_id, serve, serve_again};
use pahreba_terminal::{Terminal, TerminalOptions};
use serde::{Deserialize, Serialize};

use crate::{
    App,
    args::ModelChoice,
    keep_out::KeepOut,
    lang::Code,
    safe::safe,
    session_guest::{self, GuestBody},
    session_task::TaskBody,
};

/// A model server that is loading may need a while before the session can say that it works.
const START: Duration = Duration::from_secs(20);

/// Everything the new process needs to know. It holds the person's words, so it travels in a file
/// that only the person can read, not on the command line.
#[derive(Debug, Serialize, Deserialize)]
pub struct Order {
    pub what: Start,
    pub name: Option<String>,
    pub folder: PathBuf,
    pub worktree: bool,
    /// `false` only when the person wants another agent without the sandbox.
    pub sandbox: bool,
    pub port: Option<u16>,
    pub lang: String,
    /// The session that is over and goes on.
    pub again: Option<SessionInfo>,
    /// MCP servers of the task.
    #[serde(default)]
    pub mcp: Vec<String>,
    branch: Option<String>,
}

impl Order {
    pub fn new(app: &App, what: Start, folder: PathBuf) -> Self {
        Self {
            what,
            name: None,
            folder,
            worktree: false,
            sandbox: true,
            port: app.options.port,
            lang: app.lang.code().tag().to_owned(),
            again: None,
            mcp: Vec::new(),
            branch: None,
        }
    }

    /// Goes on with a session that is over, with the model it had unless the person chose another.
    pub fn again(app: &App, what: Start, info: SessionInfo) -> Self {
        let mut order = Self::new(app, what, PathBuf::from(&info.folder));
        let had = |name: &str| {
            let mut words = info.resume.iter().flatten().skip_while(|word| *word != name);
            words.nth(1).cloned()
        };
        if let Start::Task { model: model @ None, .. } = &mut order.what {
            *model = had("--model");
        }
        order.port = order.port.or_else(|| had("--port")?.parse().ok());
        let words = info.resume.as_deref().unwrap_or_default();
        order.mcp = words.windows(2).filter(|pair| pair[0] == "--mcp").map(|pair| pair[1].clone()).collect();
        if let SessionKind::Guest { sandboxed, .. } = info.kind {
            order.sandbox = sandboxed;
        }
        order.branch.clone_from(&info.branch);
        order.again = Some(info);
        order
    }

    /// The options that `again` reads.
    fn options(&self) -> Option<Vec<String>> {
        // A guest can go on with its own conversation until it says otherwise.
        let Start::Task { model, .. } = &self.what else { return self.again.as_ref()?.resume.clone() };
        let model = model.iter().flat_map(|model| ["--model".to_owned(), model.clone()]);
        let port = self.port.iter().flat_map(|port| ["--port".to_owned(), port.to_string()]);
        let mcp = self.mcp.iter().flat_map(|name| ["--mcp".to_owned(), name.clone()]);
        Some(model.chain(port).chain(mcp).collect())
    }
}

/// The folder of all sessions.
pub fn sessions(app: &App) -> Result<PathBuf, String> {
    Ok(app.home.as_ref().ok_or_else(|| app.lang.t("no-home"))?.join("sessions"))
}

/// Starts the session and returns when it answers. The error is a translated sentence.
pub fn launch(app: &App, mut order: Order) -> Result<SessionInfo, String> {
    let lang = &app.lang;
    let folder = sessions(app)?;
    let why = |detail: &str| lang.detail(lang.t("session-not-started"), detail);
    let id = order.again.as_ref().map_or_else(new_id, |info| info.id.clone());
    if order.worktree {
        let wanted = order.name.clone().unwrap_or_else(|| name_of(&order));
        let tree = worktree(&order.folder, &wanted, &id).map_err(|error| match error {
            WorktreeError::NotGit => lang.t("worktree-needs-git"),
            WorktreeError::Failed(detail) => lang.about("worktree-failed", "text", &detail),
        })?;
        order.branch = Some(tree.branch);
        order.folder = tree.folder;
    }
    let path = order_path(&folder, &id);
    write_private(&path, &order).map_err(|error| why(&error))?;
    let program = std::env::current_exe().map_err(|error| why(&error.to_string()))?;
    let mut command = Command::new(program);
    command.arg("session-process").arg(&id).current_dir(&order.folder);
    let start = if order.again.is_some() { pahreba_host::start_again } else { pahreba_host::start };
    let started = start(&folder, &id, command, START);
    // The new process removes it as soon as it has read it.
    let _ = fs::remove_file(&path);
    started.map_err(|error| why(&error.to_string()))
}

fn order_path(sessions: &Path, id: &str) -> PathBuf {
    sessions.with_file_name("orders").join(format!("{id}.json"))
}

fn write_private(path: &Path, order: &Order) -> Result<(), String> {
    let text = serde_json::to_string(order).map_err(|error| error.to_string())?;
    let folder = path.parent().ok_or("no folder")?;
    fs::create_dir_all(folder).map_err(|error| error.to_string())?;
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(path).map_err(|error| error.to_string())?;
    file.write_all(text.as_bytes()).map_err(|error| error.to_string())
}

struct Worktree {
    branch: String,
    folder: PathBuf,
}

enum WorktreeError {
    NotGit,
    Failed(String),
}

/// Safe as a folder and as the end of a branch name on every system.
fn fits(name: &str) -> bool {
    let plain = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    name.len() <= 32 && name.starts_with(|c: char| c.is_ascii_alphanumeric()) && name.chars().all(plain)
}

/// A copy of the project on its own branch, next to the project: `name.worktrees/<session>`, with
/// the session's name when that is a safe short one. A folder or branch that exists is left alone.
fn worktree(project: &Path, wanted: &str, id: &str) -> Result<Worktree, WorktreeError> {
    let git = |args: &[&str]| -> Result<String, WorktreeError> {
        let output = Command::new("git")
            // The project's own settings must not start programs.
            .args(["-c", "core.hooksPath=/dev/null", "-c", "core.fsmonitor=false"])
            .args(args)
            .current_dir(project)
            .stdin(Stdio::null())
            .output()
            .map_err(|error| WorktreeError::Failed(format!("git: {error}")))?;
        if output.status.success() {
            Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
        } else {
            Err(WorktreeError::Failed(String::from_utf8_lossy(&output.stderr).trim().to_owned()))
        }
    };
    let top = git(&["rev-parse", "--show-toplevel"]).map_err(|error| match error {
        // Git ran and said no.
        WorktreeError::Failed(detail) if !detail.starts_with("git: ") => WorktreeError::NotGit,
        other => other,
    });
    let top = PathBuf::from(top?);
    let name = top.file_name().ok_or_else(|| WorktreeError::Failed("the project has no name".to_owned()))?;
    let trees = top.with_file_name(format!("{}.worktrees", name.to_string_lossy()));
    let short = id.get(..6).unwrap_or(id);
    let free = |name: &str| {
        let branch = format!("refs/heads/pahreba/{name}");
        !trees.join(name).exists() && git(&["rev-parse", "--verify", "--quiet", &branch]).is_err()
    };
    let own = if !fits(wanted) {
        short.to_owned()
    } else if free(wanted) {
        wanted.to_owned()
    } else {
        format!("{wanted}-{short}")
    };
    let (branch, folder) = (format!("pahreba/{own}"), trees.join(&own));
    git(&["worktree", "add", "--quiet", "-b", &branch, &folder.to_string_lossy(), "HEAD"])?;
    Ok(Worktree { branch, folder })
}

/// The process of a session. `make` builds the application once the language is known.
pub fn session_process(id: &str, make: impl FnOnce(Code, Option<u16>) -> App) -> Exit {
    let read = || -> Result<(PathBuf, Order), String> {
        let folder = pahreba_host::default_folder().map_err(|error| error.to_string())?;
        let path = order_path(&folder, id);
        let text = fs::read_to_string(&path).map_err(|error| error.to_string())?;
        let _ = fs::remove_file(&path);
        Ok((folder, serde_json::from_str(&text).map_err(|error| error.to_string())?))
    };
    let (folder, order) = match read() {
        Ok(read) => read,
        Err(error) => {
            let _ = writeln!(std::io::stderr(), "{}", safe(&error, false));
            return Exit::Usage;
        }
    };
    let app = make(Code::from_tag(&order.lang), order.port);
    let (kind, body) = body(app, &order);
    let session = Session {
        sessions: folder,
        id: id.to_owned(),
        name: without_secrets(&order.name.clone().unwrap_or_else(|| name_of(&order))),
        kind,
        folder: order.folder.to_string_lossy().into_owned(),
        branch: order.branch.clone(),
        model: None,
        task: order.again.as_ref().and_then(|info| info.task.clone()),
        resume: order.options(),
    };
    match body {
        Ok(body) if order.again.is_some() => serve_again(session, Box::new(KeepOut(body))),
        Ok(body) => serve(session, Box::new(KeepOut(body))),
        Err(error) => {
            let _ = writeln!(std::io::stderr(), "{}", safe(&error, false));
            Exit::Error
        }
    }
}

fn body(app: App, order: &Order) -> (SessionKind, Result<Box<dyn Body>, String>) {
    match &order.what {
        Start::Task { text, model } => {
            let choice = model.as_deref().map_or(Ok(ModelChoice::Local), str::parse);
            let first = Some(text.clone()).filter(|text| !text.is_empty());
            let body = choice.map(|choice| {
                let (folder, task) = (order.folder.clone(), order.again.as_ref().and_then(|info| info.task.clone()));
                let mcp = order.mcp.clone();
                Box::new(TaskBody { app, folder, choice, first, task, mcp }) as Box<dyn Body>
            });
            (SessionKind::Task, body)
        }
        Start::Guest { agent, text } => {
            let kind = SessionKind::Guest { agent: agent.clone(), sandboxed: order.sandbox };
            let body = session_guest::entry(&app, agent).map(|entry| {
                Box::new(GuestBody {
                    app,
                    agent: entry,
                    folder: order.folder.clone(),
                    first: text.clone().filter(|text| !text.trim().is_empty()),
                    again: order.again.as_ref().and_then(session_guest::conversation),
                    sandbox: order.sandbox,
                }) as Box<dyn Body>
            });
            (kind, body)
        }
        Start::Terminal { cols, rows } => {
            let options = TerminalOptions {
                cwd: Some(order.folder.clone()),
                cols: *cols,
                rows: *rows,
                ..TerminalOptions::default()
            };
            (SessionKind::Terminal, Ok(Box::new(Terminal::new(options))))
        }
    }
}

/// The first words of the task, or what the session is.
fn name_of(order: &Order) -> String {
    match &order.what {
        Start::Task { text, .. } if !text.trim().is_empty() => {
            text.split_whitespace().take(6).collect::<Vec<_>>().join(" ")
        }
        Start::Task { .. } => "task".to_owned(),
        Start::Guest { agent, .. } => agent.clone(),
        Start::Terminal { .. } => "terminal".to_owned(),
    }
}
