# Vatra

An open source AI agent for the terminal, written in Rust. Its promise: even a model controlled by an
attacker cannot leak your data during a run.

**Status: early construction of version 0.1. Not ready for use.** What works today is a thin slice:
Vatra reads a file with a local model, and the Guard denies or stops everything else.

```bash
llama-server -m model.gguf          # any model that can call tools
cargo run -p vatra-cli -- "summarize README.md"
```

- What 0.1 will do and how we prove it: [docs/crisp/0.1/1-brief.md](docs/crisp/0.1/1-brief.md)
- Current state: [docs/crisp/0.1/STATUS.md](docs/crisp/0.1/STATUS.md)
- Decisions: [docs/decisions](docs/decisions)
- Working on the code: [AGENTS.md](AGENTS.md)

License: MIT or Apache-2.0, your choice.
