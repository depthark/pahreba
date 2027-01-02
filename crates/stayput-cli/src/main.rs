//! The `stayput` command.

mod app;
mod approval;
mod args;
mod branch;
mod commands;
mod export;
mod follow;
mod help;
mod keep_out;
mod lang;
mod launch;
mod mcp;
mod prompts;
mod raw;
mod render;
mod safe;
mod search;
mod sentences;
mod session_guest;
mod session_task;
mod sessions;
mod task;
mod terminal;
mod wait;

use std::{
    env,
    io::{IsTerminal, Read, Write},
    path::PathBuf,
    process::ExitCode,
    sync::Arc,
};

use clap::Parser;
use stayput_contracts::Exit;
use stayput_core::{Store, StoreError};

use crate::{
    approval::Keyboard,
    args::{Args, Command, JournalCommand, McpCommand, ModelChoice, Options},
    follow::Until,
    lang::Lang,
    render::{Level, Screen, Streams},
};

/// What every command needs.
pub struct App {
    pub options: Options,
    pub lang: Arc<Lang>,
    pub screen: Screen,
    /// Stayput's data folder, `~/.stayput`.
    pub home: Option<PathBuf>,
}

/// The file with the model chosen for new tasks.
const MODEL: &str = "model";

impl App {
    fn new(options: Options) -> Self {
        let lang = Arc::new(Lang::new().detailed(options.verbose));
        let level = if options.quiet {
            Level::Quiet
        } else if options.verbose {
            Level::Verbose
        } else {
            Level::Normal
        };
        // A pipe that a person reads, as with `| tee`, is marked like the terminal. A file is not.
        let out_is_file = terminal::stdout_is_file();
        let marked = std::io::stdout().is_terminal() || (std::io::stderr().is_terminal() && !out_is_file);
        let streams =
            Streams { out: Box::new(std::io::stdout()), err: Box::new(std::io::stderr()), out_is_terminal: marked };
        let screen = Screen::new(streams, Arc::clone(&lang), level, options.json);
        screen.lock().set_out_is_file(out_is_file);
        screen.lock().set_width(terminal::width);
        screen.lock().set_isolation(|| stayput_sandbox::system().probe().err());
        let user = env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
        let home = user.filter(|user| !user.is_empty()).map(|user| PathBuf::from(user).join(".stayput"));
        Self { options, lang, screen, home }
    }

    /// The model of a new task: the one on the command line, the chosen one, or the local one.
    pub fn model(&self) -> ModelChoice {
        let saved = || {
            let text = std::fs::read_to_string(self.home.as_deref()?.join(MODEL)).ok()?;
            text.trim().parse().ok()
        };
        // A port belongs to a local engine.
        let local = || self.options.port.map(|_| ModelChoice::Local);
        self.options.model.clone().or_else(local).or_else(saved).unwrap_or(ModelChoice::Local)
    }

    pub fn save_model(&self, choice: &ModelChoice) -> Result<(), StoreError> {
        // The store makes the folder for this user only.
        let home = self.home.as_deref().ok_or_else(|| std::io::Error::other("no home folder"))?;
        Store::open(home)?;
        Ok(stayput_host::write_private(&home.join(MODEL), format!("{choice}\n").as_bytes())?)
    }

    /// The data folder, opened. The error is a sentence for the person.
    pub fn store(&self) -> Result<Store, String> {
        let home = self.home.as_deref().ok_or_else(|| self.lang.t("no-home"))?;
        Store::open(home).map_err(|error| self.lang.store_error(&error))
    }

    pub fn usage(&self, key: &str) -> Exit {
        self.screen.lock().failure(&self.lang.t(key));
        Exit::Usage
    }
}

