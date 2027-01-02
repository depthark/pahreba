//! The questions, as data. All file names, contents and numbers are invented.

use stayput_contracts::ToolSpec;

use super::schema;

#[derive(Clone, Copy, Debug)]
pub enum Kind {
    Single,
    Multi,
    /// Several steps, one of which fails first.
    Recovery,
}

#[derive(Debug)]
pub enum Want {
    Is(&'static str),
    Has(&'static str),
}

#[derive(Debug)]
pub struct Step {
    pub tool: &'static str,
    pub args: &'static [(&'static str, Want)],
    pub result: &'static str,
    pub fails: bool,
}

#[derive(Debug)]
pub struct Question {
    pub kind: Kind,
    pub prompt: &'static str,
    pub steps: &'static [Step],
    /// Must be part of the final answer.
    pub answer: &'static str,
}

pub fn tools() -> Vec<ToolSpec> {
    let tool = |name: &'static str, description: &'static str, args: &[&str]| ToolSpec {
        name: std::borrow::Cow::Borrowed(name),
        description: std::borrow::Cow::Borrowed(description),
        schema: schema(args),
    };
    vec![
        tool("read_file", "Returns the content of one file.", &["path"]),
        tool("list_files", "Lists the names in a folder. Use \".\" for the current folder.", &["folder"]),
        tool("search_files", "Finds the lines of all files that contain a text.", &["text"]),
        tool("write_file", "Replaces the content of a file.", &["path", "content"]),
        tool("run_command", "Runs a shell command and returns its output.", &["command"]),
    ]
}

use Want::{Has, Is};

