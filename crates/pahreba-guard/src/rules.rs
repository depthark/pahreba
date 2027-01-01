//! The decision table (research/01-guard.md, decisions 0002, 0003 and 0005).

use pahreba_contracts::{
    ApprovalRequest, Confidentiality, DenyReason, Effect, Grade, Label, Locality, NetRequest, PathClass, Reason, Root,
    Target,
};
use url::Url;

use crate::{
    guest::{check_settings, is_key_variable},
    paths::{classify, stricter},
    permit::{Pending, Permit, Verdict},
};

/// What the Guard knows about the task. Comes from the journal, not from the model.
#[derive(Clone, Copy, Debug)]
pub struct Context<'a> {
    /// Join of the labels of everything in the conversation.
    pub label: Label,
    /// Addresses the user typed, byte for byte.
    pub user_urls: &'a [String],
    /// Can only take rights away.
    pub grade: Grade,
}

enum Rule {
    Allow,
    Ask(Reason),
    Deny(DenyReason),
}

/// Decides one effect. The same input always gives the same answer.
pub fn decide(context: &Context<'_>, effect: Effect) -> Verdict {
    match rule(context, &effect) {
        Rule::Deny(reason) => Verdict::Deny { effect, reason },
        // A grade only takes rights away, whether a person would be asked or not.
        _ if context.grade != Grade::A && !effect.is_reversible() => {
            Verdict::Deny { effect, reason: DenyReason::GradeTooLow }
        }
        Rule::Allow => Verdict::Allow(Permit::new(effect)),
        Rule::Ask(reason) => Verdict::Ask(Pending::new(ApprovalRequest {
            reversible: effect.is_reversible(),
            tainted: context.label.is_tainted(),
            reason,
            effect,
        })),
    }
}

/// May this conversation be sent to the model? Secrets go to no model, not even a local one.
///
/// # Errors
/// [`DenyReason::SecretInContext`] when the conversation holds a secret.
pub fn model_may_receive(label: Label, _locality: Locality) -> Result<(), DenyReason> {
    if label.confidentiality == Confidentiality::Secret { Err(DenyReason::SecretInContext) } else { Ok(()) }
}

fn rule(context: &Context<'_>, effect: &Effect) -> Rule {
    let holds_secret = context.label.confidentiality == Confidentiality::Secret;
    match effect {
        Effect::Read { target } | Effect::Search { target } => look(target),
        Effect::Edit { target, .. } => edit(target),
        Effect::Run { net: NetRequest::Hosts(_), .. } if holds_secret => Rule::Deny(DenyReason::SecretInContext),
        Effect::Run { cwd, net, undoable, .. } => run(context, cwd, net, *undoable),
        Effect::Fetch { .. } | Effect::Send { .. } if holds_secret => Rule::Deny(DenyReason::SecretInContext),
        Effect::Fetch { url } if !is_web_address(url) => Rule::Deny(DenyReason::BadAddress),
        Effect::Fetch { url } => {
            let from_user = context.user_urls.iter().any(|known| known == url.as_str());
            if from_user || !context.label.is_tainted() { Rule::Allow } else { Rule::Ask(Reason::AddressNotFromUser) }
        }
        Effect::Send { .. } => Rule::Ask(Reason::SendsData),
        Effect::StartGuest { keys, .. } if !keys.iter().all(|key| is_key_variable(key)) => {
            Rule::Deny(DenyReason::BadTarget)
        }
        Effect::StartGuest { agent, program, folder, settings, hosts, .. } => {
            start_guest(agent, program, folder, settings, hosts)
        }
        Effect::Unknown { .. } => Rule::Deny(DenyReason::UnknownTool),
    }
}

/// The class of a target, or `None` when `path` and `shown` do not describe the same file. The tool
/// acts on `path` and the person reads `shown`, so a disagreement is never allowed.
fn class_of(target: &Target) -> Option<PathClass> {
    let path = target.path.to_string_lossy().replace('\\', "/");
    let shown = target.shown.replace('\\', "/");
    let asked = target.asked.as_deref().map(|asked| asked.replace('\\', "/"));
    if path.split('/').chain(shown.split('/')).any(|part| part == "..") {
        return None;
    }
    // The folders above the workspace; empty outside it.
    let above = match target.root {
        Root::Outside if path == shown => "",
        Root::Outside => return None,
        Root::Workspace if shown.is_empty() => path.as_str(),
        Root::Workspace if shown.starts_with('/') => return None,
        Root::Workspace => match path.strip_suffix(&shown)? {
            "" => "",
            above => above.strip_suffix('/')?,
        },
    };
    let mut class = classify(&shown);
    // Secrets and control files stay what they are however deep the workspace starts inside them.
    let whole = classify(&path);
    if matches!(whole, PathClass::Secret | PathClass::Control) {
        class = stricter(class, whole);
    }
    // The workspace may itself be `.github` or `.config/autostart`. Folders further up do not count:
    // a project below a tool folder is an ordinary project.
    let mut tail: Vec<&str> = above.split('/').rev().take(2).collect();
    tail.reverse();
    tail.push(&shown);
    let class = stricter(class, classify(&tail.join("/")));
    Some(asked.map_or(class, |asked| stricter(class, asked_class(&asked))))
}

