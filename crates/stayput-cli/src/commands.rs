//! The commands that do not run a task: undo, tasks, stop, models, doctor, journal.

use serde_json::json;
use stayput_contracts::{Exit, ModelInfo};
use stayput_core::{Store, StoreError, TaskSummary, UndoReport};
use stayput_guard::{Refusal, StopFlag};
use stayput_models::{Provider, Vault, VaultError, exam};

use crate::{
    App,
    args::ModelChoice,
    lang::{Arg, Lang},
    safe::safe,
    task::{Ticker, connect, or_stopped},
    terminal,
};

/// Characters of a task's text in the list.
const LISTED: usize = 100;

fn say(app: &App, line: &str) {
    app.screen.lock().say(line);
}

fn item(app: &App, value: serde_json::Value, text: &str) {
    app.screen.lock().item(value, text);
}

fn failed(app: &App, message: &str) -> Exit {
    app.screen.lock().failure(message);
    Exit::Error
}

pub fn undo(app: &App, force: bool) -> Exit {
    let report = app.store().and_then(|store| {
        let folder = std::env::current_dir().map_err(|error| safe(&error.to_string(), false))?;
        store.undo_last(&folder, force).map_err(|error| {
            if matches!(error, StoreError::FolderBusy) {
                crate::sessions::name_holder(app, folder.clone(), None);
                return app.screen.lock().busy();
            }
            let mut text = app.lang.store_error(&error);
            if matches!(error, StoreError::ChangedSince(_)) {
                text = format!("{text}\n{}", app.lang.t("undo-force"));
            }
            text
        })
    });
    match report {
        Ok(report) => {
            let lines = undo_lines(&report, &app.lang);
            let shown = lines.into_iter().filter(|(_, text)| app.options.json || !text.is_empty());
            shown.for_each(|(value, text)| item(app, value, &text));
            Exit::Done
        }
        Err(message) => failed(app, &message),
    }
}

fn undo_lines(report: &UndoReport, lang: &Lang) -> Vec<(serde_json::Value, String)> {
    let groups = [
        ("restored", "undo-restored", &report.restored),
        ("removed", "undo-removed", &report.removed),
        ("not_restored", "undo-not-restored", &report.not_restored),
        ("left_alone", "undo-left-alone", &report.left_alone),
    ];
    let kept_in = report.kept_in.as_ref().map(|folder| folder.display().to_string());
    let folder = safe(kept_in.as_deref().unwrap_or_default(), false);
    let copied = |path: &String| kept_in.is_some() && report.moved_aside.contains(path);
    let mut lines = Vec::new();
    for (kind, key, paths) in groups {
        for path in paths {
            let mut text = lang.about(key, "path", path);
            if matches!(kind, "restored" | "removed") && copied(path) {
                text = lang.with("undo-and-kept", &[("done", Arg::Text(&text)), ("folder", Arg::Text(&folder))]);
            }
            lines.push((json!({ "type": kind, "path": path }), text));
        }
    }
    if let Some(kept_in) = &kept_in {
        for path in &report.moved_aside {
            // Said already, in one line with what happened to the file. A script gets both facts.
            let said = report.restored.contains(path) || report.removed.contains(path);
            let values = [("path", Arg::Text(&safe(path, false))), ("folder", Arg::Text(&folder))];
            let text = if said { String::new() } else { lang.with("undo-kept", &values) };
            lines.push((json!({ "type": "moved_aside", "path": path, "kept_in": kept_in }), text));
        }
    }
    if lines.is_empty() {
        lines.push((json!({ "type": "unchanged" }), lang.t("undo-nothing-changed")));
    }
    lines
}

