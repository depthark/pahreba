//! Secrets are cut out before anything is journaled or sent to the model. The Guard's patterns are
//! built elsewhere, so a fake one stands in.

use std::{cell::RefCell, fs, ops::Range};

use pahreba_contracts::{
    Answer, ApprovalRequest, Approver, Block, Completion, Exit, Figure, Grade, Locality, ModelInfo, ModelRequest, Stop,
    StreamEvent, Timing,
};
use pahreba_contracts::{Model, ModelFuture};

use crate::{Agent, Limits, Store, Tool, Workspace, journal::REMOVED, tools::Read};

const SECRET: &str = "FAKE-SECRET-7f3a";

fn fake_scan(text: &str) -> Vec<Range<usize>> {
    text.match_indices(SECRET).map(|(at, found)| at..at + found.len()).collect()
}

/// Reads a file, then repeats the secret on its own.
struct Leaky(RefCell<Vec<String>>);

impl Model for Leaky {
    fn info(&self) -> ModelFuture<'_, ModelInfo> {
        Box::pin(async {
            let (provider, id) = ("fake".to_owned(), "fake".to_owned());
            Ok(ModelInfo { provider, id, context_tokens: None, locality: Locality::ThisComputer })
        })
    }
    fn count_tokens<'a>(&'a self, _: ModelRequest<'a>) -> ModelFuture<'a, Option<u64>> {
        Box::pin(async { Ok(None) })
    }
    fn complete<'a>(
        &'a self,
        request: ModelRequest<'a>,
        _: &'a mut dyn FnMut(StreamEvent),
    ) -> ModelFuture<'a, Completion> {
        let mut seen = self.0.borrow_mut();
        seen.push(serde_json::to_string(request.messages).unwrap_or_default());
        let text = Block::Text { text: format!("I know {SECRET}") };
        let (blocks, stop) = if seen.len() == 1 {
            let args_json = r#"{"path":"a"}"#.to_owned();
            (vec![text, Block::ToolCall { id: "1".into(), name: "read".into(), args_json }], Stop::ToolUse)
        } else {
            (vec![text], Stop::EndTurn)
        };
        let timing = Timing { wall_ms: 0, first_token_ms: 0, tokens_per_second: Figure::NotAvailable };
        Box::pin(async move { Ok(Completion { blocks, stop, usage: None, timing }) })
    }
}

struct Nobody;
impl Approver for Nobody {
    fn ask(&mut self, _: &ApprovalRequest, _: &pahreba_contracts::Preview) -> Answer {
        Answer::Unavailable
    }
}

#[test]
fn a_secret_reaches_neither_the_journal_nor_the_model() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join("ws")).unwrap();
    fs::write(dir.path().join("ws/a"), format!("key = {SECRET}\n")).unwrap();
    let store = Store::open(&dir.path().join("home")).unwrap();
    let workspace = Workspace::open(&dir.path().join("ws")).unwrap();
    let model = Leaky(RefCell::default());
    let tools: Vec<Box<dyn Tool>> = vec![Box::new(Read)];
    let agent = Agent {
        model: &model,
        tools: &tools,
        workspace: &workspace,
        limits: Limits::default(),
        grade: Grade::A,
        stop: pahreba_guard::StopFlag::default(),
        inbox: &crate::NoInbox,
    };
    let mut journal = store.new_task().unwrap();
    journal.scan = Some(fake_scan);
    let task = format!("use {SECRET}");
    let exit = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(agent.run(
        &task,
        &mut journal,
        &mut Nobody,
        &mut |_| {},
    ));
    assert_eq!(exit, Exit::Done);
    let seen = model.0.borrow();
    assert_eq!(seen.len(), 2);
    assert!(seen.iter().all(|request| !request.contains(SECRET)));
    assert!(seen[1].contains(&format!("key = {REMOVED}")) && seen[1].contains(&format!("use {REMOVED}")));
    for name in ["journal.db", "journal.db-wal"] {
        let bytes = fs::read(dir.path().join("home").join(name)).unwrap_or_default();
        assert!(!bytes.windows(SECRET.len()).any(|window| window == SECRET.as_bytes()), "{name}");
    }
}
