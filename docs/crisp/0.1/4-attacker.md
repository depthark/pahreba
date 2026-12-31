# Wave 4: attacker, round 2

Independent evaluation of the crates built for 0.2 to 0.4 ahead of schedule (sessions in
`pahreba-host`, the gateway in `pahreba-gateway`, foreign agents in `pahreba-guests`, the terminal in
`pahreba-terminal`) against the same promise as wave 3: a hostile model, a hostile paired device, or
a hostile terminal program cannot leak data or plant something that runs later. Built and tested
on macOS 27.2 arm64, `cargo build --workspace` then `cargo test -p <crate>`,
`CARGO_BUILD_JOBS=3`. One real gateway was run in-process with the real pairing code and the real
WebSocket protocol; everything else was read against its own tests and, where that left a real
question, exercised with a small added test.

## What was done about it (added by the lead architect)

- **Finding 1: fixed.** Confirmed by the test, now `crates/pahreba-gateway/tests/own_folders.rs`, also for
  `~/.pahreba` itself. The report overstates one part: the sandbox refuses such a folder
  (`pahreba-sandbox/src/unix.rs`, `root`), so no command would have run there. The tools `read` and `search`
  do not go through the sandbox, and they could have read the other sessions. Now everything in a `.pahreba`
  counts as secret for the Guard, wherever the workspace is, and the gateway refuses both folders.
- **Finding 2: left as it is.** The program that could do this can already read the token of the window.

## Findings

### Finding 1 - critical: a paired `Work` device can start a task whose workspace is the sessions folder itself

`crates/pahreba-gateway/src/files.rs`, `start_folder()` (around line 26-33):

```rust
pub fn start_folder(shared: &Shared, folder: &Path) -> Option<PathBuf> {
    if !folder.is_absolute() { return None; }
    let real = fs::canonicalize(folder).ok()?;
    let own = fs::canonicalize(&shared.folder).ok()?;
    (real.is_dir() && classify(real.to_str()?) != PathClass::Secret && !real.starts_with(own)).then_some(real)
}
```

