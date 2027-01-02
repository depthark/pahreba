//! The command line.

use std::str::FromStr;

use clap::{Parser, Subcommand};
use stayput_models::Provider;

/// An agent that works in the current folder and asks before anything leaves it.
#[derive(Debug, Parser)]
// No colour: help and errors are lines like everything else (decision 0010).
#[command(name = "stayput", version, color = clap::ColorChoice::Never)]
pub struct Args {
    /// What to do, for example: stayput "summarize notes.md". Use - to read it from standard input.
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
    /// Port of a model engine on this computer. Without it, Stayput looks for one.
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
    /// No bell. Stayput never uses colour or redraws.
    #[arg(long, global = true)]
    pub plain: bool,
    /// An MCP server that was added with `stayput mcp add`, for this task.
    #[arg(long = "mcp", value_name = "NAME")]
    pub mcp: Vec<String>,
}

/// What a paired device may do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum PhoneRight {
    Read,
    Work,
    Approve,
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
    /// Start a task in the background.
    Start {
        task: String,
        #[arg(long)]
        name: Option<String>,
        /// On its own Git branch in its own folder.
        #[arg(long)]
        worktree: bool,
        /// Wait until the work is done and print the answer.
        #[arg(long)]
        wait: bool,
        /// An MCP server for this task.
        #[arg(long = "mcp", value_name = "NAME")]
        mcp: Vec<String>,
    },
    /// MCP servers that tasks can use.
    Mcp {
        #[command(subcommand)]
        command: McpCommand,
    },
    /// Another agent, held by the sandbox.
    Guest {
        /// pi, claude, codex, opencode or gemini.
        agent: String,
        task: Option<String>,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        worktree: bool,
        /// A host the agent may reach, remembered for this agent.
        #[arg(long = "host")]
        hosts: Vec<String>,
        /// The agent can do everything you can.
        #[arg(long)]
        no_sandbox: bool,
    },
    /// A shell that goes on when its window is closed.
    Terminal {
        #[arg(long)]
        name: Option<String>,
    },
    /// Open the app in the browser.
    App {
        /// Only print the address.
        #[arg(long)]
        no_browser: bool,
        /// End the app in the background. Sessions go on.
        #[arg(long, conflicts_with = "no_browser")]
        close: bool,
    },
    /// Connect a phone or another computer.
    Pair {
        name: String,
        #[arg(long, value_enum, default_value_t = PhoneRight::Work)]
        may: PhoneRight,
        /// Name under which your own HTTPS proxy reaches this computer.
        #[arg(long)]
        host: Option<String>,
    },
    /// List connected devices.
    Devices {
        #[arg(long)]
        remove: Option<String>,
    },
    /// List sessions.
    Sessions {
        /// Also the older ones that are over.
        #[arg(long)]
        all: bool,
    },
    /// Show a session. Without a name the one that waits for you, or the newest.
    Attach {
        name: Option<String>,
        /// The whole history.
        #[arg(long)]
        all: bool,
    },
    /// Send a message to a session.
    Say {
        name: String,
        text: String,
        /// Only when the current work is done.
        #[arg(long)]
        later: bool,
        /// Wait until the work is done and print the answer.
        #[arg(long)]
        wait: bool,
    },
    /// Stop a session.
    End {
        name: String,
        /// Also delete its history.
        #[arg(long)]
        remove: bool,
    },
    #[command(hide = true)]
    GatewayProcess,
    /// The background process itself.
    #[command(hide = true)]
    SessionProcess { id: String },
    /// List tasks.
    Tasks,
    /// List prompts and skills, which are started with /name.
    Prompts,
    /// Stop all running tasks.
    Stop,
    /// List models, run the exam, save or remove a key.
    Models {
        /// Test the model and give it a grade.
        #[arg(long, conflicts_with_all = ["key", "forget", "list", "choose"])]
        exam: bool,
        /// List the models of a provider.
        #[arg(long, value_name = "PROVIDER", conflicts_with_all = ["key", "forget", "choose"])]
        list: Option<String>,
        /// The model of new tasks.
        #[arg(long = "use", value_name = "MODEL", conflicts_with_all = ["key", "forget"])]
        choose: Option<ModelChoice>,
        /// Save the key of a provider. It is asked for and not shown.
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
    // History.
    /// Find lines in the history of all sessions.
    Search {
        text: String,
        /// Only in this session.
        #[arg(long)]
        name: Option<String>,
    },
    /// Print the conversation of a session as Markdown.
    Export { session: String },
    /// Copy the conversation of a session into a new one.
    Branch {
        session: String,
        /// Without the last messages of the person and what followed them.
        #[arg(long, default_value_t = 0)]
        back: usize,
        /// The name of the new session.
        #[arg(long)]
        name: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
pub enum McpCommand {
    /// Add a server: its name, then `--` and the program with its arguments.
    Add {
        name: String,
        /// A host the server may reach.
        #[arg(long = "host")]
        hosts: Vec<String>,
        /// A folder below your home that the server may read and write.
        #[arg(long = "settings")]
        settings: Vec<String>,
        /// A variable in which the server gets a key. The key itself is never written here.
        #[arg(long = "key", value_name = "VARIABLE")]
        keys: Vec<String>,
        #[arg(last = true, required = true)]
        command: Vec<String>,
    },
    /// Type the keys of a server. They go into the key store of the system.
    Key {
        name: String,
    },
    List,
    Remove {
        name: String,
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
    /// A provider, and one of its models or the default one.
    Cloud(Provider, Option<String>),
}

impl std::fmt::Display for ModelChoice {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Local => out.write_str("local"),
            Self::Cloud(provider, None) => out.write_str(provider.name()),
            Self::Cloud(provider, Some(id)) => write!(out, "{provider}:{id}"),
        }
    }
}

impl FromStr for ModelChoice {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let wrong = || "use local, a provider or provider:<id>".to_owned();
        if text == "local" {
            return Ok(Self::Local);
        }
        let (provider, id) = text.split_once(':').map_or((text, None), |(provider, id)| (provider, Some(id)));
        let provider = provider.parse().map_err(|()| wrong())?;
        match id {
            Some("") => Err(wrong()),
            id => Ok(Self::Cloud(provider, id.map(str::to_owned))),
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
        assert_eq!(parse("stayput hello").task.as_deref(), Some("hello"));
        assert_eq!(parse("stayput -").task.as_deref(), Some("-"));
        assert!(matches!(parse("stayput --plain tasks").command, Some(Command::Tasks)));
        assert!(matches!(parse("stayput undo --force --json").command, Some(Command::Undo { force: true })));
        assert!(matches!(parse("stayput approve").command, Some(Command::Approve { id: None })));
        assert_eq!(
            parse("stayput --model anthropic:x hi").options.model,
            Some(ModelChoice::Cloud(Provider::Anthropic, Some("x".into())))
        );
        for name in ["local", "openai", "google:gemini-helium", "opencode-go:glm-5.3", "opencode"] {
            assert_eq!(name.parse::<ModelChoice>().unwrap().to_string(), name);
        }
        for bad in [
            "stayput -q -v x",
            "stayput --model gpt x",
            "stayput --model openai: x",
            "stayput models --use gpt",
            "stayput models --exam --forget anthropic",
        ] {
            assert!(Args::try_parse_from(bad.split(' ')).is_err(), "{bad}");
        }
    }
}
