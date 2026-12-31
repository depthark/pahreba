# 0008 Journal, recovery and undo

**Decision.** SQLite (`rusqlite`, bundled), WAL, `synchronous=FULL`, `fullfsync` on macOS, one hash
chain. Intent is written before an effect, result after it. After a crash, reads repeat, edits are
matched by content hash, and commands are never repeated: Pahreba says the result is unknown and
offers undo. Before a command the workspace is saved to a content store with reflinks where possible.
Ignored files and folders over 20,000 files or 500 MB are announced as not undoable before the command
runs.

**Why.** 1,700 kills in a spike repeated no command. A durable write takes about 3 ms.
