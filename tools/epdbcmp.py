#!/usr/bin/env python3
"""Phase 11 check of the episodic file database: each tests/dbfile program with a NAME.pre.soar
that uses epmem runs in two agents, as cmcsoar tools/diff.py does. NAME.pre.soar runs first
(NAME.pre.n decisions) in an agent that is then destroyed, leaving its store in the file at its
`--set path`; then NAME.soar runs in a new agent that finds the store there. Soar 9.6.6 runs
both agents through SML; Soar-Rust runs `soar-lite --commands` twice (the first process writes
the store when its agent ends). Each side runs in its own empty directory. What each command of
the second agent prints is compared (as tools/runcmp.py does), with PRE commands before its
run and CMDS after. Usage: SOAR_RUST=BIN [PRE=..] [CMDS=..] tools/epdbcmp.py [PROG-REGEX]"""
import os, re, subprocess, sys, tempfile, glob, shutil
os.environ.setdefault('KJMERGE', '0')  # compare with Soar: Soar-Rust's merge-justifications off
os.environ.setdefault('KMAFIRST', '0')  # compare with Soar: multi-attributes --whole-file off
HERE = os.path.dirname(os.path.abspath(__file__))
CM = os.environ['CMCSOAR']
sys.path.insert(0, os.path.join(CM, 'tools')); import soarsel
import soar_sml as sml
sys.path.insert(0, HERE)
from tracenorm import norm
RUST = os.environ['SOAR_RUST']
pat = re.compile(sys.argv[1] if len(sys.argv) > 1 else '.')
EXTRA = [c for c in os.environ.get('CMDS', '').split(';') if c.strip()]
PRE = [c for c in os.environ.get('PRE', '').split(';') if c.strip()]
SET = ['decide indifferent-selection --first', 'srand 0']
D = os.path.join(CM, 'tests', 'dbfile')
progs = []
for f in sorted(glob.glob(D + '/*.pre.soar')):
    base = f[:-9]
    if not pat.search(os.path.basename(base)): continue
    if 'epmem' not in open(f).read() + open(base + '.soar').read(): continue
    if not os.path.exists(base + '.n'): continue
    progs.append(base)
k = sml.Kernel.CreateKernelInCurrentThread(True, 0)
buf = []
def cb(mid, ud, agent, msg): buf.append(msg)
ok = bad = 0
for n, base in enumerate(progs):
    npre = open(base + '.pre.n').read().strip(); N = open(base + '.n').read().strip()
    pre_cmds = SET + ['source ' + base + '.pre.soar', 'run ' + npre]
    cmds = SET + ['source ' + base + '.soar'] + PRE + ['run ' + N] + EXTRA
    sd = tempfile.mkdtemp(); rd = tempfile.mkdtemp()
    a = k.CreateAgent("p%d" % n); a.ExecuteCommandLine("cd " + sd)
    for c in pre_cmds: a.ExecuteCommandLine(c)
    k.DestroyAgent(a)
    a = k.CreateAgent("m%d" % n)
    a.RegisterForPrintEvent(sml.smlEVENT_PRINT, cb, None)
    a.ExecuteCommandLine("cd " + sd)
    soar = []
    for c in cmds:
        r = a.ExecuteCommandLine(c)
        soar.append("".join(buf) + r); buf.clear()
    k.DestroyAgent(a)
    open(os.path.join(rd, 'pre.txt'), 'w').write("\n".join(pre_cmds) + "\n")
    open(os.path.join(rd, 'main.txt'), 'w').write("\n".join(cmds) + "\n")
    subprocess.run([RUST, '--commands', 'pre.txt'], capture_output=True, text=True, cwd=rd, timeout=300)
    out = subprocess.run([RUST, '--commands', 'main.txt'], capture_output=True, text=True, cwd=rd, timeout=300).stdout
    rust, rest = [], out
    for c in cmds:
        h = rest.find('### ' + c + '\n')
        if h < 0: break
        if rust: rust[-1] += rest[:h]
        rest = rest[h + len(c) + 5:]
        rust.append('')
    if rust: rust[-1] += rest
    os.chdir(HERE)   # (the agents' `cd` moved the process: leave the directory before removing it)
    shutil.rmtree(sd, ignore_errors=True); shutil.rmtree(rd, ignore_errors=True)
    diffs = [i for i in range(len(soar)) if i >= len(rust) or norm(soar[i]) != norm(rust[i])]
    if not diffs: ok += 1; continue
    bad += 1
    i = diffs[0]
    sl, rl = norm(soar[i]), norm(rust[i]) if i < len(rust) else ['<missing>']
    j = next((j for j in range(max(len(sl), len(rl))) if (sl[j] if j < len(sl) else None) != (rl[j] if j < len(rl) else None)), 0)
    print(f"== {os.path.relpath(base, CM)} `{cmds[i]}` line {j+1}", flush=True)
    for L in sl[max(0,j-2):j+4]: print("   soar| " + L)
    for L in rl[max(0,j-2):j+4]: print("   rust| " + L)
k.Shutdown()
print(f"TOTAL {ok} / {ok+bad} programs match")