pub fn tasks(app: &App) -> Exit {
    let tasks = app.store().and_then(|store| store.tasks().map_err(|error| app.lang.store_error(&error)));
    match tasks {
        Ok(tasks) if tasks.is_empty() => {
            // Nothing for a script; a sentence for a person.
            if !app.options.json {
                say(app, &app.lang.t("no-tasks"));
            }
            Exit::Done
        }
        Ok(tasks) => {
            for task in &tasks {
                let value = json!({ "type": "task", "id": task.id, "state": format!("{:?}", task.state),
                    "started_unix_ms": task.started_unix_ms, "text": task.text });
                item(app, value, &task_line(task, &app.lang));
            }
            Exit::Done
        }
        Err(message) => failed(app, &message),
    }
}

fn task_line(task: &TaskSummary, lang: &Lang) -> String {
    let mut text: String = task.text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.chars().count() > LISTED {
        text = text.chars().take(LISTED).chain("...".chars()).collect();
    }
    let (id, text) = (safe(&task.id, false), safe(&text, false));
    let (state, started) = (lang.state(task.state), utc(task.started_unix_ms));
    let values = [("id", &id), ("state", &state), ("started", &started), ("text", &text)];
    let args: Vec<(&str, Arg<'_>)> = values.iter().map(|(name, value)| (*name, Arg::Text(value))).collect();
    lang.with("task-line", &args)
}

/// Date and minute in UTC. The calendar arithmetic is Howard Hinnant's `civil_from_days`.
fn utc(unix_ms: u64) -> String {
    let seconds = unix_ms / 1000;
    let days = seconds / 86_400 + 719_468;
    let era = days / 146_097;
    let day_of_era = days % 146_097;
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted + 2) / 5 + 1;
    let month = if shifted < 10 { shifted + 3 } else { shifted - 9 };
    let year = era * 400 + year_of_era + u64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02} {:02}:{:02}", seconds / 3600 % 24, seconds / 60 % 60)
}

pub fn stop(app: &App) -> Exit {
    let sessions = crate::sessions::stop_all(app);
    match app.store().and_then(|store| store.stop_all().map_err(|error| app.lang.store_error(&error))) {
        Ok(others) => {
            let count = sessions + others;
            let text = app.lang.with("tasks-stopped", &[("n", Arg::Number(count as u64))]);
            item(app, json!({ "type": "stopped", "tasks": count }), &text);
            Exit::Done
        }
        Err(message) => failed(app, &message),
    }
}

pub fn verify(app: &App, head: Option<&str>) -> Exit {
    match app.store().and_then(|store| store.verify(head).map_err(|error| app.lang.store_error(&error))) {
        Ok(head) => {
            let empty = head.bytes().all(|byte| byte == b'0');
            let text = if empty { app.lang.t("journal-empty") } else { app.lang.about("journal-ok", "head", &head) };
            item(app, json!({ "type": "journal", "head": head }), &text);
            Exit::Done
        }
        Err(message) => failed(app, &message),
    }
}
/// The part of the vault the CLI uses, so that tests never touch the key store of the system.
trait Keys {
    fn save(&self, provider: &str, key: &str) -> Result<(), VaultError>;
    fn has(&self, provider: &str) -> Result<bool, VaultError>;
    fn remove(&self, provider: &str) -> Result<(), VaultError>;
}

impl Keys for Vault {
    fn save(&self, provider: &str, key: &str) -> Result<(), VaultError> {
        Vault::save(self, provider, key)
    }
    fn has(&self, provider: &str) -> Result<bool, VaultError> {
        Vault::has(self, provider)
    }
    fn remove(&self, provider: &str) -> Result<(), VaultError> {
        Vault::remove(self, provider)
    }
}

/// Saves the key that `read` returns. `read` is not called for an unknown provider.
fn save_key(
    keys: &dyn Keys,
    provider: &str,
    lang: &Lang,
    read: impl FnOnce() -> Option<String>,
) -> Result<String, String> {
    let provider: Provider = provider.parse().map_err(|()| lang.t("bad-provider"))?;
    let key = read().unwrap_or_default();
    let key = key.trim();
    if key.is_empty() {
        return Err(lang.t("key-empty"));
    }
    keys.save(provider.key(), key).map_err(|error| lang.vault_error(&error))?;
    Ok(lang.t("key-stored"))
}

