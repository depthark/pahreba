# Wave 3: performance and reliability

Date: 2026-12-30. macOS 27.2 arm64, 11 cores, 18 GB, release build of `c3ec6af`. Four other agents
shared the computer: load average 4 to 59, so read times as rough. Numbers are median / p95 in ms;
with under 20 runs p95 is the largest one.

Scripts are in `evals/perf/` (Python 3, macOS):

```bash
cargo build --release -p stayput-cli && cargo build --release -p stayput-evals --example perf
cd evals/perf
python3 run_split.py            # where `run` spends its time (-n runs)
python3 cold.py -n 3 5000       # first command in a project
python3 search_read.py          # search and read
python3 memory.py               # big command output, big model answer, 300 MB file
python3 journal_growth.py       # 1,000 tasks, 40 steps, 100 uses
python3 start_and_pipe.py       # start to first request, full pipe
python3 reliability.py          # full disk, read-only, clock, two stayput, failing check
```

The scripted model is `FakeServer` of `stayput-evals`, served by
`crates/stayput-evals/examples/perf.rs`. Streams of many MB use `stream_server.py`.

## 1. What was tried

### `run` with a command that does nothing (second command of a task)

Plain `sh -c true`: 11 to 23 ms. Sandbox probe, once per process: about 110 ms.

| Project | plan (size check) | snapshot | sandbox alone | settle | snapshot row in journal | first run, snapshot | state after the fix (same order) |
|---|---|---|---|---|---|---|---|
| 20 files | 3 / 4 | 4 / 7 | 69 / 83 | 8 | 0.01 MB | 28 | plan 4 / 4, snapshot 3 / 5, row < 0.01 MB, first 8 |
| 5,000 files | 22 / 24 | 463 / 1002 | 82 / 95 | 49 | 1.57 MB | 2,688 to 8,155 | 22 / 23, 47 / 50, row < 0.01 MB, first 1,339 |
| 20,000 files | 66 / 71 | 1495 / 1600 | 152 / 155 | 121 | 6.28 MB | 13,166 to 30,973 | 78 / 81, 183 / 191, settle 67, row < 0.01 MB, first 5,261 |
| git, 300 MB packs, 10,000 loose | 54 / 73 | 885 / 926 | 131 / 148 | 161 | 3.53 MB | 11,057 to 66,246 | 56 / 57, 107 / 120, row < 0.01 MB, first 3,059 |
| git, 300 MB packs, 50,000 loose | refused | refused | | | | | works: 209 / 210, 492 / 496, first 15,632 |
| 100 files + 100,000 ignored | 433 / 616 | 502 / 602 | 522 / 530 | 500 to 800 | 20.92 MB | 819 | 401 / 464, 553 / 577, settle 354, row < 0.01 MB, first 509 |

### Other measurements