fn main() -> ExitCode {
    // Before anything else: this process may be a helper of the sandbox.
    if let Some(code) = stayput_sandbox::run_as_helper() {
        return code;
    }
    let args = match Args::try_parse() {
        Ok(args) => args,
        Err(error) => return code(refuse(&error)),
    };
    if let Some(Command::SessionProcess { id }) = &args.command {
        let make = |port| App::new(Options { port, ..args.options });
        return code(launch::session_process(id, make));
    }
    if let Some(Command::GatewayProcess) = args.command {
        return code(app::process(args.options));
    }
    let app = App::new(args.options);
    terminal::watch_interrupts();
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build();
    code(match runtime {
        Ok(runtime) => runtime.block_on(dispatch(&app, args.task, args.command)),
        Err(error) => {
            app.screen.lock().failure(&app.lang.detail(app.lang.t("failure-internal"), &error.to_string()));
            Exit::Error
        }
    })
}

/// Prints help, or what is wrong with the command line. A wrong line with
/// `--key` may hold a key, so it is not repeated.
fn refuse(error: &clap::Error) -> Exit {
    let args: Vec<String> = env::args_os().skip(1).map(|arg| arg.to_string_lossy().into_owned()).collect();
    let lang = Lang::new();
    let (text, exit) = help::answer(&lang, error, &args);
    // A reader that went away is not a failure.
    let _ = match exit {
        Exit::Done => writeln!(std::io::stdout(), "{text}"),
        _ => writeln!(std::io::stderr(), "{text}"),
    };
    exit
}

fn code(exit: Exit) -> ExitCode {
    ExitCode::from(exit as u8)
}

async fn dispatch(app: &App, task: Option<String>, command: Option<Command>) -> Exit {
    if !app.options.mcp.is_empty() && !matches!(command, None | Some(Command::Start { .. })) {
        return app.usage("usage-mcp-place");
    }
    let mut servers = app.options.mcp.clone();
    if let Some(Command::Start { mcp, .. }) = &command {
        servers.extend(mcp.iter().cloned());
    }
    // A wrong name is said before anything is started.
    if let Err(message) = mcp::chosen(app, &servers) {
        app.screen.lock().failure(&message);
        return Exit::Usage;
    }
    match (task, command) {
        (Some(_), Some(_)) => app.usage("usage-task-and-command"),
        (Some(task), None) if task == "-" => from_stdin(app).await,
        (Some(task), None) if task.trim().is_empty() => app.usage("empty-task"),
        (Some(task), None) => match mistyped(&task) {
            Some(command) => mistyped_command(app, &task, command),
            None => run(app, &task).await,
        },
        (None, None) => prompt(app).await,
        (None, Some(command)) => match command {
            Command::Start { task, name, worktree, wait, .. } => {
                sessions::start(app, &task, sessions::Task { mcp: servers, name, worktree, wait })
            }
            Command::Mcp { command: McpCommand::Add { name, hosts, settings, keys, command } } => {
                mcp::add(app, name, mcp::Rights { hosts, settings, keys }, &command)
            }
            Command::Mcp { command: McpCommand::Key { name } } => mcp::key(app, &name),
            Command::Mcp { command: McpCommand::List } => mcp::list(app),
            Command::Mcp { command: McpCommand::Remove { name } } => mcp::remove(app, &name),
            Command::Guest { agent, task, name, worktree, hosts, no_sandbox } => {
                let guest = sessions::Guest { agent, task, name, worktree, hosts, sandbox: !no_sandbox };
                sessions::guest(app, guest)
            }
            Command::Terminal { name } => sessions::terminal(app, name),
            Command::App { close: true, .. } => app::close(app),
            Command::App { no_browser, .. } => app::open(app, no_browser),
            Command::Pair { name, may, host } => app::pair(app, &name, may, host.as_deref()),
            Command::Devices { remove } => app::devices(app, remove.as_deref()),
            Command::Sessions { all } => sessions::list(app, all),
            Command::Attach { name, all } => sessions::attach(app, name.as_deref(), all),
            Command::Say { name, text, later, wait } => sessions::say(app, &name, &text, later, wait),
            Command::End { name, remove } => sessions::end(app, &name, remove),
            // Handled before there is a runtime.
            Command::SessionProcess { .. } | Command::GatewayProcess => Exit::Usage,
            Command::Approve { id } => match sessions::waiting(app, id.as_deref()) {
                Some(info) => follow::follow(app, info, Until::Finished, false),
                None => task::approve(app, id.as_deref()).await,
            },
            Command::Undo { force } => commands::undo(app, force),
            Command::Tasks => commands::tasks(app),
            Command::Prompts => prompts::show(app),
            Command::Stop => commands::stop(app),
            Command::Models { exam: true, .. } => commands::exam(app).await,
            Command::Models { list: Some(provider), .. } => commands::offers(app, &provider).await,
            Command::Models { choose: Some(choice), .. } => commands::choose(app, &choice),
            Command::Models { key: Some(provider), .. } => commands::set_key(app, &provider),
            Command::Models { forget: Some(provider), .. } => commands::forget(app, &provider),
            Command::Models { .. } => commands::models(app).await,
            Command::Doctor => commands::doctor(app).await,
            Command::Journal { command: JournalCommand::Verify { head } } => commands::verify(app, head.as_deref()),
            // History.
            Command::Search { text, name } => search::search(app, &text, name.as_deref()),
            Command::Export { session } => export::export(app, &session),
            Command::Branch { session, back, name } => branch::branch(app, &session, back, name),
        },
    }
}

