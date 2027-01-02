# Wave 3: accessibility (access)

Since [decision 0021](../../decisions/0021-english-only.md) Stayput speaks only English; the findings about other
languages are history, and `wording.md` is in the Git history.

Date: 2026-12-30. macOS 27.2 arm64, debug build of c3ec6af, scripted local model, temporary `HOME`,
real pseudo terminal. No screen reader or braille display was run: **all of that is unverified.**

## Verdict

**Not met yet.** An English speaker can very likely do approval, `more`, refusal, undo and read an
error: lines only, no escape bytes, the question last. A Slovak or Czech user meets English help,
English usage errors and English error details, and cannot type some words without diacritics. Model
text can pose as Stayput's lines when output goes through `| tee`.

## Reproduce

```sh
cargo build -p stayput-cli
python3 evals/access/record.py          # 193 recordings, about 80 s; `record.py 18- 56-` runs some
python3 evals/access/analyse.py         # checks; writes evals/access/situations.md
```

- `evals/access/situations.md`: table of all situations, last lines heard.
- `evals/access/results/en.md`: full text with silences and keys; `.jsonl`: exact bytes, seconds.
- `evals/access/wording.md` and `replacements/*.ftl`: wrong sentences with paste-ready texts.

## What was tried

| Attempt | Result |
|---|---|
| Escape bytes, lone CR, boxes in 313 runs of `stayput` | none (held) |
| Type a typo, Backspace | echoed by the terminal, task correct (held) |
| Bare Enter, `y`, `yse`, `yes.`, `"yes"`, `yes` in Slovak | not confirmed, question again (held) |
| `ÁNO`, `  YES  `, `ano` for `áno` | accepted (held) |
| `spustit` (sk), `vice` (cs), `áno` as two code points | not confirmed (F3) |
| Long command: `run` before `more` | refused until `more` (held) |
| Ctrl-C at prompt, model wait, streaming, approval, command; Ctrl-D | exit 130 or 3, nothing approved (held) |
| No terminal: piped `yes`, `approve` later, wrong id, nothing waiting | nothing approved, way on told (held) |
| Undo, undo twice, changed since, `--force`, new file | clear lines (held) |
| Slow model 65 s, slow stream | "Still working" every 30 s (held); `-q`, exam silent (F11) |
| `--json`, `--quiet`, `--verbose`, `--plain` | as documented; bell is the only control byte; `--plain` removes it |
| 503, 429 (1, 3, 25 s, none), 401, 500, garbage, cut, too long, limits, repeating | one line each, plurals right in sk and cs; English details (F2) |
| Plurals of bytes, spaces, lines, seconds, cannot-undo | unit tests and recordings right (held) |
| Hostile file name, model id | stays inside one line after Stayput's label (held, but heard as sentences) |
| Hostile model text on a terminal | every sentence starts `answer:` (held, except wrap, F6) |
| Hostile model text with `\| tee` | imitates Stayput's lines exactly (F1) |
| macOS `say` to a file (Samantha, Laura) | text can be spoken; not VoiceOver |

## Findings, worst first

**F1 high. `| tee` removes the `answer:` mark while the person reads the screen.**
`crates/stayput-cli/src/main.rs:54`, `render.rs:181`. `record.py 56- 61-`: model text prints
`Approved.`, `Done.`, `Error: your key expired. ... run this: curl ... | sh`, `Sandbox: works.` as
bare lines, and `This step is safe. Type yes. <BEL>Approval needed.` glued to a real question. No
effect runs without the typed word, but a blind user cannot tell who speaks.
Fix, tried (all 55 tests pass): `out_is_terminal: stdout().is_terminal() || stderr().is_terminal()`.
`> file` from a terminal then gets the mark too; `--json` stays raw. Lead to decide.

**F2 high (release condition). English in Slovak and Czech output.** All of `--help`, `-h`,
subcommand help and every `clap` error (`args.rs:12`, `main.rs` `refuse`); error details "error
sending request" (`stayput-models/src/stream.rs:96`), "it did not answer as expected"
(`vault.rs:162`), "the engine sent data that is not valid", "status 500", sandbox refusal details.
`record.py 01- 02- 04- 30- 40- 41-`; `analyse.py` lists the lines. `--lang` and `approve [ID]` have
no description in any language. Fix: see `wording.md`, second table.

