#!/usr/bin/env python3
"""Phase 1 check: every program parses identically in soar-lean and soar-lite-rust.

Usage: python3 -I tools/parsecmp.py CMCSOAR [--all] [-j N]
Runs the reference `parse-dump` (tools/lean/build.sh) and Rust's `parse-dump` on every in-scope
program of tools/inscope.tsv (with its .pre.soar), or on every program with --all, and compares
their output exactly. Prints one line per difference and a total.
"""
import os, subprocess, sys
from concurrent.futures import ThreadPoolExecutor
CM = os.path.abspath(sys.argv[1])
ALL = '--all' in sys.argv
J = int(sys.argv[sys.argv.index('-j') + 1]) if '-j' in sys.argv else os.cpu_count()
here = os.path.dirname(os.path.abspath(__file__))
LEAN = os.path.join(CM, '.lake', 'build', 'bin', 'parse-dump')
RUST = os.environ.get('RUST_PARSE_DUMP', os.path.join(here, '..', 'target', 'release', 'parse-dump'))
files = []
for l in open(os.path.join(here, 'inscope.tsv')):
    if l.startswith('#'): continue
    s, p, scope = l.split('\t')[:3]
    if scope != 'in' and not ALL: continue
    for f in (p + '.soar', p + '.pre.soar'):
        if os.path.exists(os.path.join(CM, 'tests', s, f)): files.append(os.path.join(s, f))
def run(f):
    d = os.path.join(CM, 'tests')
    try:
        a = subprocess.run([LEAN, f], cwd=d, capture_output=True, timeout=300).stdout
        b = subprocess.run([RUST, f], cwd=d, capture_output=True, timeout=300).stdout
    except subprocess.TimeoutExpired:
        return f, 'TIMEOUT'
    if a == b: return f, None
    la, lb = a.decode('utf-8', 'replace').splitlines(), b.decode('utf-8', 'replace').splitlines()
    i = next((k for k in range(min(len(la), len(lb))) if la[k] != lb[k]), min(len(la), len(lb)))
    return f, f'line {i+1}\n  lean: {la[i][:300] if i < len(la) else "<end>"}\n  rust: {lb[i][:300] if i < len(lb) else "<end>"}'
bad = 0
with ThreadPoolExecutor(J) as ex:
    for f, d in ex.map(run, files):
        if d: bad += 1; print('DIFF', f, d)
print(f'{len(files) - bad} / {len(files)} files parse identically')
