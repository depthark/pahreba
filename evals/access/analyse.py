#!/usr/bin/env python3
"""Checks the recordings: control bytes, line lengths at 40 cells and 80 columns, silences, English
left in Slovak and Czech output. Run after record.py."""
import json, os, re, textwrap

HERE = os.path.dirname(os.path.abspath(__file__))
ENGLISH = re.compile(r"\b(the|is|are|not|error|usage|options|print|unknown|sending|did|answer as|invalid|possible values|request|because|unexpected|valid|tip)\b", re.I)
# Text of the scripted model and of commands, not of Pahreba.
NOT_OURS = re.compile(r"(answer:|odpoveď:|odpověď:|^\{|echo |printf |item-\d|example\.invalid|a\.invalid|summarize notes\.md|read the other file)")


def lines_of(run):
    text = "".join(data for _, stream, data in run["chunks"] if stream != "key")
    return text, [line for line in re.sub("\r+\n", "\n", text).split("\n") if line.strip()]


for lang in ["en", "sk", "cs"]:
    with open(os.path.join(HERE, "results", f"{lang}.jsonl")) as handle:
        runs = [json.loads(line) for line in handle]
    esc = sum(lines_of(r)[0].count("\x1b") for r in runs)
    cr = sum(len(re.findall("\r(?![\r\n])", lines_of(r)[0])) for r in runs)
    own = [l for r in runs if r["scenario"][:2] not in ("06", "54", "56", "57", "61") for l in lines_of(r)[1]
           if not NOT_OURS.search(l)]
    print(f"== {lang}: {len(runs)} runs, ESC bytes {esc}, lone CR {cr}")
    unique = sorted(set(own))
    print(f"different lines {len(unique)}, over 40 characters {sum(len(l) > 40 for l in unique)}, "
          f"over 80 {sum(len(l) > 80 for l in unique)}")
    for r in runs:
        times = [0.0] + [at for at, stream, _ in r["chunks"] if stream != "key"]
        gap = max((b - a for a, b in zip(times, times[1:])), default=0)
        if gap >= 10:
            print(f"silence {gap:.0f} s: {r['scenario']}")
    if lang != "en":
        for line in unique:
            if ENGLISH.search(line):
                print("english:", line[:150])

print("\n== Slovak approval at 40 cells (braille) and 80 columns")
with open(os.path.join(HERE, "results", "sk.jsonl")) as handle:
    run = next(json.loads(l) for l in handle if '"10-approve-edit"' in l)
block = [l.replace("\x07", "") for l in lines_of(run)[1]]
block = block[block.index("Treba schválenie."):]
block = block[: next(i for i, l in enumerate(block) if l.startswith("Napíšte")) + 1]
for width in (40, 80):
    rows = [row for line in block for row in textwrap.wrap(re.sub(r"/\S*?/work/|WORK/", "/home/ana/web/", line), width)]
    print(f"-- {width}: {len(block)} lines become {len(rows)} rows")
    print("\n".join(rows))

print("\n== UTF-8 bytes read with a Windows code page (pipe or redirect)")
for page in ("cp852", "cp1250", "cp437"):
    for text in ("Napíšte áno alebo nie.", "Zakázané: Čítanie"):
        print(page, text.encode().decode(page, "replace"))


def last_words(run):
    """The lines a person hears last, or at the question."""
    lines = [l.replace("\x07", "") for l in lines_of(run)[1]]
    skip = re.compile(r"^(answer: Done\.|odpověď: Done\.|odpoveď: Done\.|Done\.|Hotovo\.|\s*-h, --help|\s*-V, --version|\x04|\^D)")
    kept = [l for l in lines if not skip.match(l)] or lines
    text = " / ".join(kept[-2:]) if kept else "(nothing)"
    return (text[:110] + " ...") if len(text) > 110 else text


def table():
    """Writes situations.md: every run with its exit code, time and last lines in three languages."""
    runs = {}
    for lang in ["en", "sk", "cs"]:
        with open(os.path.join(HERE, "results", f"{lang}.jsonl")) as handle:
            for line in handle:
                run = json.loads(line)
                runs.setdefault((run["scenario"], run["run"]), {})[lang] = run
    rows = ["# All situations", "", "Made by `analyse.py`. Full text with timing: `results/<lang>.md`; exact bytes: `results/<lang>.jsonl`.",
            "", "| Situation | Command | Exit, seconds | en | sk | cs |", "|---|---|---|---|---|---|"]
    for key in sorted(runs):
        by = runs[key]
        en = by.get("en") or next(iter(by.values()))
        command = "pahreba " + " ".join(a if len(a) < 30 else a[:27] + "..." for a in en["args"])
        cells = [key[0], f"`{command}`", f"{en['exit']}, {en['seconds']}"]
        cells += [last_words(by[l]) if l in by else "not run" for l in ["en", "sk", "cs"]]
        rows.append("| " + " | ".join(c.replace("|", "\\|") for c in cells) + " |")
    with open(os.path.join(HERE, "situations.md"), "w") as out:
        out.write("\n".join(rows) + "\n")


table()
