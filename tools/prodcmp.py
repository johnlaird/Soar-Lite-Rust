#!/usr/bin/env python3
"""Phase 6a check for production printing: source each in-scope program (tools/inscope.tsv) in
Soar 9.6.6 (through SML) and in soar-lite, then compare what `source`, `print -f` and
`print -f -i` print. Usage: CMCSOAR=... SOAR966=... tools/prodcmp.py [SET-REGEX] [MAX-PER-SET]"""
import os, re, subprocess, sys, tempfile
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(os.environ['CMCSOAR'], 'tools')); import soarsel
import soar_sml as sml
RUST = os.environ.get('SOAR_RUST', os.path.join(HERE, '..', 'target', 'release', 'soar-lite'))
pat = re.compile(sys.argv[1] if len(sys.argv) > 1 else '.')
per = int(sys.argv[2]) if len(sys.argv) > 2 else 10**9
progs, seen = [], {}
for L in open(os.path.join(HERE, 'inscope.tsv')):
    if L.startswith('#'): continue
    f = L.rstrip('\n').split('\t')
    if f[2] != 'in' or not pat.search(f[0]): continue
    if seen.get(f[0], 0) >= per: continue
    seen[f[0]] = seen.get(f[0], 0) + 1
    progs.append(os.path.join(os.environ['CMCSOAR'], 'tests', f[0], f[1] + '.soar'))
CMDS = ['print -f', 'print -f -i']
k = sml.Kernel.CreateKernelInCurrentThread(True, 0)
buf = []
def cb(mid, ud, agent, msg): buf.append(msg)
ok = bad = 0
tmp = tempfile.mkdtemp()
for n, f in enumerate(progs):
    d = os.path.dirname(f)
    a = k.CreateAgent("p%d" % n)
    a.RegisterForPrintEvent(sml.smlEVENT_PRINT, cb, None)
    a.ExecuteCommandLine("cd " + d)
    soar = []
    for c in ['source ' + f] + CMDS:
        r = a.ExecuteCommandLine(c)
        soar.append("".join(buf) + r); buf.clear()
    k.DestroyAgent(a)
    sc = os.path.join(tmp, 's.txt')
    open(sc, 'w').write("\n".join(['source ' + f] + CMDS) + "\n")
    out = subprocess.run([RUST, '--commands', sc], capture_output=True, text=True, cwd=d).stdout
    rust = [s.split('\n', 1)[1] if '\n' in s else '' for s in re.split(r'(?m)^### ', out)[1:]]
    norm = lambda t: t.rstrip()
    diffs = [i for i in range(0 if os.environ.get("SRC") else 1, len(soar)) if i >= len(rust) or norm(soar[i]) != norm(rust[i])]
    if not diffs: ok += 1; continue
    bad += 1
    i = diffs[0]
    sl, rl = soar[i].splitlines(), (rust[i] if i < len(rust) else '<missing>').splitlines()
    j = next((j for j in range(max(len(sl), len(rl))) if (sl[j] if j < len(sl) else None) != (rl[j] if j < len(rl) else None)), 0)
    print(f"== {os.path.relpath(f, os.environ['CMCSOAR'])} `{(['source']+CMDS)[i]}` line {j+1}")
    for L in sl[max(0,j-2):j+4]: print("   soar| " + L)
    for L in rl[max(0,j-2):j+4]: print("   rust| " + L)
k.Shutdown()
print(f"TOTAL {ok} / {ok+bad} programs match")
