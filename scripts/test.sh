#!/bin/sh
# Builds once, then runs every test program at the same time. Prints only what matters.
cd "$(dirname "$0")/.." || exit 1
out=$(mktemp -d)
cargo test --workspace --no-run --message-format=json 2>"$out/build" >"$out/json" || { grep -E '^error' -A9 "$out/build"; python3 -c "
import json,sys
for l in open('$out/json'):
    d=json.loads(l)
    if d.get('message',{}).get('level')=='error': print(d['message']['rendered'])" | head -60; exit 1; }
python3 - "$out" <<'P'
import json,os,subprocess,sys
from concurrent.futures import ThreadPoolExecutor
jobs=[]
for l in open(sys.argv[1]+'/json'):
    d=json.loads(l)
    if d.get('reason')=='compiler-artifact' and d.get('executable') and d['profile']['test']:
        folder=os.path.dirname(d['manifest_path']); jobs.append((d['target']['name'],d['executable'],folder))
env=dict(os.environ)
def run(j):
    e=dict(env,CARGO_MANIFEST_DIR=j[2],CARGO_PKG_NAME=os.path.basename(j[2])); r=subprocess.run([j[1]],cwd=j[2],capture_output=True,text=True,env=e); return j[0],r
bad=0
with ThreadPoolExecutor(4) as p:
    for name,r in p.map(run,jobs):
        s=[l for l in r.stdout.splitlines() if l.startswith('test result')]
        if s and '0 passed; 0 failed' in s[0]: continue
        print(name+':',s[0][13:75] if s else 'no result, exit '+str(r.returncode))
        if r.returncode: bad=1; print(r.stdout[-3000:],r.stderr[-1500:])
sys.exit(bad)
P
code=$?
cargo test --workspace --doc 2>&1 | grep -E 'FAILED|test result: (F|ok. [1-9])'
exit $code
