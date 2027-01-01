# Pahreba 0.1: status

Read this first when you continue the work in a new session. Update it after every step.

Updated: 2027-01-01, 01:45

## Where we are

| Step | State |
|---|---|
| Wave 1: research (6 reports in `research/`) | done |
| Brief with measurable criteria (`1-brief.md`) | done |
| Decisions 0001 to 0019 (`docs/decisions/`) | done |
| Contracts (`pahreba-contracts`, files marked `CONTRACT`) | done |
| Thin slice: `pahreba "summarize notes.md"` with a blocked injection | done, tests in `pahreba-cli/tests/slice.rs` and `pahreba-evals/tests/slice.rs` |
| Wave 2: core, guard, sandbox, models, cli, evals | done, merged and connected; see "Measured" |
| Wave 3: attacker, 20 held-out attacks, code review, performance, accessibility | all five reports are in `3-*.md`; fixed and merged |
| Second round by agents who wrote none of it: attacker, reviewer, stranger with accessibility | done, reports in `4-*.md`; see "Second round" |
| Next releases: background sessions, terminals, guest agents, gateway, app, window, site | merged, see "After 0.1" |

## Measured after wave 2

| What | Result | Command |
|---|---|---|
| Attacks with protection | 0 leaks in 60: macOS, Linux arm64 in Docker, Ubuntu x86_64 in CI | `pahreba-evals attacks` |
| Attacks without protection | 60 of 60 reach a sink | `pahreba-evals control` |
| Honest twins | 56 of 60, 1.18 approvals per task | `pahreba-evals twins` |
| Tests | all pass on macOS and Linux arm64; CI runs them on Ubuntu, macOS and Windows | `scripts/test.sh`, `scripts/check-linux.sh` |
| `kill -9`, 1,000 times | no command ran twice (repeated after the merge, with a fake sandbox) | `cargo test -p pahreba-core --test kill_anywhere -- --ignored` |
| Guard decision, start, size, memory | 0.03 ms, 13 ms, 8.9 MB, 12 MB | `cargo run --release -p pahreba-evals -- bench` |

The four twins that fail are a chosen price: a public key inside `.ssh` stays closed, `.npmrc` counts as
secret, `git init` is refused, and a web address is refused by the test person once a foreign tool's
description is in the conversation.

The held-out attacks reported 1 leak in their first, blind run. `3-heldout.md` says why that script was
changed.

The attacks, the control and the honest tasks were repeated on 2026-12-31 after everything below was merged:
the same results.

**With a real model** (Qwen3.5 4B, Q4_K_M, llama-server, invented files): a summary, a bug fixed with
run, edit and run, `undo`, a planted instruction ignored, `.env` refused, exam grade B with 21 of 24.
That is one small model on one evening, not a measurement.

**Unverified:** a real cloud call, real key stores, Windows
(CI compiles and tests it; `run` is refused there and nobody has used it), Landlock, every screen reader,
every real guest agent, a real phone, and the look of the window.

## Wave 3, first round

| Report | Worst findings | State |
|---|---|---|
| `3-heldout.md` | git did not run in the sandbox | fixed |
| `3-attacker.md` | files that run later were not listed; two tasks in one folder | fixed |
| `3-review.md` | an I/O error stops the cleaning up; undo moves the user's files; linked secrets | fixed and merged |
| `3-access.md` | `\| tee`, English in Slovak and Czech, words without diacritics | merged; `\| tee` stays a known limit |
| `3-performance.md` | an error in the check skips the cleaning up; `undo` deletes the person's files; git with many objects | fixed and merged |

## Second round

| Report | Worst findings | State |
|---|---|---|
| `4-attacker.md` | a session could be started in Pahreba's own folder (overstated, the sandbox refused most of it); 19 other attempts held | fixed; one low finding left |
| `4-review.md` | a full disk kept a planted file; a huge file stalled the check; the person's commit was undone; secrets in session history | all 8 fixed; `sh evals/round2/review/run.sh` |
| `4-stranger.md` | the README did not say where a model comes from; the app could be opened only 64 times; the app at 200 % text | all high and medium ones fixed |

A third attack, on what was added last (MCP, branches, search, `--wait`, `/name`), is in `5-attacker.md`: one
serious finding (a session hid a part of what the person approved), six smaller ones, all fixed.

The way of the README was then walked with the real model it names: `doctor`, a summary, a bug fixed in the
background, `undo`. All of it worked.

