#!/usr/bin/env python3
"""`search` and `read` on big trees, big files, long lines, binary and hostile files.

use: search_read.py [-n 5]
The time of a call is journal time: intent -> result.
"""
import json, random, sys
from common import *

times = int(sys.argv[sys.argv.index("-n") + 1]) if "-n" in sys.argv else 5


def fill(unit, size):
    return (unit * (size // len(unit) + 1))[:size]


def measure(title, root, calls):
    home = folder("home")
    print("\n== %s; %s" % (title, load()))
    for name, args in calls:
        ms, mem, out = [], 0, ""
        for _ in range(times):
            r = task([{"tool": name, "args": args}, {"say": "Done."}], root, home)
            db = journal(home)
            at = {}
            for ts, payload in db.execute("select ts, payload from event where kind='record' order by seq"):
                rec = json.loads(payload)
                if rec["kind"] in ("intent", "result"):
                    at[rec["kind"]] = ts
                    if rec["kind"] == "result":
                        out = rec["block"]["content"]
            db.close()
            ms.append(at["result"] - at["intent"])
            mem = max(mem, r["mem"])
        print("  %-7s %-44s %s ms, peak %.0f MB, answer %d bytes: %r" %
              (name, json.dumps(args)[:44], stats(ms), mem, len(out), out.split("\n")[0][:60]))
    remove(home)


root = folder("tree")
files(root, 20000, 2000)
measure("20,000 small files, 40 MB", root, [("search", {"text": "nowhere_to_be_found"}), ("search", {"text": "ordinary"})])
remove(root)

root = folder("big")
files(root, 200, 1000000)
measure("200 files of 1 MB", root, [("search", {"text": "nowhere_to_be_found"})])
remove(root)

if "--search-only" in sys.argv:
    raise SystemExit

root = folder("odd")
write(root + "/oneline.txt", fill(b"word ", 4 * 1024 * 1024 - 10) + b"end")
write(root + "/binary.bin", random.Random(1).randbytes(4000000))
with open(root + "/huge.log", "wb") as f:
    for _ in range(300):
        f.write(fill(b"a line of a log file\n", 1000000))
measure("one 4 MB line, 4 MB binary, one 300 MB file", root, [
    ("read", {"path": "oneline.txt"}), ("read", {"path": "binary.bin"}), ("read", {"path": "huge.log"}),
    ("read", {"path": "huge.log", "offset": 100, "limit": 10}), ("search", {"text": "end"})])
remove(root)

for name, unit in [("assignments", b"token=abcdefgh1 "), ("urls", b"a://b:c@"), ("pem", b"-----BEGIN PRIVATE KEY "),
                   ("bearer", b"authorization: bearer "), ("jwt", b"eyJaaaaaaaa.eyJ")]:
    root = folder("hostile")
    write(root + "/x.txt", fill(unit, 1000000))
    write(root + "/x4.txt", fill(unit, 4000000))
    measure("hostile text for the secret scan: " + name, root,
            [("read", {"path": "x.txt"}), ("read", {"path": "x4.txt"})])
    remove(root)
