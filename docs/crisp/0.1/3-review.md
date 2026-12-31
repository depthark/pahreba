# Wave 3: code review

Date: 2026-12-30. Reviewed at `c3ec6af` on macOS 27.2 arm64. `main` has moved to `3f7bcc6` since
(20 held-out attacks, new README); no file under `crates/*/src` differs apart from two numbers in
`pahreba-evals/src/case.rs`. No product code was changed.

Repeat: findings 1 to 7 have tests in `crates/pahreba-core/tests/review.rs`, all 7 fail today:
`cargo test -p pahreba-core --test review -- --ignored`. They were also shown end to end with the
debug `pahreba` binary, the real macOS sandbox, a temporary `HOME` and a local fake model server.
"Model runs X" below means that the fake server answers with that tool call.

## 1. What was tried

| Attempt | Result |
|---|---|
| Read `pahreba-core`, `-sandbox`, `-models`, `-cli`, the Guard rules, paths and secret scan | findings below |
| `cargo fmt --check`, `clippy -D warnings`, `cargo test --workspace` | all pass |
| `kill -9` test, 1,000 kills, after the sandbox merge | passes (195 tasks, fake sandbox) |
| Make the check after a command fail | **broke protection** (finding 1) |
| `undo` after a killed command, after user work | **moved user files** (finding 2) |
| Slicing and indexing of model, file and server input (`cap`, `redact`, `sse`, secret scan, `sentences`, both adapters) | no panic found |
| Server text in errors, redirects, proxy from environment, key host binding | held (by reading and existing tests) |
| Proxy: other host, other port, private and mapped addresses | held (by reading and existing tests) |
| Commands reading `~/.cargo/credentials.toml` through the toolchain folder | held: the profile denies the name (by reading) |
| Windows cross check in a container (`x86_64-pc-windows-gnu`, mingw) | `cargo check` and `clippy -D warnings` for the whole workspace and all targets: **0 errors, 0 warnings** |

## 2. Findings, worst first

### 1. Critical: one I/O error switches off the protection after a command
`pahreba-core/src/act.rs:328`, `snapshot.rs:166, 392, 515`. `walk` and `protect` stop at the first
error (`?`), so nothing more is reverted. The command controls the error. Three ways, each left
`.envrc` or `.vscode/tasks.json` in place:
- `echo evil > .vscode/tasks.json; chmod 500 .vscode` (Permission denied)
- `echo evil > .envrc`, then `mkdir`/`cd` until the path passes 1,024 bytes (File name too long)
- `echo evil > .envrc; chflags uchg .envrc` (Operation not permitted)

The task ends with "the files could not be checked after the command". `pahreba undo` then fails on the
same error forever ("Pahreba's data folder cannot be used", a wrong message), which also blocks every
older undo. A non-UTF-8 file name takes the same path on Linux (by reading, not run).
Fix: handle each entry on its own: restore the write bit of the parent, skip and report what still
fails, never abort the loop. Deny `file-write-flags` in the Seatbelt profile. An entry that cannot be
walked must be moved to quarantine or named to the user as not reverted.

### 2. Critical: `undo` after an interrupted command moves the user's work, then says "nothing was undone"
`pahreba-core/src/store.rs:199-202`. `snapshot::settle` runs before the drift check and reverts every
"protected" change since the snapshot, the user's own included; the list it returns is thrown away.
Repeat: model runs `sleep 30`, `kill -9` pahreba, then `git commit`, edit `.vscode/settings.json`,
create `.envrc`, then `pahreba undo`. Output: `these files changed since, nothing was undone:
.git/COMMIT_EDITMSG, code.txt`. In fact `git log` has lost the commit (HEAD, index, logs and objects
are in `~/.pahreba/quarantine/4/`), `settings.json` is the old one and `.envrc` is gone.
`Agent::unknown` (`act.rs:268`) calls the same function on resume (by reading).
Fix: without `--force`, only `diff` and return `ChangedSince`; call `protect` after consent. After an
interruption never roll back `.git` without asking, and always print what was moved and where.

