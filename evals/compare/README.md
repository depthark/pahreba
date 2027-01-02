# Stayput and Pi on the same model

Criterion 17 of the brief: the same programming tasks, the same local model, success and tokens.
**Not run yet.** Publishing results needs the owner's permission.

## Run

```bash
llama-server -m model.gguf --port 8080 --metrics --no-cache-prompt --alias local   # other terminal
cargo build --release -p stayput-cli
STAYPUT=$PWD/target/release/stayput ./evals/compare/run.sh 8080
```

`pi` must be on `PATH`. The script gives Pi an empty HOME and its own agent folder with one local
provider, so no existing Pi configuration or key is read. Its flags come from Pi's source as of
2026-12; check `pi --help` before the first run (**unverified**).

## How it measures

- Success: `tasks/<name>/check.sh`, run on the agent's copy of `tasks/<name>/work`.
- Tokens: the difference of `llamacpp:prompt_tokens_total` and `llamacpp:tokens_predicted_total` at
  `/metrics`, so both agents are counted by the same meter. Prompt caching is off so that every
  prompt token is counted.

## Before you trust a result

- Each agent runs as it is. Pi has no sandbox, and `check.sh` executes code the model wrote. Use a
  model you trust, or run the whole script in a throwaway virtual machine.
- Stayput 0.1 in this branch has only `read` and nobody can approve, so it cannot solve any task yet.
- Three tasks and one run each say little. Use `RUNS=5` or more.
