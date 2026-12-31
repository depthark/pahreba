# 04 Core: agent loop, journal, crash recovery, undo

## 1. Recommendation

Build `pahreba-core` as a library the CLI embeds (no daemon in 0.1): a pure state machine that only emits requests, plus one hash-chained SQLite journal (rusqlite bundled, WAL, `synchronous=FULL`, `fullfsync=ON`) written before every effect. An effect runs only by consuming an `Intent`: a Guard `Permit` that exists only after a durable commit. After a crash, edits are reconciled by content hash and `run` is never repeated automatically. `edit` and `run` share one content-addressed blob store for undo; `run` with network or over a size cap is announced as irreversible.

## 2. Evidence

Spikes: `scratchpad/spikes/core` (M-series arm64, macOS 27.2, APFS).

- 1 KiB chained append (SQLite 3.55.0, rusqlite 0.44.0): NORMAL p50 0.016 / p95 0.049 ms; FULL 0.053 / 0.159 ms; FULL+fullfsync 3.0 / 4.1 ms. Open and verify 2000 events: 3 to 4 ms.
- Stripped LTO binary: empty 302 KB, with SQLite and sha2 2.13 MB (+1.8 MB). redb 5.0.1: 899 KB, but no SQL; its latency was not measured.
- 100 trials, 1700 `kill -9` under the intent/result protocol: 0 duplicated runs, 0 wrong edit counts, 336 runs ended "unknown". This does not test power loss.
- **`kill -9` of the parent does not stop a child**: the grandchild wrote its file afterwards. A supervisor that kills the process group on pipe EOF prevented it.
- 10,000 files (39 MB): `clonefile` of the directory 80 to 85 ms; per-file clonefile 1.6 to 1.9 s; plain copy 1.8 to 2.7 s; stat walk 28 ms; hashing all 0.6 s; deleting a clone 0.8 to 1.0 s. Git first `add` + `write-tree` 16.8 s, later 0.05 s.
- `man 2 clonefile`: "Cloning directories with these functions is strongly discouraged."
- Forging a `Permit` outside its crate fails with E0451; using it twice fails with E0382.
- `std::fs::File::lock` (no extra crate) is released when the holder gets `kill -9`.
- llama-server has `/tokenize`, `cache_prompt` and reports `cache_n` ([README](https://github.com/ggml-org/llama.cpp/blob/master/tools/server/README.md)).
- Linux timings, reflink on btrfs/XFS and its absence on ext4: **unverified** here.

## 3. Proposed contract

Dependencies: `guard` (leaf) <- `core` <- `sandbox`, `models` <- `cli`.

```rust
// pahreba-guard, #![forbid(unsafe_code)]
pub enum Effect { Read{path}, Search{..}, Edit{path, before: Hash, new: Vec<u8>}, Run{argv, cwd, net} }
pub struct Request { pub call: CallId, pub effect: Effect, pub context: Label }
pub struct Permit  { req: Request, profile: SandboxProfile }  // private; no Clone, no Deserialize
pub struct Pending { req: Request }
pub enum Verdict { Allow(Permit), Ask(Pending), Deny(Reason) }
pub fn decide(policy: &Policy, req: Request) -> Verdict;
impl Pending { pub fn approve(self, a: Approval) -> Permit; }

// pahreba-core
pub fn step(s: State, i: Input) -> (State, Vec<Command>);  // no IO; replay = fold
pub enum Command { CallModel(Prompt), Request(Request), Tell(UiEvent), Finish(Outcome) }
pub struct Intent { permit: Permit, seq: u64 }              // only Journal makes it
impl Journal { pub fn begin(&mut self, p: Permit) -> Result<Intent>; }
pub trait Executor { fn execute(&self, i: Intent) -> Outcome; }  // implemented in sandbox
```

The permit carries the exact action. This stops mistakes in trusted code, not hostile in-process code. Permits are never stored: after restart, decide and ask again.

```sql
CREATE TABLE event(seq INTEGER PRIMARY KEY, task TEXT NOT NULL, ts INTEGER NOT NULL,
  kind TEXT NOT NULL, label TEXT NOT NULL, payload BLOB,      -- NULL after purge
  payload_hash BLOB NOT NULL, prev BLOB NOT NULL, hash BLOB NOT NULL) STRICT;
```

Kinds: task_started, user_input, model_request, model_response, effect_requested, decision, approval, intent, result, snapshot, compaction, budget, undo, task_stopped, task_finished.

**Chain.** One global chain: `SHA256("pahreba.j1" || seq || ts || len,task || len,kind || len,label || prev || payload_hash)`, integers little endian. Hash stored bytes (no canonical JSON). Writers use `BEGIN IMMEDIATE`. The head is printed at task end and copied to `~/.pahreba/head`. **Honest limit:** without a secret key the chain proves internal consistency only. Anyone who can write the database can rewrite all of it. Truncation shows only against a head kept elsewhere. The real protection is that the sandbox denies read and write of `~/.pahreba`.

**Redaction and retention.** Replace known vault values and common token patterns before hashing (best effort). File contents and long outputs go to `~/.pahreba/blobs/<sha256>`, mode 0600, purged after 30 days or a size cap; hashes stay, so the chain still verifies.

**Recovery (intent without result).**

| Case | Action |
| --- | --- |
| model call | call again, count the cost |
| read, search | run again |
| edit, file hash = after | record "recovered" |
| edit, file hash = before | new Guard decision, then apply |
| edit, other hash | no write, report conflict |
| run | record "unknown", never repeat alone; show user and model; offer undo |

Labels are stored per event; context label after restart = join of the labels of events in context. Never recompute a label from content.

**Edit.** `read` returns a hash. `edit(path, expected_hash, old, new)`: hash must match, `old` must occur exactly once (LF input is converted if the file is CRLF), UTF-8 only, BOM kept. Write temp file in the same directory, copy mode, `sync_all`, rename, sync directory. Refuse symlinks and hard-linked files; say that xattrs and ACLs may be lost. No parser check in 0.1.

**Undo.** Restore only when the current hash equals the hash the action left behind; otherwise refuse and name the files (`--force` saves the current one first). Before `run`, walk the workspace and store new or changed files (size, mtime, ctime, inode) with `reflink_copy::reflink_or_copy` (0.1.35); after it, record the changed set. First backup about 2 s for 10k files, later about 30 ms plus changes. Gitignored paths are excluded and reported as not undoable. `.git` is restored as one unit. Proposed cap: 20,000 files or 500 MB.

**Limits and stop.** Steps, wall time and money (price of max output reserved before each call; local = 0) are journaled and checked before every model call and effect: warn at 80%, stop at 100%. Every `run` has a timeout. Each task holds a lock on `~/.pahreba/run/<task>.lock` containing its PID. `pahreba stop` signals only lock holders (SIGTERM, SIGKILL after 2 s); the supervisor kills children.

**Daemon.** None: process start was 10 to 20 ms. A daemon buys background tasks and phone approval, neither in 0.1. Keep the CLI talking to core only through serializable `UiEvent` and `Approval`; moving later then adds a socket transport without data migration (effort **unverified**).

**Small models.** Tool output to context: head and tail, at most 8 KB, with a blob reference for the rest. Count with `/tokenize`. Keep system prompt and tool schemas byte-identical (no clock, fixed order), history append only. Over 80% of the window, drop old tool bodies in one batch down to 60% and journal it, so the cached prefix breaks rarely.

## 4. Acceptance tests

1. `cargo test -p pahreba-core kill_anywhere`: 1000 random `SIGKILL`s with a fake model; no `run` executes twice, each edit applies once, every task finishes or reports "unknown".
2. `compile_fail` doctests: forging `Permit` (E0451), reusing it (E0382), calling `execute` with a `Permit`.
3. `pahreba journal verify` passes; after flipping one byte or deleting a row it exits 1 and names the seq; with `--head H` it detects a truncated tail.
4. `kill -9` of pahreba during `run "sleep 5; touch late"`: `late` does not exist after 7 s.
5. `pahreba stop` from a second terminal ends two running tasks and all children within 3 s.
6. Edit then undo restores byte and mode equality (LF, CRLF, BOM); after a manual change, undo refuses.
7. `run` that creates, changes, deletes and renames files, then `pahreba undo`: tree hash equals the start.
8. A fake secret in tool output appears nowhere under `~/.pahreba`.
9. Label of a resumed task equals the label before the kill.
10. CI bench: append p95 under 10 ms; `pahreba --version` under 50 ms.

## 5. Risks and cuts

- Cut first if late: undo for `run` (announce every `run` as irreversible). Also cut: parser check, three-way merge undo, redb, daemon, HMAC or signed chain.
- `run` undo is honest only if sandbox writes stay inside the workspace and temp. It also reverts edits a user made during the run.
- Conflicts to resolve: the spec's parser check needs `pahreba-code`, which is not a 0.1 crate; the spec's `pahrebad` and "start under 50 ms with the core running" assume a daemon; sandbox must own kill-on-parent-death (Linux `bwrap --die-with-parent`, **unverified**; macOS supervisor) and no-follow path opening; Guard must own labels of files the agent wrote.
