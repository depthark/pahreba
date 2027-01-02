//! Help and command line errors in the user's language. `clap` reads the line; every word a person
//! sees comes from the `.ftl` files.

use clap::{
    ValueEnum,
    error::{ContextKind, ContextValue, ErrorKind},
};
use stayput_contracts::Exit;

use crate::{
    lang::{Arg, Code, Lang},
    safe::safe,
};

/// Every command with the lines that describe it and its own options.
const COMMANDS: [(&str, &[&str]); 23] = [
    ("start", &["help-start", "help-name", "help-worktree", "help-wait", "help-start-mcp"]),
    (
        "mcp",
        &[
            "help-mcp",
            "help-mcp-add",
            "help-mcp-host",
            "help-mcp-settings",
            "help-mcp-key",
            "help-mcp-save-key",
            "help-mcp-list",
            "help-mcp-remove",
        ],
    ),
    ("guest", &["help-guest", "help-guest-host", "help-no-sandbox", "help-name", "help-worktree"]),
    ("terminal", &["help-terminal", "help-name"]),
    ("sessions", &["help-sessions", "help-older"]),
    ("attach", &["help-attach", "help-all"]),
    ("say", &["help-say", "help-later", "help-wait"]),
    ("end", &["help-end", "help-remove"]),
    ("app", &["help-app", "help-no-browser", "help-close"]),
    ("pair", &["help-pair", "help-may", "help-host"]),
    ("devices", &["help-devices", "help-device-remove"]),
    ("approve", &["help-approve"]),
    ("undo", &["help-undo", "help-force"]),
    ("tasks", &["help-tasks"]),
    ("prompts", &["help-prompts"]),
    ("stop", &["help-stop"]),
    ("models", &["help-models", "help-exam", "help-key", "help-forget"]),
    ("doctor", &["help-doctor"]),
    ("journal", &["help-journal", "help-head"]),
    // History.
    ("search", &["help-search", "help-search-name"]),
    ("export", &["help-export"]),
    ("branch", &["help-branch", "help-back", "help-name"]),
    ("help", &["help-help"]),
];

const OPTIONS: [&str; 10] = [
    "help-model",
    "help-port",
    "help-json",
    "help-quiet",
    "help-verbose",
    "help-plain",
    "help-lang",
    "help-mcp-option",
    "help-help-option",
    "help-version",
];

/// `--lang` as typed, needed before and without a successful reading of the line.
pub fn requested_lang(args: &[String]) -> Option<Code> {
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let value = match arg.strip_prefix("--lang") {
            Some("") => args.next().map(String::as_str),
            Some(rest) => rest.strip_prefix('='),
            None => continue,
        };
        return value.and_then(|value| Code::from_str(value, false).ok());
    }
    None
}

/// The command a word is at most two letters away from, as it would be typed.
pub fn close_command(word: &str) -> Option<&'static str> {
    let word = word.to_lowercase();
    let near = COMMANDS.iter().map(|(name, _)| (distance(&word, name), *name)).min()?;
    (near.0 <= 2).then_some(if near.1 == "journal" { "journal verify" } else { near.1 })
}

/// Letters to add, remove or change to get from one word to the other.
fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.chars().enumerate() {
        let mut before = std::mem::replace(&mut row[0], i + 1);
        for (j, y) in b.iter().enumerate() {
            let changed = before + usize::from(x != *y);
            before = row[j + 1];
            row[j + 1] = changed.min(row[j] + 1).min(before + 1);
        }
    }
    row[b.len()]
}

/// The whole help, or the help of the command the line names.
fn help(lang: &Lang, args: &[String]) -> String {
    let named = args.iter().filter(|arg| *arg != "help").find_map(|arg| COMMANDS.iter().find(|(name, _)| name == arg));
    let mut keys = Vec::new();
    match named {
        Some((_, lines)) => keys.extend(lines.iter()),
        None => {
            keys.extend(["help-about", "help-use", "help-use-task", "help-use-prompt", "help-use-stdin"]);
            keys.push("help-commands");
            keys.extend(COMMANDS.iter().filter_map(|(_, lines)| lines.first()));
        }
    }
    keys.push("help-options");
    keys.extend(OPTIONS);
    keys.iter().map(|key| lang.t(key)).collect::<Vec<_>>().join("\n")
}

