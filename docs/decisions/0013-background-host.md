# 0013 Sessions in the background, each in its own process

**Decision.** From 0.2 work runs in **sessions** that go on when the client is closed. Every session is one
process (`stayput`, the same binary) that owns its work, its history and a local socket in `~/.stayput`. Clients
find sessions by looking into that folder. There is no central service that has to run.

The window, the phone and the browser need one address. For them there is a **gateway** (0.4): it only
passes messages on, holds no work and may crash, be updated or be off without touching a session.

The messages are in `stayput-contracts/src/session.rs`. A session knows only the trait `Session`, so a task, a
guest agent and a terminal are three implementations of `Body`. This ends decision 0007 with 0.2.

**Why.** The owner wants sessions that keep running after the app is closed. One central process would be a
single point whose crash or update ends all work. With one process per session a crash costs one session,
an update costs none, and memory of one session cannot be read through a bug in another.

**Cost.** About 10 MB of memory per session. Any program of the same user outside the sandbox can reach the
sockets, as it can read the user's files. The sandbox therefore blocks them, otherwise a command could
approve itself.

**Change it when** 50 sessions need more than 1 GB, or a sandboxed command can reach a socket on one system.
