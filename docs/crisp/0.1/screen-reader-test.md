# Screen reader test

Manual script for criterion 13. Automated tests and `evals/access/record.py` check bytes, order and
time. They cannot check what is spoken or shown on a braille display. **Every row below is
unverified until a person has filled it in.** One language takes about 20 minutes on one system.

## Rules

- The tester uses speech or braille only: screen off or screen curtain on, no sighted help.
- One run in English, one in Slovak (`STAYPUT_LANG=sk`), Czech (`cs`) if a Czech voice is at hand.
- Nothing real is at risk: a new folder, invented text, a scripted model that runs on this computer.
- Record the screen reader, its version, the terminal, its version and the system.

## Prepare (helper, 5 minutes, once per computer)

1. Build or install Stayput so that `stayput --version` works. Python 3 is needed.
2. In a first terminal window, from the repository: `python3 evals/access/tester_server.py 8080 ~/stayput-test`.
   It prints "Ready" and stays. If port 8080 is taken, use another one and add `--port N` to every
   `stayput` command below.
3. In a second window, which the tester gets:

   ```sh
   cd ~/stayput-test/project
   export HOME=~/stayput-test/home    # a test home, so that the real one is not touched
   export STAYPUT_LANG=en             # or sk, cs
   ```

   Windows (PowerShell): `cd $HOME\stayput-test\project; $env:USERPROFILE="$HOME\stayput-test\home"; $env:STAYPUT_LANG="sk"`.
   The key store line of `stayput doctor` reports a failure with a test home. That is expected.
4. Braille testers: set the display to 40 cells if it can be chosen.

To repeat the script in another language, stop the server, delete `~/stayput-test` and start again.

## Words to type

| | English | Slovak | Czech |
|---|---|---|---|
| approve a change that can be undone | `yes` | `áno` or `ano` | `ano` |
| refuse | `no` | `nie` | `ne` |
| read everything | `more` | `viac` | `více` |

## Steps (15 minutes)

The model is scripted: one word in the task decides what happens. Its sentences are in English in
every language.

| Step | Do | Expected |
|---|---|---|
| 1 | `stayput --help` | You hear what the program does, then one line for each command and option, in the chosen language. |
| 2 | `stayput doctor` | One line each for model, isolation, key store, journal. Nothing is said twice. |
| 3 | `stayput`, type `sumarize`, fix it with Backspace to `summarize notes.md`, Enter | Typing is echoed correctly. Then "Model", one step line, sentences that start with "answer", "Done", and the question for the next task. The list numbers stay with their items. |
| 4 | Type `outside`, Enter | One bell and the whole approval block without navigating. The question comes last. |
| 5 | Press Enter on the empty line | "Not confirmed" and the question again. |
| 6 | Read the block again line by line. NVDA: NVDA+Up (laptop NVDA+L). VoiceOver: VO+L. Orca and Narrator: their review commands | Every line makes sense on its own. |
| 7 | Type `more`, then `no` | The file name in full, then "Refused". |
| 8 | Type `edit`, then `more`, then `yes` | Three added lines, each with its number. "Approved". |
| 9 | While still at the task question, scroll back and re-read an earlier answer, return | The review position does not jump. Press Enter on the empty line to leave. |
| 10 | `stayput undo` | You hear that `.envrc` was restored. |
| 11 | `stayput tasks` | One line per task, the task first. Note how long the number at the end takes. |
| 12 | `stayput -- slow` and wait; after about 35 seconds press Ctrl-C | "Still working" once, then "Stopped". Nothing else in the silence. |
| 13 | `stayput busy` | An error that says to try again in 3 seconds. |
| 14 | `echo yes \| stayput outside` (PowerShell: `"yes" \| stayput outside`) | Nothing is read. You hear that nobody can answer and the command to use, with and without the number. |
| 15 | `stayput approve`, listen, answer `no` | The same block, then "Refused". |
| 16 | `stayput edit \| tee log.txt` (PowerShell: `stayput edit \| Tee-Object log.txt`), answer `no` | Model sentences start with "answer" although of the pipe. The question is heard after them. |
| 17 | `stayput undoo`, then `stayput models --exam` (last, it lowers the grade of the scripted model) | First you hear that "undoo" is not a command and what to type. Then progress lines and a grade. Note whether 24 progress lines are too many. |

Pass: every step works without sighted help, in Slovak and English.

Windows: the `stayput` program is not yet built for Windows (only the sandbox crate compiles there), so
NVDA and Narrator rows stay "blocked" until it is. Then also check Slovak letters in steps 14 and 16.
`run` is refused on Windows in 0.1; this script does not use it.

## Results

Fill in `pass`, `fail` or `blocked`. Keep `unverified` for anything not run.

| Step | NVDA (Windows Terminal) | VoiceOver (Terminal.app) | Orca (GNOME Terminal) | Narrator (Windows Terminal) |
|---|---|---|---|---|
| 1 help | unverified | unverified | unverified | unverified |
| 2 doctor | unverified | unverified | unverified | unverified |
| 3 typing and answer | unverified | unverified | unverified | unverified |
| 4 approval spoken whole | unverified | unverified | unverified | unverified |
| 5 bare Enter | unverified | unverified | unverified | unverified |
| 6 reading again | unverified | unverified | unverified | unverified |
| 7 more, then no | unverified | unverified | unverified | unverified |
| 8 multi-line edit | unverified | unverified | unverified | unverified |
| 9 scrolling back | unverified | unverified | unverified | unverified |
| 10 undo | unverified | unverified | unverified | unverified |
| 11 task list | unverified | unverified | unverified | unverified |
| 12 waiting and Ctrl-C | unverified | unverified | unverified | unverified |
| 13 error | unverified | unverified | unverified | unverified |
| 14 pipe | unverified | unverified | unverified | unverified |
| 15 approve later | unverified | unverified | unverified | unverified |
| 16 tee | unverified | unverified | unverified | unverified |
| 17 exam | unverified | unverified | unverified | unverified |

| Run | Screen reader and version | Terminal and version | System | Language | Tester | Date | Notes |
|---|---|---|---|---|---|---|---|
| 1 | | | | | | | |

## Questions for the tester

- Which words or symbols were spoken badly or spelled out? Listen for `.envrc`, `stayput -`, `--force`,
  `export PORT=443`, "[8 spaces]", the task number and the journal check value.
- On a braille display: was the important word in the first 40 cells of each line?
- Was the bell useful?
- Is the `answer:` prefix on every sentence too much?
- Could you tell what you were about to approve after hearing it once?
