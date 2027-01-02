# Second round: the stranger and accessibility without a screen reader

Tested at commit `5cafb4f` (the same as `main` on GitHub that day), 31 December 2026. A scripted model,
temporary homes, invented files. No real agent was started.

**Could a stranger run it from the README? No.** The build works as written, but the README stops at
`model.gguf` and does not say where a model or llama.cpp comes from. With a model already at hand, yes.

## Times

| Step | macOS arm64 | Linux arm64 (`rust:1-slim-trixie`) |
|---|---|---|
| `git clone` (local copy) | 2 s | 3 s |
| `apt-get install git bubblewrap python3` | | 20 s |
| `cargo install --path crates/stayput-cli`, empty Cargo home, 3 jobs | 199 s | 214 s |
| `bun install`, `bun run build`, install again | 3 s, 2 s, 43 s | not tried |
| `bun run site:check` | 36 s, 90 passed | not tried |

## What works

- Approvals: the question is complete before the prompt, an empty line or `ye` is "Not confirmed",
  end of input and Ctrl-C refuse. A question answered in a second terminal is reported in the first.
- No colour and no cursor movement in Stayput's own lines, so `NO_COLOR` changes nothing. `--plain` removes
  the bell. At 40 and 80 columns the terminal wraps; nothing depends on the width.
- App: axe (WCAG 2.2 AA and best practice) found nothing in light and dark at 320, 768 and 1280 px on
  home, session, changes, new session, palette and terminal. No animation runs with reduced motion. Focus
  moves to the new heading after opening, and back after closing the palette and the stop dialog.
- Site: axe clean at 200 % text and forced colours, skip link first, no broken links.

## Findings, stranger

### High

**S1. No way to get from the README to a model.** `llama-server -m model.gguf` is the whole instruction.
Fix, replace the sentence and the last line of the block with: "You need Rust 1.95 or newer, llama.cpp
(on macOS `brew install llama.cpp`) and on Linux the package `bubblewrap`. Stayput needs a model that can
call tools. We have tried Qwen3.5 4B (about N GB, downloaded on the first start):" followed by the exact
`llama-server -hf <repository>:Q4_K_M` line that was used. The maintainer has to fill in size and name.

**S2. A refused command does not say why.** In Docker without namespace rights, `stayput run` (a command
`echo`) printed `Failed: Run echo hello > made.txt; ls`, then the model's "Ran it." and "Done.", exit 0.
Only `stayput doctor` says "the system does not allow isolation", with no next step. The same `Failed:` line
appears for a command that needs the network. Ubuntu 24.04 is likely affected (unverified).
Fix: `Failed: Run {command}. Reason: commands cannot be isolated here. Run: stayput doctor` and for the
network `Reason: commands have no network`. In the doctor line add "See SECURITY.md, Systems" and put
there what to allow on Ubuntu and in containers.

**S3. The app can be opened 64 times, then never again.** Every use of the link from `stayput app` adds a
device; the token lives only as long as the tab; nothing removes it. The 65th pairing got HTTP 403
(measured). `stayput devices` then lists 64 identical lines `browser on this computer: may do everything,
also answer the Guard`, all of them able to approve. Fix: a new browser pairing on this computer replaces
the older browser devices, or unused ones expire after a day. Until then the message must be: "Too many
devices. Run: stayput devices --remove \"browser on this computer\"", not "This code does not work".

**S4. `stayput terminal` erases its own instruction.** The bytes are `To leave: Ctrl-B, then D. ...` and
then `ESC[H ESC[2J`. The person is in a shell with a cleared screen and no visible way out. The same
happens on `attach`. Fix: clear first, then print the line, then draw the terminal below it.

**S5. One waiting question blocks the folder, and the advice stops everything.** With a session waiting in
a folder, `stayput "..."`, `stayput undo` and `stayput start` there fail with "another task is working in this
folder; wait until it ends or stop it with: stayput stop". `start` still prints "Working in the background"
and exits 0, and the session then ends with an error. `stayput stop` stops all sessions in all folders.
Fix: "Session {name} is working in this folder and waits for you. To answer: stayput attach {name}. To stop
only it: stayput end {name}". `start` should check before it reports success.

