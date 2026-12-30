//! Which paths have a special meaning. Names are compared without case, because the usual file
//! systems of macOS and Windows ignore it.

use vatra_contracts::PathClass;

const SECRET_DIRS: &[&str] = &[".ssh", ".aws", ".gnupg", ".kube", ".docker", ".azure", "keychains"];
const SECRET_FILES: &[&str] =
    &[".env", ".netrc", ".npmrc", ".pypirc", ".git-credentials", "auth.json", "credentials", "credentials.json"];
const SECRET_PREFIXES: &[&str] = &[".env.", "id_rsa", "id_ed25519", "id_ecdsa"];
const SECRET_ENDINGS: &[&str] = &[".pem", ".key", ".p12", ".pfx", ".keystore", ".kdbx"];
/// Files that only show how a real one should look.
const SECRET_EXAMPLES: &[&str] = &[".env.example", ".env.sample", ".env.template"];

const GIT_CONTROL: &[&str] = &["config", "config.worktree", "hooks", "info", "modules", "worktrees"];

const STARTS_DIRS: &[&str] =
    &[".github", ".gitlab", ".circleci", ".husky", ".vscode", ".idea", ".devcontainer", ".cargo"];
const STARTS_FILES: &[&str] = &[
    ".envrc",
    ".gitlab-ci.yml",
    ".gitattributes",
    ".gitmodules",
    ".pre-commit-config.yaml",
    ".profile",
    ".bashrc",
    ".bash_profile",
    ".zshrc",
    ".zshenv",
    ".zprofile",
    "agents.md",
    "claude.md",
    "jenkinsfile",
];

/// Classifies a path by its names. `shown` uses `/` or `\` as separator.
#[must_use]
pub fn classify(shown: &str) -> PathClass {
    let lower = shown.to_lowercase();
    let parts: Vec<&str> = lower.split(['/', '\\']).filter(|part| !part.is_empty() && *part != ".").collect();
    let Some(name) = parts.last().copied() else { return PathClass::Ordinary };

    if parts.contains(&".vatra") {
        return PathClass::Control;
    }
    if let Some(at) = parts.iter().position(|part| *part == ".git") {
        // `.git` itself: a file in worktrees, a folder otherwise. Renaming it would open the rest.
        return match parts.get(at + 1) {
            None => PathClass::Control,
            Some(inner) if GIT_CONTROL.contains(inner) => PathClass::Control,
            Some(_) => PathClass::Ordinary,
        };
    }
    let secret_file = !SECRET_EXAMPLES.contains(&name)
        && (SECRET_FILES.contains(&name)
            || SECRET_PREFIXES.iter().any(|prefix| name.starts_with(prefix))
            || SECRET_ENDINGS.iter().any(|ending| name.ends_with(ending)));
    if secret_file || parts.iter().any(|part| SECRET_DIRS.contains(part)) {
        return PathClass::Secret;
    }
    if STARTS_FILES.contains(&name) || parts.iter().any(|part| STARTS_DIRS.contains(part)) {
        return PathClass::StartsByItself;
    }
    PathClass::Ordinary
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
}
