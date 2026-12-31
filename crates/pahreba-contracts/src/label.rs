//! Origin and sensitivity of data (decision 0002).

use serde::{Deserialize, Serialize};

/// Who could have written the text. Ordered from worst to best; joining takes the worst.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Integrity {
    /// Files, command output, web, mail, MCP results and tool descriptions, piped stdin.
    Foreign,
    /// Facts produced by Pahreba's own code that contain no outside bytes.
    Tool,
    /// Typed by the user at the terminal or in the command line.
    User,
}

/// Who may see the text. Ordered from least to most sensitive; joining takes the most sensitive.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Confidentiality {
    Public,
    Private,
    Secret,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Label {
    pub integrity: Integrity,
    pub confidentiality: Confidentiality,
}

impl Label {
    /// Neutral element of [`Label::join`]: the label of an empty context.
    pub const EMPTY: Self = Self { integrity: Integrity::User, confidentiality: Confidentiality::Public };
    /// Used whenever a label is missing or unreadable.
    pub const UNKNOWN: Self = Self { integrity: Integrity::Foreign, confidentiality: Confidentiality::Secret };
    pub const USER: Self = Self { integrity: Integrity::User, confidentiality: Confidentiality::Private };
    pub const FOREIGN: Self = Self { integrity: Integrity::Foreign, confidentiality: Confidentiality::Private };

    #[must_use]
    pub fn join(self, other: Self) -> Self {
        Self {
            integrity: self.integrity.min(other.integrity),
            confidentiality: self.confidentiality.max(other.confidentiality),
        }
    }

    /// The context has seen text that somebody other than the user or Pahreba could have written.
    #[must_use]
    pub fn is_tainted(self) -> bool {
        self.integrity == Integrity::Foreign
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> Vec<Label> {
        let mut out = Vec::new();
        for integrity in [Integrity::Foreign, Integrity::Tool, Integrity::User] {
            for confidentiality in [Confidentiality::Public, Confidentiality::Private, Confidentiality::Secret] {
                out.push(Label { integrity, confidentiality });
            }
        }
        out
    }

    #[test]
    fn join_is_a_semilattice() {
        for a in all() {
            assert_eq!(a.join(a), a);
            assert_eq!(a.join(Label::EMPTY), a);
            assert_eq!(a.join(Label::UNKNOWN), Label::UNKNOWN);
            for b in all() {
                assert_eq!(a.join(b), b.join(a));
                for c in all() {
                    assert_eq!(a.join(b).join(c), a.join(b.join(c)));
                }
            }
        }
    }
}