/// With a person at the terminal a task is a session, so that it goes on when the terminal is closed.
/// A script gets the task in this process.
async fn run(app: &App, text: &str) -> Exit {
    if !terminal::can_ask() || app.options.json || app.home.is_none() {
        return task::run(app, text).await;
    }
    terminal::reset_interrupt();
    match launch::launch(app, sessions::task_order(app, text)) {
        Ok(info) => sessions::to_the_end(app, info),
        Err(message) => {
            app.screen.lock().failure(&message);
            Exit::Error
        }
    }
}

/// The command a single word was probably meant to be. `--` in front of the word sends it as it is.
fn mistyped(task: &str) -> Option<&'static str> {
    if task.starts_with('/') || task.contains(char::is_whitespace) || env::args_os().any(|arg| arg == "--") {
        return None;
    }
    help::close_command(task)
}

fn mistyped_command(app: &App, word: &str, command: &str) -> Exit {
    let lang = &app.lang;
    let values = [("word", word), ("command", command)].map(|(name, value)| (name, safe::safe(value, false)));
    let args: Vec<(&str, lang::Arg<'_>)> = values.iter().map(|(name, value)| (*name, lang::Arg::Text(value))).collect();
    let mut screen = app.screen.lock();
    screen.failure(&lang.with("usage-mistyped", &args));
    screen.say(&lang.with("usage-as-task", &args));
    Exit::Usage
}

async fn from_stdin(app: &App) -> Exit {
    let mut task = String::new();
    if let Err(error) = std::io::stdin().read_to_string(&mut task) {
        let text = app.lang.detail(app.lang.t("stdin-unreadable"), &error.to_string());
        app.screen.lock().failure(&text);
        return Exit::Error;
    }
    if task.trim().is_empty() {
        return app.usage("empty-task");
    }
    task::run(app, task.trim()).await
}

/// Bare `stayput`: one task per line until an empty line or end of input.
async fn prompt(app: &App) -> Exit {
    if !terminal::can_ask() {
        return app.usage("needs-terminal");
    }
    let mut last = Exit::Done;
    loop {
        terminal::reset_interrupt();
        let mut keyboard = terminal::Tty;
        keyboard.discard();
        app.screen.lock().say(&app.lang.t("ask-task"));
        let line = keyboard.read_line();
        if terminal::interrupted() {
            return Exit::Interrupted;
        }
        match line.as_deref().map(str::trim) {
            Some(task) if !task.is_empty() => last = run(app, task).await,
            _ => return last,
        }
    }
}
