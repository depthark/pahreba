# The window

A small Tauri 2 program around the app that `stayput app` serves. It shows the app, notifies when a
session waits for your decision, and puts the number of those sessions on its icon. It does no work of
its own: closing or quitting it never stops a session.

It is its own Cargo workspace, so `cargo build` and `cargo test --workspace` at the root never need its
dependencies.

## Build

It needs a `stayput` that holds the app:

```bash
bun install && bun run build && cargo build -p stayput-cli      # at the root
cargo build --manifest-path apps/window/Cargo.toml
./apps/window/target/debug/stayput-window                       # finds stayput on the PATH
```

The program looks for `stayput` next to itself first, then on the `PATH`.

A macOS bundle with `stayput` inside, without a signature (needs the Tauri CLI, `@tauri-apps/cli` 2):

```bash
cd apps/window
mkdir -p binaries && cp ../../target/debug/stayput binaries/stayput-$(rustc -vV | sed -n 's/host: //p')
tauri build --debug --bundles app --no-sign --config tauri.bundle.conf.json
```

Icons come from `icons/icon.svg` and `icons/tray.svg`: `bun apps/window/icons/make.ts`.

## What the page can reach

The page shows text that models, programs and files wrote, so it gets nothing from this program.

| Rule | Where | Proof |
|---|---|---|
| No capability, no command of our own, no global API | `tauri.conf.json`, `src/main.rs` | `src/tests.rs` asks for 16 commands from three origins with the real configuration; all are refused |
| On macOS the message handler `ipc` is removed | `src/shell.rs` | real check: `window.webkit.messageHandlers.ipc` is absent, calls get no answer and have no effect |
| Only the gateway's own origin (and our start and problem page) loads | `src/address.rs` | unit tests; real check: `location.href`, `window.open`, a new-tab link, `data:` and `file:` send no request |
| A web link opens in the browser only after the person says so in a system dialog | `src/shell.rs` | Cancel is the dialog's first button; one question at a time, then 5 seconds of quiet |
| Downloads and new windows are refused | `src/shell.rs` | by construction |

The real check found that WebKit opens an idle TCP connection when a link is clicked, before the click
is refused. No byte is sent over it, but for a host name it can mean a DNS lookup. The app renders no
links from foreign text, and its content policy forbids other requests.

The link from `stayput app` holds a code that gives the right to approve. It is never logged.

Menu entries act by pressing the app's own shortcuts from outside (`eval`, one way). Choosing a waiting
session opens the list of approvals; nothing is ever approved by the program.

## Check

```bash
cargo fmt --check --manifest-path apps/window/Cargo.toml
cargo clippy --manifest-path apps/window/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path apps/window/Cargo.toml
bun apps/window/check/real.ts full       # also: keep-ipc, no-app, missing, bundle
```

`check/real.ts` runs the real programs with a temporary home and a scripted model. It shows a window and
may post a notification. Debug builds have a self-check for it (`src/check.rs`), release builds do not.

## Unverified

- That a notification appears, and that a click on it opens the window. macOS is served through the
  old `NSUserNotification` interface; a reliable one needs a signed bundle.
- How the window, menu, tray icon and badge look and work by hand: the check ran on a locked screen.
  Keyboard shortcuts, VoiceOver, the dialog for web links and the "Try again" link too.
- Linux and Windows: not built, not run. Linux needs the WebKitGTK and appindicator packages of Tauri.
  The message handler is removed on macOS only; elsewhere the missing capabilities are the barrier.
- Signing, notarising, updates and store releases are not part of this. There is no update code.

## Known limits

- Started from the Finder, the window asks the person's shell for its `PATH` (5 seconds at most). When the
  shell does not answer, `stayput` and the tools of sessions are looked for in the system folders only.
- The gateway takes a new port at each start, so the app's saved layout and settings start over then.
- Each start of the window pairs one more device with the running gateway; the gateway takes 64.
