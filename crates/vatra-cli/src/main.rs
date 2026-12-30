//! The `vatra` command.

mod approval;
mod args;
mod commands;
mod lang;
mod render;
mod safe;
mod sentences;
mod task;
mod terminal;

use std::{
    env,
    io::{IsTerminal, Read},
    path::PathBuf,
    process::ExitCode,
    sync::Arc,
};

use clap::Parser;
use vatra_contracts::Exit;
use vatra_core::Store;

use crate::{
    approval::Keyboard,
    args::{Args, Command, JournalCommand, Options},
    lang::{Code, Lang},
    render::{Level, Screen, Streams},
};

/// What every command needs.
pub struct App {
    pub options: Options,
    pub lang: Arc<Lang>,
    pub screen: Screen,
    /// Vatra's data folder, `~/.vatra`.
    pub home: Option<PathBuf>,
}

impl App {
    fn new(options: Options, code: Code) -> Self {
        let lang = Arc::new(Lang::new(code));
        let level = if options.quiet {
            Level::Quiet
        } else if options.verbose {
            Level::Verbose
        } else {
            Level::Normal
        };
        let streams = Streams {
            out: Box::new(std::io::stdout()),
            err: Box::new(std::io::stderr()),
            out_is_terminal: std::io::stdout().is_terminal(),
        };
        let screen = Screen::new(streams, Arc::clone(&lang), level, options.json);
        let user = env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
        let home = user.filter(|user| !user.is_empty()).map(|user| PathBuf::from(user).join(".vatra"));
        Self { options, lang, screen, home }
    }

    /// The data folder, opened. The error is a translated sentence.
    pub fn store(&self) -> Result<Store, String> {
        let home = self.home.as_deref().ok_or_else(|| self.lang.t("no-home"))?;
        Store::open(home).map_err(|error| self.lang.store_error(&error))
    }

    fn usage(&self, key: &str) -> Exit {
        self.screen.lock().failure(&self.lang.t(key));
        Exit::Usage
    }
}

fn main() -> ExitCode {
    // Before anything else: this process may be a helper of the sandbox.
    if let Some(code) = vatra_sandbox::run_as_helper() {
        return code;
    }
    let args = match Args::try_parse() {
        Ok(args) => args,
        Err(error) => return code(refuse(&error)),
    };
    let lang = lang::choose(args.options.lang, |name| env::var(name).ok());
    let app = App::new(args.options, lang);
    terminal::watch_interrupts();
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build();
    code(match runtime {
        Ok(runtime) => runtime.block_on(dispatch(&app, args.task, args.command)),
        Err(error) => {
            app.screen.lock().error(&error.to_string());
            Exit::Error
        }
    })
}

/// Prints what `clap` has to say. A wrong line with `--key` may hold a key, so it is not repeated.
fn refuse(error: &clap::Error) -> Exit {
    if !error.use_stderr() {
        let _ = error.print();
        return Exit::Done;
    }
    if env::args_os().any(|arg| arg.to_string_lossy().starts_with("--key")) {
        let app_lang = Lang::new(lang::choose(None, |name| env::var(name).ok()));
        let mut stderr = std::io::stderr();
        let _ = std::io::Write::write_all(&mut stderr, format!("{}\n", app_lang.t("usage-key")).as_bytes());
    } else {
        let _ = error.print();
    }
    // `clap` would use 2, which means "waiting for approval" here.
    Exit::Usage
}

fn code(exit: Exit) -> ExitCode {
    ExitCode::from(exit as u8)
}

async fn dispatch(app: &App, task: Option<String>, command: Option<Command>) -> Exit {
    match (task, command) {
        (Some(_), Some(_)) => app.usage("usage-task-and-command"),
        (Some(task), None) if task == "-" => from_stdin(app).await,
        (Some(task), None) if task.trim().is_empty() => app.usage("empty-task"),
        (Some(task), None) => task::run(app, &task).await,
        (None, None) => prompt(app).await,
        (None, Some(command)) => match command {
            Command::Approve { id } => task::approve(app, id.as_deref()).await,
            Command::Undo { force } => commands::undo(app, force),
            Command::Tasks => commands::tasks(app),
            Command::Stop => commands::stop(app),
            Command::Models { exam: true, .. } => commands::exam(app).await,
            Command::Models { key: Some(provider), .. } => commands::set_key(app, &provider),
            Command::Models { forget: Some(provider), .. } => commands::forget(app, &provider),
            Command::Models { .. } => commands::models(app).await,
            Command::Doctor => commands::doctor(app).await,
            Command::Journal { command: JournalCommand::Verify { head } } => commands::verify(app, head.as_deref()),
        },
    }
}

async fn from_stdin(app: &App) -> Exit {
    let mut task = String::new();
    if let Err(error) = std::io::stdin().read_to_string(&mut task) {
        app.screen.lock().error(&error.to_string());
        return Exit::Error;
    }
    if task.trim().is_empty() {
        return app.usage("empty-task");
    }
    task::run(app, task.trim()).await
}

/// Bare `vatra`: one task per line until an empty line or end of input.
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
            Some(task) if !task.is_empty() => last = task::run(app, task).await,
            _ => return last,
        }
    }
}
