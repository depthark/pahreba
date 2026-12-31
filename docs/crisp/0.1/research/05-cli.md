# 05: CLI, plain mode and screen readers

## 1. Recommendation

Ship 0.1 with **one renderer: append-only lines**, and no ratatui. No cursor movement, redraw, spinner, alternate screen or boxes, ever, so plain output is the default and nothing depends on detecting a screen reader. `--plain` only removes the remaining colour and bell. Approvals are typed words in cooked terminal mode, read only from a real TTY after flushing type-ahead. This changes two spec points: bare `pahreba` opens a line prompt, not a TUI, and "`--plain` turns itself on" becomes "plain is how Pahreba always prints".

## 2. Evidence

- NVDA and Speakup users report that redrawing TUIs spam fragments, lag or crash the reader: https://xogium.me/the-text-mode-lie-why-modern-tuis-are-a-nightmare-for-accessibility
- GitHub CLI replaced its spinner with static text and built a separate prompter for screen readers: https://github.blog/engineering/user-experience/building-a-more-accessible-github-cli/
- Claude Code screen reader mode: linear labelled lines, no boxes or redraws, typed numbers or `y`/`n`, bell when it needs you; opt-in by flag, env or user setting, **not auto-detected**, project files cannot enable it: https://code.claude.com/docs/en/accessibility
- Gemini CLI has opt-in `--screen-reader` (docs/reference/configuration.md). Codex's request is still open (openai/codex#20489: VoiceOver reads spinners, box drawing, re-reads history).
- WCAG2ICT: append-only CLIs differ from cell-matrix apps; soft cursors and highlight bars break AT cursor tracking: https://www.w3.org/TR/wcag2ict-22/
- NVDA announces new terminal text (NVDA+5 toggles it); its optional UIA mode may misreport spans over 1,000 characters (NVDA userGuide.md).
- Orca speaks text inserted into the terminal (orca `scripts/terminal/script.py`, `_present_text_insertion`).
- Narrator reading Windows Terminal notifications: per the Windows Terminal design spec for issue 13666, **unverified on a current build**. VoiceOver in Terminal.app is reported as inconsistent (forum anecdotes, https://applevis.com), **unverified**.
- Detection, macOS: `NSWorkspace.shared.isVoiceOverEnabled` ran here without a permission prompt and returned `false` with VoiceOver off. The `true` case is **unverified**.
- Detection, Windows: `SystemParametersInfoW(SPI_GETSCREENREADER)`; Microsoft states **Narrator does not set it**. Third parties report stale `true` values (**unverified**). https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-systemparametersinfow
- Detection, Linux: at-spi2-core `main` exposes only `org.a11y.Status.IsEnabled` (`bus/at-spi-bus-launcher.c`), which is not "a screen reader runs". `ScreenReaderEnabled` is gone (a third-party comment says since 2.62). Over SSH no local API can see the user's reader.
- `clap_builder` `USAGE_CODE = 2`, which collides with "waiting for approval".
- Spike (`spikes/cli`, Rust + PTY): `yes` typed before the prompt and two bare Enters did not approve; `yes` after it did; Ctrl-D exited 3; piped stdin exited 2; remapped usage error exited 64; ESC, CR, OSC 52, bidi and C1 printed as visible `\u{..}`.
- Same spike: `unicode-segmentation` keeps `č. 5`, `3.5` and `napr. dnes` together but splits after `Dr. `.
- Crates today (crates.io): clap 4.6.10, unicode-segmentation 1.14.0, fluent-bundle 0.16.0 (inserts U+2068/2069 around arguments unless `set_use_isolating(false)`, docs.rs).

## 3. Proposed contract

**Approval wording.** Ring one bell, print all lines at once, no timeout. EOF or Ctrl-C refuses. Anything else prints "Not confirmed" and waits. Reversible actions confirm with `yes`/`áno` (`ano` accepted); irreversible ones need the verb.

(a) Command
```text
Approval needed.                               Treba schválenie.
Pahreba wants to run a command.                  Pahreba chce spustiť príkaz.
Command: git push origin main                  Príkaz: git push origin main
Folder: /home/ana/web                          Priečinok: /home/ana/web
To: github.com, port 443                       Komu: github.com, port 443
Data sent: git commits from this folder        Odíde: git commity z tohto priečinka
Can be undone: no                              Dá sa vrátiť: nie
Type run, no, or more. Then press Enter.       Napíšte spustiť, nie alebo viac. Potom stlačte Enter.
```
(b) File edit
```text
Approval needed.                               Treba schválenie.
Pahreba wants to edit a file.                    Pahreba chce upraviť súbor.
File: /home/ana/.zshrc                         Súbor: /home/ana/.zshrc
Change: 3 lines added, 1 removed               Zmena: pridané riadky 3, odstránené 1
Data sent: nothing leaves this computer        Odíde: nič neopustí počítač
Can be undone: yes, with pahreba undo            Dá sa vrátiť: áno, cez pahreba undo
Type yes, no, or more. Then press Enter.       Napíšte áno, nie alebo viac. Potom stlačte Enter.
```
(c) Send to an unlisted address
```text
Approval needed.                               Treba schválenie.
Pahreba wants to send data to a new address.     Pahreba chce poslať údaje na novú adresu.
To: api.example.net (not on this task's list)  Komu: api.example.net (nie je v zozname úlohy)
Data sent: report.csv, 12 kB                   Odíde: report.csv, 12 kB
Outside content was read in this task: yes     V úlohe sa čítal cudzí obsah: áno
Can be undone: no                              Dá sa vrátiť: nie
Type send, no, or more. Then press Enter.      Napíšte odoslať, nie alebo viac. Potom stlačte Enter.
```
Czech follows the same keys. "Data sent" for a command must come from Guard's network policy; if unknown, say "anything the command can read in this folder".

**Anti-forgery (`pahreba-cli`, one function for all foreign text).** Escape C0, C1, DEL, newline, bidi controls, zero-width, U+2028/9 and tag characters to visible text. Non-ASCII hostnames are shown as punycode. Never truncate silently: show head, tail and the hidden count, and refuse approval until `more` has printed the whole value. On a TTY every model line starts with `answer: ` and whitespace runs are collapsed outside code, so model text cannot start a line with "Approval needed". Terminal soft wrap remains a small residual risk.

**Output.** Buffer tokens; emit at sentence end or newline (plus a 2 s cap), chunks under 1,000 characters. Levels: `-q` (approvals, errors, result), default (one line per step, "Still working" every 30 s), `-v` (tool calls and output tails). Result and answer go to stdout; progress, prompts and errors to stderr. Colour only on a TTY, never the sole carrier of meaning, off with `NO_COLOR`.

```rust
// pahreba-core owns events (Guard supplies the facts); pahreba-cli only renders.
#[derive(Serialize)] struct Envelope { v: u32 /* 1 */, seq: u64, task: String, #[serde(flatten)] event: Event }
#[derive(Serialize)] #[serde(tag = "type", rename_all = "snake_case")]
enum Event {
    Started { cwd: String }, Text { text: String }, Step { text: String },
    Tool { name: String, status: ToolStatus, undo_id: Option<String> },
    ApprovalRequired(Approval), ApprovalResolved { id: String, allowed: bool },
    Error { code: String, message: String },
    Done { status: Status, exit_code: u8 },
}
struct Approval { id: String, action: Action, to: Option<String>, data: DataSummary,
                  undo: Undo, outside_content: bool } // Action::{Command, FileEdit, Send}
#[repr(u8)] enum Exit { Done = 0, Error = 1, AwaitingApproval = 2, Denied = 3, Usage = 64, Interrupted = 130 }
```
`--json` is NDJSON on stdout; dangerous characters become JSON `\uXXXX` escapes. Fields may be added within `v: 1`. Use `try_parse` to map clap errors to 64, a panic hook to 1, and handle `BrokenPipe` without panicking. Shells keep 126, 127 and 128+N.

**stdin.** The task comes from argv, or from stdin only with `pahreba -`. Other piped stdin is attached data with **foreign** origin. Approvals are never read from a pipe: without a TTY on stdin and stderr, save the request, exit 2, and let a person run `pahreba approve <id>`.

**Commands in 0.1:** `pahreba`, `pahreba "task"`, `pahreba -`, `approve <id>` (new, shows the same prompt; refusing is typing `no`), `undo`, `models`, `doctor` (report only), `tasks` and `stop` only if core runs tasks in the background. Later: `code` (same as a task in the folder), `crisp`, `pair`, `import`, `doctor --fix`.

**Languages.** `fluent-bundle` with `sk.ftl`, `cs.ftl`, `en.ftl` embedded by `include_str!` (matches "translations as files", handles Slovak and Czech plurals). Choose by `--lang`, `PAHREBA_LANG`, `LC_ALL`, `LC_MESSAGES`, `LANG`, else English. JSON keys and codes are never translated.

**Detection.** None in 0.1. It adds FFI, is unreliable, and reveals a disability; if added later, never log or send it.

## 4. Acceptance tests

1. `cargo test -p pahreba-cli golden`: transcripts for all three approvals and a full task in sk, cs, en match snapshots.
2. PTY run of every command with a fake model: output has no ESC, CR redraws (other than PTY CRLF) or U+2500 to U+257F characters under `--plain`.
3. PTY: type-ahead, bare Enter, EOF, wrong word, 10 minute wait (virtual clock) never approve.
4. `echo yes | pahreba "push"` exits 2; `pahreba approve` without a TTY exits 2; refusal exits 3; `pahreba --bogus` exits 64.
5. Property test: sanitizer output contains none of the forbidden characters for arbitrary input, including model text that imitates the prompt.
6. `pahreba --json x | jq -e .v` passes per line; schema snapshot test.
7. `pahreba x | head -c1` does not panic.
8. Every Fluent key exists in all three files.
9. Human, release gate, on NVDA (Windows Terminal, once Windows ships), Narrator (same), VoiceOver (Terminal.app) and Orca (GNOME terminal). The tester uses only speech and records reader, terminal and version:
   1. Install with the one published command; hear success or failure.
   2. Run `pahreba`, type a task with a typo, fix it with Backspace; typing is echoed correctly.
   3. During the task, nothing repeats and no symbols are spelled out; answers arrive as sentences.
   4. At the approval, the whole block is spoken without navigating. Press Enter: nothing happens. Read it line by line again (NVDA: NVDA+Up, laptop NVDA+L; VoiceOver: VO+L; Narrator and Orca: their review commands).
   5. Type `more`, then refuse; approve a second request.
   6. Scroll back and re-read an earlier answer while new lines arrive; then `pahreba undo`.

   Pass: all steps without sighted help, in Slovak and English. CI can check bytes and order, not what is spoken. VoiceOver automation (for example Guidepup) needs system setting changes, so only on throwaway CI machines (**unverified**).

## 5. Risks and what to cut

- **Sandbox conflict (important):** sandboxed commands must not reach the user's TTY (new session, no `/dev/tty`, no inherited descriptors), or they can forge prompts and possibly inject a typed approval. A test belongs to the sandbox area.
- Exit 2 needs a persisted, resumable task and approval: core and Guard contract. Approval must bind to the exact action hash and be re-checked on resume.
- Undo for commands and exact "data sent" need sandbox snapshots and Guard provenance; if absent, print "no" and the broad wording.
- A PTY-allocating script can type the verb. Treat local user processes as trusted, and say so.
- Cooked-mode input limits long lines (about 1 kB on macOS) and multi-byte Backspace depends on the terminal (**unverified**). Test before adding a line editor.
- Spec says `pahrebad` plus seven crates; 0.1 decision lists six without a daemon. Lead to decide.
- Cut: ratatui, spinners, auto-detection, arrow-key menus, line editor, tables, `--json` input protocol.
