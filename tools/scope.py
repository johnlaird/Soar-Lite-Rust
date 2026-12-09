#!/usr/bin/env python3
"""Sort the cmcsoar regression programs into in scope / out of scope for Soar-Lite.

Usage: python3 -I tools/scope.py CMCSOAR_DIR OUT_TSV

Soar-Lite excludes episodic memory, reinforcement learning, working-memory activation,
chunking and SVS (PLAN.md). A program is out of scope when it (or any file it sources)
turns one of these on, or when its set is run by cmcsoar's tools/run_all.sh with an option
that turns one on for every program (--rl turns RL learning on). Every set in run_all.sh is
listed with the options it is run with there; an in-scope program keeps only the options
that do not enable an excluded feature (--smem, --exe, --replay, --allwm).

Writes one line per program: set, program, scope (in/out), reasons, options to run with.
"""
import os, re, sys

ROOT, OUT = sys.argv[1], sys.argv[2]
TESTS = os.path.join(ROOT, 'tests')

# Patterns in source that turn on an excluded feature (Soar 9.6 command syntax, long and short
# forms). Attached only to command lines, not to text inside rule bodies.
FEATURES = [
    ('rl',    r'^\s*rl\s+(--set|-s)\s+learning\s+on\b|^\s*rl\s+(-e|--enable)\b'),
    ('epmem', r'^\s*epmem\s+(--set|-s)\s+learning\s+on\b|^\s*epmem\s+(-e|--enable|--on)\b'),
    ('chunk', r'^\s*chunk\s+(always|alw|alwa|alway|enabled|all|on|o|onl|only|except|exc|exce|excep|unflagged|flagged)\b|^\s*chunk\s+(--set|-s)\s+learning\s+(on|always|only|except)\b'
              r'|^\s*learn\s+(--on|-e|--enable|--only|-o|--except|-E|--all-levels)\b'),
    ('wma',   r'^\s*wma\s+(--set|-s)\s+activation\s+on\b|^\s*wma\s+(-e|--enable|--on)\b'
              r'|spreading-wma-source\s+on\b'),
    ('svs',   r'^\s*svs\b'),
]
# Not excluded, but recorded: semantic memory kept in a file (PLAN.md assumption 1: in memory only)
NOTES = [('smem-db-file', r'^\s*smem\s+(--set|-s)\s+(database\s+file|path)\b')]

# run_all.sh: set -> options (first occurrence; the "again without replay" runs use --exe)
RUNALL = {}
for line in open(os.path.join(ROOT, 'tools', 'run_all.sh')):
    for m in re.finditer(r'\brun(?:each)?\s+([\w/.-]+)((?:\s+--[\w-]+)*)', line):
        RUNALL.setdefault(m.group(1), m.group(2).split())
SET_EXCL = {'--rl': 'rl', '--epmem': 'epmem', '--chunk': 'chunk'}
SET_KEEP = ('--smem', '--exe', '--replay', '--allwm', '--noreplay')

def sources(path, seen):
    """Text of a file and every file it sources (relative to the directory Soar is in)."""
    path = os.path.normpath(path)
    if path in seen or not os.path.isfile(path): return ''
    seen.add(path)
    text = open(path, encoding='latin-1').read()
    out = [text]
    cwd = [os.path.dirname(path)]
    for line in text.splitlines():
        line = line.split('#', 1)[0].strip()
        m = re.match(r'(source|pushd|cd)\s+("?)([^"\s;]+)\2', line)
        if m:
            p = os.path.join(cwd[-1], m.group(3))
            if m.group(1) == 'source': out.append(sources(p, seen))
            elif m.group(1) == 'pushd': cwd.append(p)
            else: cwd[-1] = p
        elif re.match(r'popd\b', line) and len(cwd) > 1:
            cwd.pop()
    return '\n'.join(out)

rows = []
for dirpath, dirs, files in sorted(os.walk(TESTS)):
    dirs.sort()
    rel = os.path.relpath(dirpath, TESTS)
    progs = sorted(f[:-5] for f in files if f.endswith('.soar') and not f.endswith('.pre.soar')
                   and f[:-5] + '.n' in files)
    if not progs: continue
    opts = RUNALL.get(rel)
    for p in progs:
        reasons = []
        if opts is None: reasons.append('not-in-run_all')
        else:
            reasons += [SET_EXCL[o] + '(set option)' for o in opts if o in SET_EXCL and SET_EXCL[o] == 'rl']
        text = sources(os.path.join(dirpath, p + '.soar'), set())
        if os.path.exists(os.path.join(dirpath, p + '.pre.soar')):
            text += sources(os.path.join(dirpath, p + '.pre.soar'), set())
        # input scripts for the simulated environment (tools/simenv.py) may send SVS commands
        for ext in ('.input', '.in', '.env'):
            q = os.path.join(dirpath, p + ext)
            if os.path.exists(q) and re.search(r'^\s*\S+\s+svs\b', open(q, encoding='latin-1').read(), re.M):
                reasons.append('svs')
        for name, pat in FEATURES:
            if re.search(pat, text, re.M) and name not in reasons: reasons.append(name)
        notes = [n for n, pat in NOTES if re.search(pat, text, re.M)]
        scope = 'out' if reasons else 'in'
        keep = [o for o in (opts or []) if o in SET_KEEP]
        rows.append((rel, p, scope, ','.join(reasons + notes), ' '.join(keep)))

with open(OUT, 'w') as f:
    f.write('# set\tprogram\tscope\treasons\toptions\n')
    for r in rows: f.write('\t'.join(r) + '\n')

from collections import defaultdict
tot = defaultdict(lambda: [0, 0])
for r in rows: tot[r[0]][0 if r[2] == 'in' else 1] += 1
for s in sorted(tot): print(f'{s:20s} in {tot[s][0]:4d}  out {tot[s][1]:4d}  {" ".join(RUNALL.get(s, ["(not run)"]))}')
print('total in', sum(v[0] for v in tot.values()), 'out', sum(v[1] for v in tot.values()))
