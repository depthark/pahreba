# Vatra in scripts

This page is for macOS and Linux shells. A test runs every example on it against a scripted model.

## Ask and wait

`--wait` prints the answer on standard output. Everything else goes to standard error.

```sh
vatra start "summarize notes.md" --name notes --wait > answer.txt
cat answer.txt
vatra say notes "make it shorter" --wait
```

The session stays in the list and `vatra say` wakes it up again. A name that is taken gets a number,
for example `notes 2`. The first line on standard error says the name.

Do not wait twice at the same time for the same words in one session: both commands would get the first
answer.

## Exit codes

| Code | Meaning |
|---|---|
| 0 | Done |
| 1 | Error |
| 2 | A person has to decide. The session waits: `vatra attach NAME` |
| 3 | Done, but the person refused one action |
| 64 | The command line is wrong |
| 130 | Stopped with Ctrl-C |

```sh
code=0
vatra say notes "check it once more" --wait || code=$?
echo "vatra ended with $code"
```

## A script cannot approve anything

`--wait` never asks a question and reads nothing from standard input. Piping `yes` into it does
nothing. When a task needs a decision, the command ends with code 2 and the question stays open until a
person answers it at a terminal with `vatra attach NAME`. No option changes this.

## JSON lines

With `--json` each line of standard output is one object. The first names the session. The rest have the
same form as in a task without a session: `v`, `seq`, `task`, `type` and the fields of that type.

```sh
vatra start "count the files" --name count --wait --json
```

```json
{"folder":"/home/you/project","id":"ba1c55e0fd","name":"count","type":"session","v":1}
{"v":1,"seq":1,"task":"19b7d0f2a10-1f3c-0","type":"started","workspace":"/home/you/project","model":"scripted"}
{"v":1,"seq":2,"task":"19b7d0f2a10-1f3c-0","type":"text","text":"There are three files.\n"}
{"v":1,"seq":3,"task":"19b7d0f2a10-1f3c-0","type":"finished","exit":"done"}
```

## Several tasks at once

One folder holds one working task at a time. With `--worktree` each task gets its own Git branch in its
own folder next to the project, so they can run side by side.

```sh
vatra start "fix the tests" --name tests --worktree --wait > tests.txt &
first=$!
vatra start "update the docs" --name docs --worktree --wait > docs.txt &
second=$!
wait "$first"
wait "$second"
cat tests.txt docs.txt
```

## History

```sh
vatra sessions --json
vatra search "notes"
vatra search "shorter" --name notes
vatra export notes > notes.md
vatra export notes --json > notes.jsonl
vatra branch notes --back 1 --name notes-again
vatra end notes-again --remove
```

`vatra search` looks at what was said and done, in sessions that run and in those that are over. It does
not mind capitals or accents and shows at most 50 lines. It starts nothing.

`vatra branch` copies a conversation of Vatra's own agent into a new session, without your last
messages when you give `--back`. Files are not taken back. `vatra undo` works by folder as before.
