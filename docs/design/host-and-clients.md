# One host, many clients

State: **design, nothing here is built.** 0.1 is finished first. The order of work is in
[../roadmap.md](../roadmap.md).

## The idea in five sentences

Vatra gets one process that works in the background, the **host**. It owns every session. The terminal
command, the window, the phone and the browser are only **clients**: they show a session and send what
the person types. Closing a client never stops a session. Every agent, ours or a guest, asks the same
person through the same list of approvals.

```text
clients        vatra (CLI)     app: window, phone, browser     scripts, MCP
                    \                    |                        /
                     +------------- one API --------------------+
host                 sessions, history, approvals, notifications
                     |               |                    |
session kinds      Vatra task     guest agent          terminal
                   (Guard)        (Pi, Claude Code,    (your shell)
                                  Codex, other ACP)
```

## Words

| Word | Meaning |
|---|---|
| Host | The background process on one computer. `vatra host`, the same file as the CLI |
| Workspace | A folder with its sessions. Optionally each session has its own Git worktree |
| Session | One running thing with a stable number, a name, a state and a history |
| View | How a client arranges sessions: tabs, splits, floating. Saved in the host, so it survives too |

A session does not know in which view it is shown. That is what keeps the design small: moving, splitting
or closing a view never touches running work.

## What survives what

| What happens | Vatra task | Guest agent | Terminal |
|---|---|---|---|
| The window or the terminal is closed | keeps running | keeps running | keeps running |
| The connection from the phone drops | keeps running | keeps running | keeps running |
| The task needs an approval and nobody is there | waits, state `blocked`, a notification is sent | the same, if the agent can ask through ACP | not applicable |
| The computer sleeps | pauses, then goes on | pauses, its network calls may fail | pauses |
| The host is updated | continues from the journal | restarted with its own "resume" | see below |
| The computer restarts or the host crashes | continues from the journal, no command runs twice | offered for resume, never by itself | history and folder come back, the programs do not |

A host update keeps terminals only if a small separate process holds them. Whether this is worth it is
question 2 below. "Close" and "stop" are always different words in the interface. Stopping needs its own
command.

The host starts when the first session needs it. Starting it at login is an offer, never a default. On a
computer without sessions it ends by itself.

## The Guard in this world

1. **Vatra tasks** keep the promise of 0.1. Nothing in the host can create a `Permit`.
2. **Guest agents** have their own loop, so the promise does **not** apply to them and the interface says
   so on every guest session. They run inside our sandbox: one folder, no secrets, network only to their
   model provider and to addresses the person approved. What they send to their provider cannot be judged.
   An agent that cannot work this way can be started without the sandbox only by hand, with a clear mark.
3. **Terminals** are the person. Vatra does not judge what a person types.
4. **Approving is a separate right.** The API has three: read, work, approve. Agents, scripts and MCP
   clients never get "approve". The sandbox blocks the host's socket, otherwise a command could approve
   itself. Text from sessions can never press a button: titles, states and links from a terminal are
   labelled foreign and cleaned like in 0.1.
5. **Other devices** are paired with a one-time code. Each device has its own key and rights, and it can be
   removed. The host opens no port on the network by default.
6. Any program of the same user outside the sandbox can reach the host, as it can reach the user's files.
   This is a limit of the operating system and `SECURITY.md` must say so when the host ships.

## Accessibility

- Everything the window can do also exists as a command that prints lines. The window is never the only way.
- `vatra attach` shows one session. We do not draw splits inside a terminal: decision 0010 stays valid.
  Splits, tabs and floating views belong to the window, where every pane has a name and a role.
- States are words, and a change can be spoken. Waiting for an approval is announced once.
- The window is accepted only after tests with NVDA, VoiceOver and Orca by blind people.

## Feature map

What people use in Rex, T3 Code, Orca and Pi, and where it goes. "Now" means 0.1.

| Area | Feature | Release |
|---|---|---|
| Agent | Own agent, sandbox, approvals, undo, journal, local and cloud model | now |
| Agent | Messages while it works: change direction, or add to the end | 0.2 |
| Agent | Skills (`SKILL.md`), prompt templates, project instructions, MCP servers | 0.2 |
| Agent | Branch a conversation, go back to an earlier point, export | 0.3 |
| Agent | Sub-agents that never have more rights than their parent | 0.3 |
| Agent | Extensions in TypeScript, compiled to WebAssembly with a list of rights | 0.6 |
| Sessions | Keep running after closing, attach from elsewhere, several clients at once | 0.2 |
| Sessions | Names, stable numbers, states idle, working, blocked, done, error | 0.2 |
| Sessions | History after a restart, search in history, safe text export | 0.2 |
| Sessions | One worktree per task, several tasks side by side | 0.2 |
| Sessions | Schedule, webhooks, repeated tasks | 0.6 |
| Terminals | Real terminals in the host, send text and keys, wait for a result, event stream | 0.3 |
| Terminals | Programs report their state and how to resume, by the open sequences OSC 7501 and 7577 | 0.3 |
| Guests | Pi, Claude Code, Codex and others through ACP, or in a plain terminal | 0.3 |
| Automation | API that describes itself, JSON output, a skill that teaches agents to use it, MCP server | 0.3 |
| Window | Tabs, splits, zoom, floating, move, undo close, focus history, command palette, find, copy | 0.4 |
| Window | Themes, fonts, own shortcuts, quick prompt by a global shortcut, tray, notifications | 0.4 |
| Window | Review of changes by block, notes on lines, commit, pull request | 0.4 |
| Window | Files, preview of the running app, usage in tokens, money and Wh | 0.4 |
| Remote | Phone app with approvals, pairing by QR code, browser client | 0.5 |
| Remote | Other computers over SSH or directly encrypted, port forwarding, file copy | 0.5 |
| Remote | Move a session to another computer | 0.6 |

Left out on purpose:

- **Lua configuration.** One settings file and extensions with rights do the same without code that runs unchecked.
- **Approval by default for everything** ("full access" as the default mode). It breaks the promise.
- **A hosted account.** Pairing works without one.
- **Forwarding of the SSH agent into agent sessions.** It would hand the person's keys to the agent.
  Terminals may have it.

We take ideas and open protocols from these programs, not their code or texts. MIT parts of `pi-deck`
may be reused with their notice.

## Questions answered by a small prototype before 0.2 and 0.3

1. Local connection on Windows: named pipe with an access list for one user.
2. Whether terminals should be held by a small separate process so that a host update does not end them.
3. Terminal state in the host: which library, measured on memory with 50 sessions and on hostile input.
4. Which guest agents can work inside our sandbox at all. This decides how much of point 2 above is true.
5. Whether NVDA, VoiceOver and Orca read a terminal pane in the window. If not in Tauri, then Electron.

## Sources, read on 2026-12-30

- Rex: <https://www.superlogical.com/rex/docs/llms.txt>
- T3 Code: <https://github.com/pingdotgg/t3code/tree/main/docs/user>
- Orca: <https://github.com/stablyai/orca>
- Pi: <https://github.com/earendil-works/pi/tree/main/packages/coding-agent/docs>
- Agent Client Protocol: <https://agentclientprotocol.com/get-started/agents.md>
