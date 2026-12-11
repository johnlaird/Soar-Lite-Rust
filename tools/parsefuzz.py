#!/usr/bin/env python3
"""Mutation fuzzing of the parser: random edits of regression programs (characters that matter
to the tokenizer and the loader), each parsed by the reference and the Rust parse-dump.

Usage: python3 -I tools/parsefuzz.py CMCSOAR OUTDIR N [SEED]
Single-file programs only (no `source`). Differences are kept in OUTDIR as fNNNN.soar.
"""
import os, random, subprocess, sys
from concurrent.futures import ThreadPoolExecutor
CM, OUT, N = os.path.abspath(sys.argv[1]), sys.argv[2], int(sys.argv[3])
rnd = random.Random(int(sys.argv[4]) if len(sys.argv) > 4 else 1)
here = os.path.dirname(os.path.abspath(__file__))
LEAN = os.path.join(CM, '.lake', 'build', 'bin', 'parse-dump')
RUST = os.path.join(here, '..', 'target', 'release', 'parse-dump')
srcs = []
for dp, _, fs in os.walk(os.path.join(CM, 'tests')):
    for f in fs:
        if f.endswith('.soar'):
            t = open(os.path.join(dp, f), encoding='latin-1').read()
            if 'source' not in t and len(t) < 20000: srcs.append(t)
ALPH = list('{}()<>^.|#"-+=~!@$;,\n \t0123456789.e') + ['-->', '<<', '>>', 'sp {', 'gp {', '<x>', '|a b|', 'state ', '(', 'smem --add {', 'excise ', '1.5e3', '-.5', '@+']
os.makedirs(OUT, exist_ok=True)
def mutate(t):
    t = list(t)
    for _ in range(rnd.randint(1, 6)):
        k = rnd.randrange(len(t) + 1)
        op = rnd.random()
        if op < 0.4 and t: del t[k % len(t)]
        elif op < 0.8: t.insert(k, rnd.choice(ALPH))
        else:
            j = rnd.randrange(len(t) + 1); a, b = sorted((k, j)); t[a:b] = t[a:b][::-1] if b - a < 40 else t[a:b]
    return ''.join(t)
cases = [mutate(rnd.choice(srcs)) for _ in range(N)]
def run(i):
    p = os.path.join(OUT, f'f{i:05d}.soar')
    open(p, 'w', encoding='latin-1', errors='replace').write(cases[i])
    try:
        a = subprocess.run([LEAN, p], capture_output=True, timeout=60).stdout
        b = subprocess.run([RUST, p], capture_output=True, timeout=60).stdout
    except subprocess.TimeoutExpired:
        return i, 'timeout'
    if a == b:
        os.remove(p); return i, None
    la, lb = a.decode('utf-8', 'replace').splitlines(), b.decode('utf-8', 'replace').splitlines()
    k = next((k for k in range(min(len(la), len(lb))) if la[k] != lb[k]), min(len(la), len(lb)))
    return i, f'line {k+1}\n  lean: {la[k][:200] if k < len(la) else "<end>"}\n  rust: {lb[k][:200] if k < len(lb) else "<end>"}'
bad = 0
with ThreadPoolExecutor(os.cpu_count()) as ex:
    for i, d in ex.map(run, range(N)):
        if d: bad += 1; print('DIFF', i, d)
print(f'{N - bad} / {N} mutants parse identically')
