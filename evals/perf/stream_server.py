"""A llama-server that answers with as much text as asked, in pieces of a chosen size.
The scripted server of stayput-evals sends one event per answer, which cannot hold 50 MB."""
import http.server, json, threading


def start(total, piece):
    words = "".join("Sentence number %d has some plain words in it. " % i for i in range(2000))
    words = words * (piece // len(words) + 2)

    class Handler(http.server.BaseHTTPRequestHandler):
        def log_message(self, *a):
            pass

        def do_GET(self):
            self.reply("application/json", json.dumps({"data": [{"id": "stream", "meta": {"n_ctx": 1000000000}}]}))

        def reply(self, kind, body):
            self.send_response(200)
            self.send_header("content-type", kind)
            self.send_header("content-length", str(len(body)))
            self.end_headers()
            self.wfile.write(body.encode())

        def do_POST(self):
            self.rfile.read(int(self.headers.get("content-length", 0)))
            if self.path.endswith("input_tokens"):
                return self.reply("application/json", '{"input_tokens": 10}')
            self.send_response(200)
            self.send_header("content-type", "text/event-stream")
            self.end_headers()
            event = lambda d: self.wfile.write(("data: %s\n\n" % json.dumps(d)).encode())
            sent = 0
            try:
                while sent < total:
                    n = min(piece, total - sent)
                    at = sent % 4096
                    event({"choices": [{"index": 0, "delta": {"content": words[at:at + n]}}]})
                    sent += n
                event({"choices": [{"index": 0, "delta": {}, "finish_reason": "stop"}]})
                self.wfile.write(b"data: [DONE]\n\n")
            except OSError:
                pass

    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server.server_address[1], server.shutdown
