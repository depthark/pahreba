#!/usr/bin/env python3
"""SECURITY.md: recognised secrets are left out of the history of sessions. Checked for a task and a guest.
The "agent" is a scripted stand-in in a folder of its own; no real agent is in PATH."""
import glob, os, subprocess, sys, time
sys.path.insert(0, os.environ.get("STAYPUT_REPO", os.getcwd()) + "/evals/perf")
from common import *
TOKEN = "ghp_" + "aB3dE5fG7hJ9kL1mN3pQ5rS7tU9vW1xY3zA5"  # invented
ws, home, tools = folder("ws"), folder("home"), folder("bin")
open(tools + "/claude-agent-acp", "w").write('''#!/usr/bin/env python3
import json, sys
def out(m): print(json.dumps(dict(jsonrpc="2.0", **m)), flush=True)
for line in sys.stdin:
    m = json.loads(line); how = m.get("method")
    if how == "initialize": out(dict(id=m["id"], result=dict(protocolVersion=1)))
    elif how == "session/new": out(dict(id=m["id"], result=dict(sessionId="s1")))
    elif how == "session/prompt":
        said = m["params"]["prompt"][0]["text"]
        out(dict(method="session/update", params=dict(sessionId="s1", update=dict(sessionUpdate="agent_message_chunk", content=dict(type="text", text="I got: " + said + "\\n")))))
        out(dict(id=m["id"], result=dict(stopReason="end_turn")))
''')
os.chmod(tools + "/claude-agent-acp", 0o755)
e = env(home); e["PATH"] = tools + ":/usr/bin:/bin"
def v(*a):
    return subprocess.run([STAYPUT, *a], cwd=ws, env=e, capture_output=True, text=True, stdin=subprocess.DEVNULL, timeout=60)
server = Server([{"say": "ok"}])
v("--port", server.port, "start", "use " + TOKEN)
v("guest", "claude", "use " + TOKEN, "--no-sandbox", "--name", "g")
time.sleep(3)
bad = []
for path in sorted(glob.glob(home + "/.stayput/sessions/*/*")):
    if os.path.isfile(path) and TOKEN.encode() in open(path, "rb").read():
        kind = "guest" if '"guest"' in open(os.path.dirname(path) + "/info.json").read() else "task"
        bad.append((kind, os.path.basename(path)))
print("files of the sessions that hold the token:", bad)
shown = v("sessions").stdout
print("`stayput sessions` prints the token:", TOKEN in shown)
v("stop"); server.close(); remove(ws, home, tools)
sys.exit(1 if bad else 0)
