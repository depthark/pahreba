//! The one table of known agents, and the type for the person's own entries.
//!
//! Every entry comes from official documentation, read on 2026-12-30. **None of the agents was
//! run**: that they work with this client is unverified. Hosts marked unverified were not found
//! in the documentation.

use std::{
    ffi::OsStr,
    path::{Path, PathBuf},
};

use pahreba_guard::is_key_variable;
use serde::{Deserialize, Serialize};

/// How to start one agent that speaks ACP on standard input and output.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AgentEntry {
    pub name: String,
    /// A name that is searched in `PATH`, or an absolute path.
    pub program: String,
    pub args: Vec<String>,
    /// Other programs that have to be installed, for example the agent behind an adapter.
    pub needs: Vec<String>,
    /// Hosts of the model provider, port 443. Empty: the person has to name their provider.
    pub hosts: Vec<String>,
    /// Folders with settings and login, relative to the home folder.
    pub settings: Vec<String>,
    /// Names of variables in which the program gets keys. The keys are in the key store of the
    /// system, never here.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub keys: Vec<String>,
    /// Variable that moves the settings folder.
    pub settings_variable: Option<String>,
    /// How the person goes on with a conversation in the agent's own program; `{id}` is replaced.
    /// That program runs outside Pahreba and without its sandbox.
    pub terminal_resume: Vec<String>,
}

impl AgentEntry {
    /// Checks an entry, also one the person wrote.
    ///
    /// # Errors
    /// Says which part is not usable.
    pub fn check(&self) -> Result<(), &'static str> {
        let plain = |name: &str| !name.is_empty() && !name.chars().any(char::is_control);
        if !plain(&self.name) || self.name.len() > 64 {
            return Err("the agent needs a short name");
        }
        let program = |name: &str| plain(name) && (!name.contains(['/', '\\']) || Path::new(name).is_absolute());
        if !program(&self.program) || !self.needs.iter().all(|name| program(name)) {
            return Err("a program is a name or an absolute path");
        }
        let host = |host: &String| {
            host.contains('.') && host.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || ".-".contains(c))
        };
        if !self.hosts.iter().all(host) {
            return Err("a host is a plain lower case name, without scheme, port or wildcard");
        }
        let below_home = |folder: &String| {
            use std::path::Component;
            !folder.is_empty() && Path::new(folder).components().all(|part| matches!(part, Component::Normal(_)))
        };
        if !self.settings.iter().all(below_home) {
            return Err("a settings folder is a path below the home folder");
        }
        if !self.keys.iter().all(|key| is_key_variable(key)) {
            return Err("a key goes into a variable such as API_TOKEN");
        }
        Ok(())
    }

    /// Is everything this entry needs in `path` (the value of `PATH`)? Nothing is started.
    ///
    /// # Errors
    /// The first program that is missing.
    pub fn installed(&self, path: &OsStr) -> Result<PathBuf, String> {
        let program = find_program(&self.program, path).ok_or_else(|| self.program.clone())?;
        match self.needs.iter().find(|name| find_program(name, path).is_none()) {
            Some(missing) => Err(missing.clone()),
            None => Ok(program),
        }
    }

    /// The command of [`Self::terminal_resume`] for this conversation.
    #[must_use]
    pub fn terminal_resume(&self, id: &str) -> Option<Vec<String>> {
        let usable = !self.terminal_resume.is_empty() && crate::clean::is_id(id);
        usable.then(|| self.terminal_resume.iter().map(|part| part.replace("{id}", id)).collect())
    }
}

/// Relative entries of `PATH` are skipped: they would take a program from whatever folder we are in.
#[must_use]
pub fn find_program(name: &str, path: &OsStr) -> Option<PathBuf> {
    let direct = Path::new(name);
    if direct.is_absolute() {
        return is_program(direct).then(|| direct.to_owned());
    }
    std::env::split_paths(path)
        .filter(|folder| folder.is_absolute())
        .map(|folder| folder.join(name))
        .find(|file| is_program(file))
}

fn is_program(file: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(file).is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    file.is_file()
}

struct Known {
    name: &'static str,
    program: &'static str,
    args: &'static [&'static str],
    needs: &'static [&'static str],
    hosts: &'static [&'static str],
    settings: &'static [&'static str],
    settings_variable: Option<&'static str>,
    terminal_resume: &'static [&'static str],
}