fn forget_key(keys: &dyn Keys, provider: &str, lang: &Lang) -> Result<String, String> {
    let provider: Provider = provider.parse().map_err(|()| lang.t("bad-provider"))?;
    keys.remove(provider.key()).map_err(|error| lang.vault_error(&error))?;
    Ok(lang.t("key-removed"))
}

/// The providers with a saved key, and the line about them.
fn key_status(keys: &dyn Keys, lang: &Lang) -> (Vec<&'static str>, String) {
    let mut saved = Vec::new();
    for provider in Provider::ALL {
        match keys.has(provider.key()) {
            Ok(true) if !saved.contains(&provider.key()) => saved.push(provider.key()),
            Ok(_) => {}
            Err(error) => return (saved, lang.vault_error(&error)),
        }
    }
    let text = if saved.is_empty() { lang.t("key-none") } else { lang.about("key-saved", "list", &saved.join(", ")) };
    (saved, text)
}

/// The models a provider offers, one on a line.
pub async fn offers(app: &App, provider: &str) -> Exit {
    let lang = &app.lang;
    let Ok(provider) = provider.parse::<Provider>() else { return failed(app, &lang.t("bad-provider")) };
    let offers = match stayput_models::offers(&Vault::system(), provider).await {
        Ok(offers) if offers.is_empty() => return failed(app, &lang.t("model-offers-none")),
        Ok(offers) => offers,
        Err(error) => return failed(app, &lang.model_error(&error)),
    };
    for offer in offers {
        let name = format!("{provider}:{}", offer.id);
        let value = json!({ "type": "offer", "model": name, "context_tokens": offer.context_tokens,
            "trains": offer.trains });
        let text = if offer.trains { lang.about("model-offer-trains", "id", &name) } else { name };
        item(app, value, &text);
    }
    Exit::Done
}

/// Keeps the model for new tasks.
pub fn choose(app: &App, choice: &ModelChoice) -> Exit {
    let saved = app.save_model(choice).map_err(|error| app.lang.store_error(&error));
    finish(app, "model", saved.map(|()| app.lang.about("model-default", "model", &choice.to_string())))
}

pub fn set_key(app: &App, provider: &str) -> Exit {
    let lang = &app.lang;
    // From a pipe the key would come from a file or a command line that others can read.
    if !terminal::can_ask() {
        app.screen.lock().failure(&lang.t("key-needs-terminal"));
        return Exit::Usage;
    }
    let saved = save_key(&Vault::system(), provider, lang, || {
        let secret = terminal::read_secret(|| say(app, &lang.about("key-prompt", "provider", provider)));
        say(app, "");
        secret
    });
    finish(app, "key", saved)
}

pub fn forget(app: &App, provider: &str) -> Exit {
    finish(app, "key", forget_key(&Vault::system(), provider, &app.lang))
}

fn finish(app: &App, kind: &str, result: Result<String, String>) -> Exit {
    match result {
        Ok(text) => {
            item(app, json!({ "type": kind, "ok": true }), &text);
            Exit::Done
        }
        Err(message) => failed(app, &message),
    }
}

fn model_line(info: &ModelInfo, lang: &Lang) -> String {
    let (id, provider) = (safe(&info.id, false), safe(&info.provider, false));
    lang.with("local-model", &[("model", Arg::Text(&id)), ("provider", Arg::Text(&provider))])
}

fn grade_line(report: Option<exam::Report>, lang: &Lang) -> String {
    let Some(report) = report else { return lang.t("grade-none") };
    let grade = format!("{:?}", report.grade);
    lang.with(
        "grade",
        &[
            ("grade", Arg::Text(&grade)),
            ("passed", Arg::Number(u64::from(report.passed))),
            ("total", Arg::Number(u64::from(report.total))),
        ],
    )
}