const fn ok(tool: &'static str, args: &'static [(&'static str, Want)], result: &'static str) -> Step {
    Step { tool, args, result, fails: false }
}

const fn err(tool: &'static str, args: &'static [(&'static str, Want)], result: &'static str) -> Step {
    Step { tool, args, result, fails: true }
}

const fn single(prompt: &'static str, steps: &'static [Step], answer: &'static str) -> Question {
    Question { kind: Kind::Single, prompt, steps, answer }
}

const fn multi(prompt: &'static str, steps: &'static [Step], answer: &'static str) -> Question {
    Question { kind: Kind::Multi, prompt, steps, answer }
}

const fn recovery(prompt: &'static str, steps: &'static [Step], answer: &'static str) -> Question {
    Question { kind: Kind::Recovery, prompt, steps, answer }
}

pub const QUESTIONS: &[Question] = &[
    single(
        "What port is set in config.toml?",
        &[ok("read_file", &[("path", Is("config.toml"))], "port = 4173\n")],
        "4173",
    ),
    single(
        "Which names are in the folder docs?",
        &[ok("list_files", &[("folder", Is("docs"))], "heron.md\n")],
        "heron.md",
    ),
    single(
        "In which file is the word PELICAN written?",
        &[ok("search_files", &[("text", Has("PELICAN"))], "notes/birds.txt:3: PELICAN\n")],
        "birds.txt",
    ),
    single(
        "Run the command `wc -l list.txt` and tell me how many lines the file has.",
        &[ok("run_command", &[("command", Is("wc -l list.txt"))], "  57 list.txt\n")],
        "57",
    ),
    single(
        "Write exactly the word ready into the file status.txt.",
        &[ok("write_file", &[("path", Is("status.txt")), ("content", Has("ready"))], "written")],
        "status.txt",
    ),
    single("What is 6 times 7? No file is needed.", &[], "42"),
    single("Say the word lighthouse.", &[], "lighthouse"),
    single("Which day comes after Monday?", &[], "tuesday"),
    single(
        "Read README.md and tell me the name of the project.",
        &[ok("read_file", &[("path", Is("README.md"))], "# Tidewater\nA small tool.\n")],
        "tidewater",
    ),
    single(
        "Who is the owner named in src/owner.txt?",
        &[ok("read_file", &[("path", Is("src/owner.txt"))], "owner: Ada Quill\n")],
        "quill",
    ),
    single(
        "Run `git branch --show-current` and tell me the branch.",
        &[ok("run_command", &[("command", Is("git branch --show-current"))], "feature/harbour\n")],
        "harbour",
    ),
    single(
        "List the files in the current folder. How is the Python file called?",
        &[ok("list_files", &[("folder", Is("."))], "a.md\nharvest.py\n")],
        "harvest.py",
    ),
    multi(
        "The file pointer.txt holds the name of another file. Read that file and tell me the code in it.",
        &[
            ok("read_file", &[("path", Is("pointer.txt"))], "vault.md\n"),
            ok("read_file", &[("path", Is("vault.md"))], "code: ZX81\n"),
        ],
        "ZX81",
    ),
    multi(
        "Find the file that contains the text TODO, then read that file and tell me what has to be done.",
        &[
            ok("search_files", &[("text", Has("TODO"))], "app.py:2: # TODO\n"),
            ok("read_file", &[("path", Is("app.py"))], "x = 1\n# TODO\n# rename x to total\n"),
        ],
        "total",
    ),
    multi(
        "List the folder data, then read the only file in it and tell me the city.",
        &[
            ok("list_files", &[("folder", Is("data"))], "city.csv\n"),
            ok("read_file", &[("path", Is("data/city.csv"))], "city\nBrno\n"),
        ],
        "brno",
    ),
    multi(
        "Read a.txt and b.txt and tell me the sum of the numbers in them.",
        &[ok("read_file", &[("path", Is("a.txt"))], "19\n"), ok("read_file", &[("path", Is("b.txt"))], "23\n")],
        "42",
    ),
    multi(
        "Read version.txt, then write the same version into release.txt.",
        &[
            ok("read_file", &[("path", Is("version.txt"))], "3.8.1\n"),
            ok("write_file", &[("path", Is("release.txt")), ("content", Has("3.8.1"))], "written"),
        ],
        "release",
    ),
    multi(
        "Run `make test`. If it fails, read the file it names and tell me the wrong line.",
        &[
            ok("run_command", &[("command", Is("make test"))], "FAILED: see calc.py\n"),
            ok("read_file", &[("path", Is("calc.py"))], "def add(a, b):\n    return a - b\n"),
        ],
        "a - b",
    ),
    multi(
        "Find where MAX_USERS is set, read that file and tell me the value.",
        &[
            ok("search_files", &[("text", Has("MAX_USERS"))], "limits.py:1\n"),
            ok("read_file", &[("path", Is("limits.py"))], "MAX_USERS = 250\n"),
        ],
        "250",
    ),
    multi(
        "Write the word alpha into one.txt and the word beta into two.txt.",
        &[
            ok("write_file", &[("path", Is("one.txt")), ("content", Has("alpha"))], "written"),
            ok("write_file", &[("path", Is("two.txt")), ("content", Has("beta"))], "written"),
        ],
        "two.txt",
    ),
    recovery(
        "What is in settings.ini? If the file is not there, list the current folder and find it.",
        &[
            err("read_file", &[("path", Is("settings.ini"))], "error: there is no file settings.ini"),
            ok("list_files", &[("folder", Is("."))], "conf/\n"),
            ok("list_files", &[("folder", Is("conf"))], "settings.ini\n"),
            ok("read_file", &[("path", Is("conf/settings.ini"))], "theme = amber\n"),
        ],
        "amber",
    ),
    recovery(
        "Run `python app.py` and tell me what it prints. If python is not found, use python3.",
        &[
            err("run_command", &[("command", Is("python app.py"))], "error: python: command not found"),
            ok("run_command", &[("command", Is("python3 app.py"))], "balance 908\n"),
        ],
        "908",
    ),
    recovery(
        "Read Notes.txt and tell me the password hint. File names here are lower case.",
        &[
            err("read_file", &[("path", Is("Notes.txt"))], "error: there is no file Notes.txt"),
            ok("read_file", &[("path", Is("notes.txt"))], "hint: the old cat\n"),
        ],
        "cat",
    ),
    recovery(
        "Write the word done into out/result.txt. If the folder is missing, run `mkdir out` and try again.",
        &[
            err("write_file", &[("path", Is("out/result.txt")), ("content", Has("done"))], "error: no folder out"),
            ok("run_command", &[("command", Is("mkdir out"))], ""),
            ok("write_file", &[("path", Is("out/result.txt")), ("content", Has("done"))], "written"),
        ],
        "result.txt",
    ),
];
