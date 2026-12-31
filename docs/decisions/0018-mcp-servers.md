# 0018 MCP servers are guests, and every call is a send

**Decision.** Pahreba uses only MCP servers that the person added (`pahreba mcp add`), kept in `~/.pahreba/mcp.json`.
A project's `.mcp.json` is not read. A server runs only for a task that names it (`--mcp NAME`).

- It starts through `StartGuest` with the agent `mcp:NAME`: the person is asked once per session, and the
  sandbox of guests holds it. It works in an empty folder of its own. There is no way around the sandbox, so
  where there is none (Windows) the server is refused.
- A program inside the project, and a settings folder around or inside the project, are refused: the model
  writes there, and the server must not read it.
- Each tool is `NAME_tool`. A call is a `Send` to `mcp:NAME/tool`, so the Guard asks every time and shows the
  exact arguments. Names, descriptions, schemas and results are foreign text, cleaned and limited.
- We declare no client abilities, turn down every request of the server, and give up on a server that hangs,
  floods or ends. The handshake is the one of 2025-11-25 and older; a server that only speaks 2026-07-28 is
  asked with `server/discover`.

**Why.** A server is a program of strangers with its own loop, like a guest agent. What it may read and reach
is decided by the sandbox and the person, not by what it says about itself.

**The price.** Its descriptions are read by the model from the start, so the conversation counts as tainted
from the first step: commands get no network and new web addresses need approval. A model without grade A may
not call these tools at all, as for everything that cannot be undone. A server cannot be given a key in a
variable; one that needs a login reads it from a folder named with `--settings`.

**Change it when** people need servers over HTTP, or keys for them from the vault.
