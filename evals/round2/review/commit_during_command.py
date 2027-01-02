#!/usr/bin/env python3
"""The person commits in another terminal while a command of Stayput runs. Run from the repository root."""
import os, subprocess, sys, time
sys.path.insert(0, os.environ.get("STAYPUT_REPO", os.getcwd()) + "/evals/perf")
from common import *
ws, home = folder("ws"), folder("home")
def git(*a):
    e = env(home); e.update(GIT_AUTHOR_NAME="a", GIT_AUTHOR_EMAIL="a@invalid", GIT_COMMITTER_NAME="a", GIT_COMMITTER_EMAIL="a@invalid")
    return subprocess.run(["git", *a], cwd=ws, env=e, capture_output=True, text=True, check=True).stdout.strip()
git("init", "-q"); write(ws + "/a.txt", b"one\n"); git("add", "."); git("commit", "-qm", "first")
server = Server([{"tool": "run", "args": {"command": "sleep 5"}}, {"say": "Done."}])
p = subprocess.Popen([STAYPUT, "--port", server.port, "go"], cwd=ws, env=env(home), stdout=subprocess.PIPE,
                     stderr=subprocess.PIPE, stdin=subprocess.DEVNULL, text=True)
time.sleep(3)
write(ws + "/a.txt", b"one\ntwo\n"); git("commit", "-qam", "the person's work")
mine = git("rev-parse", "HEAD")
out, err = p.communicate(timeout=60); server.close()
print(err.strip())
log = git("log", "--format=%s")
print("git log afterwards:", log.replace("\n", " | "), "| git status:", git("status", "--short"))
lost = "the person's work" not in log
remove(ws, home)
sys.exit(1 if lost else 0)
