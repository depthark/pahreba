#!/usr/bin/env python3
"""Journal: size and time after many tasks, after one long task, and after 100 uses of one project.

use: journal_growth.py [many long uses]
"""
import os, pty, select, subprocess, sys, time
from common import *

which = sys.argv[1:] or ["many", "long", "uses"]


def on_tty(args, cwd, home):
    """`approve` wants a terminal; it opens the task (checks the whole chain) and ends."""
    master, slave = pty.openpty()
    began = time.time()
    p = subprocess.Popen(["/usr/bin/time", "-l", STAYPUT] + args, cwd=cwd, env=env(home), stdin=slave, stdout=slave,
                         stderr=slave)
    os.close(slave)
    text = b""
    while True:
        if select.select([master], [], [], 0.05)[0]:
            try:
                data = os.read(master, 65536)
                if not data:
                    break
                text += data
                continue
            except OSError:
                break
        if p.poll() is not None:
            break
    p.wait()
    os.close(master)
    return (time.time() - began) * 1000, text


def commands(root, home, times=7):
    tid = journal(home).execute("select task from event order by seq desc limit 1").fetchone()[0]
    for name, args in [("tasks", ["tasks"]), ("journal verify", ["journal", "verify"])]:
        rs = [stayput(args, root, home) for _ in range(times)]
        print("  %-22s %s ms, peak %.0f MB (exit %d)" %
              (name, stats([r[0] for r in rs]), max(r[1] for r in rs), rs[0][2].returncode))
    opened = [on_tty(["approve", tid], root, home)[0] for _ in range(times)]
    print("  %-22s %s ms" % ("open last task", stats(opened)))
    new = [task([{"say": "Hello."}], root, home) for _ in range(times)]
    print("  %-22s %s ms, peak %.0f MB" % ("new task, say only", stats([r["wall"] for r in new]),
                                           max(r["mem"] for r in new)))
    db = journal(home)
    rows, payload = db.execute("select count(*), sum(length(payload)) from event").fetchone()
    db.close()
    print("  journal %d rows, %.1f MB payload, %.1f MB on disk; blobs %d files, %.1f MB; %s" %
          (rows, payload / 1e6, size(home + "/.stayput")[1] / 1e6 - size(home + "/.stayput/blobs")[1] / 1e6,
           size(home + "/.stayput/blobs")[2], size(home + "/.stayput/blobs")[0] / 1e6, load()))


def undo_time(root, home):
    wall, mem, p = stayput(["undo"], root, home)
    print("  %-22s %.0f ms, peak %.0f MB: %s" % ("undo", wall, mem, p.stderr.decode().split("\n")[0][:80]))


def many():
    root, home = folder("many"), folder("home")
    files(root, 20, 2000)
    firsts = []
    for i in range(1000):
        r = task([{"say": "Answer %d." % i}], root, home)
        if i < 20 or i >= 980:
            firsts.append(r["wall"])
    print("\n== 1,000 tasks (say only)")
    print("  task 1-20: %s ms; task 981-1000: %s ms" % (stats(firsts[:20]), stats(firsts[20:])))
    commands(root, home)
    remove(root, home)


def long_task():
    """40 steps (the limit): 38 commands that each write a file, one read, one answer."""
    for count in (20, 5000):
        root, home = folder("long"), folder("home")
        files(root, count, 2000)
        steps = [{"tool": "run", "args": {"command": "echo %d > out%d.txt" % (i, i)}} for i in range(38)]
        steps += [{"tool": "read", "args": {"path": "out0.txt"}}, {"say": "Done."}]
        r = task(steps, root, home)
        print("\n== one task of 40 steps, %d files: %.0f s, peak %.0f MB" % (count, r["wall"] / 1000, r["mem"]))
        commands(root, home, 5)
        undo_time(root, home)
        remove(root, home)


def uses():
    root, home = folder("uses"), folder("home")
    files(root, 5000, 2000)
    print("\n== 100 uses of one project (5,000 files), each one command that appends to 10 files")
    cmd = "for f in src/d0000/f00000%d.rs; do echo x >> $f; done"
    for i in range(1, 101):
        each = "for n in 0 1 2 3 4 5 6 7 8 9; do echo %d >> src/d0001/f00010$n.rs; done" % i
        task([{"tool": "run", "args": {"command": each}}, {"say": "Done."}], root, home)
        if i in (1, 10, 50, 100):
            db = journal(home)
            payload = db.execute("select sum(length(payload)) from event").fetchone()[0]
            db.close()
            b = size(home + "/.stayput/blobs")
            print("  after %3d: journal payload %.1f MB, blobs %d files %.1f MB, ~/.stayput %.1f MB" %
                  (i, payload / 1e6, b[2], b[0] / 1e6, size(home + "/.stayput")[1] / 1e6))
            sys.stdout.flush()
    commands(root, home, 5)
    undo_time(root, home)
    remove(root, home)


for name in which:
    {"many": many, "long": long_task, "uses": uses}[name]()
    sys.stdout.flush()
