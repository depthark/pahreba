//! Runs and continues tasks.

use std::{
    future::Future,
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
    thread,
    time::{Duration, Instant},
};

use vatra_contracts::{Exit, Grade, Locality, Model, ModelInfo, Record, UiEvent};
use vatra_core::{Agent, Journal, Limits, Store, StoreError, TaskState, Tool, Workspace, tools::Read};
use vatra_guard::StopFlag;
use vatra_models::{Anthropic, OpenAiChat, Vault, exam, find_local};

use crate::{
    App,
    approval::TerminalApprover,
    args::ModelChoice,
    lang::Lang,
    render::Screen,
    safe::safe,
    terminal::{self, Tty},
};

/// Every tool the model may use. A new tool is added here and nowhere else in this crate.
pub fn tools(_stop: &StopFlag) -> Vec<Box<dyn Tool>> {
    vec![Box::new(Read)]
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
fn cloud_notice(info: &ModelInfo, lang: &Lang) -> Option<String> {
    (info.locality == Locality::Cloud).then(|| lang.about("cloud-notice", "provider", &info.provider))
}

/// Ticks the screen and passes Ctrl-C on. A thread, because tools block the only other one.
struct Ticker {
    done: Option<mpsc::Sender<()>>,
    thread: Option<thread::JoinHandle<()>>,
}

impl Ticker {
    fn start(screen: Screen, stop: StopFlag) -> Self {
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

/// Runs the future to its end, or drops it when the task is stopped. Dropping cancels the request
/// to the model.
async fn unless_stopped(work: impl Future<Output = Exit>, stop: &StopFlag) -> Exit {
    let stopped = async {
        while !stop.is_stopped() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    let exit = tokio::select! {
        biased;
        exit = work => Some(exit),
        () = stopped => None,
    };
    match exit {
        Some(exit) if !stop.is_stopped() && !terminal::interrupted() => exit,
        _ => Exit::Interrupted,
    }
}

/// The journal of a new task, and the task's id when it is kept on disk.
fn new_journal(app: &App) -> Result<(Journal, Option<String>), String> {
    let lang = &app.lang;
    let home = app.home.as_deref().ok_or_else(|| lang.t("no-home"))?;
    let opened = Store::open(home).and_then(|store| {
        let before: Vec<String> = ids(&store);
        let journal = store.new_task()?;
        // The journal does not say its id, so it is the one that was not there before.
        let mut new = ids(&store).into_iter().filter(|id| !before.contains(id));
        let id = new.next().filter(|_| new.next().is_none());
        Ok((journal, id))
    });
    match opened {
        Ok(opened) => Ok(opened),
        // Only while the store is a stub. Every other failure stops the task.
        Err(StoreError::NotBuilt) => {
            app.screen.lock().say(&lang.t("journal-not-built"));
            Ok((Journal::in_memory(), None))
        }
        Err(error) => Err(lang.store_error(&error)),
    }
}

fn ids(store: &Store) -> Vec<String> {
    store.tasks().map(|tasks| tasks.into_iter().map(|task| task.id).collect()).unwrap_or_default()
}

struct Prepared {
    model: Box<dyn Model>,
    info: ModelInfo,
    workspace: Workspace,
}

async fn prepare(app: &App, choice: &ModelChoice, folder: &Path) -> Result<Prepared, String> {
    let workspace = Workspace::open(folder).map_err(|error| safe(&error.to_string(), false))?;
    let (model, info) = connect(app, choice).await?;
    Ok(Prepared { model, info, workspace })
}

/// What to do with the journal once everything is ready.
enum Work<'a> {
    Run(&'a str),
    Resume,
}

async fn drive(app: &App, ready: Prepared, mut journal: Journal, id: Option<String>, work: Work<'_>) -> Exit {
    let screen = app.screen.clone();
    let grade = match app.home.as_deref() {
        Some(home) => exam::saved(ready.model.as_ref(), home).await.map_or(Grade::B, |report| report.grade),
        None => Grade::B,
    };
    screen.lock().start_task(id.as_deref().unwrap_or("unsaved"));
    if let Some(text) = cloud_notice(&ready.info, &app.lang) {
        screen.lock().show(&UiEvent::Notice { text });
    }

    let stop = StopFlag::default();
    let _ticker = Ticker::start(screen.clone(), stop.clone());
    let mut approver = TerminalApprover {
        screen: screen.clone(),
        lang: Arc::clone(&app.lang),
        keyboard: terminal::can_ask().then_some(Tty),
        stop: stop.clone(),
        saved: id,
        bell: !app.options.plain,
    };
    let tools = tools(&stop);
    let agent = Agent {
        model: ready.model.as_ref(),
        tools: &tools,
        workspace: &ready.workspace,
        limits: Limits::default(),
        grade,
    };
    let mut ui = |event| screen.lock().show(&event);
    let exit = match work {
        Work::Run(task) => unless_stopped(agent.run(task, &mut journal, &mut approver, &mut ui), &stop).await,
        Work::Resume => unless_stopped(agent.resume(&mut journal, &mut approver, &mut ui), &stop).await,
    };
    if exit == Exit::Interrupted {
        screen.lock().stopped();
    }
    exit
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
    let ready = match prepare(app, &choice, &folder).await {
        Ok(ready) => ready,
        Err(message) => return fail(app, &message),
    };
    match new_journal(app) {
        Ok((journal, id)) => drive(app, ready, journal, id, Work::Run(task)).await,
        Err(message) => fail(app, &message),
    }
}

/// The folder and model a task was started with.
fn started(journal: &Journal) -> Option<(&str, ModelChoice)> {
    journal.entries().iter().find_map(|entry| match &entry.record {
        Record::TaskStarted { workspace, model } => Some((workspace.as_str(), recorded_model(model))),
        _ => None,
    })
}

fn recorded_model(id: &str) -> ModelChoice {
    if id.starts_with("claude") { ModelChoice::Anthropic(Some(id.to_owned())) } else { ModelChoice::Local }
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
        let journal = store.open_task(&id).map_err(|error| lang.store_error(&error))?;
        Ok((journal, id))
    });
    let (journal, id) = match opened {
        Ok(opened) => opened,
        Err(message) => return fail(app, &message),
    };
    let Some((folder, recorded)) = started(&journal) else { return fail(app, &lang.t("task-incomplete")) };
    let choice = app.options.model.clone().unwrap_or(recorded);
    let ready = match prepare(app, &choice, Path::new(folder)).await {
        Ok(ready) => ready,
        Err(message) => return fail(app, &message),
    };
    drive(app, ready, journal, Some(id), Work::Resume).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang::Code;

    #[test]
    fn a_cloud_model_is_announced_and_a_local_one_is_not() {
        let lang = Lang::new(Code::En);
        let mut info = ModelInfo {
            provider: "anthropic".into(),
            id: "claude-x".into(),
            context_tokens: None,
            locality: Locality::Cloud,
        };
        let notice = cloud_notice(&info, &lang).unwrap();
        assert!(notice.contains("file contents") && notice.contains("anthropic"), "{notice}");
        info.locality = Locality::ThisComputer;
        assert_eq!(cloud_notice(&info, &lang), None);
    }

    #[test]
    fn a_continued_task_keeps_its_model() {
        assert_eq!(recorded_model("claude-sonnet-5-6"), ModelChoice::Anthropic(Some("claude-sonnet-5-6".into())));
        assert_eq!(recorded_model("qwen"), ModelChoice::Local);
    }

    #[tokio::test]
    async fn a_stopped_task_is_dropped() {
        let stop = StopFlag::default();
        stop.stop();
        assert_eq!(unless_stopped(std::future::pending(), &stop).await, Exit::Interrupted);
        assert_eq!(unless_stopped(async { Exit::Done }, &stop).await, Exit::Interrupted);
    }
}
