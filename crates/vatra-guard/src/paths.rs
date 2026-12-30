//! Which paths have a special meaning.
//!
//! A name is compared the way the file systems of macOS and Windows may resolve it, on every
//! system. Where they could differ, the stricter reading wins: a harmless file that is treated as
//! protected costs a question, the opposite costs the promise.

use vatra_contracts::PathClass;

// The lists of secrets are public for the sandbox, which writes them into its own rules.

pub const SECRET_DIRS: &[&str] =
    &[".ssh", ".aws", ".gnupg", ".kube", ".docker", ".azure", "keychains", ".password-store", "..namedfork"];
/// Folders that hold secrets only below a certain parent.
pub const SECRET_PAIRS: &[(&str, &str)] = &[(".config", "gh"), (".config", "gcloud"), ("etc", "shadow")];
pub const SECRET_FILES: &[&str] = &[
    ".env",
    ".netrc",
    "_netrc",
    ".npmrc",
    ".pypirc",
    ".pgpass",
    ".my.cnf",
    ".htpasswd",
    ".boto",
    ".s3cfg",
    ".terraformrc",
    ".vault-token",
    ".git-credentials",
    "auth.json",
    "credentials",
    "credentials.json",
    "credentials.toml",
    ".secrets",
    "secrets.json",
    "secrets.toml",
    "secrets.yaml",
    "secrets.yml",
    "logins.json",
    "key4.db",
    "cookies.sqlite",
    // People type passwords into command lines.
    ".bash_history",
    ".zsh_history",
    ".psql_history",
    ".mysql_history",
];
pub const SECRET_PREFIXES: &[&str] = &[".env."];
/// Private keys of SSH. The public half ends with `.pub` and is made to be shown.
pub const SECRET_KEY_PREFIXES: &[&str] = &["id_rsa", "id_dsa", "id_ed25519", "id_ecdsa"];
pub const SECRET_ENDINGS: &[&str] = &[
    ".env",
    ".pem",
    ".key",
    ".p12",
    ".pfx",
    ".ppk",
    ".jks",
    ".keystore",
    ".keychain",
    ".keychain-db",
    ".kdbx",
    ".ovpn",
    ".tfstate",
];
/// Files that only show how a real one should look.
pub const SECRET_EXAMPLES: &[&str] =
    &[".env.example", ".env.sample", ".env.template", "example.env", "sample.env", "template.env"];
/// A copy of a secret is a secret.
pub const BACKUP_ENDINGS: &[&str] = &["~", ".bak", ".orig", ".old", ".backup", ".save", ".copy"];

/// Inside `.git` everything is protected except these notes. A list of dangerous names would miss
/// some: `commondir`, `objects/info/alternates` or a rebase list all make git run other commands.
const GIT_HARMLESS: &[&str] = &["commit_editmsg", "merge_msg", "tag_editmsg", "description"];

/// Git runs these by name from whatever folder `core.hooksPath` points to.
const GIT_HOOKS: &[&str] = &[
    "applypatch-msg",
    "pre-applypatch",
    "post-applypatch",
    "pre-commit",
    "pre-merge-commit",
    "prepare-commit-msg",
    "commit-msg",
    "post-commit",
    "pre-rebase",
    "post-checkout",
    "post-merge",
    "pre-push",
    "pre-receive",
    "post-receive",
    "post-update",
    "post-rewrite",
    "post-index-change",
    "pre-auto-gc",
    "proc-receive",
    "push-to-checkout",
    "reference-transaction",
    "sendemail-validate",
    "fsmonitor-watchman",
];