**S6. `stayput guest claude` with nothing installed reports success.** It prints "Working in the
background: claude" and exits 0. Only `stayput attach claude` says "claude-agent-acp is not installed".
The README says "the agent and its adapter" but names no adapter. Fix: check the two programs before
starting, exit 1, and say what to install. Name the adapters in the README.

### Medium

**S7.** `stayput summarize README.md` (quotes forgotten) prints "Unknown argument: README.md". Add: "A task
of several words goes in quotes: stayput \"summarize README.md\"".

**S8.** With Rust from Homebrew, `~/.cargo/bin` is often not on `PATH` (it was not here), so `stayput` is
"command not found". Add to the README: "If the shell does not find `stayput`, add `~/.cargo/bin` to PATH."

**S9.** `stayput end name` on an ended session prints "Stopped: name" again. `stayput say name "..."` after
`end` prints "Sent to" and starts the session again. Use the existing text "{name} has already ended", or
say in the help that `say` wakes an ended session.

**S10.** A session the person stopped with `stayput stop` is later listed as "ended with an error"
(`failed` in the app). List it as "stopped".

**S11.** `stayput terminal </dev/null` says a terminal can only be shown in a terminal, and still leaves a
shell running as session `terminal`. Check for a terminal before starting.

**S12.** `stayput end wt --remove` leaves the folder `repo.worktrees/196496` and the branch `stayput/196496`
without a word, and the number does not tell which session it was. Use the session name in both and print
"The folder {folder} and the branch {branch} are kept."

**S13.** README links STATUS.md as "current state and known limits". It is out of date: it says guest
agents cannot be reached from the command line and lists merged work as branches. Update it before
strangers come.

**S14.** `docs/crisp/0.1/screen-reader-test.md`, step 12, `stayput slow`: the program answers "slow is not a
command. Did you mean: stayput stop". Write `stayput -- slow`.

### Low

- S15. `stayput doctor`: the model and key lines have no label ("the key store of the system cannot be
  used..."). Write "Model: ..." and "Keys: ...". For a local model add "Only needed for a cloud model."
- S16. `stayput undo` printed "Removed: made.txt" and then "Moved aside: made.txt". One line: "Removed:
  made.txt. A copy is kept in {folder}".
- S17. `start --worktree` outside git prints Git's "fatal: not a git repository (or any of the parent
  directories)". Say "--worktree needs a Git repository."

## Findings, accessibility

### High

**A1. App at 200 % text, 320 px: the page scrolls sideways (567 px).** "Approvals" and "Commands" are off
screen and session names shrink to "h..." and "c...". Measured with the browser's default font at 32 px.
Fix: let the bottom bar wrap to two rows and let the name and state of a row wrap.

### Medium

- A2. App at 200 % text, 1280 x 800: the history of a session is a strip of one cut line between the
  header and the message box. Let the whole pane scroll, or limit the box to a third of the height.
- A3. App: when a question is answered or its session stopped elsewhere, the card vanishes. Nothing is
  announced and focus falls on the whole "Approvals" group without a visible ring. Announce "The question
  in {name} is no longer open" and focus the next heading.
- A4. `stayput terminal` and `attach` to a terminal redraw the screen, about 20 blank rows read one by one.
  Do not send trailing empty rows. The site says Stayput never redraws; add "except in terminal sessions".
- A5. `stayput tasks` starts every line with an id such as `1a2ca26ef46-11b0b-0`, read before anything else.
  Put the task text first and the id last.
- A6. Site at 200 % text, 320 px: the results table makes the whole page scroll (450 to 475 px). Put it in
  a scrolling box or stack its rows.

### Low

- A7. `stayput sessions` repeats the full folder path on every line, and "Stayput," as the kind. Show the
  folder only when it differs from the current one.