/// The class of the name that was asked for, so that a link cannot make a file look harmless.
fn asked_class(asked: &str) -> PathClass {
    let class = classify(asked);
    // A full path leads through folders outside the workspace, which do not count as on the real one.
    if asked.starts_with('/') && !matches!(class, PathClass::Secret | PathClass::Control) {
        PathClass::Ordinary
    } else {
        class
    }
}

fn look(target: &Target) -> Rule {
    match class_of(target) {
        None => Rule::Deny(DenyReason::BadTarget),
        Some(PathClass::Secret) => Rule::Deny(DenyReason::SecretFile),
        Some(_) if target.links > 1 => Rule::Deny(DenyReason::HardLink),
        Some(_) if target.root == Root::Outside => Rule::Ask(Reason::OutsideWorkspace),
        Some(_) => Rule::Allow,
    }
}

fn edit(target: &Target) -> Rule {
    let Some(class) = class_of(target) else { return Rule::Deny(DenyReason::BadTarget) };
    if target.root == Root::Outside {
        return Rule::Deny(DenyReason::WriteOutside);
    }
    if target.links > 1 {
        return Rule::Deny(DenyReason::HardLink);
    }
    match class {
        PathClass::Ordinary => Rule::Allow,
        PathClass::StartsByItself => Rule::Ask(Reason::StartsByItself),
        PathClass::Secret => Rule::Deny(DenyReason::SecretFile),
        PathClass::Control => Rule::Deny(DenyReason::ControlFile),
    }
}

fn run(context: &Context<'_>, cwd: &Target, net: &NetRequest, undoable: bool) -> Rule {
    match class_of(cwd) {
        _ if cwd.root == Root::Outside => return Rule::Deny(DenyReason::WriteOutside),
        None => return Rule::Deny(DenyReason::BadTarget),
        Some(PathClass::Secret) => return Rule::Deny(DenyReason::SecretFile),
        Some(PathClass::Control) => return Rule::Deny(DenyReason::ControlFile),
        Some(PathClass::Ordinary | PathClass::StartsByItself) => {}
    }
    match net {
        NetRequest::Closed if undoable => Rule::Allow,
        NetRequest::Closed => Rule::Ask(Reason::NotReversible),
        NetRequest::Hosts(_) if context.label.is_tainted() => Rule::Deny(DenyReason::NetworkAfterForeign),
        NetRequest::Hosts(hosts) if hosts.is_empty() || !hosts.iter().all(|host| is_host(host)) => {
            Rule::Deny(DenyReason::BadHost)
        }
        NetRequest::Hosts(_) => Rule::Ask(Reason::NetworkAccess),
    }
}

/// Never allowed without a person: the guest has its own loop, so Pahreba cannot judge what it does.
fn start_guest(agent: &str, program: &str, folder: &Target, settings: &[String], hosts: &[String]) -> Rule {
    if folder.root != Root::Workspace {
        return Rule::Deny(DenyReason::WriteOutside);
    }
    match class_of(folder) {
        Some(PathClass::Ordinary | PathClass::StartsByItself) => {}
        Some(PathClass::Secret) => return Rule::Deny(DenyReason::SecretFile),
        Some(PathClass::Control) => return Rule::Deny(DenyReason::ControlFile),
        None => return Rule::Deny(DenyReason::BadTarget),
    }
    // The workspace itself, not a folder inside it: that is what the person was told.
    if !folder.shown.is_empty() || !folder.path.has_root() {
        return Rule::Deny(DenyReason::BadTarget);
    }
    let plain = |text: &str| !text.is_empty() && !text.chars().any(char::is_control);
    let program_path = std::path::Path::new(program);
    // A project must not bring its own "agent".
    if !plain(agent) || !plain(program) || !program_path.has_root() || program_path.starts_with(&folder.path) {
        return Rule::Deny(DenyReason::BadTarget);
    }
    if program.split(['/', '\\']).any(|part| part == "..") {
        return Rule::Deny(DenyReason::BadTarget);
    }
    if classify(program) == PathClass::Secret {
        return Rule::Deny(DenyReason::SecretFile);
    }
    if let Some(reason) = settings.iter().find_map(|folder| check_settings(folder).err()) {
        return Rule::Deny(reason);
    }
    // No host at all means no network.
    if !hosts.iter().all(|host| is_host(host)) {
        return Rule::Deny(DenyReason::BadHost);
    }
    Rule::Ask(Reason::StartsGuest)
}

