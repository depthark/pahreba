"""Shared parts of the measurements. Run any script with -h for its use.

Build first:  cargo build --release -p stayput-cli
              cargo build --release -p stayput-evals --example perf
Every stayput process gets a fresh HOME inside PERF_DIR (default: the system's temporary folder).
"""
import json, os, random, re, shutil, sqlite3, statistics, subprocess, sys, tempfile, time

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
STAYPUT = os.environ.get("STAYPUT", ROOT + "/target/release/stayput")
PERF = os.environ.get("PERF", ROOT + "/target/release/examples/perf")
BASE = os.environ.get("PERF_DIR") or tempfile.gettempdir()


def folder(name):
    os.makedirs(BASE, exist_ok=True)
    return tempfile.mkdtemp(prefix=name + "-", dir=BASE)


def env(home):
    return {"HOME": home, "PATH": "/usr/bin:/bin", "STAYPUT_LANG": "en", "TMPDIR": BASE}


def stats(values):
    """median / p95 (nearest rank) of a list of numbers."""
    v = sorted(values)
    return "%.0f / %.0f" % (statistics.median(v), v[max(0, -(-95 * len(v) // 100) - 1)])


def load():
    return "load %.1f %.1f %.1f" % os.getloadavg()


class Server:
    """The scripted model of stayput-evals, one per stayput run."""

    def __init__(self, turns):
        f = tempfile.NamedTemporaryFile("w", delete=False, dir=BASE, suffix=".json")
        json.dump(turns, f)
        f.close()
        self.file = f.name
        self.proc = subprocess.Popen([PERF, "serve", f.name], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
        self.port = self.proc.stdout.readline().strip()

    def close(self):
        out, _ = self.proc.communicate("")
        os.unlink(self.file)
        return [float(l.split()[1]) for l in out.splitlines() if l.startswith("request")]


def stayput(args, cwd, home, **kw):
    """Runs stayput under /usr/bin/time -l; returns (wall ms, peak MB, completed process)."""
    start = time.time()
    p = subprocess.run(["/usr/bin/time", "-l", STAYPUT] + args, cwd=cwd, env=env(home), capture_output=True,
                       stdin=subprocess.DEVNULL, **kw)
    wall = (time.time() - start) * 1000
    m = re.search(rb"(\d+)\s+maximum resident set size", p.stderr)
    return wall, int(m.group(1)) / 1e6 if m else 0, p


def task(turns, cwd, home, text="do it"):
    server = Server(turns)
    start = time.time()
    wall, mem, p = stayput(["--port", server.port, "--json", text], cwd, home)
    asked = server.close()
    if p.returncode != 0:
        print(p.stdout.decode()[-2000:], p.stderr.decode()[-2000:])
        raise SystemExit("stayput failed with %d" % p.returncode)
    return {"wall": wall, "mem": mem, "start": start, "requests": asked, "stdout": p.stdout, "stderr": p.stderr}


def journal(home):
    return sqlite3.connect(home + "/.stayput/journal.db")


def size(path):
    """(bytes of content, bytes allocated, files)."""
    a = b = n = 0
    for d, _, files in os.walk(path):
        for f in files:
            s = os.lstat(os.path.join(d, f))
            a, b, n = a + s.st_size, b + s.st_blocks * 512, n + 1
    return a, b, n


def write(path, data):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "wb") as f:
        f.write(data)


def files(root, count, bytes_each, per_folder=100, prefix="src"):
    """Text files with different contents, so that nothing is shared between them."""
    line = b"let value = compute(input, 42); // ordinary line of code\n"
    body = (line * (bytes_each // len(line) + 1))[:bytes_each]
    for i in range(count):
        d = os.path.join(root, prefix, "d%04d" % (i // per_folder))
        if i % per_folder == 0:
            os.makedirs(d, exist_ok=True)
        with open(os.path.join(d, "f%06d.rs" % i), "wb") as f:
            f.write(b"// %d\n" % i + body)


def project(kind):
    """Invented projects. The git one has files shaped like packs and loose objects, not valid ones."""
    root = folder("proj-" + kind)
    if kind == "small":
        files(root, 20, 2000)
    elif kind == "f5k":
        files(root, 5000, 4000)
    elif kind == "f20k":
        files(root, 20000, 2000)
    elif kind in ("git", "git10k", "bigpack"):
        files(root, 100, 2000)
        packs, loose = {"git": (3, 50000), "git10k": (3, 10000), "bigpack": (6, 0)}[kind]
        rng = random.Random(1)
        subprocess.run(["git", "init", "-q", root], check=True, env=env(root + "-home"))
        for i in range(packs):
            write(root + "/.git/objects/pack/pack-%040d.pack" % i, rng.randbytes(100 * 1000 * 1000))
        for i in range(256):
            os.makedirs(root + "/.git/objects/%02x" % i, exist_ok=True)
        for i in range(loose):
            with open(root + "/.git/objects/%02x/%038x" % (i % 256, i), "wb") as f:
                f.write(rng.randbytes(200))
    elif kind == "ignored":
        files(root, 100, 2000)
        write(root + "/.gitignore", b"node_modules/\n")
        files(root, 100000, 100, prefix="node_modules")
    else:
        raise SystemExit("unknown project " + kind)
    os.sync()
    return root


def remove(*paths):
    for p in paths:
        shutil.rmtree(p, ignore_errors=True)
