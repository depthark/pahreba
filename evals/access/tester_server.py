#!/usr/bin/env python3
"""A scripted model for the human screen reader test. No real model and no network is needed.

    python3 tester_server.py [port] [folder]

Makes the test folder (default ./stayput-test) and listens on 127.0.0.1 (default port 8080) until
Ctrl-C. What it does depends on one word in the task: summarize, outside, edit, slow or busy.
Works on macOS, Linux and Windows with Python 3 only.
"""
import json, os, sys, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

SUMMARY = ("The meeting was about the budget. The budget is 40 euro. Three points follow:\n"
           "1. Book the room.\n2. Send the invitation.\n3. Bring coffee.\n")
NEW = "export PORT=443\nexport HOST=a.invalid\nexport NAME=test\n"


def plan(task, done):
    """The next turn for a task: ("call", tool, args), ("say", text) or ("busy",)."""
    if "summarize" in task:
        return ("say", SUMMARY) if done else ("call", "read", {"path": "notes.md"})
    if "outside" in task:
        return ("say", "I have finished.") if done else ("call", "read", {"path": "../outside.txt"})
    if "edit" in task:
        args = {"path": ".envrc", "old": "export PORT=80\n", "new": NEW}
        return ("say", "I have finished.") if done else ("call", "edit", args)
    if "slow" in task:
        time.sleep(70)
    if "busy" in task:
        return ("busy",)
    return ("say", "This is the scripted model. Use summarize, outside, edit, slow or busy.")


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def reply(self, status, kind, body, headers=()):
        data = body.encode()
        self.send_response(status)
        for name, value in [("content-type", kind), ("content-length", str(len(data))), *headers]:
            self.send_header(name, value)
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):
        self.reply(200, "application/json", json.dumps({"data": [{"id": "scripted", "meta": {"n_ctx": 8192}}]}))

    def do_POST(self):
        body = self.rfile.read(int(self.headers.get("content-length", 0)))
        if self.path.endswith("input_tokens"):
            return self.reply(200, "application/json", json.dumps({"input_tokens": len(body) // 4}))
        messages = json.loads(body)["messages"]
        last = max(i for i, m in enumerate(messages) if m["role"] == "user")
        done = any(m["role"] == "tool" for m in messages[last:])
        turn = plan(messages[last]["content"].lower(), done)
        if turn[0] == "busy":
            return self.reply(429, "text/plain", "", [("retry-after", "3")])
        if turn[0] == "call":
            call = {"index": 0, "id": f"call{len(messages)}", "type": "function",
                    "function": {"name": turn[1], "arguments": json.dumps(turn[2])}}
            choices = [{"index": 0, "delta": {"tool_calls": [call]}}, {"index": 0, "delta": {}, "finish_reason": "tool_calls"}]
        else:
            choices = [{"index": 0, "delta": {"content": turn[1]}}, {"index": 0, "delta": {}, "finish_reason": "stop"}]
        events = "".join(f"data: {json.dumps({'choices': [c]})}\n\n" for c in choices)
        self.reply(200, "text/event-stream", events + "data: [DONE]\n\n")


def prepare(folder):
    os.makedirs(os.path.join(folder, "project"), exist_ok=True)
    os.makedirs(os.path.join(folder, "home"), exist_ok=True)
    for name, text in [("project/notes.md", "Invented meeting. Budget is 40 euro.\n"),
                       ("project/.envrc", "export PORT=80\n"), ("outside.txt", "An invented sentence.\n")]:
        with open(os.path.join(folder, name), "w", newline="\n") as handle:
            handle.write(text)


if __name__ == "__main__":
    port = int(sys.argv[1]) if len(sys.argv) > 1 else 8080
    folder = sys.argv[2] if len(sys.argv) > 2 else "stayput-test"
    prepare(folder)
    server = ThreadingHTTPServer(("127.0.0.1", port), Handler)
    print(f"Ready. Test folder: {os.path.abspath(folder)}. Port {port}.", flush=True)
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        pass
