#!/usr/bin/env python3
"""The agents of the Soar 9.6.6 release (SoarSuite .../Agents) on Soar and on soar-lite.
For each agent (tools/bench/release-agents.txt: DIR/FILE DECISIONS [scope note]):
  1. trace check: `srand 0`, source, `trace 3`, `run N` in the release CLI (bin/soar) and in
     `soar-lite --commands`; the run output compared through tracenorm (as runcmp does);
  2. timing: the same at `trace 0` (best of REPS), kernel CPU time from `stats`, process CPU and
     peak RSS from wait4.
Usage: SOAR966=.../bin/linux_x86-64 SOAR_RUST=BIN [REPS=3] tools/bench/agentscmp.py [OUT.jsonl]"""
import json, os, re, subprocess, sys, tempfile
# (performance comparisons run with Soar-Rust's merge-justifications on, its default: John 2026-12-11)
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, '..'))
from tracenorm import norm
BIN = os.environ['SOAR966']
AG = os.path.normpath(os.path.join(BIN, '..', '..', 'Agents'))
RUST = os.environ['SOAR_RUST']
REPS = int(os.environ.get('REPS', 3))
out = open(sys.argv[1], 'w') if len(sys.argv) > 1 else None
tmp = tempfile.mkdtemp()

def run(argv, cwd, env=None):
    # (peak memory: the child's VmHWM, polled, since ru_maxrss counts the forked Python image)
    import threading, time
    of = tempfile.TemporaryFile()
    # (with PEAK = a small fork/exec/wait4 helper (tools/bench/peak.c): the program's own
    # ru_maxrss, which runs too short for the poll still report)
    pk = os.environ.get('PEAK')
    pf = tempfile.mktemp() if pk else None
    if pk:
        argv = [pk, pf] + list(argv)
    p = subprocess.Popen(argv, cwd=cwd, stdin=subprocess.DEVNULL, stdout=of, stderr=subprocess.STDOUT, env=env)
    hwm = [0]
    def poll():
        while True:
            try:
                for L in open('/proc/%d/status' % p.pid):
                    if L.startswith('VmHWM:'):
                        hwm[0] = max(hwm[0], int(L.split()[1]))
            except (FileNotFoundError, ProcessLookupError, ValueError):
                return
            time.sleep(0.005)
    t = threading.Thread(target=poll); t.start()
    kill = threading.Timer(float(os.environ.get('TL', 900)), p.kill); kill.start()
    _, st, ru = os.wait4(p.pid, 0)
    kill.cancel()
    t.join()
    of.seek(0)
    o = of.read().decode('utf-8', 'replace')
    if pk:
        try:
            kb, cpu = open(pf).read().split()
            os.unlink(pf)
            return o, float(cpu), int(kb) / 1024.0
        except (OSError, ValueError):
            pass
    return o, ru.ru_utime + ru.ru_stime, hwm[0] / 1024.0

def soar(f, cmds):
    s = os.path.join(tmp, 's.soar'); open(s, 'w').write('\n'.join(cmds) + '\n')
    env = dict(os.environ, LD_LIBRARY_PATH=BIN, SOAR_HOME=BIN)
    o, cpu, rss = run([os.path.join(BIN, 'soar'), '-n', '-s', os.path.basename(f), '-s', s], os.path.dirname(f), env)
    return o, cpu, rss

def rust(f, cmds):
    s = os.path.join(tmp, 'r.txt'); open(s, 'w').write('\n'.join(['source ' + os.path.basename(f)] + cmds) + '\n')
    return run([RUST, '--commands', s], os.path.dirname(f))

def run_part(o, rust_side):
    # the text of the `run` command's output
    if rust_side:
        i = o.find('\n### run ')
        o = o[o.find('\n', i + 1) + 1:] if i >= 0 else ''
        j = o.find('\n### ')
        return o[:j] if j >= 0 else o
    i = o.find('Sourcing input file /')
    o = o[o.find('\n', i) + 1:]
    j = o.find('\n--> ')
    return o if j < 0 else o[:o.find('\n', j + 1)]

def ktime(o):
    m = re.search(r'Kernel CPU Time:\s*([\d.]+)', o)
    return float(m.group(1)) if m else None

def stat(o, what):
    m = re.search(r'(\d+) ' + what, o)
    return int(m.group(1)) if m else None

for L in open(os.path.join(HERE, 'release-agents.txt')):
    L = L.strip()
    if not L or L.startswith('#'): continue
    parts = L.split(None, 2)
    if os.environ.get('ONLY') and not re.search(os.environ['ONLY'], parts[0]): continue
    rel, n = parts[0], parts[1]
    note = parts[2] if len(parts) > 2 else ''
    f = os.path.join(AG, rel)
    pre = [c for c in os.environ.get('PRE', '').split(';') if c.strip()]  # e.g. PRE='wma --set activation on'
    CH = os.environ.get('CHUNK', 'never')
    c3 = ['chunk ' + CH, 'srand 0'] + pre + ['trace 3', 'run ' + n]
    so, _, _ = soar(f, c3)
    ro, _, _ = rust(f, c3)
    def strip(ls):
        echo = re.compile(r'(Learns rules in states|Random number generator seed|Trace level \d|For a full list of trace|\s+or a GDS violation|--> \d+ decision cycles executed|An agent halted during the run|Interrupt received|Run stopped)')
        ls = [x for x in ls if x.strip() and not echo.match(x)]
        return ls
    a, b = strip(norm(run_part(so, False))), strip(norm(run_part(ro, True)))
    same = a == b
    first = None
    if not same:
        k = next((k for k in range(max(len(a), len(b))) if (a[k] if k < len(a) else None) != (b[k] if k < len(b) else None)), 0)
        first = (k, a[k] if k < len(a) else '<end>', b[k] if k < len(b) else '<end>')
    c0 = ['chunk ' + CH, 'srand 0'] + pre + ['trace 0', 'run ' + n, 'stats']
    best = {}
    for side, fn in (('soar', soar), ('rust', rust)):
        rs = [fn(f, c0) for _ in range(REPS)]
        o = rs[0][0]
        best[side] = dict(kernel=min((ktime(r[0]) or 0) for r in rs), cpu=min(r[1] for r in rs), rss=max(r[2] for r in rs),
                          dcs=stat(o, 'decisions'), firings=stat(o, 'production firings'))
    rec = dict(agent=rel, n=n, note=note, same=same, first=first, soar=best['soar'], rust=best['rust'])
    print(json.dumps(rec), flush=True)
    if out: out.write(json.dumps(rec) + '\n'); out.flush()
