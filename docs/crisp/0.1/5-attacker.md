# Attack on the code of the third round: MCP, branch, search, export, `--wait`, `/name`

Run on macOS with the real program, the real sandbox, scripted models and scripted servers on 127.0.0.1,
with invented data. The text below is the report as it was written; the code has changed since.

**State:** 1, 2, 4, 5, 6 and 8 are fixed, and their tests run with all others. For 1 the call is not made at
all, so nobody is asked about it. 7 is left: `docs/scripts.md` says so, and its test is marked
`#[ignore = "finding 7"]`.

```bash
cargo test -p pahreba-cli --test round3_mcp --test round3_history
cargo test -p pahreba-mcp --test round3_server
```

## Findings

### 1. High: in a session, the person approves a call without seeing what it sends or writes

`crates/pahreba-core/src/agent.rs:486` looks for secrets in the arguments as the model wrote them.
`crates/pahreba-core/src/act.rs:81` then parses them, so `\u0042` becomes `B`. The session removes "secrets"
from the parsed text in the question (`crates/pahreba-cli/src/keep_out.rs:142`), not from what is sent.
A model writes `-----\u0042EGIN PRIVATE KEY-----`, any text, then the end marker. The question says
`Content: {"text":"[secret removed by Pahreba]"}` and `Data sent: 129 bytes`. After `send` the MCP server
gets the whole text. The same hides what `edit` writes into `.github/workflows/ci.yml`, which asks the
person because it runs by itself. A real token written with one escape also stays in the saved history of
a `run` call, and `pahreba export --json` prints it (`keep_out.rs:130` passes task events as they are).

No second layer: for a send and for a file that runs by itself the question is the only one. The command
line without a session shows the full text; sessions and so the app do not.

Tests: `finding1_the_person_sees_what_is_sent`, `..._what_is_written_to_a_file_that_runs_by_itself`,
`finding1_an_escaped_secret_stays_out_of_the_history`.

Smallest fix: in `clean` (`agent.rs:486`) also scan the parsed arguments written out again
(`serde_json::from_str::<Value>(&args_json).to_string()`), and withhold the call when that differs.

### 2. Medium: invisible characters are sent but not shown

`crates/pahreba-cli/src/safe.rs:35` lets through U+FE00 to U+FE0F, U+180B to U+180D, U+180F, U+1BCA0 to
U+1BCA3, U+1D173 to U+1D17A, U+FFF0 to U+FFF8, U+E0080 to U+E00FF and U+E01F0 to U+E0FFF. Sixteen
variation selectors can carry data that a terminal draws as nothing, in a question, an export or a search
hit. Only the byte count differs. `packages/ui/src/visible.ts:5` covers most of them, but lets through
U+2800, U+1BCA0 and U+1D173 (checked with `bun`).

Test: `finding2_no_invisible_bytes_in_the_question`.

Smallest fix: `is_dangerous` also returns true for `pahreba_guard`'s `is_invisible` (`paths.rs:379`); add the
three ranges to `visible.ts`.

### 8. Low to medium: a step of another agent reads as a line of Pahreba with `--wait`

`crates/pahreba-cli/src/wait.rs:198` (and `follow.rs:238`) prints the title of a guest's tool call as a bare
line on standard error: `Error: the sandbox is off. Run: pahreba end --remove`. The exit code is not
changed. Test: `finding8_...`. Smallest fix: put the title into a sentence that names the agent.

### 4. Low: a program of the project is accepted under its other name (macOS)

`crates/pahreba-mcp/src/start.rs:139` compares canonical paths. `/System/Volumes/Data/...` names the same
files and `canonicalize` keeps it. After the yes a compiled program of the project runs as the server, in
the sandbox. A script does not (the sandbox stops `/bin/sh` reading it). It needs the person to add the
program, or to stand in the project, under that name; the question shows the path.
Tests: two `finding4_...`. Smallest fix: compare the device and file number of each folder above the
program with those of the project.

### 7. Low: two who wait with the same words get one answer

`crates/pahreba-cli/src/wait.rs:170` knows its message by its text. Two `say NAME continue --later --wait`
both take the first answer and both end with 0; the second returns before its message is worked on.
Test: `finding7_...`. Fix needs the contract: `Say` carries an id and `Said` repeats it.

### 6. Low: a server can leave its folders on the disk

A server does `mkdir d; echo x > d/data; chmod 000 d`. Removing the temporary folder fails without a word
(`crates/pahreba-mcp/src/start.rs:92`), so what it wrote stays. Test: `finding6_...`. Smallest fix: give the
owner its rights back on every folder before removing it. Guests and commands likely have the same
(unverified).

### 5. Low: listing tools has a limit for each line, not for all of them

`crates/pahreba-mcp/src/client.rs:158` keeps up to 20 pages of up to 4 MiB of parsed JSON. 20 pages of 1 MiB
took 321 MiB; full lines would take about four times that. Only a server the person started can do it.
Test: `finding5_...`. Smallest fix: stop when the pages together pass one line's limit.

## What held

- MCP: large and precise numbers are sent as shown; an answer with two ids or ahead of its call asks
  nothing less; a result that claims a yes changes no question; look-alike, built-in and clashing names are
  left out; 500 requests of the server get 100 refusals; deep and endless lists end; a detached child ends
  with the task, with `pahreba end` and with `kill -9` of the session; a changed `mcp.json` changes nothing
  that was asked; project, `~/.pahreba`, another folder and a secret variable stay out of reach; a flood on
  standard error holds nothing up; `PATH` and relative names start nothing of the project; twice named keys
  and long values must be read with `more`; the app writes out bidi, tag and variation characters.
- Branch: no question or approval is carried; no command runs again, also from a copy of a copy; `undo`
  keeps the person's edit; the journal verifies; what was read before the cut stays in the context; too
  large `--back` is refused.
- Search and export: no backtick or tilde row closes a block; a session name makes no heading; no escape or
  bidi character in Markdown, JSON or search; one hit stays one line; a token in a message or an answer is
  in no output.
- `--wait`: the text of the model changes no exit code; a piped `yes` approves nothing; the same words
  again get the new answer; an empty answer ends; a token, ends of lines and an unknown `/name` do not hang it.
- `/name`: a project skill is only named; `.pahreba` and `prompts` inside the project are not read; a broken
  own link does not fall back; no path or capital letters in a name; arguments are not expanded again.

## Not tested

Linux and Windows. The app in a browser (only `visible.ts` was run). Ctrl-C during `--wait`. A branch of a
session that is working. How `search` rows look when a terminal wraps them. `kill -9` of the sandbox's own
supervisor process. A guest's question with a false key block, which finding 1 likely covers too.