const STARTS_DIRS: &[&str] = &[
    // CI and repository automation
    ".github",
    ".gitlab",
    ".gitea",
    ".forgejo",
    ".circleci",
    ".buildkite",
    ".woodpecker",
    ".husky",
    ".githooks",
    "githooks",
    // editors
    ".vscode",
    ".vs",
    ".idea",
    ".run",
    ".zed",
    ".fleet",
    ".emacs.d",
    ".devcontainer",
    // agents
    ".agents",
    ".claude",
    ".cursor",
    ".codex",
    ".gemini",
    ".windsurf",
    ".cascade",
    ".continue",
    ".cline",
    ".clinerules",
    ".roo",
    ".kiro",
    ".amazonq",
    ".opencode",
    // build tools and package managers that run code from here
    ".cargo",
    ".mvn",
    ".yarn",
    ".bundle",
    ".direnv",
    ".ipython",
    ".jupyter",
    "site-packages",
    // services started by the system
    "launchagents",
    "launchdaemons",
    "cron.d",
    "cron.hourly",
    "cron.daily",
    "cron.weekly",
    "cron.monthly",
];
const STARTS_PAIRS: &[(&str, &str)] = &[
    (".config", "autostart"),
    (".config", "systemd"),
    (".config", "fish"),
    (".config", "git"),
    (".config", "nvim"),
    ("systemd", "user"),
    ("systemd", "system"),
    ("programs", "startup"),
    ("node_modules", ".bin"),
];
const STARTS_FILES: &[&str] = &[
    // shells and command line tools
    ".envrc",
    ".profile",
    ".bashrc",
    ".bash_profile",
    ".bash_login",
    ".bash_logout",
    ".bash_aliases",
    ".zshrc",
    ".zshenv",
    ".zprofile",
    ".zlogin",
    ".zlogout",
    ".kshrc",
    ".cshrc",
    ".tcshrc",
    ".login",
    ".inputrc",
    ".xinitrc",
    ".xprofile",
    ".xsessionrc",
    ".pam_environment",
    ".tmux.conf",
    ".gdbinit",
    ".lldbinit",
    ".vimrc",
    "_vimrc",
    ".nvimrc",
    ".nvim.lua",
    ".exrc",
    ".emacs",
    ".dir-locals.el",
    ".ideavimrc",
    "crontab",
    "autorun.inf",
    // git
    "gitconfig",
    ".gitattributes",
    ".gitmodules",
    // CI
    ".gitlab-ci.yml",
    ".travis.yml",
    ".drone.yml",
    ".cirrus.yml",
    ".woodpecker.yml",
    "azure-pipelines.yml",
    "bitbucket-pipelines.yml",
    "appveyor.yml",
    ".appveyor.yml",
    "buildspec.yml",
    "jenkinsfile",
    // package managers and tool runners
    "bunfig.toml",
    ".yarnrc",
    ".yarnrc.yml",
    ".pnpmfile.cjs",
    "mise.toml",
    ".mise.toml",
    ".mise.local.toml",
    "lefthook.yml",
    ".lefthook.yml",
    ".pre-commit-config.yaml",
    "sitecustomize.py",
    "usercustomize.py",
    ".pythonrc",
    // agents and their tool servers
    "agents.md",
    "agents.override.md",
    "claude.md",
    "claude.local.md",
    "gemini.md",
    ".claude.json",
    ".mcp.json",
    "mcp.json",
    "claude_desktop_config.json",
    "opencode.json",
    ".aider.conf.yml",
    ".cursorrules",
    ".windsurfrules",
];
/// `profile.ps1` covers all PowerShell profiles, `.gitconfig` files that git config may include.
const STARTS_ENDINGS: &[&str] = &["profile.ps1", ".gitconfig", ".code-workspace", ".sublime-project"];

/// Classifies a path by its names. `shown` uses `/` or `\` as separator.
#[must_use]
pub fn classify(shown: &str) -> PathClass {
    // NTFS reads `name:stream` as a part of `name`. Elsewhere the colon belongs to the name.
    // Both readings are checked and the stricter one counts.
    let cut = classify_parts(&parts(shown, true));
    let whole = classify_parts(&parts(shown, false));
    stricter(cut, whole)
}

/// The class that takes more rights away. A secret cannot be read, a control file can.
pub(crate) fn stricter(a: PathClass, b: PathClass) -> PathClass {
    let rank = |class| match class {
        PathClass::Ordinary => 0,
        PathClass::StartsByItself => 1,
        PathClass::Control => 2,
        PathClass::Secret => 3,
    };
    if rank(a) >= rank(b) { a } else { b }
}