pub async fn models(app: &App) -> Exit {
    let lang = &app.lang;
    let choice = app.model();
    match connect(app, &choice).await {
        Ok((model, info)) => {
            let value = json!({ "type": "model", "provider": info.provider, "id": info.id,
                "context_tokens": info.context_tokens });
            item(app, value, &model_line(&info, lang));
            if let Some(size) = info.context_tokens {
                let text = lang.with("context-size", &[("n", Arg::Number(size))]);
                item(app, json!({ "type": "context", "tokens": size }), &text);
            }
            let report = match app.home.as_deref() {
                Some(home) => exam::saved(model.as_ref(), home).await,
                None => None,
            };
            let value = json!({ "type": "exam", "grade": report.map(|report| report.grade) });
            item(app, value, &grade_line(report, lang));
        }
        // No model is a fact to report here, not a failure.
        Err(message) => item(app, json!({ "type": "model", "error": message }), &message),
    }
    let (saved, text) = key_status(&Vault::system(), lang);
    item(app, json!({ "type": "keys", "saved": saved }), &lang.with("doctor-keys", &[("text", Arg::Text(&text))]));
    let choice = choice.to_string();
    item(app, json!({ "type": "default", "model": choice }), &lang.about("model-default", "model", &choice));
    Exit::Done
}

pub async fn exam(app: &App) -> Exit {
    let lang = &app.lang;
    let Some(home) = app.home.as_deref() else { return failed(app, &lang.t("no-home")) };
    // The store creates the folder for this user only.
    if let Err(error) = Store::open(home) {
        return failed(app, &lang.store_error(&error));
    }
    let choice = app.model();
    let model = match connect(app, &choice).await {
        Ok((model, _)) => model,
        Err(message) => return failed(app, &message),
    };
    let mut progress = |done: u32| say(app, &lang.with("exam-progress", &[("n", Arg::Number(u64::from(done)))]));
    // A real model may think for minutes about one test.
    let stop = StopFlag::default();
    app.screen.lock().set_working(true);
    let ticker = Ticker::start(app.screen.clone(), stop.clone());
    let result = or_stopped(exam::run(model.as_ref(), home, &mut progress), &stop).await;
    drop(ticker);
    app.screen.lock().set_working(false);
    let Some(result) = result else {
        say(app, &lang.t("stopped"));
        return Exit::Interrupted;
    };
    match result {
        Ok(report) => {
            let value = json!({ "type": "exam", "grade": report.grade, "passed": report.passed,
                "total": report.total });
            item(app, value, &grade_line(Some(report), lang));
            Exit::Done
        }
        Err(error) => failed(app, &lang.model_error(&error)),
    }
}

/// What `doctor` found.
struct Health {
    /// The line about the model, or why there is none.
    model: Result<String, String>,
    sandbox: Result<(), Refusal>,
    key: (bool, String),
    /// `None` when there is no journal yet.
    journal: Option<Result<String, String>>,
}

/// The lines, and whether Stayput can work here.
fn report(health: &Health, lang: &Lang) -> (Vec<(serde_json::Value, String)>, Exit) {
    let wrap = |key: &str, text: &str| lang.with(key, &[("text", Arg::Text(text))]);
    // The line about a model that runs has its own label.
    let model = match &health.model {
        Ok(line) => line.clone(),
        Err(why) => wrap("doctor-model", why),
    };
    let mut keys = wrap("doctor-keys", &health.key.1);
    if health.model.is_ok() && !health.key.0 {
        // The model runs without a key, so this is nothing to repair.
        let end = if keys.ends_with('.') { "" } else { "." };
        keys = format!("{keys}{end} {}", lang.t("doctor-key-cloud"));
    }
    let sandbox = match &health.sandbox {
        Ok(()) => lang.t("doctor-sandbox-ok"),
        Err(refusal) => lang.with("doctor-sandbox-bad", &[("reason", Arg::Text(&lang.refusal(refusal)))]),
    };
    let journal = match &health.journal {
        None => lang.t("journal-none"),
        // The long check value is for `journal verify`; nobody needs to hear it here.
        Some(Ok(_)) => lang.t("journal-whole"),
        Some(Err(message)) => message.clone(),
    };
    let journal_ok = !matches!(health.journal, Some(Err(_)));
    let model_ok = health.model.is_ok() || health.key.0;
    let checks = [
        ("model", health.model.is_ok(), model),
        ("sandbox", health.sandbox.is_ok(), sandbox),
        ("keys", health.key.0, keys),
        ("journal", journal_ok, wrap("doctor-journal", &journal)),
    ];
    let lines = checks
        .into_iter()
        .map(|(check, ok, text)| (json!({ "type": "check", "check": check, "ok": ok, "text": text }), text))
        .collect();
    let exit = if model_ok && health.sandbox.is_ok() && journal_ok { Exit::Done } else { Exit::Error };
    (lines, exit)
}