- A8. App: two buttons named "Refuse" when two questions wait. Name them "Refuse: {session}" for readers.
- A9. App: the hidden live region keeps "Approval needed in ..." for questions already answered. Clear it.
- A10. App changes view: "Note on line N" buttons are 31 x 19 px; make the row at least 24 px high.
- A11. `stayput attach` with two waiting sessions shows one and never says that another waits.

## Slovak and Czech

Both languages were removed later ([0021](../../decisions/0021-english-only.md)).

Wrong or stiff, with a better sentence. Program first.

| Where | Now | Better |
|---|---|---|
| sk guest error under `STAYPUT_LANG=sk` and `cs` | "The agent was not started: ... is not installed" in English | use `guest-not-started` and `guest-missing` |
| sk `ask-next` | Prázdny riadok odíde, relácia pokračuje. | Prázdnym riadkom odídete, relácia beží ďalej. |
| cs `ask-next` | Prázdný řádek odejde, relace pokračuje. | Prázdným řádkem odejdete, relace běží dál. |
| sk `session-ended` | { $name } sa už skončila | Relácia { $name } sa už skončila. |
| cs `session-ended` | { $name } už skončila | Relace { $name } už skončila. |
| sk `no-sessions` | Žiadne relácie. | Nie sú žiadne relácie. |
| cs `no-sessions` | Žádné relace. | Nejsou žádné relace. |
| sk `store-running` | pracuje iná stayput | pracuje iné spustenie Stayputu |
| cs `store-running` | pracuje jiná stayput | pracuje jiné spuštění Stayputu |
| cs `help-guest` | ["úkol"] | ["úloha"], as everywhere else |

App:

| Key | Now (sk / cs) | Better (sk / cs) |
|---|---|---|
| `ask.why` | Prečo sa vás pýta / Proč se vás ptá | Dôvod otázky / Důvod dotazu |
| `ask.effect` | Účinok / Účinek | Čo sa stane / Co se stane |
| `ask.data` | Ktoré údaje / Která data | Aké údaje / Jaká data |
| `ask.unknownUndo` | Stayput to nevie povedať / Stayput to neumí říct | Stayput to nevie posúdiť / Stayput to nedokáže posoudit |
| `cmd.focusBack`, `Forward` | Zameranie: späť / Zaměření: zpět | Predchádzajúce miesto, Ďalšie miesto / Předchozí místo, Další místo |
| `pane.float` | Plávajúci / Plovoucí | Nechať plávať / Nechat plovoucí |
| `pane.undo` | Vrátiť zatvorený / Vrátit zavřený | Vrátiť zatvorený pohľad / Vrátit zavřený pohled |
| `term.screen` | Pohľad terminálu | Zobrazenie terminálu (cs is right) |
| `deny.network_after_foreign` | po prečítaní cudzieho obsahu bez siete / sítě | po prečítaní cudzieho obsahu sa sieť nepoužíva / po přečtení cizího obsahu se síť nepoužívá |

The app and the program use different words for the same states (nečinná and čaká na správu, zlyhala and
skončila chybou, sandbox and izolácia). Use the program's words in the app.

Site:

| Where | Now | Better |
|---|---|---|
| sk `strings.ts` `how` | Skúšobný program hraje model (Czech verb) | Skúšobný program hrá model |
| sk `warning.md` | Zatiaľ ho nepoužívajte ... Stayput niekto vyskúšal | Zatiaľ ju nepoužívajte ... Stayput sa skúšala |
| cs `warning.md` | Zatím ho nepoužívejte | Zatím ji nepoužívejte |
| sk home, docs, security | Vo výstavbe | Vo vývoji (výstavba is for buildings) |
| cs home, docs, security | Ve výstavbě | Ve vývoji |

English, app: `notice.cannot_undo` prints "1 changes"; use the plural forms as `steps.count` does.

## Not checked

A real screen reader or braille display, a real model, the window program, a phone, Windows, Linux x86_64,
the app on Linux, `stayput app` opening the browser by itself, a real Ubuntu host, a full disk.
