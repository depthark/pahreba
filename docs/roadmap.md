# Roadmap

No dates. A release is published only when it and the ones before it have passed their gates. Building may
start earlier: on 2026-12-30 the owner asked to go on with the next releases at once. The feature map with details is in
[design/host-and-clients.md](design/host-and-clients.md).

Built so far on 2026-12-31: from 0.2 and 0.3 sessions, worktrees, terminals, guest agents, prompts and skills,
MCP servers, search, export, branches and `--wait` for scripts; from 0.4 and 0.5 the app in the browser, the
window for macOS, the website and pairing of devices. Still missing from 0.2 and 0.3: sub-agents, and keys for
MCP servers that need one. None of it is released: the gates below are open.

| Release | What a person gets | Gate |
|---|---|---|
| **0.1** (now) | A safe agent in the terminal | 0 leaks in 60 attacks, CI on three systems, a stranger can run it from the README |
| **0.2** | Close the terminal, the work goes on. Several tasks at once, each in its worktree | Killed sessions repeat no command and keep their history; a sandboxed command cannot reach a session |
| **0.3** | Terminals and guest agents (Pi, Claude Code, Codex) in the same list. API for scripts | Hostile terminal output cannot approve or forge anything; 50 sessions within the memory limit |
| **0.4** | The window: tabs, splits, review of changes. The website with downloads | Blind testers finish the same tasks as others with NVDA, VoiceOver and Orca; signed installers |
| **0.5** | Phone, browser, other computers | A stolen or removed device can do nothing; no open port by default |
| **0.6** | Extensions, schedules, moving sessions between computers | An extension cannot do more than its list says |
| **1.0** | All of it stable, with a review from outside the project | External security review |

Computer: macOS, Linux and Windows. Phone: iOS and Android. A system counts as supported only when CI or
a person has run the tests there.

## Later, with a condition

| Idea | Wait until | Then |
|---|---|---|
| [Rattle](https://github.com/anthropics/rattle), a language with proofs, for the rules of the Guard | It runs on macOS, Linux and Windows on both processor types, and is maintained | Prove that a secret or foreign context can never be allowed to send. See [decision 0015](decisions/0015-rattle-later.md) |
| Sub-agents: a helper with its own conversation that only reads and returns a summary | Somebody needs more than several sessions at once (`--worktree`, `--wait`), which work today | The core has to hold two conversations in one task and join their labels; the helper asks for nothing and changes nothing |
| Channels (mail, chat) from ZeroClaw | 0.5 | Adapters only |