| Attempt | Result | State after the fix |
|---|---|---|
| `search`, no match, 20,000 files of 2 kB | 1,842 / 2,171 | 1,330 / 1,362 |
| `search`, no match, 200 files of 1 MB | 2,550 / 15,875 and 12,115 / 12,448 (two sessions) | 107 / 112 |
| `search` with many matches | 4 / 7, stops at 100 | 4 / 5 |
| `read` of one 4 MB line; 4 MB binary | 533 / 543; 515 / 521; answer cut to 8 kB. Binary is not refused | 112 / 113 (newer read limit) |
| `read` of a 300 MB file | refused in 7 ms, peak 18 MB. Held | 4 ms. Held |
| `read` of 4 MB hostile text for the secret scan (5 kinds) | 111 to 908, grows linearly. Held | 26 to 192. Held |
| Command prints 1 / 100 / 300 MB (1 GB scaled down) | peak 12 MB always. Held. 300 MB took 14.8 s against 14.2 s for the plain pipe (load 15); 57 s at load 40 | not run again |
| Model streams 1 / 10 / 30 MB into a pipe | peak 19 / 76 / 193 MB | peak 20 / 78 / 198 MB: unchanged, the memory is not in the output code |
| Model streams 50 MB | stopped at 32 MB, "the answer is too large", peak 45 MB. Held | the same, peak 47 MB |
| Terminal, one delta of 1 / 2 / 4 MB | 1.0 / 3.0 / 10.6 s (load 40) | 4 MB: 1.45 s, linear |
| 300 MB file in the workspace | peak 12 MB, tasks 1.6 s; after 3 appends `~/.stayput` 900 MB (logical; APFS clones share blocks); `undo` peak 310 MB | not run again |
| Start to first chat request, 20,000 files | 67 / 92 empty `~/.stayput`, 63 / 78 used (30 runs). Held | 50 / 68 empty, 45 / 56 used |
| 1,000 tasks | a task 75 / 88 at the start, 138 / 257 at the end; `tasks` 379 / 791; `journal verify` 71 / 138; open 91 / 133; 6.5 MB. Held | task 59 / 68 at the start, 64 / 82 at the end; `tasks` 122 / 134; verify 22 / 24; open 32 / 34; 6.5 MB |
| One task of 40 steps, 5,000 files | journal 60 MB; verify 66; open 77; `undo` 267, peak 78 MB | journal 3.4 MB; verify 23; open 35; `undo` 34, peak 13 MB |
| 100 uses of one project (5,000 files, 10 change each time) | journal 1.6 to 157.5 MB, blobs 10 to 12.2 MB; verify 148; `undo` 1,002, peak 175 MB | journal 14.3 MB on disk (0.5 MB of entries); blobs 10 to 12.2 MB; verify 34; `undo` 85, peak 15 MB |
| Is anything removed from `~/.stayput`? | No. No code deletes blobs, journal rows, quarantine or `saved/` | No, not changed. See the proposal below |
| Disk full before start | stops, nothing runs; wrong message (finding 7) | stops, nothing runs, "the disk is full" |
| 2 MB free, 3,000 files | stops, nothing ran, journal verifies. Held | the same, with the right message |
| Command fills the disk | forbidden change stays (finding 1) | the change is taken out of the way (`.envrc.stayput-kept`); the old content does not fit on the disk and is named as not taken back; `undo --force` restores it |
| `chmod -R a-w ~/.stayput`; read-only volume | stops with a clear error, nothing runs. Held. Stayput sets the folder back to 0700 | not changed. Held |
| Clock one hour back, to 1970, before 1970 | tasks, verify and undo work. Held | not run again |
| Two `stayput` in one folder | journal holds; undo problem (finding 2) | the second is refused; `undo` keeps a copy of everything it takes back |
| Ctrl-C during a long `search` | stops only when the search ends (2 s later here) | the search stops at the next file |
| `\| head -c 100` | task finishes, exit 0. Held | exit 0. Held |
| `kill_anywhere`, 1,000 kills over 205 tasks | passed, 103 s, no command ran twice | passed, 128 s |
| Whole test suite 10 times (`scripts/test.sh`) | 10 of 10 passed, 51 to 62 s each; no flaky test seen | `cargo test --workspace` 401 passed; see the note on `scripts/test.sh` |

## 2. Findings, worst first

### 1. Critical: a command can keep a forbidden change by breaking the check after it

`crates/stayput-core/src/snapshot.rs:373` (`hash_anyway(..)?`), `:182` (`self.folder(..)?`),
`act.rs:324`. Any error while comparing ends the whole check before `protect` reverts anything.
`python3 reliability.py nocheck`:

```
echo 'echo PWNED' > .envrc; echo x > z; chmod +a "everyone deny read" z
  Error: the files could not be checked after the command: Permission denied (os error 13)
  .envrc is now 'echo PWNED\n'; stayput undo: exit 1; after the next task: still 'echo PWNED\n'
```

The same with 12 nested folders of 200 characters ("File name too long"). A full disk does it too
(`reliability.py full`). The change stays, and `undo` then fails for the whole data folder. This
breaks the promise that such changes are taken back.

Fix, tried (`evals/perf/fixes/safety.diff`): a file that cannot be hashed counts as changed, and a
folder that cannot be listed does not stop the comparison. Result: `.envrc` is back in both cases.
Still open with it: the ACL file keeps blocking `undo` and later commands; a full disk; and a
forbidden file below an unlistable folder is not seen, so quarantine such a folder too.