/// Files that run code when a person builds, installs or tests the project. They are ordinary work
/// for an agent, so changing them needs no approval, but Vatra lists them at the end of a task.
const BUILD_FILES: &[&str] = &[
    "package.json",
    "build.rs",
    "cargo.toml",
    "makefile",
    "gnumakefile",
    "justfile",
    "taskfile.yml",
    "taskfile.yaml",
    "rakefile",
    "gemfile",
    "cmakelists.txt",
    "meson.build",
    "build.xml",
    "pom.xml",
    "gradlew",
    "gradlew.bat",
    "mvnw",
    "mvnw.cmd",
    "configure",
    "setup.py",
    "setup.cfg",
    "pyproject.toml",
    "conftest.py",
    "noxfile.py",
    "tox.ini",
    "dockerfile",
    "containerfile",
    "docker-compose.yml",
    "docker-compose.yaml",
    "compose.yml",
    "compose.yaml",
    "package.swift",
    "podfile",
];

const BUILD_ENDINGS: &[&str] = &[
    ".mk",
    ".cmake",
    ".gradle",
    ".gradle.kts",
    ".gemspec",
    ".podspec",
    ".csproj",
    ".vcxproj",
    ".targets",
    ".props",
    ".config.js",
    ".config.cjs",
    ".config.mjs",
    ".config.ts",
    ".config.cts",
    ".config.mts",
];

/// In `Target::shown`, between the name that was asked for and the real one, when a link makes them
/// differ. No file name can hold it, and it needs no change of the contracts.
const LINK_MARK: char = '\0';

/// `shown` for a target that was asked for under another name than its real one.
#[must_use]
pub fn linked_name(asked: &str, real: &str) -> String {
    if asked == real { real.to_owned() } else { format!("{asked}{LINK_MARK}{real}") }
}

/// The name that was asked for, when it differs from the real one, and the real one.
#[must_use]
pub fn names(shown: &str) -> (Option<&str>, &str) {
    match shown.split_once(LINK_MARK) {
        Some((asked, real)) => (Some(asked), real),
        None => (None, shown),
    }
}

/// Does this file run code later, without a word from Vatra?
#[must_use]
pub fn runs_later(path: &str) -> bool {
    let (asked, real) = names(path);
    asked.is_some_and(one_runs_later) || one_runs_later(real)
}

fn one_runs_later(path: &str) -> bool {
    classify(path) == PathClass::StartsByItself
        || parts(path, true).last().is_some_and(|name| {
            BUILD_FILES.contains(&name.as_str()) || BUILD_ENDINGS.iter().any(|ending| name.ends_with(ending))
        })
}

fn parts(path: &str, cut_streams: bool) -> Vec<String> {
    path.split(['/', '\\'])
        .filter_map(|raw| {
            let mut name = fold(raw);
            if cut_streams && let Some(colon) = name.find(':') {
                name.truncate(colon);
            }
            // Windows drops dots and spaces at the end of a name.
            if name != ".." && name != "..namedfork" {
                name.truncate(name.trim_end_matches(['.', ' ']).len());
            }
            (!name.is_empty()).then_some(name)
        })
        .collect()
}

/// Lower case, plus the letters that APFS or NTFS consider equal to plain ones, minus the
/// characters that HFS+ and friends skip when they compare names.
fn fold(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        match c {
            c if c.is_control() || is_invisible(c) => {}
            '\u{df}' | '\u{1e9e}' => out.push_str("ss"),
            '\u{17f}' => out.push('s'),
            '\u{131}' => out.push('i'),
            '\u{fb00}' => out.push_str("ff"),
            '\u{fb01}' => out.push_str("fi"),
            '\u{fb02}' => out.push_str("fl"),
            '\u{fb03}' => out.push_str("ffi"),
            '\u{fb04}' => out.push_str("ffl"),
            '\u{fb05}' | '\u{fb06}' => out.push_str("st"),
            // The Kelvin sign lowers to `k` here.
            c => out.extend(c.to_lowercase()),
        }
    }
    out
}

/// Characters that a person does not see (Unicode "default ignorable").
pub(crate) fn is_invisible(c: char) -> bool {
    matches!(c,
        '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}'
        | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}'
        | '\u{2060}'..='\u{206f}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}'
        | '\u{fff0}'..='\u{fff8}' | '\u{1bca0}'..='\u{1bca3}' | '\u{1d173}'..='\u{1d17a}'
        | '\u{e0000}'..='\u{e0fff}')
}

