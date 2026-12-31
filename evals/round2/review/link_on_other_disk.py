#!/usr/bin/env python3
"""The project lies on another disk than ~/.pahreba. A link the check moves away is deleted, not kept."""
import glob, os, subprocess, sys
sys.path.insert(0, os.environ.get("PAHREBA_REPO", os.getcwd()) + "/evals/perf")
from common import *
base, home = folder("disk"), folder("home")
image, mnt = base + "/d.dmg", base + "/mnt"; os.mkdir(mnt)
subprocess.run(["hdiutil", "create", "-quiet", "-size", "20m", "-fs", "APFS", "-volname", "vrev2", image], check=True)
subprocess.run(["hdiutil", "attach", "-quiet", "-nobrowse", "-mountpoint", mnt, image], check=True)
try:
    ws = mnt + "/ws"; os.makedirs(ws)
    server = Server([{"tool": "run", "args": {"command": "ln -s shared/settings .envrc"}}, {"say": "Done."}])
    p = subprocess.run([PAHREBA, "--port", server.port, "go"], cwd=ws, env=env(home), capture_output=True, text=True,
                       stdin=subprocess.DEVNULL, timeout=120)
    server.close()
    print(p.stderr.strip()[-400:])
    # `glob` skips names that start with a dot.
    kept = [f for f in (os.path.join(q, n) for q in glob.glob(home + "/.pahreba/quarantine/*") for n in os.listdir(q))
            if os.path.islink(f) or os.path.exists(f)]
    gone = not os.path.lexists(ws + "/.envrc")
    print("the link is gone from the project:", gone, "| kept in quarantine:", kept)
finally:
    subprocess.run(["hdiutil", "detach", "-quiet", "-force", mnt], check=True)
    remove(base, home)
sys.exit(1 if gone and not kept else 0)