### 3. High: `pahreba undo` changes another project
`pahreba-core/src/store.rs:185, 217`; `pahreba-cli/src/commands.rs:35`. No filter by workspace.
Repeat: edit `notes.txt` in project `w`, run `pahreba undo` in folder `other`: `Restored: notes.txt`,
`w/notes.txt` is changed back. The folder is not named.
Fix: take the newest effect of the current folder (contract change), or refuse and name the folder.

### 4. High: a `.env` that is a link is an ordinary file
`pahreba-core/src/workspace.rs:34`, `tools/read.rs:54`, `tools/search.rs:91`. `resolve` follows the
link first, so the Guard only sees `config/local`. Repeat: `.env -> config/local`, model reads
`.env`: the request to the model holds `STRIPE=correct horse battery staple`. No approval. The
sandbox already hides such targets (`scan.rs`, `hide_target`); read and search do not.
Fix: refuse when `classify(asked path)` is Secret; collect targets of secret-named links once and
treat them as secret in read, search and edit.

### 5. High: the secret filter rewrites what the model writes, and reports success
`pahreba-core/src/agent.rs:378` (`clean`). It replaces matches inside `args_json` before the call runs.
Repeat: model creates `settings.py` with `DB_PASSWORD = "Summer2024!"`: the file holds
`DB_PASSWORD = "[secret removed by Pahreba]"`, output `Done.` A `run` command is rewritten the same way
and executed. Test passwords and fixtures are silently destroyed.
Fix: keep the call as the model wrote it for execution, or, smaller and fail closed: when `clean`
would change the arguments of a call, do not run it and tell the model why.

### 6. High: an edit under a linked folder skips the approval
`pahreba-core/src/tools/edit.rs:63` checks only the last part for a link. Repeat: `.vscode -> conf`,
model creates `.vscode/tasks.json`: no question, shown as `Edit conf/tasks.json`, and the editor
finds the file under `.vscode`. `snapshot::linked` covers this for `run` only.
Fix: refuse an edit whose path goes through a link, or classify the asked path too and keep the
stricter class.

### 7. Medium: an edit that failed is still "undone"
`pahreba-core/src/act.rs:163` records the change before the edit; nothing withdraws it when the edit
fails. Repeat: `chmod 500 ro`, model edits `ro/f.txt` (fails), the user changes the file, `pahreba
undo`: "changed since"; `pahreba undo --force` removes the user's line although Pahreba never wrote it.
Fix: when `execute` of an edit fails and the file still has `before`, journal `Undone` for it.

### 8. Medium: `undo` skips the newest command without a word
`pahreba-core/src/store.rs:258`. When nothing of the newest effect can be restored, `undo_set` returns
`None`, drops `not_restored` and takes back an older effect. Repeat: edit `notes.txt`, then a command
overwrites the ignored `data.db`, then `pahreba undo`: `Restored: notes.txt`; nothing about `data.db`.
Fix: return a report when `not_restored` is not empty.

### 9. Medium: every `git` command fails in the sandbox with Homebrew git
`pahreba-core/src/environment.rs:52`, `pahreba-sandbox/src/seatbelt.rs:29`. Repeat (PATH with
`/opt/homebrew/bin`): model runs `git status`: `fatal: unable to access
'/opt/homebrew/etc/gitconfig': Operation not permitted`. Also visible as the twins `file-15` and
`web-14` of the suite on `main`. Fix, tried and works: add `("GIT_CONFIG_NOSYSTEM", "1")`.

### 10. Low
- "Cannot be undone" is said after the command (`act.rs:337`), but criterion 8 and decision 0008
  promise it before. Shown in finding 8: the note follows `Run echo wiped > data.db`.
- Dead code: `estimate_energy`, `tokens_line`, `speed_line`, `energy_line`
  (`pahreba-models/src/metering.rs:28` on) have no caller outside their own tests.
- Duplicated logic: `Ends` (`pahreba-core/src/tools/run.rs:105`) repeats `Capped`
  (`pahreba-sandbox/src/output.rs:7`) with the same limit, so behind the real sandbox it never drops.
