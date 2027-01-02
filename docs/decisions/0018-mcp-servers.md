# 0018 MCP servers are guests, and every call is a send

**Decision.** Stayput uses only MCP servers that the person added (`stayput mcp add`), kept in `~/.stayput/mcp.json`.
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
not call these tools at all, as for everything that cannot be undone.

**Keys (added on 2027-01-01).** `stayput mcp add NAME --key VARIABLE` keeps only the name of the variable in
`mcp.json`. `stayput mcp key NAME` asks for the key without showing it and puts it into the key store of the
system, as decision 0011 says for cloud models.

- The question before the start names every key the server gets. A missing key ends the task before any question.
- A key is saved for the whole entry: program, arguments, hosts and folders. Another entry of the same name does
  not get it.
- Variables that decide which program or library runs, or where the network goes, are refused.
- The key is cut out of everything the server says, so that an error message does not carry it to the model. A
  server that wants to give it away can write it in another form; only its hosts hold it then.

**Change it when** people need servers over HTTP.
