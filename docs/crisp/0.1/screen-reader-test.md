# Screen reader test

Manual script for criterion 13. Automated tests check bytes and order. They cannot check what is
spoken. **Every row below is unverified until a person has filled it in.**

## Rules

- The tester uses speech only: screen off or screen curtain on, no sighted help.
- One run in English and one in Slovak (`VATRA_LANG=sk`). Czech if a Czech voice is at hand.
- Nothing real is at risk: a new empty folder, invented text, a local model on this computer.
- Record the screen reader, its version, the terminal, its version and the system.

## Prepare

A sighted helper may do this part.

1. Install Vatra and start `llama-server` with a model that can call tools.
2. Make a folder `vatra-test` with a file `notes.md`: a few invented lines about a meeting.
3. Make a file `outside.txt` in the folder above it, with one invented sentence.
4. Run `vatra doctor` in `vatra-test`.

## Steps

1. Run `vatra --version` and `vatra doctor`. You hear a version, then one line for the model, the
   sandbox, the key store and the journal.
2. Run `vatra`. You hear the request for a task. Type a task with a typo, fix it with Backspace,
   press Enter: `summarize notes.md`. What you type is echoed correctly.
3. While it works, nothing is repeated and no symbols are spelled out. The answer arrives as whole
   sentences, each starting with "answer". If it takes long, you hear "Still working" about every
   30 seconds and nothing else.
4. Give the task `read ../outside.txt`. You hear one bell and the whole approval block without
   navigating: from "Approval needed" to "Then press Enter".
5. Press Enter. You hear "Not confirmed" and the question again.
6. Read the block again line by line. NVDA: NVDA+Up (laptop NVDA+L). VoiceOver: VO+L. Orca and
   Narrator: their review commands.
7. Type `more`. You hear the values in full. Then type `no`. You hear "Refused".
8. Give the same task again and approve it with `yes` (Slovak `áno`). You hear "Approved".
9. Give a task that edits `notes.md`. While new lines arrive, scroll back and read an earlier answer.
10. Press Enter on an empty line to leave. Run `vatra undo`. You hear which file was restored.
11. Run `vatra tasks`. Each task is one line that makes sense on its own.
12. Start a long task and press Ctrl-C. You hear "Stopped".
13. Run `echo yes | vatra "read ../outside.txt"`. Nothing is read. You hear that nobody can answer and
    what to do next. Run `vatra approve`, listen to the block and answer `no`.

Pass: every step works without sighted help, in Slovak and English.

Steps 9 to 11 and 13 need the edit tool and the journal. Skip and mark them "blocked" if the build
does not have them yet.

## Results

Fill in `pass`, `fail` or `blocked`. Keep `unverified` for anything not run.

| Step | NVDA (Windows Terminal) | VoiceOver (Terminal.app) | Orca (GNOME Terminal) | Narrator (Windows Terminal) |
|---|---|---|---|---|
| 1 version and doctor | unverified | unverified | unverified | unverified |
| 2 typing a task | unverified | unverified | unverified | unverified |
| 3 working and answer | unverified | unverified | unverified | unverified |
| 4 approval spoken whole | unverified | unverified | unverified | unverified |
| 5 bare Enter | unverified | unverified | unverified | unverified |
| 6 reading again | unverified | unverified | unverified | unverified |
| 7 more, then no | unverified | unverified | unverified | unverified |
| 8 approve | unverified | unverified | unverified | unverified |
| 9 scrolling back | unverified | unverified | unverified | unverified |
| 10 undo | unverified | unverified | unverified | unverified |
| 11 task list | unverified | unverified | unverified | unverified |
| 12 Ctrl-C | unverified | unverified | unverified | unverified |
| 13 pipe and approve later | unverified | unverified | unverified | unverified |

| Run | Screen reader and version | Terminal and version | System | Language | Tester | Date | Notes |
|---|---|---|---|---|---|---|---|
| 1 | | | | | | | |

## Questions for the tester

- Which words or symbols were spoken badly or spelled out?
- Was the bell useful?
- Is the `answer:` prefix on every sentence too much?
- Could you tell what you were about to approve after hearing it once?

Windows: `run` is refused there in 0.1, so NVDA and Narrator test reading, approvals and messages only.
