#!/usr/bin/env python3
"""Memory and time: a command that prints a lot, a model that streams a lot, a big file.

use: memory.py [command stream file terminal]
"""
import http.server, json, os, pty, select, subprocess, sys, threading, time
from common import *
from stream_server import start

which = sys.argv[1:] or ["command", "stream", "terminal", "file"]


def command():
    root = folder("cmd")
    files(root, 5, 100)
    for mb in (1, 100, 300):
        rs = []
        for _ in range(3):
            home = folder("home")
            cmd = "head -c %d /dev/zero | tr '\\0' a" % (mb * 1000000)
            rs.append(task([{"tool": "run", "args": {"command": cmd}}, {"say": "Done."}], root, home))
            remove(home)
        print("command prints %4d MB: task %s ms, peak %.0f MB; %s" %
              (mb, stats([r["wall"] for r in rs]), max(r["mem"] for r in rs), load()))
    remove(root)


def stream():
    root = folder("stream")
    for total, piece in [(1, 20), (10, 200), (30, 1000), (50, 1000)]:
        port, stop = start(total * 1000000, piece)
        home = folder("home")
        wall, mem, p = pahreba(["--port", str(port), "go"], root, home)
        stop()
        err = [l for l in p.stderr.decode(errors="replace").splitlines() if l.startswith("Error")]
        print("model streams %2d MB in pieces of %4d B: %.0f ms, peak %.0f MB, exit %d, stdout %.1f MB %s; %s" %
              (total, piece, wall, mem, p.returncode, len(p.stdout) / 1e6, err[:1], load()))
        remove(home)
    remove(root)


def on_terminal(total, piece, limit=120):
    """stdout is a terminal that is read at once, so the answer goes through the sentence cutter."""
    root, home = folder("tty"), folder("home")
    port, stop = start(total, piece)
    master, slave = pty.openpty()
    began = time.time()
    p = subprocess.Popen([PAHREBA, "--port", str(port), "go"], cwd=root, env=env(home), stdin=subprocess.DEVNULL,
                         stdout=slave, stderr=subprocess.DEVNULL)
    os.close(slave)
    got = 0
    while time.time() - began < limit:
        if select.select([master], [], [], 0.1)[0]:
            try:
                data = os.read(master, 65536)
            except OSError:
                break
            if not data:
                break
            got += len(data)
        elif p.poll() is not None:
            break
    took = time.time() - began
    try:
        p.wait(5)
    except subprocess.TimeoutExpired:
        pass
    done = p.poll() is not None
    p.kill()
    p.wait()
    stop()
    os.close(master)
    print("terminal: answer of %5.2f MB in pieces of %7d B: %.2f s%s; %s" %
          (total / 1e6, piece, took, "" if done else " and NOT finished (killed)", load()))
    remove(root, home)
    sys.stdout.flush()


def terminal():
    for total, piece in [(1000000, 20), (250000, 250000), (500000, 500000), (1000000, 1000000),
                         (2000000, 2000000), (4000000, 4000000)]:
        on_terminal(total, piece)


def file():
    root = folder("bigfile")
    files(root, 5, 100)
    with open(root + "/data.bin", "wb") as f:
        for _ in range(300):
            f.write(os.urandom(1000000))
    home = folder("home")
    rs = [task([{"tool": "run", "args": {"command": "true"}}, {"tool": "run", "args": {"command": ":"}},
                {"say": "Done."}], root, home) for _ in range(4)]
    print("300 MB file, two commands: first task %.0f ms, later %s ms, peak %.0f MB, ~/.pahreba %.0f MB; %s" %
          (rs[0]["wall"], stats([r["wall"] for r in rs[1:]]), max(r["mem"] for r in rs),
           size(home + "/.pahreba")[1] / 1e6, load()))
    # The command changes the file: every change keeps a new full copy.
    for i in range(3):
        task([{"tool": "run", "args": {"command": "echo %d >> data.bin" % i}}, {"say": "Done."}], root, home)
    print("after 3 commands that append a line: ~/.pahreba %.0f MB of content" % (size(home + "/.pahreba")[0] / 1e6))
    began = time.time()
    wall, mem, p = pahreba(["undo"], root, home)
    print("undo: %.0f ms, peak %.0f MB, exit %d" % (wall, mem, p.returncode))
    remove(root, home)


for name in which:
    globals()[name]()
    sys.stdout.flush()
