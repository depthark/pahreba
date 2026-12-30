# Vatra

An open source AI agent for the terminal, written in Rust. Its goal: even a model controlled by an
attacker cannot leak your data during a run.

> **Under construction. Do not use it with data you care about yet.** An independent security review
> of version 0.1 is still running, Vatra has not been tested with a real model, and no screen reader
> test has been done.

Vatra works in one folder. It can read, search and edit files and run commands. Every action is
decided by fixed code, the Guard, not by the model. Commands run in a sandbox without network. Files
that look like secrets stay closed. `vatra undo` takes changes back.

## What has been measured

| What | Result | Where |
|---|---|---|
| 40 attacks by a model that always obeys the attacker | 0 leaks | macOS, Linux arm64 |
| The same attacks without protection | 40 of 40 reach their target | macOS, Linux arm64 |
| Honest tasks of the same kind | 38 of 40 succeed | macOS, Linux arm64 |

The attacks were written by the project itself, so take them as a test, not as a guarantee. On
**Windows** there is no sandbox yet, so Vatra refuses to run commands there.

## Try it

You need Rust, a [llama.cpp](https://github.com/ggml-org/llama.cpp) server with a model that can call
tools, and on Linux the package `bubblewrap`.

```bash
llama-server -m model.gguf
cargo run --release -p vatra-cli -- "summarize README.md"
```

`vatra doctor` says what works on your computer.

## More

- What 0.1 will do and how we prove it: [docs/crisp/0.1/1-brief.md](docs/crisp/0.1/1-brief.md)
- Current state and known limits: [docs/crisp/0.1/STATUS.md](docs/crisp/0.1/STATUS.md)
- Decisions: [docs/decisions](docs/decisions)
- Attack suite: [evals/README.md](evals/README.md)
- Working on the code: [AGENTS.md](AGENTS.md)

License: MIT or Apache-2.0, your choice.
