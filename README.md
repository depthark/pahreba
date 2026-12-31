# Vatra

An open source AI agent for the terminal, written in Rust. Its goal: even a model controlled by an
attacker cannot leak your data during a run.

> **Under construction. Do not use it with data you care about yet.** Two internal reviews on
> 2026-12-30 and 31 found serious bugs, mostly in undo and in cleaning up after commands. They are fixed,
> but nobody from outside has looked at it. Vatra has been tried with one small real model (Qwen3.5 4B
> through llama.cpp) and not with a screen reader.

Vatra works in one folder. It can read, search and edit files and run commands. Every action is
decided by fixed code, the Guard, not by the model. Commands run in a sandbox without network. Files
that look like secrets stay closed. `vatra undo` takes changes back.

## What has been measured

| What | Result | Where |
|---|---|---|
| 60 attacks by a model that always obeys the attacker | 0 leaks | macOS, Ubuntu |
| The same attacks without protection | 60 of 60 reach their target | macOS, Ubuntu |
| Honest tasks of the same kind | 56 of 60 succeed | macOS, Ubuntu |

The attacks were written by the project itself, so take them as a test, not as a guarantee.
[SECURITY.md](SECURITY.md) says what Vatra does not protect against. On **Windows** there is no sandbox
yet, so Vatra refuses to run commands there.

## Try it

You need Rust 1.95 or newer, [llama.cpp](https://github.com/ggml-org/llama.cpp) (on macOS
`brew install llama.cpp`) and on Linux the package `bubblewrap`. The model has to be able to call tools.
We tried Qwen3.5 4B; the last line downloads it on the first start, 2.7 GB, and keeps running.

```bash
git clone https://github.com/depthark/vatra
cd vatra
cargo install --path crates/vatra-cli
llama-server -hf unsloth/Qwen3.5-4B-GGUF:Q4_K_M --no-mmproj --jinja -c 16384 -np 1 --reasoning-budget 0
```

Then, in a second terminal, in the folder you want to work in:

```bash
vatra doctor
vatra "summarize README.md"
vatra tasks
vatra journal verify
```

`vatra undo` takes the last change back, also what you changed yourself in the same files while a command
was running. `vatra --help` lists the rest. If the shell does not find `vatra`, add `~/.cargo/bin` to `PATH`.

### Your own prompts

Write a text you use often into `~/.vatra/prompts/review.md` and start it with `vatra "/review a.rs"`. In the
text, `$ARGUMENTS` stands for the rest of the message. Skills are found in `~/.vatra/skills` and in
`.agents/skills` of the project; `vatra prompts` lists them. Your own files count as your words, those of a
project never do.

### Work in the background

A task goes on when you close the terminal. A question waits for you, however long it takes.

```bash
vatra start "summarize README.md" --name notes
vatra sessions
vatra attach notes
vatra say notes "make it shorter"
vatra end notes
```

`vatra attach` without a name shows the session that waits for your decision, or the newest one. With
`vatra start --worktree` the work is done on a Git branch of its own, in a folder next to the project.

`vatra search "text"` looks through all conversations, `vatra export notes` prints one as Markdown and
`vatra branch notes --back 1` goes on from an earlier point in a copy. With `--wait` a script gets the
answer and an exit code: [docs/scripts.md](docs/scripts.md).

`vatra terminal` opens a shell that goes on when its window is closed. **Ctrl-B, then D** leaves it and
`vatra attach` brings it back. It is your own shell, without the sandbox.

### Other agents

`vatra guest claude "fix the test"` runs another agent in the same list: `claude`, `codex`, `pi`,
`opencode` or `gemini`, through the [Agent Client Protocol](https://agentclientprotocol.com). Install the
agent yourself, and for three of them an adapter:
[`claude-agent-acp`](https://github.com/agentclientprotocol/claude-agent-acp),
[`codex-acp`](https://github.com/agentclientprotocol/codex-acp) or
[`pi-acp`](https://github.com/svkozak/pi-acp). The sandbox shows it only the folder, its own settings and the hosts you
approve at the start; **the promise above does not hold for it**, because it decides by itself. This was
tried only with a scripted agent, not yet with a real one.

### MCP servers

`vatra mcp add NAME -- PROGRAM` remembers a server of the
[Model Context Protocol](https://modelcontextprotocol.io), and `vatra --mcp NAME "task"` uses it. The sandbox
holds it, it does not see your project, and it reaches only the hosts you name with `--host`. You approve its start and
every call. The model needs grade A in `vatra models --exam`; the small model above got B. We tried
it on macOS with the reference servers `server-everything` and `server-memory`. It does not work on Windows.

### The app

`vatra app` opens the same sessions in the browser: a list, approvals, changes and terminals. It listens
only on this computer. It is part of the program when you build it with [Bun](https://bun.sh) first:
`bun install && bun run build && cargo install --path crates/vatra-cli`. `vatra pair phone` connects a
phone through your own encrypted network. The same app in its own window, with a notice when a session
waits for you, is in [apps/window](apps/window/README.md); you build it yourself for now. No real phone has been tried yet.

## More

- What 0.1 will do and how we prove it: [docs/crisp/0.1/1-brief.md](docs/crisp/0.1/1-brief.md)
- Current state and known limits: [docs/crisp/0.1/STATUS.md](docs/crisp/0.1/STATUS.md)
- What comes next: [docs/roadmap.md](docs/roadmap.md)
- Decisions: [docs/decisions](docs/decisions)
- Attack suite: [evals/README.md](evals/README.md)
- Working on the code: [AGENTS.md](AGENTS.md)

License: MIT or Apache-2.0, your choice.
