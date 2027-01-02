# 0014 One repository, Rust and Bun, one direction

**Decision.** Rust owns everything that must be safe: agent, Guard, sandbox, host, network. TypeScript owns
what people see. Both live in this repository: a Cargo workspace in `crates/` and a Bun workspace in
`packages/` and `apps/`.

```text
crates/
  stayput-contracts, stayput-guard, stayput-core, stayput-sandbox, stayput-models, stayput-cli, stayput-evals   0.1
  stayput-host        session process, history, sockets, client                                    0.2
  stayput-terminal    real terminals and their screen                                              0.3
  stayput-guests      other agents through ACP, inside our sandbox                                 0.3
  stayput-gateway     one local address for window, phone and browser                              0.4
  stayput-net         connection to other devices; pairing is in the gateway                       later
packages/
  protocol          TypeScript types, generated from Rust, never edited by hand                  0.4
  client            connection to the host, reconnect, one state                                 0.4
  ui                accessible components                                                        0.4
  tools             checks and helpers for the workspace                                         0.4
  sdk               extensions                                                                   0.6
apps/
  app               one interface for window, phone and browser                                  0.4
  window            the app in its own window; its own Cargo workspace, because of Tauri         0.4
  site              website and documentation                                                    0.4
```

Rules against a mess:

1. A folder is created in the release that needs it, with its first user. No empty placeholders.
2. Dependencies go one way: `apps` -> `ui`, `client` -> `protocol` <- generated from `stayput-contracts`.
   `site` depends only on `ui`. CI checks it.
3. No rule about safety in TypeScript. A client asks, the host decides.
4. `cargo build` never needs Bun. Who wants only the terminal program never installs JavaScript.
5. One command checks each half: `scripts/test.sh` and `bun run check`.

**Why.** One change of the API touches both halves, and one repository keeps them the same. A single
interface for window, phone and browser is less work than three. Writing the core in TypeScript as well
would bring a runtime into the part that must stay small.

**Change it when** the window needs releases much more often than the core.