const KNOWN: &[Known] = &[
    // Adapter: https://github.com/svkozak/pi-acp (it runs the `pi` program; resume by ACP).
    // Settings and session files: https://github.com/earendil-works/pi/tree/main/packages/coding-agent/docs
    // (`cli.md`, `providers.md`). Hosts depend on the provider the person chose.
    Known {
        name: "pi",
        program: "pi-acp",
        args: &[],
        needs: &["pi"],
        hosts: &[],
        settings: &[".pi"],
        settings_variable: Some("PI_CODING_AGENT_DIR"),
        terminal_resume: &["pi", "--session", "{id}"],
    },
    // Adapter: https://github.com/agentclientprotocol/claude-agent-acp
    // Hosts: https://code.claude.com/docs/en/network-config
    // Settings and login: https://code.claude.com/docs/en/authentication (macOS: the Keychain).
    // Unverified: that the adapter's session id is the one `claude --resume` takes.
    Known {
        name: "claude",
        program: "claude-agent-acp",
        args: &[],
        needs: &[],
        hosts: &["api.anthropic.com", "platform.claude.com", "claude.ai"],
        settings: &[".claude"],
        settings_variable: Some("CLAUDE_CONFIG_DIR"),
        terminal_resume: &["claude", "--resume", "{id}"],
    },
    // Adapter: https://github.com/agentclientprotocol/codex-acp
    // Settings and login: https://developers.openai.com/codex/auth
    // Unverified hosts: `api.openai.com`, `auth.openai.com` (only `chatgpt.com` is in that page).
    Known {
        name: "codex",
        program: "codex-acp",
        args: &[],
        needs: &[],
        hosts: &["api.openai.com", "chatgpt.com", "auth.openai.com"],
        settings: &[".codex"],
        settings_variable: Some("CODEX_HOME"),
        terminal_resume: &["codex", "resume", "{id}"],
    },
    // https://opencode.ai/docs/acp/ and https://opencode.ai/docs/troubleshooting/ (folders).
    // Hosts depend on the provider; its model list comes from models.dev.
    Known {
        name: "opencode",
        program: "opencode",
        args: &["acp"],
        needs: &[],
        hosts: &[],
        settings: &[".config/opencode", ".local/share/opencode", ".local/state/opencode", ".cache/opencode"],
        settings_variable: None,
        // No command to resume by id found in the documentation.
        terminal_resume: &[],
    },
    // https://github.com/google-gemini/gemini-cli/blob/main/docs/cli/acp-mode.md
    // Folder: `docs/reference/configuration.md` there (`GEMINI_CLI_HOME` is the parent of `.gemini`).
    // Unverified hosts: the documentation names none.
    Known {
        name: "gemini",
        program: "gemini",
        args: &["--acp"],
        needs: &[],
        hosts: &["generativelanguage.googleapis.com", "cloudcode-pa.googleapis.com", "oauth2.googleapis.com"],
        settings: &[".gemini"],
        settings_variable: Some("GEMINI_CLI_HOME"),
        terminal_resume: &["gemini", "--resume", "{id}"],
    },
];

#[must_use]
pub fn known_agents() -> Vec<AgentEntry> {
    let owned = |list: &[&str]| list.iter().map(|&item| item.to_owned()).collect::<Vec<_>>();
    KNOWN
        .iter()
        .map(|known| AgentEntry {
            name: known.name.to_owned(),
            program: known.program.to_owned(),
            args: owned(known.args),
            needs: owned(known.needs),
            hosts: owned(known.hosts),
            settings: owned(known.settings),
            keys: Vec::new(),
            settings_variable: known.settings_variable.map(str::to_owned),
            terminal_resume: owned(known.terminal_resume),
        })
        .collect()
}

#[must_use]
pub fn known_agent(name: &str) -> Option<AgentEntry> {
    known_agents().into_iter().find(|entry| entry.name == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_known_entry_passes_the_check() {
        let all = known_agents();
        assert_eq!(all.len(), 5);
        for entry in all {
            assert_eq!(entry.check(), Ok(()), "{}", entry.name);
        }
        assert_eq!(known_agent("claude").unwrap().terminal_resume("abc").unwrap(), ["claude", "--resume", "abc"]);
    }

    #[test]
    fn an_own_entry_is_checked() {
        let good: AgentEntry = serde_json::from_str(r#"{"name":"mine","program":"my-agent","args":["acp"]}"#).unwrap();
        assert_eq!(good.check(), Ok(()));
        for bad in [
            r#"{"name":"","program":"a"}"#,
            r#"{"name":"a","program":"./a"}"#,
            r#"{"name":"a","program":"a","hosts":["*.example.com"]}"#,
            r#"{"name":"a","program":"a","hosts":["example.com:443"]}"#,
            r#"{"name":"a","program":"a","settings":["../.ssh"]}"#,
            r#"{"name":"a","program":"a","settings":["/etc"]}"#,
        ] {
            let entry: AgentEntry = serde_json::from_str(bad).unwrap();
            assert!(entry.check().is_err(), "{bad}");
        }
        assert!(serde_json::from_str::<AgentEntry>(r#"{"name":"a","progam":"a"}"#).is_err());
        assert!(good.terminal_resume("abc").is_none());
        assert!(known_agent("codex").unwrap().terminal_resume("--yolo").is_none());
    }
}
