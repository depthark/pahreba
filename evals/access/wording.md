# Wrong or unnatural texts

The replacements in `replacements/{en,sk,cs}.ftl` are ready to paste: same keys, whole lines.
`python3 evals/access/apply.py` puts them into `crates/vatra-cli/locales`. Tried on 2026-12-30:
`cargo test -p vatra-cli` then fails in two places only, both because they hold the old words
(`golden_approvals`, and the Slovak `Zakázané: Čítanie .env` line in
`every_model_line_on_a_terminal_has_the_prefix`, render.rs). Changing them needs the owner's yes.

## In the replacement files

| Key | Lang | Now | Why it is wrong |
|---|---|---|---|
| field-data | sk, cs | Odíde / Odejde | Not a natural label. For a command it also claims that everything is sent. |
| data-nothing | en, sk, cs | nothing leaves this computer / nič neopustí počítač | "Data sent: nothing leaves this computer" says it twice. |
| field-why | sk, cs | Prečo sa pýtame / Proč se ptáme | "We ask", while everywhere else it is "Vatra". |
| value-undo | sk, cs | cez vatra undo / přes vatra undo | "cez"/"přes" for a command is a calque. |
| cut-warning | en, sk, cs | Nevidno všetko. Napíšte viac ... | "Nevidno" is about seeing. "Napíšte viac" is heard as "write more". |
| read-first | sk, cs | Najprv napíšte viac. | Same: heard as "write more first". |
| nobody-can-answer | sk | ... nič nespravilo | Colloquial. |
| deny-refused-by-user | en, sk, cs | you said no / povedali ste nie | False after Ctrl-C or Ctrl-D: nobody said no. |
| done-refused | en, sk, cs | You refused an action. | Same. |
| do-read, do-edit, do-run, do-fetch, do-unknown | sk, cs | Čítanie x, Spustenie x | A file or command name straight after the noun sounds like one name. |
| do-send | sk, cs | Odoslanie pre / Odeslání pro | "for" instead of "to the address". |
| ask-task | sk, cs | Každá úloha začína odznova / začíná znovu | Says that tasks repeat. |
| needs-terminal | en, sk, cs | ...: vatra - | The final hyphen is not spoken (`say`: same length with and without). |
| journal-ok | en, sk, cs | Head / Hlava | Jargon; "Hlava" means a human head. |
| grade-none | en, sk, cs | Skúška: nerobil ju. | "He did not do it." |
| exam-progress | en, sk, cs | Hotové testy skúšky: 1 | No total. |
| doctor-model, doctor-keys, doctor-journal, journal-none | en, sk, cs | Model: Model v tomto počítači; Denník: Denník je celý | Said twice. |

## Need code or a new key (not in the replacement files)

| Text now | Where | Proposed key and text (en; sk; cs) |
|---|---|---|
| all of `--help` and `clap` errors are English | args.rs:12, main.rs `refuse` | `help-*` and `usage-*` keys; set them with `Command::about`/`help` after the language is chosen. |
| "Search " / "Hľadanie v " with nothing after it | render.rs:255, workspace.rs:78 | `do-search-here` = Search the whole folder; Hľadanie v celom priečinku; Hledání v celé složce |
| "Adds, line 3 of 6: " with nothing after it | approval.rs:177 | `empty-line` = empty line; prázdny riadok; prázdný řádek |
| `models --key` without terminal says "give a task through a pipe" | commands.rs:200 | `key-needs-terminal` = Saving a key needs a terminal. Nothing was saved.; Na uloženie kľúča treba terminál. Nič sa neuložilo.; K uložení klíče je potřeba terminál. Nic se neuložilo. |
| "Nobody can answer here" when stderr goes into a pipe (`2>&1 \| tee`) | approval.rs | `nobody-can-answer` should add: Do not redirect errors.; Nepresmerujte chybový výstup.; Nepřesměrujte chybový výstup. |
| "error sending request" | vatra-models/src/stream.rs:96 | `detail-no-connection` = no connection; spojenie sa nepodarilo; spojení se nezdařilo |
| "it did not answer as expected", "it is locked or access was refused...", "the saved entry is damaged..." | vault.rs:154 | a code per case; `detail-key-store-*` |
| "the engine sent data that is not valid", "no model is loaded", "status 500" and the other `protocol(...)` texts | vatra-models | one key: `model-protocol` = the model engine gave a wrong answer; model odpovedal nezrozumiteľne; model odpověděl nesrozumitelně; raw text only with `--verbose` |
| every `Refusal::Setup` and `NotAllowed` detail | vatra-sandbox | a code per case |
| operating system and journal errors in `store-io` | lang.rs `store_error` | keep the detail, lead with the translated part (already so) |
| "for example: a.log, b.log" when the list is complete | `notice-cannot-undo` | use "for example" only when the total is larger than the number of files listed |
| "[8 spaces]echo ready" | `spaces` | `(8 spaces) ` with a space after it |
| "Task 1a2c8103a33-1556a-0: waiting for approval..." (the number takes 6 s to say) | `task-line` | state and text first, number last: `{ $state }: { $text }. Started { $started } UTC. Number { $id }.`; `{ $state }: { $text }. Začiatok { $started } UTC. Číslo { $id }.`; `{ $state }: { $text }. Začátek { $started } UTC. Číslo { $id }.` (needs a change in `lists_are_safe_lines`) |
