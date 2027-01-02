#!/usr/bin/env python3
"""Start to first request; a full pipe and a slow reader; a closed pipe.

use: start_and_pipe.py [start pipe]
"""
import os, signal, subprocess, sys, time
from common import *
from stream_server import start as stream

which = sys.argv[1:] or ["start", "pipe"]


def start():
    root, home = folder("start"), folder("home")
    files(root, 20000, 100)
    for title in ("empty ~/.stayput", "used ~/.stayput"):
        ms = []
        for i in range(30):
            if title.startswith("empty"):
                remove(home + "/.stayput")
            r = task([{"say": "Hi."}], root, home)
            ms.append((r["requests"][0] - r["start"]) * 1000)
        print("start -> first chat request, %s, 20,000 files: %s ms (30 runs); %s" % (title, stats(ms), load()))
    remove(root, home)


def pipe():
    """Nobody reads. Does one Ctrl-C, a second one, SIGTERM or `stayput stop` end it?"""
    for stream_name in ("stdout", "stderr"):
        for how in ("SIGINT", "SIGTERM", "stop", "reader"):
            root, home = folder("pipe"), folder("home")
            port, close = stream(3000000, 100)
            args = [STAYPUT, "--port", str(port), "go"]
            if stream_name == "stderr":
                args.insert(1, "--json")
            full = stream_name == "stdout"
            p = subprocess.Popen(args, cwd=root, env=env(home), stdin=subprocess.DEVNULL,
                                 stdout=subprocess.PIPE if full else subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            if not full:
                p.kill()
                p.wait()
                close()
                remove(root, home)
                continue
            time.sleep(2)
            blocked = p.poll() is None
            began = time.time()
            if how == "reader":
                p.stdout.read()
            elif how == "stop":
                said = stayput(["stop"], root, home)[2]
            else:
                p.send_signal(getattr(signal, how))
            try:
                code = p.wait(5)
                result = "ended with %s after %.0f ms" % (code, (time.time() - began) * 1000)
            except subprocess.TimeoutExpired:
                result = "still running after 5 s"
                p.send_signal(signal.SIGINT)
                try:
                    result += "; second signal: ended with %s" % p.wait(5)
                except subprocess.TimeoutExpired:
                    result += "; second signal: still running"
                    p.kill()
            out = p.stdout.read()
            db = journal(home)
            last = db.execute("select payload from event order by seq desc limit 1").fetchone()[0]
            db.close()
            print("full %s, %-7s blocked %s; %s; last record %s" %
                  (stream_name, how + ":", blocked, result, last.decode()[:50]))
            close()
            remove(root, home)
    root, home = folder("closed"), folder("home")
    port, close = stream(3000000, 100)
    p = subprocess.run("%s --port %d go | head -c 100 >/dev/null; echo ${PIPESTATUS[0]}" % (STAYPUT, port), shell=True,
                       executable="/bin/bash", cwd=root, env=env(home), capture_output=True, text=True, timeout=120)
    print("closed pipe (| head -c 100): exit", p.stdout.strip(), p.stderr.strip()[-60:])
    close()
    remove(root, home)


for name in which:
    globals()[name]()
