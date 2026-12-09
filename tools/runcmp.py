#!/usr/bin/env python3
"""Phase 6a check for `run`: for each in-scope program (tools/inscope.tsv) with a decision count
(NAME.n), no pre-run (NAME.pre.soar) and no input script, run in Soar 9.6.6 (through SML) and
in soar-lite the command session
    decide indifferent-selection --first / srand 0 / source NAME.soar / run N / CMDS...
and compare what each command printed. CMDS (env, ';'-separated) adds commands after the run,
e.g. CMDS='stats;print --stack'; PRE (env, ';'-separated) adds commands before the run, e.g.
PRE='trace 5' (working-memory and preference trace lines are compared as sets within each run
of them, as in clicmp). Usage: tools/runcmp.py [SET-REGEX] [MAX-PER-SET]"""
import os, re, subprocess, sys, tempfile
HERE = os.path.dirname(os.path.abspath(__file__))
CM = os.environ['CMCSOAR']
sys.path.insert(0, os.path.join(CM, 'tools')); import soarsel
import soar_sml as sml
RUST = os.environ.get('SOAR_RUST', os.path.join(HERE, '..', 'target', 'release', 'soar-lite'))
pat = re.compile(sys.argv[1] if len(sys.argv) > 1 else '.')
per = int(sys.argv[2]) if len(sys.argv) > 2 else 10**9
EXTRA = [c for c in os.environ.get('CMDS', '').split(';') if c.strip()]
PRE = [c for c in os.environ.get('PRE', '').split(';') if c.strip()]
SETLINE = re.compile(r'^(=>WM: |<=WM: |[+-] \()')
TIMED = re.compile(r'^(\(.*s\) real$|      Time \(sec\) |Soar \d.* on .* at |Kernel:|Input fn:|Outpt fn:|Callbcks:|Totals:| Kernel CPU Time:| Total  CPU Time:)')
TT = re.compile(r'^(=>WM: |<=WM: )\((\d+): ')
def setrun(run):
    """A run of working-memory and preference lines as sets: the elements, and apart from
    them the timetags each kind of line carries (Soar numbers a batch of new elements in an
    order of its own lists too)."""
    body, tags = [], []
    if os.environ.get('IDNORM'):
        # identifiers blanked: smem retrieval order (and so the names of what is made from a
        # retrieval) follows Soar's pointer-ordered symbol maps, which John accepted as
        # unmatched (2026-12-09); the lines must still agree one for one
        run = [re.sub(r'\b[A-Z]\d+\b', '#', L) for L in run]
    for L in run:
        m = TT.match(L)
        if m:
            body.append(m.group(1) + '(' + L[m.end():])
            tags.append(m.group(1) + m.group(2))
        else:
            body.append(L)
    return sorted(body) + sorted(tags)
CONDTT = re.compile(r'^(?: \d+)+ -->$|^WME with time tag \d+$')
def norm(t):
    o = [re.sub(r'[\d.]+ msec/', 'X msec/', L) for L in t.splitlines() if not TIMED.match(L)]
    if os.environ.get('TTNORM'):
        # a firing's matched timetags blanked (trace -t/-f): Soar numbers a batch of new
        # elements in an order of its own, and prints freed elements' timetags when a rule
        # retracts on the top state
        o = [re.sub(r'\d+', '#', L) if CONDTT.match(L) else L for L in o]
    while o and not o[-1].strip(): o.pop()
    out, run = [], []
    for L in o:
        if SETLINE.match(L):
            run.append(L)
        else:
            out.extend(setrun(run)); run = []
            out.append(L)
    out.extend(setrun(run))
    return out
progs, seen = [], {}
for L in open(os.path.join(HERE, 'inscope.tsv')):
    if L.startswith('#'): continue
    f = L.rstrip('\n').split('\t')
    if f[2] != 'in' or not pat.search(f[0]): continue
    base = os.path.join(CM, 'tests', f[0], f[1])
    if not os.path.exists(base + '.n') or os.path.exists(base + '.pre.soar'): continue
    if any(os.path.exists(base + x) for x in ('.input', '.env.py')): continue
    if seen.get(f[0], 0) >= per: continue
    seen[f[0]] = seen.get(f[0], 0) + 1
    if base + '.soar' not in progs: progs.append(base + '.soar')
k = sml.Kernel.CreateKernelInCurrentThread(True, 0)
buf = []
def cb(mid, ud, agent, msg): buf.append(msg)
ok = bad = 0
tmp = tempfile.mkdtemp()
for n, f in enumerate(progs):
    d = os.path.dirname(f)
    N = open(f[:-5] + '.n').read().strip()
    cmds = ['decide indifferent-selection --first', 'srand 0', 'source ' + f] + PRE + ['run ' + N] + EXTRA
    a = k.CreateAgent("r%d" % n)
    a.RegisterForPrintEvent(sml.smlEVENT_PRINT, cb, None)
    a.ExecuteCommandLine("cd " + d)
    soar = []
    for c in cmds:
        r = a.ExecuteCommandLine(c)
        soar.append("".join(buf) + r); buf.clear()
    k.DestroyAgent(a)
    sc = os.path.join(tmp, 's.txt')
    open(sc, 'w').write("\n".join(cmds) + "\n")
    try:
        out = subprocess.run([RUST, '--commands', sc], capture_output=True, text=True, cwd=d, timeout=300).stdout
    except subprocess.TimeoutExpired:
        out = ''
    rust = [s.split('\n', 1)[1] if '\n' in s else '' for s in re.split(r'(?m)^### ', out)[1:]]
    diffs = [i for i in range(len(soar)) if i >= len(rust) or norm(soar[i]) != norm(rust[i])]
    if not diffs: ok += 1; continue
    bad += 1
    i = diffs[0]
    sl, rl = norm(soar[i]), norm(rust[i]) if i < len(rust) else ['<missing>']
    j = next((j for j in range(max(len(sl), len(rl))) if (sl[j] if j < len(sl) else None) != (rl[j] if j < len(rl) else None)), 0)
    print(f"== {os.path.relpath(f, CM)} `{cmds[i]}` line {j+1}", flush=True)
    for L in sl[max(0,j-2):j+4]: print("   soar| " + L)
    for L in rl[max(0,j-2):j+4]: print("   rust| " + L)
k.Shutdown()
print(f"TOTAL {ok} / {ok+bad} programs match")
