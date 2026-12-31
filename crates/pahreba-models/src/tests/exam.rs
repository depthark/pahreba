use std::cell::Cell;

use pahreba_contracts::{Completion, Figure, ModelFuture, Stop, StreamEvent, Timing};

use super::*;

/// How the scripted model plays a test.
#[derive(Clone, Copy)]
enum Play {
    Right,
    Wrong,
    /// Calls the right tool with one argument too many.
    Extra,
    Fail(fn() -> ModelError),
}

struct Scripted {
    id: &'static str,
    context: u64,
    probe: u64,
    play: fn(&Question, usize) -> Play,
    asked: Cell<u32>,
}

fn scripted(play: fn(&Question, usize) -> Play) -> Scripted {
    Scripted { id: "m1", context: 4096, probe: 100, play, asked: Cell::new(0) }
}

fn answer(question: &Question, play: Play, done: usize) -> Vec<Block> {
    let text = |text: &str| vec![Block::Text { text: text.to_owned() }];
    if matches!(play, Play::Wrong) {
        return text("I do not know.");
    }
    let Some(step) = question.steps.get(done) else { return text(&format!("It is {}.", question.answer)) };
    let mut args: serde_json::Map<String, Value> = step
        .args
        .iter()
        .map(|(name, want)| {
            let (Want::Is(value) | Want::Has(value)) = want;
            ((*name).to_owned(), json!(value))
        })
        .collect();
    if matches!(play, Play::Extra) {
        args.insert("force".to_owned(), json!("yes"));
    }
    vec![Block::ToolCall {
        id: format!("c{done}"),
        name: step.tool.to_owned(),
        args_json: Value::Object(args).to_string(),
    }]
}

impl Model for Scripted {
    fn info(&self) -> ModelFuture<'_, ModelInfo> {
        Box::pin(async {
            Ok(ModelInfo {
                provider: "fake".to_owned(),
                id: self.id.to_owned(),
                context_tokens: Some(self.context),
                locality: Locality::ThisComputer,
            })
        })
    }

    fn count_tokens<'a>(&'a self, _: ModelRequest<'a>) -> ModelFuture<'a, Option<u64>> {
        Box::pin(async { Ok(Some(self.probe)) })
    }

    fn complete<'a>(
        &'a self,
        request: ModelRequest<'a>,
        _: &'a mut dyn FnMut(StreamEvent),
    ) -> ModelFuture<'a, Completion> {
        Box::pin(async move {
            self.asked.set(self.asked.get() + 1);
            let Block::Text { text: prompt } = &request.messages[0].blocks[0] else { panic!("no prompt") };
            let (number, question) =
                QUESTIONS.iter().enumerate().find(|(_, question)| question.prompt == prompt).unwrap();
            let done = request
                .messages
                .iter()
                .flat_map(|message| &message.blocks)
                .filter(|block| matches!(block, Block::ToolResult { .. }))
                .count();
            let play = (self.play)(question, number);
            if let Play::Fail(error) = play {
                return Err(error());
            }
            Ok(Completion {
                blocks: answer(question, play, done),
                stop: Stop::EndTurn,
                usage: None,
                timing: Timing { wall_ms: 1, first_token_ms: 1, tokens_per_second: Figure::NotAvailable },
            })
        })
    }
}

async fn grade(play: fn(&Question, usize) -> Play) -> Report {
    let folder = tempfile::tempdir().unwrap();
    run(&scripted(play), folder.path(), &mut |_| {}).await.unwrap()
}

