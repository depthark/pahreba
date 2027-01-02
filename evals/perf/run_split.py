#!/usr/bin/env python3
"""`run` with a command that does nothing: where the time goes.

use: run_split.py [small f5k f20k git git10k bigpack ignored] [-n 7]

Each task runs two commands; the numbers below are of the second one. The phases come from the time stamps of the journal (milliseconds):
  plan      model answer -> intent      (snapshot::fits, one walk)
  snapshot  intent -> snapshot stored   (walk, hash of every file, save)
  run+after snapshot -> changes stored  (sandbox and settle)
`sandbox` is timed alone in the same folder by `perf sandbox`; settle = run+after - sandbox.
"""
import json, subprocess, sys, time
from common import *

args = sys.argv[1:]
times = 7
if "-n" in args:
    times = int(args[args.index("-n") + 1])
    del args[args.index("-n"):args.index("-n") + 2]
kinds = args or ["small", "f5k", "f20k", "git", "git10k", "bigpack", "ignored"]

sh = []
for _ in range(50):
    t = time.perf_counter()
    subprocess.run(["sh", "-c", "true"], check=True)
    sh.append((time.perf_counter() - t) * 1000)
print("plain sh -c true, ms median/p95: %.1f / %.1f" % (statistics.median(sh), sorted(sh)[47]))

# Two commands: the first in a process also proves the isolation, the second is the steady state.
turns = [{"tool": "run", "args": {"command": "true"}}, {"tool": "run", "args": {"command": ":"}}, {"say": "Done."}]
for kind in kinds:
    root = project(kind)
    home = folder("home")
    before = load()
    runs = []
    for i in range(times + 1):
        r = task(turns, root, home)
        db = journal(home)
        tid = db.execute("select task from event order by seq desc limit 1").fetchone()[0]
        commands, at, last, refused, denied_after = [], {}, 0, None, 0
        for k, ts, payload in db.execute("select kind, ts, payload from event where task=? order by seq", (tid,)):
            if k == "record":
                rec = json.loads(payload)
                k = rec["kind"]
                if k == "result" and "Exit code 0" not in rec["block"]["content"]:
                    refused = (rec["block"]["content"], at[next(x for x in at if x == "model_answer")])
            if k == "snapshot":
                last = len(payload)
            at[k] = ts
            if k == "denied":
                denied_after = ts - at["model_answer"]
            if k == "result" and not refused:
                commands.append({"plan": at["intent"] - at["model_answer"], "snapshot": at["snapshot"] - at["intent"],
                                 "rest": at["changes"] - at["snapshot"]})
        db.close()
        if refused:
            print("\n== %s: run REFUSED after %d ms: %s" % (kind, denied_after, refused[0]))
            break
        first, second = commands
        r.update(second, first=first, snap=last)
        runs.append(r)
    if not runs:
        remove(root, home)
        continue
    alone = subprocess.run([PERF, "sandbox", root, str(times)], env=env(folder("home")), capture_output=True,
                           text=True, check=True).stdout.split()
    probe, sandbox = float(alone[1]), [float(x) for x in alone[3::2]]
    cold, warm = runs[0], runs[1:]
    content, _, n = size(root)
    print("\n== %s: %d files, %.0f MB; %d warm runs; %s -> %s" % (kind, n, content / 1e6, times, before, load()))
    print("cold (first) run, ms: total %.0f plan %d snapshot %d run+after %d" %
          (cold["wall"], cold["first"]["plan"], cold["first"]["snapshot"],
                                                                       cold["first"]["rest"]))
    for key, title in [("wall", "task, 2 commands"), ("plan", "plan (fits)"), ("snapshot", "snapshot"),
                       ("rest", "sandbox+settle")]:
        print("  %-15s %s ms" % (title, stats([r[key] for r in warm])))
    print("  %-15s %s ms (probe once %.0f ms)" % ("sandbox alone", stats(sandbox), probe))
    print("  %-15s %.0f ms (sandbox+settle minus sandbox alone)" %
          ("settle", statistics.median([r["rest"] for r in warm]) - statistics.median(sandbox)))
    print("  %-15s %s ms (with the probe)" % ("first command", stats([r["first"]["rest"] for r in warm])))
    print("  peak memory     %.0f MB" % max(r["mem"] for r in runs))
    print("  snapshot row    %.2f MB per command" % (warm[-1]["snap"] / 1e6))
    jb = size(home + "/.stayput")
    blobs = size(home + "/.stayput/blobs")
    print("  ~/.stayput after %d runs: %.1f MB; blobs %d files %.1f MB (shares clones with the project)" %
          (len(runs), jb[1] / 1e6, blobs[2], blobs[0] / 1e6))
    sys.stdout.flush()
    remove(root, home)
