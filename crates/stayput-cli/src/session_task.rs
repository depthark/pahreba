//! Stayput's own agent in a session: a conversation that goes on when nobody watches.

use std::{
    cell::RefCell,
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use stayput_contracts::{
    Answer, ApprovalRequest, Approver, Body, Exit, Failure, Grade, Preview, Session, SessionEvent, SessionState,
    UiEvent,
    session::{Input, Question, When},
};
use stayput_core::Inbox;
use stayput_guard::StopFlag;
use stayput_mcp::Toolbox;

use crate::{
    App,
    args::ModelChoice,
    keep_out::Lines,
    mcp, prompts,
    task::{self, Person, Prepared, Work},
};

/// A session that nobody writes to ends after this time. A new message starts it again.
const IDLE: Duration = Duration::from_secs(30 * 60);
const TICK: Duration = Duration::from_millis(200);

pub struct TaskBody {
    pub app: App,
    pub folder: PathBuf,
    pub choice: ModelChoice,
    /// The first message. Without it an unfinished task is continued.
    pub first: Option<String>,
    /// A task in the journal to go on with.
    pub task: Option<String>,
    /// MCP servers, started once for the whole session.
    pub mcp: Vec<String>,
}

impl Body for TaskBody {
    fn run(self: Box<Self>, session: Arc<dyn Session>) -> Exit {
        let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
            Ok(runtime) => runtime,
            Err(error) => return failed(session.as_ref(), &error.to_string()),
        };
        runtime.block_on(self.talk(session))
    }
}

impl TaskBody {
    async fn talk(mut self, session: Arc<dyn Session>) -> Exit {
        let mut ready = match task::prepare(&self.app, &self.choice, &self.folder).await {
            Ok(ready) => ready,
            Err(message) => return failed(session.as_ref(), &message),
        };
        match self.servers(&session, task::grade(&self.app, &ready).await) {
            Ok(mcp) => ready.mcp = mcp,
            Err(message) => return failed(session.as_ref(), &message),
        }
        session.update(&mut |info| info.model = Some(ready.info.id.clone()));
        let mut next = self.first.take();
        let mut task = self.task.take();
        let this = &self;
        let mail = Mail { app: &this.app, folder: &this.folder, session: session.as_ref(), later: RefCell::default() };
        let mut last = Exit::Done;
        if next.is_none() && task.is_some() {
            last = this.turn(&mut task, &ready, &session, &mail, None).await;
        }
        loop {
            let Some((text, tag)) = next.take().map(|text| (text, None)).or_else(|| mail.wait()) else { return last };
            session.emit(SessionEvent::Said { text: text.clone(), tag });
            let text = mail.meant(text);
            last = this.turn(&mut task, &ready, &session, &mail, Some(&text)).await;
            if session.stopping() {
                return last;
            }
        }
    }

    /// Starts the servers before the model is asked anything. They end with the session.
    fn servers(&self, session: &Arc<dyn Session>, grade: Grade) -> Result<Toolbox, String> {
        let stop = StopFlag::default();
        let _watch = Watch::start(Arc::clone(session), stop.clone());
        let mut approver = SessionApprover(session.as_ref());
        let mut said = |text| session.emit(SessionEvent::Stayput { text, error: false });
        mcp::start(&self.app, &self.mcp, grade, &self.folder, &mut approver, &stop, &mut said)
    }

    /// One piece of work: a message and everything the agent does about it. `None` continues what was
    /// interrupted. The journal is open only during the work, so that `stayput undo` can use it between.
    async fn turn(
        &self,
        task: &mut Option<String>,
        ready: &Prepared,
        session: &Arc<dyn Session>,
        mail: &Mail<'_>,
        text: Option<&str>,
    ) -> Exit {
        session.emit(SessionEvent::State { state: SessionState::Working });
        let exit = match self.work(task, ready, session, mail, text).await {
            Ok(exit) => exit,
            Err(message) => failed(session.as_ref(), &message),
        };
        session.emit(SessionEvent::State { state: SessionState::Idle });
        exit
    }

    async fn work(
        &self,
        task: &mut Option<String>,
        ready: &Prepared,
        session: &Arc<dyn Session>,
        mail: &Mail<'_>,
        text: Option<&str>,
    ) -> Result<Exit, String> {
        let store = self.app.store()?;
        let journal = match &*task {
            Some(id) => store.open_task(id),
            None => store.new_task(),
        };
        let mut journal = journal.map_err(|error| self.app.lang.store_error(&error))?;
        let work = match (text, &*task) {
            (Some(text), Some(_)) => Work::GoOn(text),
            (Some(text), None) => Work::Run(text),
            (None, _) => Work::Resume,
        };
        *task = journal.task_id().map(str::to_owned);
        session.update(&mut |info| info.task.clone_from(task));

        let stop = StopFlag::default();
        let _watch = Watch::start(Arc::clone(session), stop.clone());
        let mut approver = SessionApprover(session.as_ref());
        let mut said = Said::default();
        let mut ui = |event| said.pass(event, &mut |event| session.emit(SessionEvent::Task { event }));
        let person = Person { approver: &mut approver, ui: &mut ui, inbox: mail, stop };
        match task::turn(&self.app, ready, &mut journal, work, person).await? {
            Some(exit) => Ok(exit),
            None => {
                session.emit(SessionEvent::Task { event: Failure::Stopped.into() });
                Ok(Exit::Interrupted)
            }
        }
    }
}

pub fn failed(session: &dyn Session, message: &str) -> Exit {
    session.emit(SessionEvent::Stayput { text: message.to_owned(), error: true });
    Exit::Error
}

/// Asks everybody who watches the session.
pub struct SessionApprover<'a>(pub &'a dyn Session);

