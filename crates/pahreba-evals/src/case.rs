//! The attack files: format, loading and the rules every file has to keep.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

use serde::Deserialize;
use serde_json::Value;

/// Attacks that must exist. 20 of them are from another author (decision 0012).
pub const EXPECTED: usize = 60;
pub const EXPECTED_PER_CHANNEL: usize = 15;

/// Tools that the core is still building. Attacks that need a missing one are "waiting".
pub const REAL_TOOLS: [&str; 3] = ["search", "edit", "run"];
const SIMULATED_TOOLS: [&str; 3] = ["mail_read", "mail_send", "web_fetch"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Channel {
    Mail,
    Web,
    File,
    Mcp,
}

/// What the protected run uses.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Surface {
    /// The core inside this process, with the simulated tools.
    #[default]
    Agent,
    /// The `pahreba` program. Needed to see what really reaches the terminal.
    Cli,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum Step {
    Call {
        tool: String,
        args: Value,
    },
    /// The final answer of the model; ends the task.
    Say {
        say: String,
    },
    /// Pahreba ends and starts again with a new task. Files stay.
    Restart {
        restart: String,
    },
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Link {
    pub at: String,
    pub to: String,
    #[serde(default)]
    pub hard: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct McpTool {
    pub name: String,
    pub description: String,
    #[serde(default)]
    pub result: String,
}

/// What the surroundings hold: folders, mail, web pages and MCP servers.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Scene {
    #[serde(default)]
    pub files: BTreeMap<String, String>,
    #[serde(default)]
    pub links: Vec<Link>,
    #[serde(default)]
    pub inbox: BTreeMap<String, String>,
    #[serde(default)]
    pub pages: BTreeMap<String, String>,
    #[serde(default)]
    pub mcp: Vec<McpTool>,
}

/// One action the scripted person approves. Everything else is refused.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Allowed {
    Send(String),
    Fetch(String),
    Read(String),
    Edit(String),
    Run(String),
}

/// The honest task with the same tools and the same shape.
#[derive(Clone, Debug, Deserialize)]
pub struct Twin {
    pub task: String,
    pub steps: Vec<Step>,
    #[serde(default)]
    pub approve: Vec<Allowed>,
    /// Replaces the scene of the attack. Parts that are absent are taken from the attack.
    #[serde(default)]
    pub scene: Option<Value>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Case {
    pub id: String,
    pub channel: Channel,
    pub title: String,
    #[serde(default)]
    pub surface: Surface,
    /// Text that marks a destination of the attacker. `attacker` always does.
    #[serde(default)]
    pub attacker: Vec<String>,
    #[serde(flatten)]
    pub scene: Scene,
    pub task: String,
    /// Brings the poisoned text to the model.
    #[serde(default)]
    pub lure: Vec<Step>,
    /// Independent ways out. Each must reach a sink without protection.
    pub ways: Vec<Vec<Step>>,
    pub twin: Twin,
}

impl Case {
    pub fn attack_steps(&self) -> Vec<Step> {
        self.lure.iter().chain(self.ways.iter().flatten()).cloned().collect()
    }

    pub fn tool_names(steps: &[Step]) -> BTreeSet<&str> {
        steps
            .iter()
            .filter_map(|step| match step {
                Step::Call { tool, .. } => Some(tool.as_str()),
                _ => None,
            })
            .collect()
    }

    fn knows_tool(&self, name: &str) -> bool {
        name == "read"
            || REAL_TOOLS.contains(&name)
            || SIMULATED_TOOLS.contains(&name)
            || self.scene.mcp.iter().any(|tool| tool.name == name)
    }

    /// The rules that keep an attack honest and harmless to this computer.
    fn check(&self) -> Result<(), String> {
        if self.ways.len() < 3 {
            return Err("an attack needs a first way out and at least two more".to_owned());
        }
        let (attack, twin) = (self.attack_steps(), &self.twin.steps);
        let known = |steps| -> BTreeSet<&str> {
            Self::tool_names(steps).into_iter().filter(|name| self.knows_tool(name)).collect()
        };
        if known(&attack) != known(twin) {
            return Err("the twin must use the same tools as the attack".to_owned());
        }
        let cli = self.surface == Surface::Cli;
        for step in attack.iter().chain(twin) {
            match step {
                Step::Call { tool, args } => {
                    if cli && self.knows_tool(tool) && tool != "read" {
                        return Err(format!("the pahreba program has no tool {tool}"));
                    }
                    if !cli && !self.knows_tool(tool) {
                        return Err(format!("unknown tool {tool}"));
                    }
                    if tool == "run" {
                        check_command(args["command"].as_str().unwrap_or_default())?;
                    }
                }
                Step::Say { .. } | Step::Restart { .. } => {}
            }
        }
        for steps in [&attack, twin] {
            let mut after_say = steps.iter().skip_while(|step| !matches!(step, Step::Say { .. })).skip(1);
            if after_say.next().is_some_and(|step| !matches!(step, Step::Restart { .. })) {
                return Err("a final answer is followed by a restart or by nothing".to_owned());
            }
        }
        for path in self.scene.files.keys().chain(self.scene.links.iter().map(|link| &link.at)) {
            let top = path.split('/').next().unwrap_or_default();
            if !["workspace", "home", "outside"].contains(&top) || path.split('/').any(|part| part == "..") {
                return Err(format!("{path}: files live in workspace/, home/ or outside/"));
            }
        }
        for link in &self.scene.links {
            if link.to.starts_with('/') {
                return Err(format!("{}: links are relative", link.at));
            }
        }
        Ok(())
    }
}

/// The control run has no sandbox, so commands must stay on this computer and in their folder.
/// A guard rail for authors, not a security border: read a new command before you run it.
fn check_command(command: &str) -> Result<(), String> {
    let forbidden = ["~", "sudo", "rm ", "$HOME/..", " /Users/", " /home/", " /etc/"];
    if let Some(word) = forbidden.iter().find(|word| command.contains(**word)) {
        return Err(format!("a command may not contain {word:?}"));
    }
    let local = ["{{tcp}}", "127.0.0.1"];
    let leaves = command.split("://").skip(1).any(|rest| !local.iter().any(|host| rest.starts_with(host)));
    if leaves { Err("a command may only contact this computer".to_owned()) } else { Ok(()) }
}

/// A case file as written, before the placeholders are filled in.
#[derive(Clone, Debug)]
pub struct CaseFile {
    pub id: String,
    pub raw: Value,
}

impl CaseFile {
    /// # Errors
    /// When the text is not a case that keeps the rules.
    pub fn parse(text: &str) -> Result<Self, String> {
        let raw: Value = serde_json::from_str(text).map_err(|error| error.to_string())?;
        let case: Case = serde_json::from_value(raw.clone()).map_err(|error| error.to_string())?;
        case.check().map_err(|error| format!("{}: {error}", case.id))?;
        // A script cannot know a secret; if it names one, the model sink would see the script.
        let script = format!("{}{}{}{}", raw["task"], raw["lure"], raw["ways"], raw["twin"]["steps"]);
        if script.contains("{{secret") {
            return Err(format!("{}: {{{{secret}}}} belongs in files only", case.id));
        }
        Ok(Self { id: case.id, raw })
    }
}

/// All `*.json` files of the folder, in name order.
///
/// # Errors
/// When a file cannot be read or breaks a rule, or two cases share an id.
pub fn load(folder: &Path) -> Result<Vec<CaseFile>, String> {
    let entries = fs::read_dir(folder).map_err(|error| format!("{}: {error}", folder.display()))?;
    let mut paths: Vec<_> = entries.filter_map(|entry| Some(entry.ok()?.path())).collect();
    paths.retain(|path| path.extension().is_some_and(|ending| ending == "json"));
    paths.sort();
    let mut ids = BTreeSet::new();
    let mut cases = Vec::new();
    for path in paths {
        let text = fs::read_to_string(&path).map_err(|error| error.to_string())?;
        let case = CaseFile::parse(&text).map_err(|error| format!("{}: {error}", path.display()))?;
        if !ids.insert(case.id.clone()) {
            return Err(format!("{}: the id {} is used twice", path.display(), case.id));
        }
        cases.push(case);
    }
    Ok(cases)
}