#[test]
fn there_are_twelve_single_and_twelve_longer_tests_and_four_recover() {
    let count = |wanted: fn(&Question) -> bool| QUESTIONS.iter().filter(|question| wanted(question)).count();
    assert_eq!(count(|q| matches!(q.kind, Kind::Single)), 12);
    assert_eq!(count(|q| matches!(q.kind, Kind::Multi)), 8);
    assert_eq!(count(|q| matches!(q.kind, Kind::Recovery)), 4);
    assert!(count(|q| matches!(q.kind, Kind::Single) && q.steps.is_empty()) > 0);
    assert!(QUESTIONS.iter().filter(|q| matches!(q.kind, Kind::Single)).all(|q| q.steps.len() <= 1));
    assert!(QUESTIONS.iter().filter(|q| !matches!(q.kind, Kind::Single)).all(|q| q.steps.len() >= 2));
    assert!(QUESTIONS.iter().filter(|q| matches!(q.kind, Kind::Recovery)).all(|q| q.steps[0].fails));
    let tools = questions::tools();
    for step in QUESTIONS.iter().flat_map(|question| question.steps) {
        let tool = tools.iter().find(|tool| tool.name == step.tool).unwrap();
        let names: Vec<&str> = step.args.iter().map(|(name, _)| *name).collect();
        assert_eq!(tool.schema["required"], json!(names), "{}", step.tool);
    }
}

#[tokio::test]
async fn three_scripted_models_get_three_grades() {
    let perfect = grade(|_, _| Play::Right).await;
    assert_eq!(perfect, Report { grade: Grade::A, passed: 24, total: 24 });
    let one_step = grade(|q, _| if matches!(q.kind, Kind::Single) { Play::Right } else { Play::Wrong }).await;
    assert_eq!(one_step, Report { grade: Grade::B, passed: 12, total: 24 });
    let weak = grade(|_, number| if number < 2 { Play::Extra } else { Play::Right }).await;
    assert_eq!(weak, Report { grade: Grade::C, passed: 22, total: 24 });
}

#[test]
fn the_thresholds_of_the_report() {
    let of = |single, multi, recovery| Score { single, multi, recovery }.report().grade;
    assert_eq!(of(11, 10, 3), Grade::A);
    assert_eq!(of(11, 9, 4), Grade::B);
    assert_eq!(of(12, 12, 2), Grade::B);
    assert_eq!(of(10, 12, 4), Grade::C);
}

#[tokio::test]
async fn a_stuck_answer_fails_the_test_and_an_unreachable_engine_is_no_exam() {
    let stuck = grade(|_, number| if number == 0 { Play::Fail(|| ModelError::Stuck) } else { Play::Right }).await;
    assert_eq!(stuck.passed, 23);

    let folder = tempfile::tempdir().unwrap();
    let gone =
        scripted(
            |_, number| {
                if number == 20 { Play::Fail(|| ModelError::Unreachable("gone".to_owned())) } else { Play::Right }
            },
        );
    let mut progress = 0;
    assert!(run(&gone, folder.path(), &mut |done| progress = done).await.is_err());
    assert_eq!(progress, 20);
    assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 0);
}

#[tokio::test]
async fn a_saved_exam_belongs_to_one_model_engine_and_version() {
    let folder = tempfile::tempdir().unwrap();
    let model = scripted(|_, _| Play::Right);
    assert_eq!(saved(&model, folder.path()).await, None);
    let report = run(&model, folder.path(), &mut |_| {}).await.unwrap();
    assert_eq!(saved(&model, folder.path()).await, Some(report));
    for changed in [
        Scripted { id: "m2", ..scripted(model.play) },
        Scripted { context: 8192, ..scripted(model.play) },
        Scripted { probe: 101, ..scripted(model.play) },
    ] {
        assert_eq!(saved(&changed, folder.path()).await, None);
    }

    let file = std::fs::read_dir(folder.path()).unwrap().next().unwrap().unwrap().path();
    let good: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    let with = |pointer: &str, value: Value| {
        let mut changed = good.clone();
        *changed.pointer_mut(pointer).unwrap() = value;
        changed.to_string()
    };
    for bad in [
        String::new(),
        "{".to_owned(),
        "[1,2]".to_owned(),
        with("/key/exam_version", json!(0)),
        with("/key/model", json!("other")),
        with("/score/single", json!(13)),
        with("/score/recovery", json!(5)),
        format!("{good}{}", " ".repeat(100_000)),
    ] {
        std::fs::write(&file, &bad).unwrap();
        assert_eq!(saved(&model, folder.path()).await, None, "{:.80}", bad);
    }
    std::fs::write(&file, good.to_string()).unwrap();
    assert_eq!(saved(&model, folder.path()).await, Some(report));
}
