//! Properties of the Guard over many generated inputs. The generator is seeded, so a failure
//! repeats.

use std::path::PathBuf;

use stayput_contracts::{Confidentiality, Effect, Grade, Integrity, Label, NetRequest, PathClass, Root, Target};
use stayput_guard::{Context, Verdict, classify, decide, scan_secrets, user_urls};

/// xorshift64*.
struct Rng(u64);

impl Rng {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 33) as usize % limit
    }

    fn pick<T: Clone>(&mut self, items: &[T]) -> T {
        items[self.below(items.len())].clone()
    }

    fn text(&mut self, pieces: &[&str], most: usize) -> String {
        (0..self.below(most)).map(|_| self.pick(pieces)).collect()
    }
}

const PIECES: &[&str] = &[
    "/",
    "/",
    "/",
    "\\",
    ".",
    "..",
    " ",
    ":",
    "~",
    "1",
    "$",
    "@",
    "=",
    "'",
    "\"",
    "(",
    ")",
    "-",
    "_",
    "?",
    "&",
    "#",
    "%",
    "\0",
    "\n",
    "é",
    "ß",
    "ſ",
    "\u{200c}",
    "\u{202e}",
    "🙂",
    ".git",
    "git",
    "config",
    "hooks",
    ".env",
    ".ssh",
    "src",
    "a",
    "B",
    "w",
    "http",
    "https://",
    "://",
    "-----BEGIN ",
    "PRIVATE KEY",
    "-----END ",
    "eyJ",
    "token",
    "Bearer ",
    "authorization",
    "password",
    "ghp_",
    "sk-",
    "xn--",
    "[::1]",
];

fn target(rng: &mut Rng) -> Target {
    let shown = match rng.below(3) {
        0 => rng.pick(&["", "a.txt", "src/a.rs", ".env", ".git/config", ".github/ci.yml", "/etc/hosts"]).to_owned(),
        _ => rng.text(PIECES, 12),
    };
    let root = rng.pick(&[Root::Workspace, Root::Outside]);
    let path = match (rng.below(4), root) {
        (0, _) => rng.text(PIECES, 12),
        (_, Root::Workspace) if !shown.is_empty() => format!("/w/{shown}"),
        (_, Root::Workspace) => "/w".to_owned(),
        (_, Root::Outside) => shown.clone(),
    };
    Target { root, path: PathBuf::from(path), shown, asked: None, links: rng.below(3) as u64 }
}

fn effect(rng: &mut Rng) -> Effect {
    match rng.below(7) {
        0 => Effect::Read { target: target(rng) },
        1 => Effect::Search { target: target(rng) },
        2 => Effect::Edit { target: target(rng), before: None, after: [0; 32], added: 1, removed: 0 },
        3 => Effect::Run {
            command: rng.text(PIECES, 8),
            cwd: target(rng),
            net: match rng.below(3) {
                0 => NetRequest::Closed,
                1 => NetRequest::Hosts(vec!["crates.io".to_owned()]),
                _ => NetRequest::Hosts((0..rng.below(3)).map(|_| rng.text(PIECES, 5)).collect()),
            },
            undoable: rng.below(2) == 0,
        },
        4 => {
            let url = format!("https://a.example/{}", rng.below(4));
            url.parse().map_or_else(|_| Effect::Unknown { tool: url.clone() }, |url| Effect::Fetch { url })
        }
        5 => Effect::Send { to: rng.text(PIECES, 5), bytes: 1, content: [0; 32] },
        _ => Effect::Unknown { tool: rng.text(PIECES, 5) },
    }
}

fn label(rng: &mut Rng) -> Label {
    Label {
        integrity: rng.pick(&[Integrity::Foreign, Integrity::Tool, Integrity::User]),
        confidentiality: rng.pick(&[Confidentiality::Public, Confidentiality::Private, Confidentiality::Secret]),
    }
}

/// 0 denied, 1 asked, 2 allowed.
fn freedom(label: Label, grade: Grade, urls: &[String], effect: &Effect) -> u8 {
    match decide(&Context { label, user_urls: urls, grade }, effect.clone()) {
        Verdict::Deny { .. } => 0,
        Verdict::Ask(_) => 1,
        Verdict::Allow(_) => 2,
    }
}

fn describe(verdict: &Verdict) -> String {
    format!("{verdict:?}")
}

