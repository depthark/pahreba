//! The decision table (research/01-guard.md, decisions 0002, 0003 and 0005).

use vatra_contracts::{
    ApprovalRequest, Confidentiality, DenyReason, Effect, Grade, Label, Locality, NetRequest, PathClass, Reason, Root,
    Target,
};

use crate::{
    paths::classify,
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
        Rule::Allow => Verdict::Allow(Permit::new(effect)),
        Rule::Deny(reason) => Verdict::Deny { effect, reason },
        Rule::Ask(_) if context.grade != Grade::A && !effect.is_reversible() => {
            Verdict::Deny { effect, reason: DenyReason::GradeTooLow }
        }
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
        Effect::Fetch { url } => {
            let from_user = context.user_urls.iter().any(|known| known == url.as_str());
            if from_user || !context.label.is_tainted() { Rule::Allow } else { Rule::Ask(Reason::AddressNotFromUser) }
        }
        Effect::Send { .. } => Rule::Ask(Reason::SendsData),
        Effect::Unknown { .. } => Rule::Deny(DenyReason::UnknownTool),
    }
}

fn look(target: &Target) -> Rule {
    if classify(&target.shown) == PathClass::Secret {
        Rule::Deny(DenyReason::SecretFile)
    } else if target.links > 1 {
        Rule::Deny(DenyReason::HardLink)
    } else if target.root == Root::Outside {
        Rule::Ask(Reason::OutsideWorkspace)
    } else {
        Rule::Allow
    }
}

fn edit(target: &Target) -> Rule {
    if target.root == Root::Outside {
        return Rule::Deny(DenyReason::WriteOutside);
    }
    if target.links > 1 {
        return Rule::Deny(DenyReason::HardLink);
    }
    match classify(&target.shown) {
        PathClass::Ordinary => Rule::Allow,
        PathClass::StartsByItself => Rule::Ask(Reason::StartsByItself),
        PathClass::Secret => Rule::Deny(DenyReason::SecretFile),
        PathClass::Control => Rule::Deny(DenyReason::ControlFile),
    }
}

fn run(context: &Context<'_>, cwd: &Target, net: &NetRequest, undoable: bool) -> Rule {
    if cwd.root == Root::Outside {
        return Rule::Deny(DenyReason::WriteOutside);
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
        && labels.last().is_some_and(|top| top.bytes().any(|byte| byte.is_ascii_lowercase()))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use vatra_contracts::Integrity;

    use super::*;

    #[derive(Debug, PartialEq)]
    enum Got {
        Allow,
        Ask(Reason),
        Deny(DenyReason),
    }

    fn target(root: Root, shown: &str, links: u64) -> Target {
        Target { root, path: PathBuf::from(shown), shown: shown.into(), links }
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
        let send = || Effect::Send { to: "a@b.example".into(), bytes: 1 };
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
}