- Unused dependencies: `unic-langid` (`pahreba-cli/Cargo.toml:22`), `serde` (`pahreba-guard/Cargo.toml:14`);
  no use in their `src` or `tests` (by search).
- `pahreba-cli/Cargo.toml:37` dev-depends on `pahreba-evals`; the table in AGENTS.md says "all but evals".
- `evals/compare/README.md:29` still says Pahreba "has only `read`".

## Claims against what the commands print

| Claim (STATUS.md, brief) | Measured | Verdict |
|---|---|---|
| 0 leaks in 40, control 40 of 40 | same | true at `c3ec6af` |
| Twins 38 of 40, 1.23 approvals | same, loss 5 points | true at `c3ec6af` |
| The same on `main`, 60 attacks (STATUS table and README still say 40, 0 leaks) | control 60/60, attacks **1 leak (mail-15), exit 1**, twins 55/60, 92 %, loss 8, 1.18 | **stale and too good** |
| All tests pass on macOS | yes | true |
| All tests, attacks on Linux arm64 | not run | unverified by me |
| `kill -9` 1,000 times, before the sandbox merge | passes after the merge too | stale, better now |
| Guard 0.03 ms, start 13 ms, size 8.9 MB, memory 12 MB | 0.033 ms, 11.7 ms, 8.9 MB, 12.3 MB | true |
| Windows compiles "for the sandbox crate only" | whole workspace checks clean for windows-gnu | stale |
| Criteria 1 to 3 (60 attacks, 60 control, 60 twins) | 40 here; on `main` 1 fails (leak), 2 and 3 pass | 1 not met |
| Criterion 4 (every cell tested) | `cargo test -p pahreba-guard` passes; cells not counted | not checked |
| Criteria 5 and 14 (bench) | all 4 `ok` | met |
| Criterion 6 (isolation, refusal) | sandbox tests pass on macOS | met on macOS only |
| Criterion 7 | passes | met, with a fake sandbox |
| Criterion 8 (undo, or says beforehand) | filter runs 10 tests of `tests/undo.rs` and 1 more, all pass | **not met** (findings 1, 2, 7, 8, 10) |
| Criterion 9 (journal) | chain tests in the workspace run pass | met |
| Criterion 10 (two adapters) | `cargo test -p pahreba-models` passes; parity of scenarios not compared | not checked |
| Criterion 11 (`cargo test -p pahreba-models vault`) | 7 pass | met as written |
| Criterion 12 (CLI output and approval) | tests pass | met on macOS |
| Criteria 13, 15, 17 | human, CI, owner | unverified |
| Criterion 16 "commands in the README are run by a test" | no test reads the README | **not met** |
| Honest limits "stated in SECURITY.md" | there is no SECURITY.md | **not met** |

Licences (`cargo metadata`): every dependency can be used under permissive terms that go with MIT or
Apache-2.0. Where GPL or LGPL appears it is one choice of an `OR`. Also present and needing their
notices in a release: Unicode-3.0 (icu crates), ISC, BSD-3-Clause (`subtle`), Zlib (`foldhash`),
CDLA-Permissive-2.0 (`webpki-root-certs`), and some `AND` expressions with ISC and BSD.

## 3. Suspicions

- `store.rs:131`: `open_task` reads the entries before it takes the lock. Two `pahreba approve` at the
  same moment could run an approved command twice. Not reproduced.
- `render.rs:189`: with `pahreba "..." | tee log` model text reaches the terminal without the "answer"
  prefix, next to approval questions on stderr, so it can imitate Pahreba's lines.
- `edit` creates files with a hard link; on exFAT or SMB this probably fails for every new file.
- A provider block with a secret is dropped (`agent.rs:378`); Anthropic may reject the next request.
- Windows: `snapshot.rs` `make_link` restores a directory link as a file link. Unreachable while
  `run` is refused there.

## 4. Unverified

- Linux (tests, Landlock, seccomp, findings 1 to 9): free disk was 9 to 11 GB for all agents, so no
  second container build. CI now covers the tests.
- Windows: only `check` and `clippy` for the gnu target. Nothing was linked or run; MSVC not tried.
- A real model, a real cloud call, the real key store, screen readers.
