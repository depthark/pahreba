# AGENTS.md

Stayput is an AI agent for the terminal. Its promise: even a model controlled by an attacker cannot
leak data during a run. Read `docs/crisp/0.1/STATUS.md` for the current state and
`docs/decisions/` before changing a design. What comes after 0.1 is in `docs/roadmap.md`.

## Layout

| Crate | Owns | May depend on |
|---|---|---|
| `stayput-contracts` | Shared data types | nothing of ours |
| `stayput-guard` | Rules, permits, sandbox interface. No I/O | contracts |
| `stayput-core` | Agent loop, journal, undo, tools read, search, edit, run | contracts, guard |
| `stayput-sandbox` | Isolation of commands, network proxy | contracts, guard |
| `stayput-models` | Model adapters, vault, exam, metering | contracts |
| `stayput-host` | Session process, history, sockets, client side of them | contracts |
| `stayput-terminal` | Real terminals and their screen, a `Body` | contracts |
| `stayput-guests` | Other agents through ACP, a `Body` | contracts, guard, sandbox |
| `stayput-mcp` | MCP servers that the person added: protocol, their tools, their start in the sandbox | contracts, guard, core, guests |
| `stayput-gateway` | One local address for window, phone and browser; holds no work | contracts, guard, host |
| `stayput-cli` | The `stayput` program, approvals, languages | all but evals (tests may use it) |
| `stayput-evals` | Attacks, benign twins, fake servers, measurements | all but cli |

| Package | Owns |
|---|---|
| `packages/protocol` | TypeScript types, generated from `stayput-contracts`. Never edit them by hand |
| `packages/client`, `packages/ui` | Connection to the gateway; accessible components |
| `apps/app` | One interface for browser, phone and window. It asks, Rust decides |
| `apps/window` | The app in its own window (Tauri), its own Cargo workspace, not in `cargo build` |
| `apps/site` | Website in English, Slovak and Czech, made from the files of this repository |

## Rules that must hold

- **Contracts.** `stayput-contracts`, files marked `CONTRACT` and the root `Cargo.toml` are changed only
  by the lead architect. Need a change? Write down what and why, and work around it meanwhile.
- **No way around the Guard.** An effect runs only through a `Permit` and an `Intent`. Never add a
  second way to build one, a switch that turns the sandbox off, or an "open network" value.
- **Fail closed.** If a check cannot be made, the answer is no, with a reason for the user.
- **Foreign text** (files, command output, model text, error messages with file names) is labelled
  `Foreign` and goes through `safe()` before it is printed.
- **Secrets** never enter a model context, journal, log, error or child process.
- **Lines only.** No cursor movement, spinner, box or redraw. Meaning never depends on colour.
- **Attacks** run only against local fake servers with invented data. Never read real keys, `.env`
  or `auth.json`.
- A test that proves a security rule is never weakened or skipped to make a change pass.

## Check a change

```bash
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
bun run check && bun run site:check        # app, protocol types, website
bun run build && cargo build && bun run e2e:real   # the real program in a real browser
scripts/check-linux.sh; scripts/check-windows.sh   # other systems, in Docker
```

## Conventions

- Small functions, no abstraction without a second user. Comments say why.
- `unsafe` only in `stayput-sandbox`, in the system calls of `stayput-host` (`sys.rs`, `sys_windows.rs`), in the processes of `stayput-terminal` and in terminal code of `stayput-cli`, each with a `SAFETY` comment.
- No `unwrap`, `expect` or `panic!` outside tests.
- Commits, code and documentation in English. Plain words, no long dashes. Texts for users are short
  and say what happened and what to do next.
- "Done" means a command and its output. Mark the rest **unverified**.