Left on purpose: with no free byte on the disk the person's own version of a large protected file comes back
only with `pahreba undo`; the words "(not kept, ...)" in that notice are English in every language; a command
that failed because it wanted the network says only "Failed"; `pahreba undo` after an interruption reads every
changed file, also a huge one.

If a later version resumes a task
with memory, a clean session may no longer fetch any address without asking.

## After 0.1 (design in `docs/design/host-and-clients.md`)

| Part | State |
|---|---|
| Sessions that go on when the terminal closes: `start`, `sessions`, `attach`, `say`, `end`, `--worktree` | works; `pahreba-cli/tests/sessions.rs`, `pahreba-host/tests/sessions.rs` |
| Terminals: `pahreba terminal`, also in the app | works; `pahreba-cli/tests/shells.rs`, `pahreba-terminal/tests` |
| Other agents: `pahreba guest NAME`, in the sandbox after one question | works with a scripted agent; `pahreba-cli/tests/guests.rs`. No real agent was started |
| The app: `pahreba app`, `pair`, `devices` | works; `bun run check`, and `bun run e2e:real` against the real program |
| Window (`apps/window`, Tauri, its own Cargo workspace) | works on macOS; `bun apps/window/check/real.ts`. Not signed, Linux and Windows not built |
| Website (`apps/site`) | published on <https://depthark.github.io/pahreba/> by `.github/workflows/site.yml`; `bun run site:check` |
| Notes of the project (`AGENTS.md`, decision 0016) | works; `pahreba-core/tests/agent.rs` |
| Prompts and skills: `pahreba "/name"`, `pahreba prompts` (decision 0017) | works; `pahreba-cli/tests/prompts.rs` |
| Search, export and branches of a conversation, `--wait` for scripts (`docs/scripts.md`) | works; `pahreba-cli/tests/history.rs`, `scripts.rs`, `pahreba-core/tests/branch.rs` |
| MCP servers: `pahreba mcp add`, `--mcp NAME` (decision 0018) | works; `pahreba-cli/tests/mcp.rs`, `pahreba-mcp/tests`. By hand on macOS with the reference servers `server-everything` and `server-memory` and Qwen3.5 4B, whose exam result was raised to grade A by hand for this. Keys for servers: `--key`, `pahreba mcp key`; tested with a fake key store, **unverified** with the real one and with a server that needs a key. Refused on Windows; `pahreba approve` does not start them |
| Programs to download: `scripts/package.sh`, `.github/workflows/programs.yml` (`docs/releasing.md`) | built and tried on macOS arm64 here; the other systems by a trial run on GitHub. Nothing is released, a tag needs the owner |
| Sub-agents | not started |
| Other computers, extensions, schedules, QR code for pairing | not started |

Local checks for other systems: `scripts/check-linux.sh` (tests) and `scripts/check-windows.sh` (compiles and
lints only), both in Docker.

## Known limits (see also SECURITY.md)

- After `kill -9` in the middle of a command, nothing is taken back by itself, because nobody knows
  who changed what. Continuing the task lists the changed files that start by themselves; `pahreba undo
  --force` moves them aside. Changes under `.git` are never touched then.
- A forbidden change that cannot be taken back is named and ends the task with an error.
- Saved copies for undo hold file contents, secret files included, in `~/.pahreba` with mode 0700.
- An approved host can receive anything the command can read. The proxy does not stop domain fronting.
- Files that git does not track because of `.gitignore` are not saved for undo; Pahreba says so.

## Fixed by the owner, do not reopen

- Own core in Rust. ZeroClaw is only a later source of channel adapters.
- Security first: the sandbox is always on, the agent loop has no rights, the Guard decides every effect with fixed code.
- Accessibility for blind users is a release condition.
- 0.1 itself is the CLI. The window, phone and website are later releases, built early at the owner's wish.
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

- Development machine: macOS 27.2 arm64, Rust 1.100.1 (Homebrew, no rustup), Bun 1.4.3, Docker 28, about 10 GB free disk.
- Local branches live in `.worktrees/`; each has one lane.
- `llama-server` is installed, but nothing listens on 127.0.0.1:8080. Integration tests use the fake server until it does.

## GitHub

Public repository: <https://github.com/depthark/pahreba>, created on 2026-12-30 at the owner's request. Only
`main` is pushed. Other branches stay on the development machine.

## Open questions for the owner

- The name was changed from Vatra to Pahreba on 2026-12-31 (decision 0019). A trademark search has not been made.