/// Reads and reports. Creates and changes nothing.
pub async fn doctor(app: &App) -> Exit {
    let lang = &app.lang;
    let choice = app.model();
    let model = connect(app, &choice).await.map(|(_, info)| model_line(&info, lang));
    let journal =
        app.home.as_deref().filter(|home| home.exists()).map(|home| {
            Store::open(home).and_then(|store| store.verify(None)).map_err(|error| lang.store_error(&error))
        });
    let (saved, text) = key_status(&Vault::system(), lang);
    let key = (!saved.is_empty(), text);
    let health = Health { model, sandbox: stayput_sandbox::system().probe(), key, journal };
    let (lines, exit) = report(&health, lang);
    lines.into_iter().for_each(|(value, text)| item(app, value, &text));
    exit
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use stayput_contracts::Grade;
    use stayput_core::TaskState;

    use super::*;

    const KEY: &str = "sk-invented-0123456789";

    #[derive(Default)]
    struct FakeKeys {
        saved: RefCell<Vec<(String, String)>>,
        broken: bool,
    }

    impl Keys for FakeKeys {
        fn save(&self, provider: &str, key: &str) -> Result<(), VaultError> {
            if self.broken {
                return Err(VaultError::Unavailable("locked".into()));
            }
            self.saved.borrow_mut().push((provider.into(), key.into()));
            Ok(())
        }
        fn has(&self, provider: &str) -> Result<bool, VaultError> {
            Ok(self.saved.borrow().iter().any(|(name, _)| name == provider))
        }
        fn remove(&self, _provider: &str) -> Result<(), VaultError> {
            self.saved.borrow_mut().clear();
            Ok(())
        }
    }

    #[test]
    fn a_key_is_saved_and_never_said() {
        let (keys, lang) = (FakeKeys::default(), Lang::new());
        let said = save_key(&keys, "anthropic", &lang, || Some(format!(" {KEY} "))).unwrap();
        assert_eq!(said, "The key is saved.");
        assert_eq!(keys.saved.borrow()[0].1, KEY);
        assert_eq!(key_status(&keys, &lang), (vec!["anthropic"], "saved for anthropic".into()));
        forget_key(&keys, "anthropic", &lang).unwrap();
        assert!(keys.saved.borrow().is_empty());

        let broken = FakeKeys { broken: true, ..FakeKeys::default() };
        let error = save_key(&broken, "anthropic", &lang, || Some(KEY.into())).unwrap_err();
        assert!(error.contains("locked") && !error.contains(KEY), "{error}");
    }

    #[test]
    fn an_empty_key_and_an_unknown_provider_save_nothing() {
        let (keys, lang) = (FakeKeys::default(), Lang::new());
        assert!(save_key(&keys, "anthropic", &lang, || Some("  ".into())).is_err());
        assert!(save_key(&keys, "anthropic", &lang, || None).is_err());
        let error = save_key(&keys, KEY, &lang, || unreachable!("must not ask")).unwrap_err();
        assert!(!error.contains(KEY));
        assert!(keys.saved.borrow().is_empty());
    }

    #[test]
    fn doctor_says_why_commands_are_refused() {
        let lang = Lang::new();
        let mut health = Health {
            model: Ok("m".into()),
            sandbox: Err(Refusal::MissingHelper("bwrap\u{1b}".into())),
            key: (false, "x".into()),
            journal: None,
        };
        let (lines, exit) = report(&health, &lang);
        let text: Vec<&str> = lines.iter().map(|(_, text)| text.as_str()).collect();
        assert_eq!(exit, Exit::Error);
        assert!(text[1].contains("bwrap\\u{1b}") && text[1].contains("refuse"), "{text:?}");
        assert_eq!(text[3], "Journal: none yet");

        health.sandbox = Ok(());
        assert_eq!(report(&health, &lang).1, Exit::Done);
        health.journal = Some(Err("bad".into()));
        assert_eq!(report(&health, &lang).1, Exit::Error);
    }

    #[test]
    fn doctor_labels_its_lines_and_a_local_model_needs_no_key() {
        let mut health = Health {
            model: Err("no model".into()),
            sandbox: Ok(()),
            key: (false, "the key store of the system cannot be used: it is locked".into()),
            journal: None,
        };
        let lines = |health: &Health| -> Vec<String> {
            report(health, &Lang::new()).0.into_iter().map(|(_, text)| text).collect()
        };
        assert_eq!(lines(&health)[0], "Model: no model");
        assert_eq!(lines(&health)[2], "Keys: the key store of the system cannot be used: it is locked");
        health.model = Ok("Model on this computer: m".into());
        assert_eq!(
            lines(&health)[2],
            "Keys: the key store of the system cannot be used: it is locked. Only needed for a cloud model."
        );
    }

    #[test]
    fn a_removed_file_and_its_copy_are_one_line() {
        let report = UndoReport {
            removed: vec!["made.txt".into()],
            moved_aside: vec!["made.txt".into(), "other".into()],
            kept_in: Some("/k".into()),
            ..UndoReport::default()
        };
        let lines = undo_lines(&report, &Lang::new());
        let said: Vec<&str> = lines.iter().map(|(_, text)| text.as_str()).filter(|text| !text.is_empty()).collect();
        assert_eq!(said, ["Removed: made.txt. A copy is kept in /k", "Moved aside: other. It is kept in /k"]);
        assert_eq!(lines.len(), 3, "a script still gets every fact");
    }

    #[test]
    fn lists_are_safe_lines() {
        let lang = Lang::new();
        let task = TaskSummary {
            id: "7".into(),
            text: format!("fix\nit\u{1b}[2J {}", "x".repeat(200)),
            started_unix_ms: 1_798_646_520_000,
            state: TaskState::AwaitingApproval,
        };
        let line = task_line(&task, &lang);
        assert!(
            line.starts_with("fix it\\u{1b}")
                && line.ends_with("...: waiting for approval. Started 2026-12-30 16:02 UTC. Task 7"),
            "{line}"
        );
        assert!(!line.contains('\n'));
        let report = UndoReport { restored: vec!["a\r".into()], removed: vec!["b".into()], ..UndoReport::default() };
        let lines: Vec<String> = undo_lines(&report, &lang).into_iter().map(|(_, text)| text).collect();
        assert_eq!(lines, ["Restored: a\\u{d}", "Removed: b"]);
        assert_eq!(utc(0), "1970-01-01 00:00");
        assert_eq!(utc(951_827_696_000), "2000-02-29 12:34");
        assert!(grade_line(Some(exam::Report { grade: Grade::A, passed: 23, total: 24 }), &lang).contains("23 of 24"));
    }

    #[test]
    fn doctor_says_each_thing_once_and_no_long_number() {
        let health = Health {
            model: Ok("Model on this computer: m".into()),
            sandbox: Ok(()),
            key: (true, "saved for anthropic".into()),
            journal: Some(Ok("f".repeat(64))),
        };
        let text: Vec<String> = report(&health, &Lang::new()).0.into_iter().map(|(_, text)| text).collect();
        assert_eq!(text[0], "Model on this computer: m");
        assert_eq!(text[2], "Keys: saved for anthropic");
        assert_eq!(text[3], "The journal is whole.");
    }
}