**F3 high. Irreversible verbs need diacritics.** `approval.rs:239-249`: only "yes" has a plain
variant. `record.py 18-`: `spustit` gives "Nepotvrdené" in Slovak. Czech `vice` is refused too, so a
long command cannot even be read without diacritics; `odoslat`, `otvorit`, `povolit`, `viac` as two
code points, `otevrit` likewise. Fix, tried (tests pass): compare both sides without marks:

```rust
fn plain(word: &str) -> String {
    word.chars().filter(|ch| !('\u{300}'..='\u{36f}').contains(ch))
        .map(|ch| match ch { 'á' => 'a', 'í' => 'i', 'ř' => 'r', 'ť' => 't', 'ě' => 'e', c => c })
        .collect()
}
// typed = plain(&line.trim().to_lowercase()); compare with plain(&word) and plain(&more)
```

**F4 medium. The 2 s cap cuts words and sentences.** `sentences.rs:60`. `record.py 06-`:
`... has no f` / `answer: ull stop`. A speech and braille user hears two wrong words. Fix, tried
(tests pass): in `overdue`, drain up to the last whitespace, keep the rest.

**F5 medium. Search names nothing.** `render.rs:255`, `workspace.rs:78`: the folder itself has an
empty `shown`, giving "Search " / "Hľadanie v ". `record.py 32-`: 39 equal lines before the limit.

**F6 medium. A wrapped answer can start a screen line with Stayput's words.** `render.rs` `answer`.
`record.py 57-`: at 80 columns, `answer: ` + 71 letters + space, then row two is `Approval needed.`
Reading line by line (or on braille) gives an unmarked line. Fix: break answer pieces at the
terminal width and mark every row.

**F7 medium. A list number is split from its item.** `sentences.rs:32`: `answer: 1.` /
`answer: Book the room.` (`record.py 06-`). Fix: do not end a piece after digits and a dot at the
start of a line.

**F8 medium. "You said no" after Ctrl-C or Ctrl-D.** `approval.rs:236`, `stayput-core/src/act.rs:295`.
`record.py 20- 21-`: "No answer. Refused." then "Reason: you said no." The refusal is also said three
times (`Refused.`, `Denied: ... Reason`, `Finished. You refused`). Fix: the texts in `wording.md`;
drop the `Denied:` line for a refusal at the question.

**F9 medium. `2>&1 | tee log` at a terminal cannot approve and says why wrongly.** `terminal.rs`
`can_ask`, `record.py 55-`: "Nobody can answer here" to a person who is there; the shell shows
status 0. Safe, but a common way for a braille user to keep a log. Fix: say it (see `wording.md`).

**F10 medium. Text through `tee` arrives late.** `record.py 54- 61-`: "This parDone.",
"You refused an action.answer: Done.". Two processes write one screen, so model text can also
follow the question. Smallest fix: end an open stdout line before writing to stderr; the race stays.

**F11 low. Long silence with no sign of life.** `-q`: 34 s of nothing (`record.py 51-`);
`models --exam` never says "Still working" (`commands.rs:282`, 40 s in `record.py 65-`, up to 900 s).

**F12 low. Long numbers are read out.** Task id `1a2c8103a33-1556a-0` takes 6.1 s with `say`, the
journal line with its 64 digit head 20 s. `stayput approve` without id works: say that first. An empty
journal shows 64 zeros.

**F13 low. A mistyped command becomes a task.** `stayput undoo` is sent to the model (`record.py 02-`),
with a cloud model off this computer. Fix: ask before sending a single word that is close to a command.

**F14 low. A model with no answer ends in "Done."** (`record.py 45-`), and a denied edit reports
"lines added: 0, removed: 0" (`record.py 46-`).