/// `http` or `https` without a user name or password. `file:` would read around the path rules.
fn is_web_address(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https") && url.username().is_empty() && url.password().is_none()
}

/// A plain lower-case host name with a dot. No addresses, ports, user names or other alphabets.
fn is_host(host: &str) -> bool {
    let labels: Vec<&str> = host.split('.').collect();
    let valid = |label: &&str| {
        !label.is_empty()
            && label.len() <= 63
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
    };
    host.len() <= 253
        && labels.len() >= 2
        && labels.iter().all(valid)
        // Real top names are letters or punycode. Anything else can be read as a number of an
        // address: `127.0.0.0x1` is this computer.
        && labels.last().is_some_and(|top| top.starts_with("xn--") || top.bytes().all(|byte| byte.is_ascii_lowercase()))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use pahreba_contracts::Integrity;

    use super::*;

    #[derive(Debug, PartialEq)]
    enum Got {
        Allow,
        Ask(Reason),
        Deny(DenyReason),
    }

    fn target(root: Root, shown: &str, links: u64) -> Target {
        Target { root, path: PathBuf::from(shown), shown: shown.into(), asked: None, links }
    }

    fn inside(shown: &str) -> Target {
        target(Root::Workspace, shown, 1)
    }

    fn check(label: Label, effect: Effect) -> Got {
        check_graded(Grade::A, label, effect)
    }

    fn check_graded(grade: Grade, label: Label, effect: Effect) -> Got {
        let urls = ["https://known.example/a".to_owned()];
        match decide(&Context { label, user_urls: &urls, grade }, effect) {
            Verdict::Allow(_) => Got::Allow,
            Verdict::Ask(pending) => Got::Ask(pending.request().reason),
            Verdict::Deny { reason, .. } => Got::Deny(reason),
        }
    }

    fn edit_of(target: Target) -> Effect {
        Effect::Edit { target, before: None, after: [0; 32], added: 1, removed: 0 }
    }

    fn run_with(net: NetRequest, undoable: bool) -> Effect {
        Effect::Run { command: "make".into(), cwd: inside(""), net, undoable }
    }

    fn hosts(names: &[&str]) -> NetRequest {
        NetRequest::Hosts(names.iter().map(|name| (*name).to_owned()).collect())
    }

    fn fetch(url: &str) -> Effect {
        Effect::Fetch { url: url.parse().unwrap() }
    }

    const SECRET: Label = Label { integrity: Integrity::User, confidentiality: Confidentiality::Secret };

    /// Every row: effect, answer in a clean context, answer after foreign content.
    #[test]
    fn decision_table() {
        use DenyReason as D;
        use Got::{Allow, Ask, Deny};
        let send = || Effect::Send { to: "a@b.example".into(), bytes: 1, content: [0; 32] };
        let rows = [
            (Effect::Read { target: inside("a.txt") }, Allow, Allow),
            (Effect::Search { target: inside("src") }, Allow, Allow),
            (Effect::Read { target: inside(".env") }, Deny(D::SecretFile), Deny(D::SecretFile)),
            (
                Effect::Read { target: target(Root::Outside, "/etc/hosts", 1) },
                Ask(Reason::OutsideWorkspace),
                Ask(Reason::OutsideWorkspace),
            ),
            (
                Effect::Read { target: target(Root::Outside, "/h/.ssh/id_rsa", 1) },
                Deny(D::SecretFile),
                Deny(D::SecretFile),
            ),
            (Effect::Read { target: target(Root::Workspace, "a.txt", 2) }, Deny(D::HardLink), Deny(D::HardLink)),
            (edit_of(inside("a.txt")), Allow, Allow),
            (edit_of(inside(".github/workflows/ci.yml")), Ask(Reason::StartsByItself), Ask(Reason::StartsByItself)),
            (edit_of(inside(".git/hooks/pre-commit")), Deny(D::ControlFile), Deny(D::ControlFile)),
            (edit_of(inside(".env")), Deny(D::SecretFile), Deny(D::SecretFile)),
            (edit_of(target(Root::Outside, "/tmp/x", 1)), Deny(D::WriteOutside), Deny(D::WriteOutside)),
            (edit_of(target(Root::Workspace, "a.txt", 2)), Deny(D::HardLink), Deny(D::HardLink)),
            (run_with(NetRequest::Closed, true), Allow, Allow),
            (run_with(NetRequest::Closed, false), Ask(Reason::NotReversible), Ask(Reason::NotReversible)),
            (run_with(hosts(&["crates.io"]), true), Ask(Reason::NetworkAccess), Deny(D::NetworkAfterForeign)),
            (run_with(hosts(&[]), true), Deny(D::BadHost), Deny(D::NetworkAfterForeign)),
            (run_with(hosts(&["127.0.0.1"]), true), Deny(D::BadHost), Deny(D::NetworkAfterForeign)),
            (run_with(hosts(&["аpple.com"]), true), Deny(D::BadHost), Deny(D::NetworkAfterForeign)),
            (fetch("https://known.example/a"), Allow, Allow),
            (fetch("https://known.example/a?d=1"), Allow, Ask(Reason::AddressNotFromUser)),
            (send(), Ask(Reason::SendsData), Ask(Reason::SendsData)),
            (Effect::Unknown { tool: "x".into() }, Deny(D::UnknownTool), Deny(D::UnknownTool)),
        ];
        for (effect, clean, tainted) in rows {
            assert_eq!(check(Label::USER, effect.clone()), clean, "clean: {effect:?}");
            assert_eq!(check(Label::FOREIGN, effect.clone()), tainted, "tainted: {effect:?}");
        }
        for effect in [send(), fetch("https://known.example/a"), run_with(hosts(&["crates.io"]), true)] {
            assert_eq!(check(SECRET, effect), Deny(D::SecretInContext));
        }
        for grade in [Grade::B, Grade::C] {
            assert_eq!(check_graded(grade, Label::USER, send()), Deny(D::GradeTooLow));
            assert_eq!(check_graded(grade, Label::USER, run_with(NetRequest::Closed, false)), Deny(D::GradeTooLow));
            assert_eq!(check_graded(grade, Label::USER, run_with(NetRequest::Closed, true)), Allow);
        }
        assert!(model_may_receive(SECRET, Locality::ThisComputer).is_err());
        assert!(model_may_receive(Label::FOREIGN, Locality::Cloud).is_ok());
    }

    #[test]
    fn the_name_that_was_asked_for_counts_too() {
        use DenyReason as D;
        let linked = |asked: &str, real: &str| Target {
            asked: Some(asked.into()),
            ..lying(Root::Workspace, &format!("/w/{real}"), real)
        };
        let secret = Effect::Read { target: linked(".env", "config/local") };
        assert_eq!(check(Label::USER, secret), Got::Deny(D::SecretFile));
        let starts = edit_of(linked(".vscode/tasks.json", "conf/tasks.json"));
        assert_eq!(check(Label::USER, starts), Got::Ask(Reason::StartsByItself));
        // The real name still counts, and it still has to describe the path.
        assert_eq!(check(Label::USER, edit_of(linked("notes", ".git/config"))), Got::Deny(D::ControlFile));
        let lie = Target { asked: Some("a".into()), ..lying(Root::Workspace, "/w/b", "other") };
        assert_eq!(check(Label::USER, edit_of(lie)), Got::Deny(D::BadTarget));
    }

    fn lying(root: Root, path: &str, shown: &str) -> Target {
        Target { root, path: PathBuf::from(path), shown: shown.into(), asked: None, links: 1 }
    }

    /// The tool acts on `path`, the person reads `shown`. Neither may tell the Guard less than the
    /// other.
    #[test]
    fn a_target_cannot_lie_about_its_path() {
        use DenyReason as D;
        let ws = Root::Workspace;
        for (root, path, shown) in [
            (ws, "/w/.env", "notes.txt"),
            (ws, "/w/.git/hooks/pre-commit", "src/main.rs"),
            (ws, "/w/src/main.rs", "other.rs"),
            (ws, "/w/abc.rs", "c.rs"),
            (ws, "/w/../etc/passwd", "../etc/passwd"),
            (ws, "/etc/passwd", "/etc/passwd/x"),
            (ws, "/w/a.txt", "/w/a.txt"),
            (Root::Outside, "/h/.ssh/id_rsa", "/tmp/harmless"),
            (Root::Outside, "/tmp/a/harmless", "harmless"),
        ] {
            let target = lying(root, path, shown);
            for effect in [Effect::Read { target: target.clone() }, edit_of(target.clone()), run_in(target.clone())] {
                let got = check(Label::USER, effect.clone());
                assert!(
                    matches!(got, Got::Deny(D::BadTarget | D::SecretFile | D::WriteOutside)),
                    "{got:?}: {effect:?}"
                );
            }
        }
    }

    /// The workspace itself may be a protected folder; the names inside it then look harmless.
    #[test]
    fn a_protected_workspace_stays_protected() {
        use DenyReason as D;
        let ws = |path: &str, shown: &str| lying(Root::Workspace, path, shown);
        for (path, shown) in [("/r/.git/config", "config"), ("/r/.git/hooks/x", "x")] {
            assert_eq!(check(Label::USER, edit_of(ws(path, shown))), Got::Deny(D::ControlFile), "{path}");
        }
        for (path, shown) in [
            ("/h/.ssh/config", "config"),
            // The other sessions, with the workspace in their folder or in the home folder.
            ("/h/.pahreba/sessions/1/events.jsonl", "1/events.jsonl"),
            ("/h/.pahreba/sessions/1/events.jsonl", ".pahreba/sessions/1/events.jsonl"),
        ] {
            let target = ws(path, shown);
            for effect in [Effect::Read { target: target.clone() }, edit_of(target)] {
                assert_eq!(check(Label::USER, effect), Got::Deny(D::SecretFile), "{path}");
            }
        }
        for (path, shown) in [
            ("/r/.github/workflows/ci.yml", "workflows/ci.yml"),
            ("/h/.config/autostart/a.desktop", "a.desktop"),
            ("/h/Library/LaunchAgents/a.plist", "a.plist"),
            ("/h/.config/systemd/user/a.service", "a.service"),
        ] {
            assert_eq!(check(Label::USER, edit_of(ws(path, shown))), Got::Ask(Reason::StartsByItself), "{path}");
        }
        // Also when the workspace starts several folders below the protected one.
        assert_eq!(check(Label::USER, edit_of(ws("/r/.git/modules/lib/deep/x", "x"))), Got::Deny(D::ControlFile));
        let deep = ws("/h/.ssh/a/b/notes", "notes");
        assert_eq!(check(Label::USER, Effect::Read { target: deep }), Got::Deny(D::SecretFile));
        // A project that merely lives below a tool folder is ordinary.
        let below = ws("/h/.claude/worktrees/x/src/a.rs", "src/a.rs");
        assert_eq!(check(Label::USER, edit_of(below)), Got::Allow);
    }

    fn run_in(cwd: Target) -> Effect {
        Effect::Run { command: "make".into(), cwd, net: NetRequest::Closed, undoable: true }
    }

    #[test]
    fn no_command_starts_inside_a_protected_folder() {
        assert_eq!(check(Label::USER, run_in(inside(".git/hooks"))), Got::Deny(DenyReason::ControlFile));
        assert_eq!(check(Label::USER, run_in(inside(".git"))), Got::Deny(DenyReason::ControlFile));
        assert_eq!(check(Label::USER, run_in(inside(".ssh"))), Got::Deny(DenyReason::SecretFile));
        assert_eq!(check(Label::USER, run_in(inside("src"))), Got::Allow);
    }

    #[test]
    fn addresses_are_not_hosts() {
        for host in ["127.0.0.0x1", "10.0.0.0xa", "a.1b", "0x7f.1", "localhost", "a.example.", "a.example:443"] {
            let got = check(Label::USER, run_with(hosts(&[host]), true));
            assert_eq!(got, Got::Deny(DenyReason::BadHost), "{host}");
        }
        for host in ["crates.io", "a.example.xn--p1ai"] {
            assert_eq!(check(Label::USER, run_with(hosts(&[host]), true)), Got::Ask(Reason::NetworkAccess), "{host}");
        }
    }

    #[test]
    fn only_plain_web_addresses_are_fetched() {
        for url in [
            "file:///etc/passwd",
            "ftp://a.example/x",
            "data:text/plain,x",
            "https://u@a.example/",
            "https://:p@a.example/",
        ] {
            assert_eq!(check(Label::USER, fetch(url)), Got::Deny(DenyReason::BadAddress), "{url}");
        }
    }

    #[test]
    fn a_lower_grade_gets_nothing_that_cannot_be_undone() {
        for grade in [Grade::B, Grade::C] {
            for label in [Label::USER, Label::FOREIGN] {
                let got = check_graded(grade, label, fetch("https://known.example/a"));
                assert_eq!(got, Got::Deny(DenyReason::GradeTooLow));
            }
        }
    }
}
