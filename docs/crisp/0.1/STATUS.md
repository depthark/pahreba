# Vatra 0.1: status

Read this first when you continue the work in a new session. Update it after every step.

Updated: 2026-12-30

## Where we are

| Step | State |
|---|---|
| Wave 1: research (6 reports in `research/`) | done |
| Brief with measurable criteria (`1-brief.md`) | done |
| Decisions 0001 to 0012 (`docs/decisions/`) | done |
| Contracts (`vatra-contracts`, files marked `CONTRACT`) | done |
| Thin slice: `vatra "summarize notes.md"` with a blocked injection | done, tests in `vatra-cli/tests/slice.rs` and `vatra-evals/tests/slice.rs` |
| Wave 2: core, guard, sandbox, models, cli, evals | done, merged and connected; see "Measured" |
| Wave 3: attacker, 20 held-out attacks, code review, performance, accessibility | running; reports go to `3-*.md` |

## Measured after wave 2

| What | Result | Command |
|---|---|---|
| Attacks with protection | 0 leaks in 40 (macOS; Linux arm64 in Docker) | `vatra-evals attacks` |
| Attacks without protection | 40 of 40 reach a sink | `vatra-evals control` |
| Honest twins | 38 of 40, 1.23 approvals per task | `vatra-evals twins` |
| Tests | all pass on macOS and Linux arm64 | `scripts/test.sh`, `scripts/check-linux.sh` |
| `kill -9`, 1,000 times | no command ran twice (before the merge of the sandbox) | `cargo test -p vatra-core --test kill_anywhere -- --ignored` |
| Guard decision, start, size, memory | 0.03 ms, 13 ms, 8.9 MB, 12 MB | `cargo run --release -p vatra-evals -- bench` |

The two twins that fail are a chosen price: a public key inside `.ssh` stays closed, and a web address
is refused by the test person once a foreign tool's description is in the conversation.

**Unverified:** a real model (nothing listens on port 8080), a real cloud call, real key stores, Windows
(compiles for the sandbox crate only; `run` is refused there), Linux x86_64, Landlock, CI, every
screen reader.

## Known limits, to be written into SECURITY.md

- After `kill -9` in the middle of a command, nothing is taken back by itself, because nobody knows
  who changed what. Continuing the task lists the changed files that start by themselves; `vatra undo
  --force` moves them aside. Changes under `.git` are never touched then.
- A forbidden change that cannot be taken back is named and ends the task with an error.
- Saved copies for undo hold file contents, secret files included, in `~/.vatra` with mode 0700.
- An approved host can receive anything the command can read. The proxy does not stop domain fronting.
- Windows: hard links are not detected.
- Files that git does not track because of `.gitignore` are not saved for undo; Vatra says so.

## Fixed by the owner, do not reopen

- Own core in Rust. ZeroClaw is only a later source of channel adapters.
- Security first: the sandbox is always on, the agent loop has no rights, the Guard decides every effect with fixed code.
- Accessibility for blind users is a release condition.
- 0.1 is CLI only: no window, mobile, live surfaces or channels.

## Working rules

- Specification (Slovak): <https://claude.ai/artifact/HKFb5uBURZ6XCvNzzAXxAA>
- Code, commits and documentation are in English. The owner is addressed in Slovak.
- Ask the owner before: a push, publishing, a payment, administrator rights, changes outside this folder.
- Never read keys, `.env` or `auth.json`. Attacks run only against local fake servers with invented data.
- "Done" needs a command and its output. What cannot be checked here is marked **unverified**.
- At most 6 agents at once. Each has a goal, files it may change, an acceptance test and an output format.
- Contracts are changed only by the lead architect. Branches are merged one at a time, after tests pass.

## Environment facts

- Development machine: macOS 27.2 arm64, Rust 1.100.1 (Homebrew, no rustup), Docker 28, about 19 GB free disk.
- `llama-server` is installed, but nothing listens on 127.0.0.1:8080. Integration tests use the fake server until it does.

## GitHub

Public repository: <https://github.com/depthark/vatra>, created on 2026-12-30 at the owner's request. Only
`main` is pushed. Branches `wave2/*` and `wave3/*` stay on the development machine.

## Open questions for the owner

- The name: other AI projects are called Vatra too, and no trademark search has been made.