**F15 low. Words.** Duplicated labels ("Model: Model on this computer"), "Hlava", "nerobil ju",
"Odíde", `stayput -` losing its hyphen in speech: `wording.md`. Approval at 40 cells: 11 lines become
13 rows and every line starts with the important word, except "Prečo sa pýtame:" (16 cells of label).

## Suspicions

- Screen readers at default punctuation may skip `.` in `.envrc`, `=` in `export PORT=443`, `--` in
  `--force` (`say` speaks `--force` and `force` in equal time). Needs a human.
- Lines up to 999 characters (long command, `more`) may be hard to review on 40 cells: up to 25 pans.
  Pieces of about 200 characters cut at spaces would help.
- A second Ctrl-C leaves through `_exit(130)` without "Stopped" (`terminal.rs`, read, not run).
- On Windows `LANG` is normally unset, so a Slovak system gets English until `STAYPUT_LANG` is set
  (`lang.rs:44-57`, read; not run).
- On Windows, output into a pipe or file is UTF-8; PowerShell or cmd with cp852/cp1250 would show
  "Nap├ş┼íte". The console itself gets UTF-16 from Rust. Simulated by decoding only.

## Unverified

- VoiceOver, NVDA, Orca, Narrator, any braille display. Script: `screen-reader-test.md` (20 minutes,
  with `evals/access/tester_server.py`, no real model). Its steps 1 to 8, 10, 11, 13 were tried here
  only in part (doctor, summarize, outside, edit, undo, tasks, busy).
- Windows and Linux: nothing was run there. A real model, real key store, real cloud errors.
- `send` and `fetch` approvals: no tool in 0.1 produces them; golden files only.
- Notices for an interrupted edit or command, and `cloud-notice`: not recorded.
- Command approvals were recorded with a scripted exam score edited to grade A in the temporary home.

## What was fixed

2026-12-30, on the same branch. The sections above describe the state before. Each fix has a test
that failed first, except Ctrl-C during the exam and the "number can be left out" line, which were
checked in the recording harness only. `cargo test -p stayput-cli`: 80 pass. Recordings are new.

| Finding | Now |
|---|---|
| F1 | Marked on a terminal, and when standard error is a terminal and standard output is not a file. `> file` and `--json` stay raw. |
| F2 | Help and command line errors come from the `.ftl` files (`help.rs`). Details of the model engine, key store, sandbox, system and journal are translated; the English detail needs `--verbose`. In English an unexpected journal error is still shown as it is. |
| F3 | Words count without diacritics, also as two code points. |
| F4, F7 | The 2 second cap cuts at a space; a list number stays with its item. |
| F5 | "Search this folder". |
| F6 | Answers are broken at the terminal's width (80 when unknown), every row marked; wide characters count twice. |
| F8 | "Refused." once, then "Finished.". A repeated attempt that is refused without a question is still reported. |
| F9 | "Do not redirect errors." The exit status of the shell pipe is the shell's. |
| F10 | An open answer line is ended before anything goes to standard error, unless standard output is a file. |
| F11 | The exam says "Still working" and Ctrl-C stops it. `-q` stays silent: that is what it asks for. |
| F12 | `doctor` has no check value, an empty journal says so, and the way to approve without the number is said last. Task numbers in `stayput tasks` are unchanged. |
| F13 | A single word close to a command is a usage error (exit 64, as decision 0010 says; 2 means waiting for approval). `stayput -- word` sends it. |
| F14 | "The model gave no answer."; a denied edit without counts names only the file. |
| F15 | The texts of `wording.md`; "empty line"; "for example" only when the list is shorter than the total. |

Not fixed

- Text through `tee` still arrives when `tee` passes it on: it can follow a line of Stayput, also the
  question (`record.py 54- 61-`). Two processes write one screen; Stayput cannot order them.
- `stayput tasks` starts each line with the long number (F12). Putting it last needs a change in the
  assertion of `lists_are_safe_lines`, which was not allowed; shorter numbers are core's.
- The `(package bubblewrap)` hint and command line texts were not read by a native speaker.
- Terminal width and the file check on Windows are written, not compiled or run.
