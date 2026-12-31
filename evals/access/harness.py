"""Runs the real `pahreba` in a pseudo terminal against a scripted local model and records bytes and time.

Only the standard library. Unix only. HOME is always a new temporary folder.
"""
import fcntl, json, os, pty, re, select, signal, struct, subprocess, tempfile, termios, threading, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
PAHREBA = os.environ.get("PAHREBA") or os.path.join(ROOT, "target", "debug", "pahreba")
PATIENCE = 90


class Fake(ThreadingHTTPServer):
    """A llama-server that answers from a list of turns. When the list ends it says "Done."."""

    daemon_threads = True

    def __init__(self, turns, model="scripted", n_ctx=8192):
        super().__init__(("127.0.0.1", 0), Handler)
        self.turns, self.model, self.n_ctx, self.step = list(turns), model, n_ctx, 0
        self.lock = threading.Lock()
        threading.Thread(target=self.serve_forever, daemon=True).start()

    def handle_error(self, request, client_address):
        pass  # Pahreba closes the connection when it is stopped.


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def plain(self, status, body, headers=()):
        data = body.encode()
        self.send_response(status)
        for name, value in headers:
            self.send_header(name, value)
        self.send_header("content-length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):
        meta = {"n_ctx": self.server.n_ctx}
        self.plain(200, json.dumps({"data": [{"id": self.server.model, "meta": meta}]}))

    def do_POST(self):
        body = self.rfile.read(int(self.headers.get("content-length", 0)))
        if self.path.endswith("input_tokens"):
            return self.plain(200, json.dumps({"input_tokens": len(body) // 4}))
        with self.server.lock:
            step, self.server.step = self.server.step, self.server.step + 1
        turns = self.server.turns
        turn = turns[step] if step < len(turns) else {"say": "Done."}
        time.sleep(turn.get("delay", 0))
        if "status" in turn:
            return self.plain(turn["status"], turn.get("body", ""), turn.get("headers", ()))
        self.send_response(200)
        self.send_header("content-type", "text/event-stream")
        self.end_headers()
        finish = "stop"
        if "call" in turn:
            finish = "tool_calls"
            tool, args = turn["call"]
            self.event({"tool_calls": [{"index": 0, "id": f"call{step}", "type": "function",
                                        "function": {"name": tool, "arguments": json.dumps(args)}}]})
        say = turn.get("say", [])
        for delay, text in [(0, say)] if isinstance(say, str) else say:
            time.sleep(delay)
            self.event({"content": text})
        if "raw" in turn:
            self.wfile.write(turn["raw"].encode())
            return
        if turn.get("cut"):
            return
        self.event({}, turn.get("finish", finish))
        usage = {"prompt_tokens": 10, "completion_tokens": turn.get("tokens", 5)}
        self.wfile.write(f"data: {json.dumps({'choices': [], 'usage': usage})}\n\ndata: [DONE]\n\n".encode())

    def event(self, delta, finish=None):
        choice = {"index": 0, "delta": delta, "finish_reason": finish}
        self.wfile.write(f"data: {json.dumps({'choices': [choice]})}\n\n".encode())
        self.wfile.flush()


def controlling_terminal():
    os.setsid()
    fcntl.ioctl(0, termios.TIOCSCTTY, 0)


class Run:
    """One start of a program. `mode`: tty, or notty (standard input and outputs are not a terminal)."""

    def __init__(self, argv, cwd, env, mode="tty", columns=80, stdin=None):
        self.log, self.start = [], time.monotonic()  # (seconds, "out" or "key", bytes)
        if mode == "tty":
            self.master, slave = pty.openpty()
            fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 40, columns, 0, 0))
            self.proc = subprocess.Popen(argv, cwd=cwd, env=env, stdin=slave, stdout=slave, stderr=slave,
                                         preexec_fn=controlling_terminal, close_fds=True)
            os.close(slave)
            self.sources = [self.master]
        else:
            self.master = None
            self.proc = subprocess.Popen(argv, cwd=cwd, env=env, stdin=subprocess.PIPE, start_new_session=True,
                                         stdout=subprocess.PIPE, stderr=subprocess.PIPE)
            self.proc.stdin.write((stdin or "").encode())
            self.proc.stdin.close()
            self.sources = [self.proc.stdout.fileno(), self.proc.stderr.fileno()]
            self.names = {self.sources[0]: "stdout", self.sources[1]: "stderr"}
        self.thread = threading.Thread(target=self.read, daemon=True)
        self.thread.start()
        self.matched = 0

    def read(self):
        open_ = list(self.sources)
        while open_:
            ready, _, _ = select.select(open_, [], [], 0.2)
            for fd in ready:
                try:
                    data = os.read(fd, 65536)
                except OSError:
                    data = b""
                if not data:
                    open_.remove(fd)
                    continue
                stream = "out" if self.master is not None else self.names[fd]
                self.log.append((round(time.monotonic() - self.start, 3), stream, data))
            if not ready and self.proc.poll() is not None:
                break

    def output(self):
        return b"".join(data for _, stream, data in list(self.log) if stream != "key")

    def wait(self, text):
        limit = time.monotonic() + PATIENCE
        while True:
            at = self.output().find(text.encode(), self.matched)
            if at >= 0:
                self.matched = at + len(text.encode())
                return True
            if time.monotonic() > limit or (self.proc.poll() is not None and not self.thread.is_alive()):
                self.log.append((round(time.monotonic() - self.start, 3), "key", f"NEVER SEEN {text!r}".encode()))
                return False
            time.sleep(0.01)

    def send(self, keys):
        data = keys if isinstance(keys, bytes) else keys.encode()
        self.log.append((round(time.monotonic() - self.start, 3), "key", data))
        os.write(self.master, data)

    def end(self):
        try:
            code = self.proc.wait(PATIENCE)
        except subprocess.TimeoutExpired:
            os.killpg(self.proc.pid, signal.SIGKILL)
            code = "killed: still running"
        self.thread.join(5)
        return code, round(time.monotonic() - self.start, 2)


class Place:
    """A project folder, a file outside it and a home folder, all new."""

    def __init__(self, lang, files=None):
        self.top = tempfile.TemporaryDirectory(prefix="pahreba-access-")
        top = os.path.realpath(self.top.name)
        self.work, self.home = os.path.join(top, "work"), os.path.join(top, "home")
        os.makedirs(self.work)
        os.makedirs(self.home)
        base = {"notes.md": "Invented meeting. Budget is 40 euro.\n", ".envrc": "export PORT=80\n",
                "../other.txt": "OUTSIDE invented sentence.\n"}
        base.update(files or {})
        for name, text in base.items():
            path = os.path.normpath(os.path.join(self.work, name))
            os.makedirs(os.path.dirname(path), exist_ok=True)
            with open(path, "w") as handle:
                handle.write(text)
        self.env = {"HOME": self.home, "PAHREBA_LANG": lang, "TERM": "xterm-256color", "PATH": "/usr/bin:/bin"}


def visible(data):
    """The bytes as text, with control bytes written out. CR LF of the terminal is one newline."""
    text = re.sub("\r+\n", "\n", data.decode("utf-8", "backslashreplace"))
    return "".join(ch if ch == "\n" or (ch >= " " and ch != "\x7f") else f"<{ord(ch):02X}>" for ch in text)


def transcript(log):
    out, last = [], 0.0
    for at, stream, data in log:
        if at - last >= 2:
            out.append(f"\n~~ {at - last:.1f} s with no output ~~\n" if stream != "key" else "")
        last = at
        if stream == "key":
            out.append(f"\n>>> keys {data.decode('utf-8', 'backslashreplace')!r} at {at:.1f} s\n")
        else:
            prefix = "" if stream == "out" else f"[{stream}] "
            out.append(prefix + visible(data))
    return "".join(out).replace("\n\n>>>", "\n>>>")
