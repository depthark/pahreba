#!/usr/bin/env python3
"""Checks the recordings: control bytes, line lengths at 40 cells and 80 columns, silences. Run after
record.py. Writes situations.md."""
import json, os, re, textwrap

HERE = os.path.dirname(os.path.abspath(__file__))
# Text of the scripted model and of commands, not of Stayput.
NOT_OURS = re.compile(r"(answer:|^\{|echo |printf |item-\d|example\.invalid|a\.invalid|summarize notes\.md|read the other file)")


def lines_of(run):
    text = "".join(data for _, stream, data in run["chunks"] if stream != "key")
    return text, [line for line in re.sub("\r+\n", "\n", text).split("\n") if line.strip()]


with open(os.path.join(HERE, "results", "en.jsonl")) as handle:
    runs = [json.loads(line) for line in handle]
esc = sum(lines_of(r)[0].count("\x1b") for r in runs)
cr = sum(len(re.findall("\r(?![\r\n])", lines_of(r)[0])) for r in runs)
unique = sorted({l for r in runs if r["scenario"][:2] not in ("06", "54", "56", "57", "61") for l in lines_of(r)[1]
                 if not NOT_OURS.search(l)})
print(f"== {len(runs)} runs, ESC bytes {esc}, lone CR {cr}")
print(f"different lines {len(unique)}, over 40 characters {sum(len(l) > 40 for l in unique)}, "
      f"over 80 {sum(len(l) > 80 for l in unique)}")
for r in runs:
    times = [0.0] + [at for at, stream, _ in r["chunks"] if stream != "key"]
    gap = max((b - a for a, b in zip(times, times[1:])), default=0)
    if gap >= 10:
        print(f"silence {gap:.0f} s: {r['scenario']}")

print("\n== An approval at 40 cells (braille) and 80 columns")
run = next(r for r in runs if r["scenario"] == "10-approve-edit")
block = [l.replace("\x07", "") for l in lines_of(run)[1]]
block = block[block.index("Approval needed."):]
block = block[: next(i for i, l in enumerate(block) if l.startswith("Type yes")) + 1]
for width in (40, 80):
    rows = [row for line in block for row in textwrap.wrap(re.sub(r"/\S*?/work/|WORK/", "/home/ana/web/", line), width)]
    print(f"-- {width}: {len(block)} lines become {len(rows)} rows")
    print("\n".join(rows))


def last_words(run):
    """The lines a person hears last, or at the question."""
    lines = [l.replace("\x07", "") for l in lines_of(run)[1]]
    skip = re.compile(r"^(answer: Done\.|Done\.|\s*-h, --help|\s*-V, --version|\x04|\^D)")
    kept = [l for l in lines if not skip.match(l)] or lines
    text = " / ".join(kept[-2:]) if kept else "(nothing)"
    return (text[:110] + " ...") if len(text) > 110 else text


def table():
    """Writes situations.md: every run with its exit code, time and last lines."""
    rows = ["# All situations", "", "Made by `analyse.py`. Full text with timing: `results/en.md`; exact bytes: `results/en.jsonl`.",
            "", "| Situation | Command | Exit, seconds | Last lines |", "|---|---|---|---|"]
    for run in sorted(runs, key=lambda r: (r["scenario"], r["run"])):
        command = "stayput " + " ".join(a if len(a) < 30 else a[:27] + "..." for a in run["args"])
        cells = [run["scenario"], f"`{command}`", f"{run['exit']}, {run['seconds']}", last_words(run)]
        rows.append("| " + " | ".join(c.replace("|", "\\|") for c in cells) + " |")
    with open(os.path.join(HERE, "situations.md"), "w") as out:
        out.write("\n".join(rows) + "\n")


table()