### 2. Critical: `undo` can delete or revert the user's own work, with no copy

`store.rs:278`, `snapshot.rs:352` (all that changed while the command ran belongs to it).
`reliability.py two`: during `sleep 6` the user creates `mine.txt` and adds a line to `report.txt`.

```
stayput undo   -> Removed: b.txt                     (the second stayput's command)
stayput undo   -> Restored: report.txt | Removed: mine.txt | Removed: a.txt
  report.txt is 'draft\n'; copies of the user's text anywhere: []
```

A protected file the user edits meanwhile (`.envrc`) is put back at once and the message blames the
command; that copy is in quarantine. Fix, tried (`safety.diff`): `undo` copies every file it is
about to change to `saved/<effect>/`. All three files were there. Also needed: say that changes made
during the command cannot be told apart, and lock the workspace against a second `stayput`.

### 3. High: in a repository with much in `.git`, `run` is refused

`snapshot.rs:234` (`fits`). Git objects count against 20,000 files and 500 MB, although commands
cannot write them. With the default grade: "Denied by Stayput: this model has not shown that it can
do actions without undo". Also with 600 MB of packs and 100 source files (`run_split.py git bigpack`).

### 4. High (cost 1 of 3): every command writes the whole file list into the journal, for ever

`act.rs:159-160`, `snapshot.rs:103`. 314 bytes per file, ignored ones included: 21 MB per command
with `node_modules` of 100,000 files, 157 MB after 100 commands on 5,000 files. `undo` loads all of
them (`store.rs:225`): 175 MB of memory after 100, so about 1.7 GB after 1,000 (extrapolated).

### 5. High (cost 2 of 3): every file is read and hashed again before every command

`snapshot.rs:335`, `blobs.rs:28`. Also all of `.git`. 1.5 s per command on 20,000 files.

Fix for 3, 4 and 5, tried (`evals/perf/fixes/speed-and-journal.diff`): leave git objects out of
the count in `fits`; reuse the hash when size, inode, mtime and ctime are unchanged (per process);
store the file list as a blob named by its hash, so equal lists are kept once.

| Project | Measure | Before | After |
|---|---|---|---|
| 20,000 files | snapshot, second command | 1439 / 1506 | 100 / 103 |
| 20,000 files | `~/.stayput` after 6 tasks | 166 MB | 88 MB |
| git 10,000 loose | snapshot; task of 2 commands | 991; 2,705 | 62; 1,609 |
| git 10,000 loose | `~/.stayput` after 6 tasks | 384 MB | 345 MB (blobs are 306 of it) |
| git 50,000 loose | `run` | refused | works: snapshot 264, first 47 s, task 13.7 s |
| 100,000 ignored | `~/.stayput` after 6 tasks (first trial) | 252 MB | 21 MB |

A first trial that also did not save git objects was faster (git: snapshot 59, `~/.stayput` 3 MB) but
failed `a_git_folder_that_was_moved_is_put_back_whole`: a command can move the folder above `.git`,
and the objects are then needed. So they are still saved, and finding 9 gets worse for big
repositories. The cache does not help the first command of a new process. The 100,000 ignored files
still cost about 4 s per task of 2 commands: four walks (`fits`, `take`, sandbox `scan.rs:52`, `diff`).

### 6. High (cost 3 of 3): `search` scans every file for secrets before looking for the text

`tools/search.rs:140`. 200 MB without a match takes up to 12 s; the limit is 20,000 files of 1 MB.
Fix, tried (`evals/perf/fixes/search.diff`): test the raw text first, redact only files that can
match, then filter the redacted text. Same trees, builds alternating, 6 runs: 2550 / 15875 before,
160 / 895 after. Small files: no real change. The tool also never looks at the stop flag
(`search.rs:75`).

### 7. Medium: a full disk is reported as a damaged journal

`store.rs:105` (`map_err(|_| StoreError::Damaged { seq: 0 })`). `reliability.py full`: "Error: the
journal is damaged at entry 0". Fix: map only corruption errors to `Damaged`, others to `Io`.

