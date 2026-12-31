//! Runs and continues tasks.

use std::{
    future::Future,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{Arc, mpsc},
    thread,
    time::{Duration, Instant},
};

use vatra_contracts::{Approver, Exit, Grade, Locality, Model, ModelInfo, Notice, Record, UiEvent};
use vatra_core::{
    Agent, Inbox, Journal, Limits, NoInbox, TaskState, Tool, Workspace, run_environment,
    tools::{Edit, Read, Run, Search},
};
use vatra_guard::StopFlag;
use vatra_mcp::Toolbox;
use vatra_models::{Anthropic, OpenAiChat, Vault, exam, find_local};

use crate::{
    App,
    approval::TerminalApprover,
    args::ModelChoice,
    mcp, prompts,
    render::Screen,
    terminal::{self, Tty},
};

/// The names of `tools`; no tool of a server may take one.
pub const BUILT_IN: [&str; 4] = ["read", "search", "edit", "run"];

/// Vatra's own tools. A new tool is added here and nowhere else in this crate.
fn tools(workspace: &Workspace, scratch: &Path, stop: &StopFlag) -> Vec<Box<dyn Tool>> {
    let run = Run::new(Rc::from(vatra_sandbox::system()), run_environment(workspace, scratch), stop.clone());
    vec![Box::new(Read), Box::new(Search), Box::new(Edit), Box::new(run)]
}

/// The model the user chose, already answering. The error is a translated sentence.
pub async fn connect(app: &App, choice: &ModelChoice) -> Result<(Box<dyn Model>, ModelInfo), String> {
    let lang = &app.lang;
    let port = app.options.port;
    let model: Box<dyn Model> = match choice {
        ModelChoice::Anthropic(_) if port.is_some() => return Err(lang.t("usage-port-cloud")),
        ModelChoice::Anthropic(id) => {
            let id = id.as_deref().unwrap_or(Anthropic::DEFAULT_MODEL);
            Box::new(Anthropic::new(&Vault::system(), id).map_err(|error| lang.model_error(&error))?)
        }
        ModelChoice::Local => match port {
            Some(port) => Box::new(OpenAiChat::local(port).map_err(|error| lang.model_error(&error))?),
            None => Box::new(find_local().await.ok_or_else(|| lang.t("no-model"))?),
        },
    };
    let info = model.info().await.map_err(|error| lang.model_error(&error))?;
    Ok((model, info))
}

/// Said once per task: with a cloud model, what Vatra reads leaves this computer.
fn cloud_notice(info: &ModelInfo) -> Option<Notice> {
    (info.locality == Locality::Cloud).then(|| Notice::CloudModel { provider: info.provider.clone() })
}

/// Ticks the screen and passes Ctrl-C on. A thread, because tools block the only other one.
pub struct Ticker {
    done: Option<mpsc::Sender<()>>,
    thread: Option<thread::JoinHandle<()>>,
}

impl Ticker {
    pub fn start(screen: Screen, stop: StopFlag) -> Self {
        let (done, waiting) = mpsc::channel::<()>();
        let thread = thread::spawn(move || {
            while waiting.recv_timeout(Duration::from_millis(100)) == Err(mpsc::RecvTimeoutError::Timeout) {
                if terminal::interrupted() {
                    stop.stop();
                }
                screen.lock().tick(Instant::now());
            }
        });
        Self { done: Some(done), thread: Some(thread) }
    }
}

