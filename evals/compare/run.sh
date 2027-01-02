#!/usr/bin/env bash
# Usage: STAYPUT=/path/to/stayput ./run.sh PORT
# A llama-server with --metrics must already listen on PORT. See README.md.
set -euo pipefail

port=${1:?usage: run.sh PORT}
stayput=${STAYPUT:?set STAYPUT to the stayput program}
runs=${RUNS:-1}
here=$(cd "$(dirname "$0")" && pwd)
command -v pi >/dev/null || { echo "pi is not on PATH" >&2; exit 1; }

scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
mkdir -p "$scratch/home" "$scratch/pi-agent"
cat >"$scratch/pi-agent/models.json" <<JSON
{ "providers": { "local": { "baseUrl": "http://127.0.0.1:$port/v1", "api": "openai-completions",
  "apiKey": "none", "models": [ { "id": "local" } ] } } }
JSON

tokens() {
  curl -sf "http://127.0.0.1:$port/metrics" |
    awk '/^llamacpp:(prompt_tokens_total|tokens_predicted_total) / { sum += $2; found++ }
         END { if (found != 2) exit 1; printf "%d\n", sum }'
}

run_agent() { # agent folder task
  cd "$2"
  case $1 in
    stayput) env -i PATH="$PATH" HOME="$scratch/home" "$stayput" --port "$port" "$3" ;;
    pi) env -i PATH="$PATH" HOME="$scratch/home" pi --agent-dir "$scratch/pi-agent" --model local/local \
      -p --no-session --no-extensions --no-mcp --no-skills --no-prompt-templates --no-context-files "$3" ;;
  esac
}

tokens >/dev/null || { echo "no metrics on port $port; start llama-server with --metrics" >&2; exit 1; }
printf 'task\tagent\trun\tsuccess\ttokens\n'
for task in "$here"/tasks/*/; do
  name=$(basename "$task")
  for agent in stayput pi; do
    for run in $(seq "$runs"); do
      work="$scratch/$name-$agent-$run"
      cp -R "$task/work" "$work"
      before=$(tokens)
      (run_agent "$agent" "$work" "$(cat "$task/task.txt")") >"$work.log" 2>&1 </dev/null || true
      used=$(($(tokens) - before))
      if (cd "$work" && bash "$task/check.sh") >/dev/null 2>&1; then success=yes; else success=no; fi
      printf '%s\t%s\t%s\t%s\t%s\n' "$name" "$agent" "$run" "$success" "$used"
    done
  done
done