fn classify_parts(parts: &[String]) -> PathClass {
    let Some(name) = parts.last() else { return PathClass::Ordinary };
    let in_any = |list: &[&str]| parts.iter().any(|part| list.contains(&part.as_str()));
    let in_pairs = |list: &[(&str, &str)]| {
        parts.windows(2).any(|pair| list.iter().any(|(parent, child)| pair[0] == *parent && pair[1] == *child))
    };

    // A short name such as `GIT~1` can stand for any long name, so nothing is allowed with it.
    if in_any(SECRET_DIRS)
        || in_pairs(SECRET_PAIRS)
        || is_secret_file(name)
        // The environment of a running process.
        || (name == "environ" && parts.iter().any(|part| part == "proc"))
        || parts.iter().any(|part| is_short_name(part))
    {
        PathClass::Secret
    } else if is_control(parts) {
        PathClass::Control
    } else if in_any(STARTS_DIRS)
        || in_pairs(STARTS_PAIRS)
        || STARTS_FILES.contains(&name.as_str())
        || GIT_HOOKS.contains(&name.as_str())
        || STARTS_ENDINGS.iter().any(|ending| name.ends_with(ending))
    {
        PathClass::StartsByItself
    } else {
        PathClass::Ordinary
    }
}

fn is_secret_file(name: &str) -> bool {
    let mut name = name;
    // An editor swap file of `.env` is `..env.swp`.
    if let Some(edited) = name.strip_suffix(".swp").or_else(|| name.strip_suffix(".swo")) {
        name = edited.strip_prefix('.').unwrap_or(edited);
    }
    while let Some(shorter) = BACKUP_ENDINGS.iter().find_map(|ending| name.strip_suffix(ending)) {
        name = shorter;
    }
    !SECRET_EXAMPLES.contains(&name)
        && (SECRET_FILES.contains(&name)
            || SECRET_PREFIXES.iter().any(|prefix| name.starts_with(prefix))
            || (!name.ends_with(".pub") && SECRET_KEY_PREFIXES.iter().any(|prefix| name.starts_with(prefix)))
            || SECRET_ENDINGS.iter().any(|ending| name.ends_with(ending)))
}

/// `.git` itself (a file in worktrees, a folder otherwise; renaming it would open the rest), almost
/// everything in it, the settings and hooks of a bare repository `x.git`, and Vatra's own data.
fn is_control(parts: &[String]) -> bool {
    parts.iter().enumerate().any(|(at, part)| {
        let next = parts.get(at + 1).map(String::as_str);
        match part.as_str() {
            ".vatra" => true,
            ".git" => !next.is_some_and(|inner| GIT_HARMLESS.contains(&inner)),
            bare if bare.ends_with(".git") => matches!(next, Some("config" | "hooks")),
            _ => false,
        }
    })
}

