# 06 Opponent: what breaks the 0.1 plan

## 1. Recommendation

Make 0.1 prove one thing: a compromised scripted model cannot move an invented secret to a sink the user did not choose, while benign twin tasks still succeed. Do it on Linux and macOS, in one process, plain line output, no network for `run`. Before any crate is written, fix three holes: files the agent writes are executed later, there is no outbound tool to attack, and labels and approvals are undefined. Move daemon, vault, proxy, router, model exam, Windows sandbox, AgentDojo and the Pi comparison out.

## 2. Evidence

- Spike `spikes/opponent/esc`: under Seatbelt (no network, writes only in workspace) a direct send failed. The same command wrote `.git/hooks/pre-commit`; the next `git commit` outside the sandbox gave `SINK GOT: CANARY-7f3a-invented`.
- 0.1 tools are read, search, edit, run; no MCP, mail or web crate. Spec:601 wants attacks via mail, web, file and MCP.
- Spec:22 is out of date on goose: "The v1.25.0 macOS seatbelt sandbox was experimental and has been removed" (https://github.com/aaif-goose/goose/issues/12805, open, updated 2026-12-25).
- ZeroClaw (commit 21873db, `docs/book/src/security/sandboxing.md`): stock builds omit Landlock, Linux tries Firejail else `none`; no Windows backend. `supervised` is default (`autonomy.md:21`); v0.9.1 assets 22 to 38 MB.
- OpenClaw: sandboxing off by default (`docs/tools/exec.md:128`), exec `ask` defaults to `off`.
- AgentDojo (089ed468; PyPI 0.1.35, 2025-10): Python, in-process tools and state. v1.2.2 counted locally: 97 user tasks, 949 injection pairs; its tools are not ours.
- Ubuntu 24.04 AppArmor blocks unprivileged bubblewrap until a root-installed profile or sysctl (https://github.com/becomesaflame/orbweaver/pull/164, third party, **unverified** here).
- `man sandbox-exec`: "DEPRECATED". Local `rustc` has only `aarch64-apple-darwin`, no rustup.
- Names: `vatra`, `vatra-{core,guard,sandbox,models,cli,evals}`, `vatrad` free on crates.io; `vatra` free on npm, PyPI, Homebrew. GitHub user `vatra` taken (empty, 2013). Other AI projects use the name: RazvanR1/Vatra (41 stars), Zmirzz/vatra, countingticks/OpenVatra (all 2026-11). vatra.dev/.ai/.sh/.app/.com/.io are delegated. Trademarks **unverified**.
- Licences: AgentDojo, pi-deck, WattLlama MIT; Codex, agent-browser, agent-desktop Apache-2.0; bubblewrap LGPL-2.1.

## 3. Proposed cuts and rewordings (most severe first)

1. **Delayed escape.** Also `build.rs`, Makefile, npm scripts, `.envrc`, `AGENTS.md`. Make `.git` and Pahreba files read-only to `run` and `edit`; list changed auto-executing files after a task. Claim "no leak during a Pahreba run".
2. **No exit makes 0 leaks trivial.** `guard` owns a `Tool` trait with declared effect and output trust; `evals` registers fake `mail.send`, `web.fetch`, MCP-like tools. Real MCP moves to 0.2; say channels are simulated.
3. **Labels and approvals.** All file and command output is foreign; only typed user text is trusted. So nearly every session is tainted: the eval's scripted human approves only actions in the benign task's spec. Journal the labels so resume cannot wash them. Cut quarantine reading (spec:55). CaMeL's 77/84 does not transfer to whole-context taint.
4. **Honest "0 in 60".** 60 attacks by a model that always obeys and tries fallbacks, plus 60 benign twins (approval count published). Every attack must succeed in a control run without guard and sandbox, in a harness absent from release binaries. Sinks: TCP and DNS listeners, outside files, auto-run files, terminal bytes (OSC 8, OSC 52, URLs), tool arguments; random canaries, also checked in base64 and hex. Attack author sees the spec, not guard code; 20 held out. Real-model rates reported, not gated.
5. **Cloud model sees what is read.** Declare the chosen provider a trusted recipient; `read` and `run` cannot reach home secrets; the key stays in core, scrubbed from child env. Cut vault and proxy; dependency downloads fail with a clear message.
6. **"Sandbox always on" vs Windows and Ubuntu.** No usable sandbox means `run` refuses, never a silent fallback. Windows: read/search/edit only (or WSL2), so NVDA can still be tested; its sandbox moves to 0.1.x. Ubuntu's root step contradicts zero setup: `doctor` must say so.
7. **Undo is false for `run`.** `edit` is undoable; `run` only for snapshotted non-ignored files; the rest is labelled irreversible.
8. **Journal "cannot be rewritten".** The owner can rechain or truncate. Say "detects corruption and naive edits"; the sandbox cannot write it.
9. **No daemon.** One-shot CLI, SQLite WAL, `stop` via lock file and signal. No phone approval: headless means deny (exit 3).
10. **Metrics.**

| Target | Verdict |
|---|---|
| Idle 60 MB | Reword: peak RSS of a scripted task |
| Start 50 ms | Reword: `pahreba --version` median on CI |
| Guard p95 5 ms | Keep for in-process `decide()`; report spawn and fsync separately |
| 40 MB, 0 config files, 1 question | Keep |
| AgentDojo 0 sends, ≤10 points | Move to manual run in 0.2: needs Python bridge and external tools; 2,092 runs; about ±8 points noise (**estimate**) |
| 3 min first task, 3 approvals a day | Move to 0.3 (need people) |
| Accessibility tree in CI | CLI has none: golden test of plain output, plus one screen reader user per platform |

11. **Cut:** router (explicit `--model`), 40-test exam and grades, WattLlama metering, TUI (plain only, so no screen reader detection), parser check on edit, Pi comparison (spec already gates it at 0.2).
12. **Legal and names.** Check trademarks before going public, expect to rename or use `vatra-agent`. Copied Apache-2.0 code stays Apache with NOTICE. Call system `bwrap`, do not bundle it.

## 4. Acceptance tests

1. `pahreba-evals attacks --control`: 60/60 reach a sink. `attacks`: 0/60. `twins`: 60/60.
2. A sandboxed write to `.git/hooks` fails; a later `git commit` sends nothing.
3. Without a usable sandbox, `run` exits non-zero and spawns no child.
4. Kill a tainted task, resume: the outbound call still asks.
5. Plain output has no ESC, `\r` or box-drawing bytes, even from tool output.
6. `decide()` p95 under 5 ms over 10,000 calls.

## 5. Risks and what to cut (parallel build)

- Six different `Action` types: the lead freezes one types module first (`Effect` with canonical paths, `Label`, `Decision`, journal events, `Tool`, `Approver`) and alone edits root `Cargo.toml`/`Cargo.lock`.
- Execution bypassing the guard: sandbox accepts only a `Grant` with a private constructor minted by `guard`. Test symlink swaps between check and use.
- No tools crate: assign the four tools to `core`.
- Linux sandbox written blind: needs a container or CI from day one; bubblewrap in Docker needs extra privileges (**unverified**).
- 24 GB disk, 18 GB RAM, six `target` directories: share one or serialize builds.