impl Drop for Ticker {
    fn drop(&mut self) {
        self.done.take();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Runs the future to its end, or drops it when the task is stopped; then it gives `None`. Dropping
/// cancels the request to the model.
pub async fn or_stopped<T>(work: impl Future<Output = T>, stop: &StopFlag) -> Option<T> {
    let stopped = async {
        while !stop.is_stopped() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    tokio::select! {
        biased;
        exit = work => Some(exit),
        () = stopped => None,
    }
}

fn new_journal(app: &App) -> Result<Journal, String> {
    app.store()?.new_task().map_err(|error| app.lang.store_error(&error))
}

pub struct Prepared {
    pub model: Box<dyn Model>,
    pub info: ModelInfo,
    pub workspace: Workspace,
    /// Tools of the MCP servers of this session.
    pub mcp: Toolbox,
}

pub async fn prepare(app: &App, choice: &ModelChoice, folder: &Path) -> Result<Prepared, String> {
    let lang = &app.lang;
    let workspace =
        Workspace::open(folder).map_err(|error| lang.detail(lang.t("folder-unusable"), &error.to_string()))?;
    let (model, info) = connect(app, choice).await?;
    Ok(Prepared { model, info, workspace, mcp: Toolbox::new(&BUILT_IN) })
}

/// What to do with the journal once everything is ready.
#[derive(Clone, Copy)]
pub enum Work<'a> {
    Run(&'a str),
    Resume,
    /// A new message in a task that has ended.
    GoOn(&'a str),
}

/// The person's side of a task: who is asked, who sees the events, who writes in between.
pub struct Person<'a> {
    pub approver: &'a mut dyn Approver,
    pub ui: &'a mut dyn FnMut(UiEvent),
    pub inbox: &'a dyn Inbox,
    pub stop: StopFlag,
}

/// What the exam of the model allows. Without one it is `B`.
pub async fn grade(app: &App, ready: &Prepared) -> Grade {
    match app.home.as_deref() {
        Some(home) => exam::saved(ready.model.as_ref(), home).await.map_or(Grade::B, |report| report.grade),
        None => Grade::B,
    }
}

/// Runs one task to its end. `None` when it was stopped. The error is a translated sentence.
pub async fn turn(
    app: &App,
    ready: &Prepared,
    journal: &mut Journal,
    work: Work<'_>,
    person: Person<'_>,
) -> Result<Option<Exit>, String> {
    let grade = grade(app, ready).await;
    let Person { approver, ui, inbox, stop } = person;
    if let Some(notice) = cloud_notice(&ready.info) {
        ui(notice.into());
    }
    // Home and temporary folder of the commands. Removed when the task ends.
    let scratch = tempfile::Builder::new()
        .prefix("vatra-")
        .tempdir()
        .map_err(|error| app.lang.detail(app.lang.t("failure-internal"), &error.to_string()))?;
    let mut tools = tools(&ready.workspace, scratch.path(), &stop);
    tools.extend(ready.mcp.tools(&stop));
    let agent = Agent {
        model: ready.model.as_ref(),
        tools: &tools,
        workspace: &ready.workspace,
        limits: Limits::default(),
        grade,
        stop: stop.clone(),
        inbox,
    };
    Ok(match work {
        Work::Run(task) => or_stopped(agent.run(task, journal, approver, ui), &stop).await,
        Work::Resume => or_stopped(agent.resume(journal, approver, ui), &stop).await,
        Work::GoOn(text) => or_stopped(agent.go_on(text, journal, approver, ui), &stop).await,
    })
}

async fn drive(app: &App, ready: Prepared, mut journal: Journal, work: Work<'_>) -> Exit {
    let id = journal.task_id().map(str::to_owned);
    let screen = app.screen.clone();
    screen.lock().start_task(id.as_deref().unwrap_or("unsaved"));
    let stop = StopFlag::default();
    let _ticker = Ticker::start(screen.clone(), stop.clone());
    let mut approver = approver(app, &stop, id);
    let mut ui = |event| screen.lock().show(&event);
    let person = Person { approver: &mut approver, ui: &mut ui, inbox: &NoInbox, stop };
    match turn(app, &ready, &mut journal, work, person).await {
        Ok(Some(exit)) => exit,
        Ok(None) => {
            screen.lock().stopped();
            Exit::Interrupted
        }
        Err(message) => fail(app, &message),
    }
}

/// Asks at this terminal; `saved` is the task that can be continued later.
fn approver(app: &App, stop: &StopFlag, saved: Option<String>) -> TerminalApprover<Tty> {
    TerminalApprover {
        screen: app.screen.clone(),
        lang: Arc::clone(&app.lang),
        keyboard: terminal::can_ask().then_some(Tty),
        stop: stop.clone(),
        saved,
        bell: !app.options.plain,
    }
}

/// Starts the servers named with `--mcp`, before the model is asked anything.
fn servers(app: &App, grade: Grade, folder: &Path) -> Result<Toolbox, String> {
    let stop = StopFlag::default();
    let _ticker = Ticker::start(app.screen.clone(), stop.clone());
    let mut approver = approver(app, &stop, None);
    let mut said = |line: String| app.screen.lock().say(&line);
    mcp::start(app, &app.options.mcp, grade, folder, &mut approver, &stop, &mut said)
}

fn fail(app: &App, message: &str) -> Exit {
    let mut screen = app.screen.lock();
    screen.start_task("unsaved");
    screen.failure(message);
    screen.show(&UiEvent::Finished { exit: Exit::Error });
    Exit::Error
}

/// A new task in the current folder.
pub async fn run(app: &App, task: &str) -> Exit {
    terminal::reset_interrupt();
    let choice = app.options.model.clone().unwrap_or(ModelChoice::Local);
    let folder = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    crate::sessions::name_holder(app, folder.clone(), None);
    let mut ready = match prepare(app, &choice, &folder).await {
        Ok(ready) => ready,
        Err(message) => return fail(app, &message),
    };
    match servers(app, grade(app, &ready).await, &folder) {
        Ok(mcp) => ready.mcp = mcp,
        Err(message) => return fail(app, &message),
    }
    match new_journal(app) {
        Ok(journal) => {
            let (text, problem) = prompts::meant(app, &folder, task.to_owned());
            if let Some(problem) = problem {
                app.screen.lock().say(&problem);
            }
            drive(app, ready, journal, Work::Run(&text)).await
        }
        Err(message) => fail(app, &message),
    }
}

/// The folder and model a task was started with.
pub fn started(journal: &Journal) -> Option<(&str, ModelChoice)> {
    journal.entries().iter().find_map(|entry| match &entry.record {
        Record::TaskStarted { workspace, provider, model } => {
            Some((workspace.as_str(), recorded_model(provider, model)))
        }
        _ => None,
    })
}

fn recorded_model(provider: &str, id: &str) -> ModelChoice {
    if provider == "anthropic" { ModelChoice::Anthropic(Some(id.to_owned())) } else { ModelChoice::Local }
}

/// Continues a task that waits for a person, asking again at this terminal.
pub async fn approve(app: &App, id: Option<&str>) -> Exit {
    let lang = &app.lang;
    if !terminal::can_ask() {
        let line = lang.about("approve-needs-terminal", "id", id.unwrap_or_default());
        app.screen.lock().say(line.trim_end());
        return Exit::AwaitingApproval;
    }
    terminal::reset_interrupt();
    let opened = app.store().and_then(|store| {
        let id = match id {
            Some(id) => id.to_owned(),
            None => {
                let tasks = store.tasks().map_err(|error| lang.store_error(&error))?;
                let waiting = tasks.into_iter().find(|task| task.state == TaskState::AwaitingApproval);
                waiting.ok_or_else(|| lang.t("nothing-waiting"))?.id
            }
        };
        store.open_task(&id).map_err(|error| lang.store_error(&error))
    });
    let journal = match opened {
        Ok(journal) => journal,
        Err(message) => return fail(app, &message),
    };
    let Some((folder, recorded)) = started(&journal) else { return fail(app, &lang.t("task-incomplete")) };
    let choice = app.options.model.clone().unwrap_or(recorded);
    crate::sessions::name_holder(app, PathBuf::from(folder), None);
    let ready = match prepare(app, &choice, Path::new(folder)).await {
        Ok(ready) => ready,
        Err(message) => return fail(app, &message),
    };
    drive(app, ready, journal, Work::Resume).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang::{Code, Lang};

    #[test]
    fn a_cloud_model_is_announced_and_a_local_one_is_not() {
        let mut info = ModelInfo {
            provider: "anthropic".into(),
            id: "claude-x".into(),
            context_tokens: None,
            locality: Locality::Cloud,
        };
        let notice = Lang::new(Code::En).notice(&cloud_notice(&info).unwrap());
        assert!(notice.contains("file contents") && notice.contains("anthropic"), "{notice}");
        info.locality = Locality::ThisComputer;
        assert_eq!(cloud_notice(&info), None);
    }

    #[test]
    fn a_continued_task_keeps_its_model() {
        assert_eq!(
            recorded_model("anthropic", "claude-sonnet-5-6"),
            ModelChoice::Anthropic(Some("claude-sonnet-5-6".into()))
        );
        assert_eq!(recorded_model("llama-server", "claude-like"), ModelChoice::Local);
    }

    #[tokio::test]
    async fn a_stopped_task_is_dropped() {
        let stop = StopFlag::default();
        stop.stop();
        assert_eq!(or_stopped(std::future::pending::<Exit>(), &stop).await, None);
        // A task that ended by itself keeps its result.
        assert_eq!(or_stopped(async { Exit::Done }, &stop).await, Some(Exit::Done));
    }
}
