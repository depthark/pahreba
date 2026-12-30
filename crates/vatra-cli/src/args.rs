//! The command line.

use std::str::FromStr;

use clap::{Parser, Subcommand};

use crate::lang::Code;

/// An agent that works in the current folder and asks before anything leaves it.
#[derive(Debug, Parser)]
// No colour: help and errors are lines like everything else (decision 0010).
#[command(name = "vatra", version, color = clap::ColorChoice::Never)]
pub struct Args {
    /// What to do, for example: vatra "summarize notes.md". Use - to read it from standard input.
    pub task: Option<String>,
    #[command(subcommand)]
    pub command: Option<Command>,
    #[command(flatten)]
    pub options: Options,
}

#[derive(Debug, clap::Args)]
pub struct Options {
    /// local, anthropic or anthropic:<id>
    #[arg(long, global = true)]
    pub model: Option<ModelChoice>,
    /// Port of a model engine on this computer. Without it, Vatra looks for one.
    #[arg(long, global = true)]
    pub port: Option<u16>,
    /// One JSON object per line on standard output.
    #[arg(long, global = true)]
    pub json: bool,
    /// Only approvals, errors and the result.
    #[arg(short, long, global = true)]
    pub quiet: bool,
    /// Also finished steps and the folder.
    #[arg(short, long, global = true, conflicts_with = "quiet")]
    pub verbose: bool,
    /// No bell. Vatra never uses colour or redraws.
    #[arg(long, global = true)]
    pub plain: bool,
    #[arg(long, global = true, value_enum)]
    pub lang: Option<Code>,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Decide about a task that waits for approval.
    Approve { id: Option<String> },
    /// Take back the newest change.
    Undo {
        /// Also files that changed since. They are saved first.
        #[arg(long)]
        force: bool,
    },
    /// List tasks.
    Tasks,
    /// Stop all running tasks.
    Stop,
    /// List models, run the exam, save or remove a key.
    Models {
        /// Test the model and give it a grade.
        #[arg(long, conflicts_with_all = ["key", "forget"])]
        exam: bool,
        /// Save the key of a provider (anthropic). It is asked for and not shown.
        #[arg(long, value_name = "PROVIDER", conflicts_with = "forget")]
        key: Option<String>,
        /// Remove the saved key of a provider.
        #[arg(long, value_name = "PROVIDER")]
        forget: Option<String>,
    },
    /// Check the model, the sandbox, the key store and the journal. Changes nothing.
    Doctor,
    /// Check the record of what happened.
    Journal {
        #[command(subcommand)]
        command: JournalCommand,
    },
}

#[derive(Debug, Subcommand)]
pub enum JournalCommand {
    /// Check the chain of records.
    Verify {
        /// A head printed earlier; finds a cut end.
        #[arg(long)]
        head: Option<String>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModelChoice {
    Local,
    Anthropic(Option<String>),
}

impl FromStr for ModelChoice {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text.split_once(':') {
            None if text == "local" => Ok(Self::Local),
            None if text == "anthropic" => Ok(Self::Anthropic(None)),
            Some(("anthropic", id)) if !id.is_empty() => Ok(Self::Anthropic(Some(id.to_owned()))),
            _ => Err("use local, anthropic or anthropic:<id>".to_owned()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(line: &str) -> Args {
        Args::try_parse_from(line.split(' ')).unwrap()
    }

    #[test]
    fn tasks_commands_and_options() {
        assert_eq!(parse("vatra hello").task.as_deref(), Some("hello"));
        assert_eq!(parse("vatra -").task.as_deref(), Some("-"));
        assert!(matches!(parse("vatra --lang sk tasks").command, Some(Command::Tasks)));
        assert!(matches!(parse("vatra undo --force --json").command, Some(Command::Undo { force: true })));
        assert!(matches!(parse("vatra approve").command, Some(Command::Approve { id: None })));
        assert_eq!(parse("vatra --model anthropic:x hi").options.model, Some(ModelChoice::Anthropic(Some("x".into()))));
        for bad in ["vatra -q -v x", "vatra --model gpt x", "vatra models --exam --forget anthropic"] {
            assert!(Args::try_parse_from(bad.split(' ')).is_err(), "{bad}");
        }
    }
}