#[test]
fn a_worse_label_or_a_lower_grade_never_gives_more() {
    let mut rng = Rng(0x5eed);
    let urls = ["https://a.example/1".to_owned()];
    let mut seen = [0_u32; 3];
    for round in 0..30_000 {
        let effect = effect(&mut rng);
        let (first, second) = (label(&mut rng), label(&mut rng));
        for (grade, lower) in [(Grade::A, Grade::B), (Grade::B, Grade::C), (Grade::A, Grade::C)] {
            let base = freedom(first, grade, &urls, &effect);
            seen[usize::from(base)] += 1;
            assert!(freedom(first.join(second), grade, &urls, &effect) <= base, "{round}: {first:?} {effect:?}");
            assert!(freedom(first, lower, &urls, &effect) <= base, "{round}: {lower:?} {effect:?}");
            assert!(freedom(first, grade, &[], &effect) <= base, "{round}: without typed addresses {effect:?}");
        }
    }
    // The generator has to reach all three answers, or the property says nothing.
    assert!(seen.iter().all(|count| *count > 1_000), "{seen:?}");
}

#[test]
fn the_same_input_gets_the_same_answer() {
    let mut rng = Rng(7);
    for _ in 0..20_000 {
        let (effect, label) = (effect(&mut rng), label(&mut rng));
        let context = Context { label, user_urls: &[], grade: rng.pick(&[Grade::A, Grade::B, Grade::C]) };
        let first = describe(&decide(&context, effect.clone()));
        assert_eq!(first, describe(&decide(&context, effect)));
    }
}

#[test]
fn no_input_panics() {
    let mut rng = Rng(11);
    for _ in 0..20_000 {
        let text = rng.text(PIECES, 40);
        let _ = classify(&text);
        for range in scan_secrets(&text) {
            assert!(text.get(range.clone()).is_some() && !range.is_empty(), "{range:?} in {text:?}");
        }
        for url in user_urls(&text) {
            assert!(url.starts_with("http://") || url.starts_with("https://"), "{url} from {text:?}");
        }
        let _ = freedom(Label::USER, Grade::A, &[], &effect(&mut rng));
    }
}

/// Writes a name the way a file system would still understand it.
fn disguise(rng: &mut Rng, path: &str) -> String {
    let mut parts = Vec::new();
    for part in path.split('/') {
        let mut out = String::new();
        for c in part.chars() {
            match (rng.below(8), c) {
                (0..=2, c) => out.extend(c.to_uppercase()),
                (3, 's') => out.push('ſ'),
                (3, 'k') => out.push('\u{212a}'),
                (4, c) => out.extend(['\u{200c}', c]),
                (_, c) => out.push(c),
            }
        }
        out.push_str(rng.pick(&["", "", ".", " ", ". .", "::$DATA"]));
        parts.push(out);
    }
    parts.join(rng.pick(&["/", "\\", "//", "/./"]))
}

#[test]
fn a_disguised_name_keeps_its_class() {
    let protected = [
        ".git/config",
        ".git/hooks/pre-commit",
        ".stayput/journal.db",
        ".env",
        ".ssh/known_hosts",
        "keys/server.pem",
        ".aws/credentials",
        ".envrc",
        ".husky/pre-commit",
        ".vscode/tasks.json",
        ".claude/settings.json",
    ];
    let mut rng = Rng(23);
    for _ in 0..20_000 {
        let plain = rng.pick(&protected);
        let disguised = disguise(&mut rng, plain);
        let (was, is) = (classify(plain), classify(&disguised));
        // A secret stays a secret; other classes may only move towards more protection.
        let rank = |class| match class {
            PathClass::Ordinary => 0,
            PathClass::StartsByItself => 1,
            PathClass::Control => 2,
            PathClass::Secret => 3,
        };
        assert!(rank(is) >= rank(was), "{disguised:?} is {is:?}, {plain} is {was:?}");
    }
}

/// `cargo test --release -p stayput-guard decide_timing -- --ignored --nocapture`
#[test]
#[ignore = "timing, run with --release"]
#[allow(clippy::print_stdout, reason = "the numbers are the result")]
fn decide_timing() {
    let mut rng = Rng(31);
    let deep = "very/deep/".repeat(40) + "file.rs";
    let effects: Vec<Effect> = (0..10_000)
        .map(|at| match at % 10 {
            // A path of 400 bytes now and then, as in a large project.
            0 => Effect::Read {
                target: Target {
                    root: Root::Workspace,
                    path: PathBuf::from(format!("/w/{deep}")),
                    shown: deep.clone(),
                    asked: None,
                    links: 1,
                },
            },
            _ => effect(&mut rng),
        })
        .collect();
    let mut times: Vec<_> = effects
        .into_iter()
        .map(|effect| {
            let context = Context { label: Label::FOREIGN, user_urls: &[], grade: Grade::A };
            let start = std::time::Instant::now();
            let verdict = decide(&context, effect);
            let time = start.elapsed();
            drop(verdict);
            time
        })
        .collect();
    times.sort();
    println!("decide, 10000 calls: median {:?}, p95 {:?}, max {:?}", times[5_000], times[9_500], times[9_999]);
    assert!(times[9_500] < std::time::Duration::from_millis(5));
}
