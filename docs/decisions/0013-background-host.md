# 0013 A background host from 0.2

**Decision.** From 0.2 one process per user, `vatra host`, owns all sessions. The CLI, the window, the
phone and the browser are clients of one API. Closing a client never stops a session. The host is the same
binary as the CLI, starts when it is needed and opens no network port. This ends decision 0007 with 0.2;
0.1 stays without a background process.

**Why.** The owner wants sessions that keep running after the app is closed, and everything that Rex, T3
Code and Pi users are used to. The core already talks to the outside only through serialisable events and
an `Approver`, and a task already continues from the journal, so the core does not change its rules.

**Cost.** A process that can be reached by other programs of the same user. Approving is therefore a
separate right and the sandbox blocks the host's socket.

**Change it when** the prototype shows that a sandboxed command can reach the host on one of the systems.