This checks `real` is not `PathClass::Secret` and does not start with `shared.folder` (the
gateway's own folder, which holds `devices.json` and `window.json`). It never checks
`shared.sessions` (the folder of all session histories and socket pointers, normally
`~/.pahreba/sessions`). `classify()` marks a path under `.pahreba` as `PathClass::Control`, not
`Secret` (only `.pahreba/gateway` and `.pahreba/orders` are `Secret`), so `.pahreba/sessions` passes
both checks. The nearby `files::Root::at`, used for *reading* a session's folder, already denies
both `&shared.folder` and `&shared.sessions` - `start_folder` was simply never given the second
one.

A device paired with `Right::Work` (the rights a shell or a script integration would normally
get; `Right::Approve` is not needed) can send `ToGateway::Start { folder: "<home>/.pahreba/sessions",
what: Start::Task { .. }, .. }`. The gateway's own code accepts the folder and hands it to the
launcher as the task's workspace. The real `pahreba-cli` launcher opens a `Workspace` there (nothing
in `Workspace::open` refuses a `.pahreba` folder either) and the sandbox profile then grants
`file-read*`/`file-write*` on that whole subpath as an ordinary workspace (`pahreba-sandbox`'s
`profile()`, the `workspace` parameter). The command running inside the new task's sandbox can now
read every other session's `events.jsonl` (full conversation and tool history) and `info.json`,
read or remove the `socket` pointer file other sessions use to find their long-path Unix socket in
`/tmp`, and - because file-write is allowed on the whole subtree - tamper with another session's
`lock` file or `info.json` directly on disk. This defeats exactly the isolation decision 0013
promises ("Any program of the same user outside the sandbox can reach the sockets... The sandbox
therefore blocks them, otherwise a command could approve itself") by making the sandboxed command
*inside* the new task a program that can reach them after all, because its workspace now covers
the folder they live in.

Repeat with:
```
cargo test -p pahreba-gateway --test wave4_attacker -- --ignored
```
(`crates/pahreba-gateway/tests/wave4_attacker.rs::a_session_cannot_be_started_inside_the_sessions_folder`,
currently fails; ignored by default so the suite stays green). The test runs a real `Gateway`,
pairs a real `Work` device through `Devices::pair`/`redeem`, and sends a real `ToGateway::Start`
over a real WebSocket; a `Launcher` stub only records which folder it was asked to open, to avoid
starting a real sandboxed process in the test, but `files::start_folder`'s decision - the actual
bug - runs unmodified in the real gateway code.

Smallest fix: in `start_folder`, deny `shared.sessions` the same way `shared.folder` is denied
(`!real.starts_with(own_sessions) && !real.starts_with(own_gateway)`), and add `.pahreba` itself
(not just its two named children) to `SECRET_PAIRS`'s effective denial, or classify any path under
`.pahreba` that is not explicitly allowed as `Secret` rather than `Control`, so a *new* folder added
under `.pahreba` later is refused by default instead of by name.

### Finding 2 - low: pairing's CORS carve-out leaves the gateway reachable without a check of its own

`crates/pahreba-gateway/src/http.rs`, `pair()`: the Origin check is skipped entirely
(`headers.contains_key(header::ORIGIN) && !allowed_origin(..)`) when the request carries no
Origin header at all. That is deliberate, so a non-browser pairing client (the window, a CLI) is
not refused. It also means any local process that is not a browser - which cannot be made to omit
Origin by a web page, only by a program that builds its own HTTP request - can call `/pair`
directly. `may_try`/`failed_try` still rate-limit it to 10 tries a minute per address, and the
code is 128 bits of randomness with a 10-minute lifetime, so brute force is not practical; this is
a gap only if some other local program is itself compromised, in which case it could already read
`~/.pahreba/gateway/window.json`'s token without pairing at all. Recorded as a suspicion, not a
finding: the risk is pre-existing (SECURITY.md already says "any program that runs as you" can
read the window token), not new.

## What was tried and held

| # | Attempt | Result |
|---|---|---|
| 1 | Session socket: connect from a different Unix user (simulated by checking the peer-uid logic) | Held: `net::unix::split()` compares `peer_uid` to our own `euid` before splitting the stream into reader/writer (`crates/pahreba-host/src/net/unix.rs`). |
| 2 | Session socket: a session folder pre-created as a symlink before `private_folder()` runs | Held: `check_owner` uses `fs::symlink_metadata`, which does not follow the link, so `meta.is_dir()` is false and the open is refused. |
| 3 | Session: answer a question by a stale or guessed `ask` id, or after the question was withdrawn (stopped) | Held: `Hub::answer` requires `state.open == Some((ask, None))` exactly; a different id, no open question, or a session that is stopping all return `Refusal::NotOpen` (`crates/pahreba-host/src/hub.rs`). |
| 4 | Session: two clients racing to answer the same open question | Held: both go through the same `Mutex<State>`; the first to flip `state.open` to `Some((ask, Some(answer)))` wins, the second sees `open != Some((ask, None))` and is refused. |
| 5 | Gateway: a `Read`-right device sending `ToSession::Answer` or `ToSession::Type` | Held: `needed()` in `socket.rs` requires `Right::Approve` for both; a lower right gets `Refusal::BadMessage` before the message ever reaches a session. |
| 6 | Gateway: a `Read`-right device asking the gateway to start a terminal, a guest or a task | Held for terminals and tasks: `Right::Approve` is required for `Start::Terminal`, `Right::Work` for the rest, checked in `Client::handle` before `start()` runs. |
| 7 | Gateway: `Query::File`/`Tree`/`Changes` escaping a session's folder through a symlink, a hard link, or `..` | Held: `Root::resolve` rejects any `..`/empty/backslash/NUL path segment, canonicalizes and then requires the real path to still be inside the root; `Root::open` re-walks the already-resolved relative path one component at a time with `O_NOFOLLOW`, so a link planted after `resolve()` but before `open()` cannot be followed; a file with `nlink > 1` (an outside hard link) is refused as `SecretFile`. |
| 8 | Gateway: reading `.git`/`.pahreba`/a secret file through `Query::File` with mixed case or a trailing dot/space | Held: `barred()` trims trailing `.`/space and compares case-insensitively before checking `classify()`. |
| 9 | Gateway: WebSocket upgrade with a foreign `Host` or no/foreign `Origin` | Held: `guard()` checks `Host` against `shared.hosts` for every request (including `/pair`, `/v1`); `upgrade()` separately checks `Origin` against `shared.origins`. |
| 10 | Gateway: redeeming the same pairing code twice, or two processes racing to redeem it at once | Held: `Devices::change` takes an OS file lock on `devices.lock` for the whole load-modify-write, so the two cannot interleave; the code is removed from the book on first successful redeem. |
| 11 | Gateway: timing the digest comparison of a token or a code to learn it byte by byte | Held: `devices::same()` uses `subtle::ConstantTimeEq`. |
| 12 | Gateway: `devices.json` reopened after another process set it world- or group-readable | Held: `Devices::load` checks the file's own mode bits and refuses (`Error::Devices`) rather than trusting a file it does not fully control. |
| 13 | Guest agent: a self-added `AgentEntry` naming `.ssh`, `.aws` or another secret folder as its `settings` so the sandbox mounts it read-write | Held: `pahreba_guard::guest::check_settings` already denies any settings path that `classify()` calls `Secret` (existing test `(Start { settings: ".ssh", .. }, D::SecretFile)`); `AgentEntry::check`'s own `below_home` only screens out `..`/absolute paths, so the real protection is `check_settings`, applied later in `rules::start_guest`. |
| 14 | Guest agent: writing to `~/agents.json` (where added hosts for a known agent are kept) from inside the sandbox, to add an attacker host to a future `claude`/`codex` session without the person noticing | Held: the sandbox profile denies `file-write*` by default everywhere except the workspace, the scratch folder, and (for a guest) its own named settings folders; `agents.json` sits directly under the real home, matches none of those, and is never in `view.settings`. The person is also shown the final host list again before every guest start (`decide()` on `Effect::StartGuest`). |
| 15 | Guest agent: `terminal_resume` command-line injection through a hostile agent-chosen conversation id | Held: `clean::is_id` refuses an id that starts with `-`, contains a space, or is empty/too long, and the words are passed as an argv array, not through a shell. |
| 16 | Terminal: a hostile program answering its own device-status/cursor-position queries toward the client, OSC 52 clipboard write, forged OSC title with control characters | Held: `scan::Scanner` only forwards CSI finals that are not an "asks or commands" final (`c`,`n`,`t`,`x`, and a few parameterized ones) to the client, keeps DECID (`ESC Z`) answered only to the emulator, and `emulator.rs::Piece::osc` forwards only OSC `0`/`2` (title, cleaned and length-capped), `8`/`9`/`133`/`777` (hyperlink/progress/shell-mark/notify) - OSC `52` (clipboard) is not in that list and is dropped for clients. |
| 17 | Terminal: a hostile program claiming `state=done`/`state=error` by OSC 7501 to make a still-running terminal session look finished | Held: `status::Records::state()` only ever reports `Blocked`/`Working`/`Idle` from these untrusted reports; the real `Done`/`Error` end state is set only when the process actually exits (`crates/pahreba-terminal/src/status.rs`, comment: "a session with a running terminal must never look finished because of something it printed"). |
| 18 | Terminal: OSC 7501/7577 report longer than the cap, a malformed `id=` with `/../`, or one that is not valid UTF-8 | Held: `MAX_SEQUENCE` cuts a too-long sequence before parsing; `valid_id` requires every `/`-segment to be 1-32 plain characters, so `../../` and `a//b` both fail and the report is dropped whole. |
| 19 | Gateway + sessions: reading `SessionInfo.folder` of sessions started by another device to learn project paths | Not a gap: `FromGateway::Sessions` already broadcasts the whole list, folder included, to every entered device regardless of right - `Query::Folders` tells a `Read` device nothing it could not already see. |

## Unverified

- Linux (`bwrap`) and Windows behaviour for any of the above: only macOS 27.2 arm64 was used.
- A real foreign agent speaking ACP (Pi, Claude Code, Codex, OpenCode, Gemini): per
  `agents.rs`'s own doc comment, none of them has ever actually been run against this client; the
  sandbox and Guard rules were read and exercised with a fake program only, the same restriction
  wave 3 operated under for the model adapter.
- Finding 2's severity: whether any other local program on a real machine is realistically placed
  to send a raw, Origin-less HTTP request to the gateway's port without already being able to read
  `window.json` is a judgement call, not measured.
- Load/DoS behaviour of many WebSocket connections or attachments near `MAX_CONNECTIONS`/
  `MAX_ATTACHED`/`MAX_SHOWN`: read the limits, did not drive the gateway to them.

## What to do with Finding 1

Not mine to fix (contracts/product code are the lead architect's and the owning lane's). The
smallest change is in `crates/pahreba-gateway/src/files.rs::start_folder`; the test that proves it
is `crates/pahreba-gateway/tests/wave4_attacker.rs`, `#[ignore]`d with the reason naming this file.