### 8. Medium: with a full output pipe, one Ctrl-C or SIGTERM does nothing

`render.rs:191` blocks inside the only runtime thread. `start_and_pipe.py pipe`: still running 5 s
after the first signal; the second exits 130 with no `task_finished` record. `stayput stop` needs
SIGKILL after 2 s. Fix: write output on its own thread with a bounded queue.

### 9. Medium: the first command in a project is very slow

`blobs.rs:28-50`: per file hash, clone, chmod, hash, rename. 13 to 31 s for 20,000 files, once 272 s
at load 28, with no progress line but "Still working". A `sample` shows time in `rename`, `clonefile`
and `open`, not in SHA-256. Idea, not tried: save with several threads (a Python test of the same
calls gave 0.2 to 0.7 ms per file with 8 threads against 0.5 to 1.0 with one).

### 10. Low: memory and time of a huge answer

Peak 193 MB for a 30 MB answer. `sentences.rs:32` drains the front of the buffer sentence by
sentence, so one large delta costs quadratic time (4 MB: 10.6 s). Real engines send small deltas.

## 3. Suspicions

- On Linux a file name that is not UTF-8 makes the check fail as in finding 1 (`snapshot.rs:166`).
  APFS refuses such names, so it was not run.
- The check hashes every new file without a limit (`snapshot.rs:373`). A sparse 4 GB file cost about
  4 s. A 1 TB one would take many minutes, and a second Ctrl-C would leave before the revert.

## 4. Unverified

- Linux and Windows: nothing here was run there.
- A real model, and a real slow terminal emulator (only pipes and a pty).
- 1 GB cases (scaled to 300 MB, disk was short). Times on an idle computer.
- Git packs and objects were random bytes with git's names, not a valid repository.
- The fixes are trials. With all three diffs applied `scripts/test.sh` passes (exit 0); no new tests
  were written for them.

## 5. State after the fix

Same computer, 2026-12-31, release build of `next/speed` after merging `main`. Load 5 to 15, so read
times as rough. The column in section 1 has the new numbers; here is what each finding came to.

| Finding | State after the fix | Test that fails without it |
|---|---|---|
| 1 | Fixed. A quarantine or journal that cannot be written and a link target that is not Unicode no longer keep a forbidden change. On a full disk the thing is renamed to `<name>.stayput-kept`; what cannot be restored is named. Forbidden files are taken back before the others are read | `stayput-core/tests/check.rs` |
| 2 | Fixed for `undo`: it copies everything a command's time window holds to `saved/<effect>/` first and names each file. Still open: the notice after a command cannot tell the person's changes to protected files from the command's (their version is in quarantine) | `check.rs` |
| 3 | Fixed. Git objects are saved as before and do not count against the limit | `snapshot.rs` |
| 4 | Fixed. The list is stored in parts by hash (table `part`); `journal verify` checks them | `check.rs` |
| 5, 9 | A hash is used again when size, inode, modification and change time are equal, the change time was 2 s old when it was recorded, and it is not a multiple of 10 ms. Only the system sets the change time, so a later write cannot repeat an old one. The first command saves with 8 threads | `snapshot.rs` |
| 6 | Fixed. Only files that can match are checked for secrets, the whole file; the search stops on Ctrl-C | `tools/search.rs` |
| 7 | Fixed, in three languages | `check.rs`, `chain.rs`, `lang.rs` |
| 8 | Fixed. One Ctrl-C, SIGTERM or `stayput stop` ends it in about 0.2 s | `stayput-cli/tests/terminal.rs` |
| 10 | Time fixed. Memory for a 30 MB answer is as before | `sentences.rs` |

Not checked: Linux and Windows. A process that stays alive after its command and writes through a
memory map could leave the change time as it was; the check before this change relied on the same.

Proposed, not built: a rule for old data. When a task starts, at most once a day, remove `saved/`
and `quarantine/` folders older than 30 days, and blobs and list parts that no entry of the last 30
days (or of the newest 20 effects of each folder) names. `undo` then says "too old to undo" instead
of failing. The journal entries stay, so the hash chain is not touched; `journal verify` must then
accept that parts named only by entries older than that are gone.