/// What to print for a line that `clap` did not turn into a command, and how to exit.
pub fn answer(lang: &Lang, error: &clap::Error, args: &[String]) -> (String, Exit) {
    let kind = error.kind();
    match kind {
        ErrorKind::DisplayHelp => return (help(lang, args), Exit::Done),
        ErrorKind::DisplayVersion => return (format!("stayput {}", env!("CARGO_PKG_VERSION")), Exit::Done),
        // `clap` would use 2, which means "waiting for approval" here.
        ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand | ErrorKind::MissingSubcommand => {
            return (help(lang, args), Exit::Usage);
        }
        _ => {}
    }
    if args.iter().any(|arg| arg.starts_with("--key")) {
        return (lang.t("usage-key"), Exit::Usage);
    }
    let context = |wanted| match error.get(wanted) {
        Some(ContextValue::String(text)) => text.clone(),
        Some(ContextValue::Strings(texts)) => texts.join(" "),
        _ => String::new(),
    };
    // "--model <MODEL>" is the option "--model".
    let name = |text: String| safe(text.split(" <").next().unwrap_or_default(), false);
    let arg = name(context(ContextKind::InvalidArg));
    let value = safe(&context(ContextKind::InvalidValue), false);
    let other = name(context(ContextKind::PriorArg));
    let key = match kind {
        ErrorKind::UnknownArgument | ErrorKind::InvalidSubcommand => "usage-unknown",
        ErrorKind::ArgumentConflict => "usage-conflict",
        ErrorKind::InvalidValue if arg == "--lang" && !value.is_empty() => "usage-bad-lang",
        ErrorKind::InvalidValue if value.is_empty() => "usage-missing-value",
        ErrorKind::ValueValidation if arg == "--model" => "usage-model",
        ErrorKind::InvalidValue | ErrorKind::ValueValidation => "usage-bad-value",
        _ => "usage-other",
    };
    let arg =
        if kind == ErrorKind::InvalidSubcommand { safe(&context(ContextKind::InvalidSubcommand), false) } else { arg };
    let text = lang.with(key, &[("arg", Arg::Text(&arg)), ("value", Arg::Text(&value)), ("other", Arg::Text(&other))]);
    let mut lines = vec![lang.with("error", &[("text", Arg::Text(&text))])];
    if kind == ErrorKind::UnknownArgument
        && let Some(task) = unquoted_task(&context(ContextKind::InvalidArg), args)
    {
        lines.push(lang.with("usage-quotes", &[("task", Arg::Text(&task))]));
    }
    lines.push(lang.t("usage-more"));
    (lines.join("\n"), Exit::Usage)
}

/// The words of a task whose quotes were forgotten, when they can be shown inside quotes as typed.
fn unquoted_task(unknown: &str, args: &[String]) -> Option<String> {
    let at = args.iter().position(|arg| arg == unknown).filter(|_| !unknown.starts_with('-'))?;
    let first = at.checked_sub(1)?;
    let word = |arg: &String| !arg.starts_with('-') && !arg.contains(|c: char| c.is_control() || "\"$`\\!".contains(c));
    let is_command = COMMANDS.iter().any(|(name, _)| args.get(first).is_some_and(|arg| arg == name));
    if is_command || !args.get(first).is_some_and(word) {
        return None;
    }
    let words: Vec<&str> = args[first..].iter().take_while(|arg| word(arg)).map(String::as_str).collect();
    (words.len() > 1).then(|| safe(&words.join(" "), false))
}

#[cfg(test)]
mod tests {
    use clap::CommandFactory;

    use super::*;
    use crate::args::Args;

    /// A new command or option cannot be forgotten in the help.
    #[test]
    fn the_help_names_every_command_and_option() {
        for code in Code::ALL {
            let lang = Lang::new(code);
            let mut command = Args::command();
            command.build();
            let all = help(&lang, &[]);
            for sub in command.get_subcommands().filter(|command| !command.is_hide_set()) {
                let name = sub.get_name();
                assert!(all.contains(&format!("stayput {name}")), "{code:?} {name}");
                let own = help(&lang, &[name.to_owned()]);
                for arg in sub.get_arguments().filter(|arg| !arg.is_global_set()) {
                    if let Some(long) = arg.get_long().filter(|long| *long != "help") {
                        assert!(own.contains(&format!("--{long}")), "{code:?} {name} {long}");
                    }
                }
            }
            for long in command.get_arguments().filter_map(clap::Arg::get_long) {
                assert!(all.contains(&format!("--{long}")), "{code:?} {long}");
            }
            assert!(all.lines().all(|line| line.chars().count() <= 80), "{all}");
        }
    }

    #[test]
    fn close_words_and_far_words() {
        for (word, command) in [("undoo", "undo"), ("Tasks", "tasks"), ("jurnal", "journal verify"), ("halp", "help")] {
            assert_eq!(close_command(word), Some(command), "{word}");
        }
        for word in ["hi", "summarize", "x", "refactor"] {
            assert_eq!(close_command(word), None, "{word}");
        }
    }
}
