#!/usr/bin/env python3
"""The first command in a project (nothing saved yet), repeated with a fresh HOME each time.

use: cold.py [-n 3] [files]      prints the whole task and its snapshot phase
"""
import sys
from common import *

times = int(sys.argv[sys.argv.index("-n") + 1]) if "-n" in sys.argv else 3
count = int(sys.argv[-1]) if sys.argv[-1].isdigit() and sys.argv[-2:-1] != ["-n"] else 5000
root = folder("cold")
files(root, count, 2000)
wall, snap, before = [], [], load()
for _ in range(times):
    home = folder("home")
    wall.append(task([{"tool": "run", "args": {"command": "true"}}, {"say": "Done."}], root, home)["wall"])
    at = dict(journal(home).execute("select case when kind='record' then json_extract(cast(payload as text),'$.kind') "
                                    "else kind end, ts from event"))
    snap.append(at["snapshot"] - at["intent"])
    remove(home)
print("first run, %d files: task %s ms, snapshot %s ms (%d runs); %s -> %s" %
      (count, stats(wall), stats(snap), times, before, load()))
remove(root)