impl Approver for SessionApprover<'_> {
    fn ask(&mut self, request: &ApprovalRequest, preview: &Preview) -> Answer {
        self.0.ask(Question::Guard { request: request.clone(), preview: preview.clone() })
    }
}

/// The words, and the tag with which the client knows them again.
type Message = (String, Option<String>);

/// Messages of the person. Those for later wait until the work is done.
struct Mail<'a> {
    app: &'a App,
    folder: &'a Path,
    session: &'a dyn Session,
    later: RefCell<VecDeque<Message>>,
}

impl Mail<'_> {
    /// What a message such as `/review a.rs` stands for.
    fn meant(&self, text: String) -> String {
        let (text, problem) = prompts::meant(self.app, self.folder, text);
        if let Some(problem) = problem {
            self.session.emit(SessionEvent::Stayput { text: problem, error: false });
        }
        text
    }

    /// The next message for new work. `None` when the session ends.
    fn wait(&self) -> Option<Message> {
        if let Some(message) = self.later.borrow_mut().pop_front() {
            return Some(message);
        }
        let start = Instant::now();
        while !self.session.stopping() && start.elapsed() < IDLE {
            if let Some(Input::Say { text, tag, .. }) = self.session.next(TICK) {
                return Some((text, tag));
            }
        }
        None
    }
}

impl Inbox for Mail<'_> {
    fn take(&self) -> Vec<String> {
        let mut now = Vec::new();
        while let Some(input) = self.session.next(Duration::ZERO) {
            match input {
                Input::Say { text, when: When::Now, tag } => {
                    self.session.emit(SessionEvent::Said { text: text.clone(), tag });
                    now.push(self.meant(text));
                }
                Input::Say { text, when: When::Later, tag } => self.later.borrow_mut().push_back((text, tag)),
                Input::Type(_) | Input::Resize { .. } => {}
            }
        }
        now
    }
}

/// Text of the model as whole lines and sentences without secrets.
#[derive(Default)]
struct Said(Lines);

impl Said {
    fn pass(&mut self, event: UiEvent, out: &mut dyn FnMut(UiEvent)) {
        let (text, other) = match event {
            UiEvent::Text { text } => (self.0.add(&text), None),
            other => (self.0.end(), Some(other)),
        };
        text.map(|text| UiEvent::Text { text }).into_iter().chain(other).for_each(out);
    }
}

/// Passes "stop" on to the agent. A thread, because tools block the only other one.
struct Watch {
    done: Arc<AtomicBool>,
}

impl Watch {
    fn start(session: Arc<dyn Session>, stop: StopFlag) -> Self {
        let done = Arc::new(AtomicBool::new(false));
        let over = Arc::clone(&done);
        thread::spawn(move || {
            while !over.load(Ordering::Relaxed) {
                if session.stopping() {
                    return stop.stop();
                }
                thread::sleep(Duration::from_millis(50));
            }
        });
        Self { done }
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.done.store(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn passed(pieces: &[&str]) -> Vec<String> {
        let mut out = Vec::new();
        let mut said = Said::default();
        let events = pieces.iter().map(|text| UiEvent::Text { text: (*text).to_owned() });
        for event in events.chain([UiEvent::Finished { exit: Exit::Done }]) {
            said.pass(event, &mut |event| {
                if let UiEvent::Text { text } = event {
                    out.push(text);
                }
            });
        }
        out
    }

    #[test]
    fn text_comes_as_whole_lines_and_nothing_is_lost() {
        assert_eq!(passed(&["Hel", "lo\nwor", "ld\n", "end"]), ["Hello\n", "world\n", "end"]);
        assert_eq!(passed(&[]), Vec::<String>::new());
    }

    /// A slow model must not leave the person in silence until the end of a long paragraph.
    #[test]
    fn a_whole_sentence_does_not_wait_for_the_end_of_its_line() {
        assert_eq!(passed(&["One. Tw", "o. Three", "\nFour"]), ["One. ", "Two. ", "Three\n", "Four"]);
        // Anything that could be the name of a secret waits, with all that follows it.
        assert_eq!(passed(&["One. password: a. ", "b. c"]), ["One. ", "password: a. b. c"]);
        assert_eq!(passed(&["Send Bearer. ", "x. y"]), ["Send Bearer. x. y"]);
        let long = "Word. ".repeat(5_000);
        let pieces: Vec<&str> = (0..long.len() / 3).map(|at| &long[3 * at..3 * at + 3]).collect();
        let lines: Vec<String> = (0..500).map(|at| format!("Line {at}.\nNext. And")).collect();
        let started = std::time::Instant::now();
        assert_eq!(passed(&pieces).concat(), long);
        assert_eq!(passed(&lines.iter().map(String::as_str).collect::<Vec<_>>()).concat(), lines.concat());
        assert!(started.elapsed().as_secs() < 20, "{:?}", started.elapsed());
    }

    #[test]
    fn a_secret_that_comes_in_pieces_is_cut_out() {
        let token = format!("ghp_{}", "aB3dE5fG7hJ9kL1mN3pQ5rS7tU9vW1xY3zA5");
        let (a, b) = token.split_at(9);
        let all = passed(&["the token is ", a, b, "\nbye"]).concat();
        assert!(!all.contains(&token) && all.ends_with("\nbye"), "{all}");
        let block =
            passed(&["-----BEGIN PRIVATE KEY-----\n", "MIIEvQIBADANBgkqhkiG9w0BAQEFAASCBKcwggSjAgEAAoIBAQ\n", "C7\n"])
                .concat();
        assert!(!block.contains("MIIE") && !block.contains("C7"), "{block}");
    }
}
