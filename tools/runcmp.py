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
os.environ.setdefault('KJMERGE', '0')  # compare with Soar: Soar-Rust's merge-justifications off
os.environ.setdefault('KMAFIRST', '0')  # compare with Soar: multi-attributes --whole-file off
HERE = os.path.dirname(os.path.abspath(__file__))
CM = os.environ['CMCSOAR']
sys.path.insert(0, os.path.join(CM, 'tools')); import soarsel
import soar_sml as sml
RUST = os.environ.get('SOAR_RUST', os.path.join(HERE, '..', 'target', 'release', 'soar-lite'))
pat = re.compile(sys.argv[1] if len(sys.argv) > 1 else '.')
per = int(sys.argv[2]) if len(sys.argv) > 2 else 10**9
EXTRA = [c for c in os.environ.get('CMDS', '').split(';') if c.strip()]
PRE = [c for c in os.environ.get('PRE', '').split(';') if c.strip()]
# RL=1: the programs out of scope only for RL, run as cmcsoar tools/diff.py --rl --explore does
# (learning on, epsilon-greedy 0.3, srand 42), with `print --rl` after the run
RLMODE = os.environ.get('RL') == '1'
if RLMODE: EXTRA = EXTRA + ['print --rl']
# FEAT=wma,epmem,...: the out-of-scope programs that need only these Soar-Rust components (RL=1
# means FEAT=rl plus the RL settings and print --rl)
FEAT = set(x for x in os.environ.get('FEAT', '').split(',') if x) | ({'rl', 'rl(set option)'} if RLMODE else set())
sys.path.insert(0, HERE)
from tracenorm import norm
progs, seen = [], {}
for L in open(os.path.join(HERE, 'inscope.tsv')):
    if L.startswith('#'): continue
    f = L.rstrip('\n').split('\t')
    if FEAT:
        if f[2] == 'in' or not set(f[3].split(',')) <= FEAT: continue
    elif f[2] != 'in': continue
    if not pat.search(f[0]): continue
    if os.environ.get('PROG') and not re.search(os.environ['PROG'], f[1]): continue
    base = os.path.join(CM, 'tests', f[0], f[1])
    if not os.path.exists(base + '.n') or os.path.exists(base + '.pre.soar'): continue
    if any(os.path.exists(base + x) for x in ('.input', '.env.py')): continue
    if seen.get(f[0], 0) >= per: continue
    seen[f[0]] = seen.get(f[0], 0) + 1
    if base + '.soar' not in progs: progs.append(base + '.soar')
# FRESH=1: each program's Soar run in a process of its own (SVS's `rand()` and its
# `filter_dirty_bit` are process-wide in Soar, so a program's results can depend on those run
# before it in the same process)
if os.environ.get('FRESH') == '1' and len(progs) > 1:
    ok = 0
    for f in progs:
        env = dict(os.environ, PROG='^' + re.escape(os.path.basename(f)[:-5]) + '$')
        set_ = os.path.relpath(os.path.dirname(f), os.path.join(CM, 'tests'))
        r = subprocess.run([sys.executable, os.path.abspath(__file__), '^' + re.escape(set_) + '$'], env=env, capture_output=True, text=True)
        lines = r.stdout.splitlines()
        if lines and lines[-1].startswith('TOTAL 1 /'): ok += 1
        else: print("\n".join(L for L in lines if not L.startswith('TOTAL')), flush=True)
    print(f"TOTAL {ok} / {len(progs)} programs match")
    sys.exit(0)
k = sml.Kernel.CreateKernelInCurrentThread(True, 0)
buf = []
def cb(mid, ud, agent, msg): buf.append(msg)
ok = bad = 0
tmp = tempfile.mkdtemp()
for n, f in enumerate(progs):
    d = os.path.dirname(f)
    N = open(f[:-5] + '.n').read().strip()
    rlset = ['rl --set learning on', 'decide indifferent-selection --epsilon-greedy',
             'decide indifferent-selection --epsilon 0.3', 'srand 42'] if RLMODE else []
    cmds = ['decide indifferent-selection --first', 'srand 0'] + rlset + ['source ' + f] + PRE + ['run ' + N] + EXTRA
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
    # (sections start at each command's own header line: a program's output can begin with ### too)
    rust, rest = [], out
    for c in cmds:
        h = rest.find('### ' + c + '\n')
        if h < 0: break
        if rust: rust[-1] += rest[:h]
        rest = rest[h + len(c) + 5:]
        rust.append('')
    if rust: rust[-1] += rest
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