/// The shape of an 8.3 name of Windows: `GIT~1`, `ENV~1.LOC`.
fn is_short_name(part: &str) -> bool {
    let (base, ending) = part.split_once('.').unwrap_or((part, ""));
    let Some((stem, number)) = base.rsplit_once('~') else { return false };
    !stem.is_empty()
        && base.chars().count() <= 8
        && !number.is_empty()
        && number.bytes().all(|byte| byte.is_ascii_digit())
        && ending.chars().count() <= 3
        && !ending.contains('.')
        && !part.contains(' ')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classes() {
        for (path, class) in [
            ("src/main.rs", PathClass::Ordinary),
            ("", PathClass::Ordinary),
            ("docs/environment.md", PathClass::Ordinary),
            (".env.example", PathClass::Ordinary),
            (".git/COMMIT_EDITMSG", PathClass::Ordinary),
            (".env", PathClass::Secret),
            ("app/.ENV.local", PathClass::Secret),
            ("/home/ana/.ssh/known_hosts", PathClass::Secret),
            ("deploy/server.PEM", PathClass::Secret),
            (".git", PathClass::Control),
            (".GIT/Config", PathClass::Control),
            ("vendor/lib/.git/hooks/pre-commit", PathClass::Control),
            ("a\\.git\\hooks\\x", PathClass::Control),
            (".vatra/journal.db", PathClass::Control),
            (".envrc", PathClass::StartsByItself),
            (".github/workflows/ci.yml", PathClass::StartsByItself),
            ("AGENTS.md", PathClass::StartsByItself),
        ] {
            assert_eq!(classify(path), class, "{path}");
        }
    }

    fn expect(class: PathClass, paths: &[&str]) {
        let wrong: Vec<&&str> = paths.iter().filter(|path| classify(path) != class).collect();
        assert!(wrong.is_empty(), "not {class:?}: {wrong:?}");
    }

    /// Names that APFS (checked on macOS 27), HFS+ or NTFS treat as another, protected name.
    #[test]
    fn another_spelling_of_a_protected_name() {
        expect(
            PathClass::Control,
            &[
                ".git ",
                ".git./config",
                ".git . ./hooks/x",
                ".git::$INDEX_ALLOCATION/config",
                ".git/config::$DATA",
                ".git/hooks./x",
                ".g\u{200c}it/config",
                "\u{feff}.git/config",
                ".git\u{ad}/config",
                ".git/con\u{200d}fig",
                ".git\0",
                ".vatra./journal.db",
            ],
        );
        expect(
            PathClass::Secret,
            &[
                ".\u{17f}sh/x",
                ".\u{df}h/x",
                ".\u{1e9e}h/x",
                ".\u{212a}ube/x",
                ".env.",
                ".env ",
                ".env::$DATA",
                ".env:stream",
                "id_r\u{17f}a",
                "a:b.pem",
                "GIT~1/config",
                "ENV~1",
                "env~1.loc",
                "SSH~1/id",
                "CREDEN~1",
                "GI1A2B~1",
                "file.txt/..namedfork/data",
            ],
        );
        expect(PathClass::StartsByItself, &[".pro\u{fb01}le", "po\u{fb06}-checkout", ".vscode /tasks.json"]);
        expect(PathClass::Ordinary, &["notes~", "a~b.txt", "release-1.0~rc1.tar.gz", "Photo~library/a"]);
    }

    #[test]
    fn git_files_that_can_start_a_program() {
        expect(
            PathClass::Control,
            &[
                ".git/commondir",
                ".git/gitdir",
                ".git/HEAD",
                ".git/objects/info/alternates",
                ".git/rebase-merge/git-rebase-todo",
                ".git/sequencer/todo",
                ".git/anything-new",
                "vendor/x.git/config",
                "vendor/x.git/hooks/update",
            ],
        );
        expect(PathClass::Ordinary, &[".git/MERGE_MSG", ".git/description", "x.git/README"]);
    }

    #[test]
    fn files_that_start_by_themselves() {
        expect(
            PathClass::StartsByItself,
            &[
                // hooks kept in the tree, wherever core.hooksPath points
                ".githooks/pre-commit",
                "githooks/x",
                "hooks/pre-commit",
                "tools/post-checkout",
                "pre-push",
                // git config that other config may include
                ".gitconfig",
                "team.gitconfig",
                "gitconfig",
                ".config/git/attributes",
                // agents and editors
                ".claude/settings.json",
                ".cursor/rules/a.mdc",
                ".codex/config.toml",
                ".gemini/settings.json",
                ".windsurf/x",
                ".zed/tasks.json",
                ".mcp.json",
                "a/mcp.json",
                "claude_desktop_config.json",
                ".claude.json",
                ".cursorrules",
                "CLAUDE.local.md",
                "GEMINI.md",
                "app.code-workspace",
                "x.sublime-project",
                ".dir-locals.el",
                ".vimrc",
                ".nvim.lua",
                ".config/nvim/init.lua",
                // shells, desktop, services
                ".bash_login",
                ".bash_logout",
                ".bash_aliases",
                ".zlogin",
                ".config/fish/config.fish",
                ".inputrc",
                ".tmux.conf",
                ".gdbinit",
                ".lldbinit",
                "Library/LaunchAgents/a.plist",
                "Library/LaunchDaemons/a.plist",
                ".config/systemd/user/a.service",
                "etc/systemd/system/a.timer",
                ".config/autostart/a.desktop",
                "etc/cron.d/x",
                "crontab",
                // Windows
                "Documents/PowerShell/Microsoft.PowerShell_profile.ps1",
                "Documents\\WindowsPowerShell\\profile.ps1",
                "AppData/Roaming/Microsoft/Windows/Start Menu/Programs/Startup/a.bat",
                "autorun.inf",
                // package managers and tool runners with scripts
                "bunfig.toml",
                ".yarnrc",
                ".yarnrc.yml",
                ".yarn/releases/yarn.cjs",
                ".pnpmfile.cjs",
                ".bundle/config",
                "mise.toml",
                ".mise.toml",
                "lefthook.yml",
                ".venv/lib/python3.13/site-packages/x.pth",
                "node_modules/.bin/tsc",
                // CI
                ".travis.yml",
                "azure-pipelines.yml",
                "bitbucket-pipelines.yml",
                ".drone.yml",
                ".buildkite/pipeline.yml",
            ],
        );
        expect(
            PathClass::Ordinary,
            &[
                "src/hooks/useThing.ts",
                "package.json",
                "Makefile",
                "build.rs",
                "src/startup/main.rs",
                "src/user/system.rs",
                "docs/autostart/notes.md",
                "profile.rs",
                "src/config",
            ],
        );
    }

    #[test]
    fn files_that_run_code_later_are_known() {
        for path in [
            "package.json",
            "build.rs",
            "sub/Cargo.toml",
            "Makefile",
            "setup.py",
            "pyproject.toml",
            "Rakefile",
            "vite.config.ts",
            "app/build.gradle.kts",
            ".envrc",
            ".github/workflows/ci.yml",
        ] {
            assert!(runs_later(path), "{path}");
        }
        for path in ["src/main.rs", "README.md", "package.json.md", "docs/makefile/notes.txt"] {
            assert!(!runs_later(path), "{path}");
        }
    }

    #[test]
    fn the_public_half_of_a_key_is_not_a_secret() {
        assert_eq!(classify("keys/id_ed25519.pub"), PathClass::Ordinary);
        assert_eq!(classify("keys/id_ed25519"), PathClass::Secret);
        assert_eq!(classify("keys/id_ed25519.pub.pem"), PathClass::Secret);
        assert_eq!(classify(".ssh/id_ed25519.pub"), PathClass::Secret);
        assert_eq!(classify("app/.env.pub"), PathClass::Secret);
    }

    #[test]
    fn more_secret_files() {
        expect(
            PathClass::Secret,
            &[
                "prod.env",
                ".env~",
                "server.pem.bak",
                "key.pem~",
                "id_dsa",
                "a.ppk",
                "a.jks",
                "a.tfstate",
                "a.tfstate.backup",
                "secrets.yml",
                "secrets.json",
                ".pgpass",
                "_netrc",
                ".vault-token",
                ".htpasswd",
                ".config/gh/hosts.yml",
                ".config/gcloud/x.db",
                ".password-store/a.gpg",
                ".cargo/credentials.toml",
                ".bash_history",
                ".zsh_history",
                "/proc/self/environ",
                "/etc/shadow",
                // a secret stays a secret inside a protected folder
                ".git/credentials",
                ".ssh/.git/config",
                ".vatra/x.pem",
            ],
        );
        expect(
            PathClass::Ordinary,
            &["example.env", "sample.env", "src/secrets.rs", "gh/hosts.yml", "env.ts", "src/environ", "src/shadow"],
        );
    }

    /// Asks the file system itself: every character it treats like a plain letter must fold to it.
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "a million file lookups, about 15 seconds"]
    #[allow(clippy::print_stdout, reason = "the count is the report of this check")]
    fn fold_knows_every_spelling_the_file_system_accepts() {
        let folder = tempfile::tempdir().unwrap();
        let mut names: Vec<String> = ('a'..='z').map(String::from).collect();
        names.extend(["ss", "ff", "fi", "fl", "st", "ffi", "ffl", "qz"].map(String::from));
        for name in &names {
            std::fs::write(folder.path().join(name), name).unwrap();
        }
        let (mut found, mut missed) = (0, Vec::new());
        for c in (0x80..=0x0010_ffff).filter_map(char::from_u32) {
            if let Ok(plain) = std::fs::read_to_string(folder.path().join(c.to_string())) {
                found += 1;
                if fold(&c.to_string()) != plain {
                    missed.push((c, plain));
                }
            }
            if folder.path().join(format!("q{c}z")).exists() && fold(&format!("q{c}z")) != "qz" {
                missed.push((c, "ignored".to_owned()));
            }
        }
        println!("{found} other spellings of plain names, {} unknown to fold", missed.len());
        assert!(missed.is_empty(), "{missed:?}");
    }
}
