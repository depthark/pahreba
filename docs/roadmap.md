# Roadmap

No dates. A release starts when the one before it has passed its gate. The feature map with details is in
[design/host-and-clients.md](design/host-and-clients.md).

| Release | What a person gets | Gate |
|---|---|---|
| **0.1** (now) | A safe agent in the terminal | 0 leaks in 60 attacks, CI on three systems, a stranger can run it from the README |
| **0.2** | Close the terminal, the work goes on. Several tasks at once, each in its worktree | 1,000 kills of the host lose no session and repeat no command; a sandboxed command cannot reach the host |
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
| Channels (mail, chat) from ZeroClaw | 0.5 | Adapters only |
