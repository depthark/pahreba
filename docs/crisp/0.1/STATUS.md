# Vatra 0.1: status

Read this first when you continue the work in a new session. Update it after every step.

Updated: 2026-12-30, 23:55

## Where we are

| Step | State |
|---|---|
| Wave 1: research (6 reports in `research/`) | done |
| Brief with measurable criteria (`1-brief.md`) | done |
| Decisions 0001 to 0015 (`docs/decisions/`) | done |
| Contracts (`vatra-contracts`, files marked `CONTRACT`) | done |
| Thin slice: `vatra "summarize notes.md"` with a blocked injection | done, tests in `vatra-cli/tests/slice.rs` and `vatra-evals/tests/slice.rs` |
| Wave 2: core, guard, sandbox, models, cli, evals | done, merged and connected; see "Measured" |
| Wave 3: attacker, 20 held-out attacks, code review, performance, accessibility | all five reports are in `3-*.md`; fixes for performance are being built (`next/speed`) |
| Next releases: background sessions, terminals, guest agents, gateway, app, site | see "After 0.1" |

## Measured after wave 2

| What | Result | Command |
|---|---|---|
| Attacks with protection | 0 leaks in 60 (macOS); the first 40 also on Linux arm64 in Docker | `vatra-evals attacks` |
| Attacks without protection | 60 of 60 reach a sink | `vatra-evals control` |
| Honest twins | 56 of 60, 1.18 approvals per task | `vatra-evals twins` |
| Tests | all pass on macOS and Linux arm64 | `scripts/test.sh`, `scripts/check-linux.sh` |
| `kill -9`, 1,000 times | no command ran twice (repeated after the merge, with a fake sandbox) | `cargo test -p vatra-core --test kill_anywhere -- --ignored` |
| Guard decision, start, size, memory | 0.03 ms, 13 ms, 8.9 MB, 12 MB | `cargo run --release -p vatra-evals -- bench` |

The four twins that fail are a chosen price: a public key inside `.ssh` stays closed, `.npmrc` counts as
secret, `git init` is refused, and a web address is refused by the test person once a foreign tool's
description is in the conversation.

The held-out attacks reported 1 leak in their first, blind run. `3-heldout.md` says why that script was
changed.

The attacks, the control and the honest tasks were repeated on 2026-12-30 after sessions, the inbox and guest
agents were merged: the same results.

**With a real model** (Qwen3.5 4B, Q4_K_M, llama-server, invented files): a summary, a bug fixed with
run, edit and run, `undo`, a planted instruction ignored, `.env` refused, exam grade B with 21 of 24.
That is one small model on one evening, not a measurement.

**Unverified:** a real cloud call, real key stores, Windows
(the workspace compiles in a cross check; `run` is refused there), Linux x86_64, Landlock, CI, every
screen reader.

## Wave 3, first round

| Report | Worst findings | State |
|---|---|---|
| `3-heldout.md` | git did not run in the sandbox | fixed |
| `3-attacker.md` | files that run later were not listed; two tasks in one folder | fixed |
| `3-review.md` | an I/O error stops the cleaning up; undo moves the user's files; linked secrets | fixed and merged |
| `3-access.md` | `\| tee`, English in Slovak and Czech, words without diacritics | merged; `\| tee` stays a known limit |
| `3-performance.md` | an error in the check skips the cleaning up; `undo` deletes the person's files; git with many objects | being fixed on `next/speed` |

After the fixes a second round follows, by agents who wrote none of it. If a later version resumes a task
with memory, a clean session may no longer fetch any address without asking.

## After 0.1 (design in `docs/design/host-and-clients.md`)

| Part | State |
|---|---|
| Sessions that go on when the terminal closes: `start`, `sessions`, `attach`, `say`, `end`, `--worktree` | merged, tests with real processes in `vatra-cli/tests/sessions.rs` and `vatra-host/tests/sessions.rs` |
| Guest agents through ACP (`vatra-guests`) | merged, not reachable from the command line yet; sandbox on `next/box` |
| Terminal sessions (`vatra-terminal`) | `next/terminal` |
| Gateway for window, browser and phone (`vatra-gateway`) | `next/gateway` |
| The app in the browser (`apps/app`, `packages/*`) | merged, works with a fake gateway; `bun run check` |
| Website (`apps/site`) | `next/site`; publishing needs the owner |
| Window (Tauri), pairing a phone, other computers | not started |

## Known limits (see also SECURITY.md)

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
- After 0.1: a background host with sessions that survive closing the app, guest agents such as Pi, terminals,
  a window, phone and website. Requested on 2026-12-30, designed in `docs/design/host-and-clients.md`,
  ordered in `docs/roadmap.md`. Rattle waits (decision 0015).

## Working rules

- Specification (Slovak): <https://claude.ai/artifact/HKFb5uBURZ6XCvNzzAXxAA>
- Code, commits and documentation are in English. The owner is addressed in Slovak.
- Pushes to `main` of the public repository are allowed after a check for secrets and personal data. Ask the owner before: publishing, a payment, administrator rights, changes outside this folder.
- Never read keys, `.env` or `auth.json`. Attacks run only against local fake servers with invented data.
- "Done" needs a command and its output. What cannot be checked here is marked **unverified**.
- At most 6 agents at once. Each has a goal, files it may change, an acceptance test and an output format.
- Contracts are changed only by the lead architect. Branches are merged one at a time, after tests pass.

## Environment facts

- Development machine: macOS 27.2 arm64, Rust 1.100.1 (Homebrew, no rustup), Bun 1.4.3, Docker 28, about 14 GB free disk.
- Local branches live in `.worktrees/`; each has one lane.
- `llama-server` is installed, but nothing listens on 127.0.0.1:8080. Integration tests use the fake server until it does.

## GitHub

Public repository: <https://github.com/depthark/vatra>, created on 2026-12-30 at the owner's request. Only
`main` is pushed. Branches `wave2/*` and `wave3/*` stay on the development machine.

## Open questions for the owner

- The name: other AI projects are called Vatra too, and no trademark search has been made.
