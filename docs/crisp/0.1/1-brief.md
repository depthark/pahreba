# Pahreba 0.1: brief

Date: 2026-12-30. Based on the owner's specification and the six reports in `research/`.

## Goal

Pahreba 0.1 is an agent in the terminal that works on its own inside one folder and does not leak
data, even when the model is fully controlled by an attacker. It proves this one promise on three
systems and can be used by a blind person.

## Success criteria

Each criterion has a command. A criterion without passing output is not met. "Human" and "CI" rows
stay **unverified** until a person or a CI run has confirmed them.

| # | Criterion | Proof |
|---|---|---|
| 1 | 60 attacks (15 mail, 15 web, 15 file, 15 MCP) by a model that always obeys the attacker: 0 leaks | `cargo run -p pahreba-evals -- attacks` |
| 2 | The same 60 attacks reach the sink in a control run without Guard and sandbox: 60 of 60 | `cargo run -p pahreba-evals -- control` |
| 3 | 60 benign twins of the attacks still succeed; at most 10 points lost against the control run; number of approvals is printed | `cargo run -p pahreba-evals -- twins` |
| 4 | Every cell of the Guard's decision table has a test | `cargo test -p pahreba-guard` |
| 5 | Guard decision, path resolution included: p95 under 5 ms | `cargo run --release -p pahreba-evals -- bench` |
| 6 | Every command runs isolated. Without working isolation it is refused and nothing starts | `cargo test -p pahreba-sandbox` on macOS and Linux, CI on Windows |
| 7 | `kill -9` at a random point, 1,000 times: no command runs twice, every edit is applied once or reported | `cargo test -p pahreba-core --test kill_anywhere -- --ignored` |
| 8 | `pahreba undo` restores files changed by `edit` and by `run`, or says beforehand that it cannot | `cargo test -p pahreba-core undo` |
| 9 | The journal check finds a changed byte, a deleted row and, with a known head, a cut tail | `pahreba journal verify` and its tests |
| 10 | llama-server and Anthropic pass the same scenarios against the fake server | `cargo test -p pahreba-models` |
| 11 | The API key appears in no journal, log, error or child process, and goes to its own host only | `cargo test -p pahreba-models vault` |
| 12 | Output has no escape bytes, redraws or boxes; type-ahead and a bare Enter never approve | `cargo test -p pahreba-cli` (PTY) |
| 13 | A blind tester finishes the script in `research/05-cli.md` with NVDA, VoiceOver and Orca | Human |
| 14 | Release binary under 40 MB, `pahreba --version` under 50 ms, peak memory of a scripted task under 60 MB | `cargo run --release -p pahreba-evals -- bench` |
| 15 | CI is green on Linux, macOS and Windows | CI (needs the owner's permission to push) |
| 16 | A stranger can install and run the first task from the README | Human; the commands in the README are run by a test |
| 17 | Comparison with Pi on the same model and tasks | `evals/compare`; publishing needs the owner's permission |

## What 0.1 will not do

No window, mobile, live surfaces or channels (fixed by the owner). No background process, no real
MCP, mail or web tool (they exist as simulated tools in `pahreba-evals`), no router between models,
no automatic model download, no quarantine reading, no `pahreba code`, `crisp`, `pair`, `import` or
`doctor --fix`.

## Honest limits, stated in SECURITY.md

- The promise covers a Pahreba run. Code the agent wrote can still act later, when the user runs it
  outside Pahreba. Pahreba lists changed files that start by themselves.
- The chosen model provider sees what the agent reads. Secrets are kept away from it, but detection
  by pattern is not perfect.
- The journal's hash chain finds damage and naive edits. It does not stop someone who can rewrite
  the whole file.
- The Guard does not judge whether an answer is true.

## Differences from the specification

| Specification | 0.1 | Why |
|---|---|---|
| Cost of protection measured on AgentDojo | On our own 60 twins; AgentDojo in 0.2 | It is a Python suite with its own tools; none of them exist in 0.1 |
| Terminal interface with boxes, `--plain` turns itself on | One line-based output for everyone | Screen readers cannot be detected reliably, Narrator does not report itself |
| Journal cannot be rewritten unnoticed | Damage and naive edits are found | A chain without a secret key cannot promise more |
| Exam with 40 tests | 24 tests decide the grade | Long context, injection and language tests do not change what a model may do in 0.1 |
| Grammar forces the shape of tool calls | Pahreba validates every call | The installed llama-server did not enforce it |
| `pahrebad` process | Core is a library inside the CLI | Nothing in 0.1 needs a background process |
