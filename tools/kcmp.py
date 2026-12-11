"""Re-run the Rust side of the in-scope programs on the Soar-style kernel (phase 7) and compare
its decision trace and working memory with soar-lean's (.exe.*), as difft.py does.

Needs the command lines difft.py records (NAME.rargs, written by a run_inscope.sh run with
SOAR_RUST set). Usage: SOAR_RUST=BIN [JOBS=4] [NORM=1] [PROG=REGEX] python3 tools/kcmp.py [SET...]
NORM=1 also renames identifiers in the trace and the first column of the wm lines (state
numbers can differ when rules make identifiers in another order within an elaboration).
Writes NAME.kern.trace/.wm next to the others; prints one line per difference and a total.
"""
import os, sys, glob, json, re, subprocess
os.environ.setdefault('KJMERGE', '0')  # compare with Soar: Soar-Rust's merge-justifications off
os.environ.setdefault('KMAFIRST', '0')  # compare with Soar: multi-attributes --whole-file off
from concurrent.futures import ThreadPoolExecutor
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import tolcmp
CM = os.environ.get('CMCSOAR') or os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'reference', 'cmc', 'cmcsoar')
RUST = os.path.abspath(os.environ['SOAR_RUST'])
NORM = bool(os.environ.get('NORM'))
PROG = re.compile(os.environ.get('PROG', ''))
sets = sys.argv[1:] or sorted(os.path.relpath(os.path.dirname(p), os.path.join(CM, 'tests')) for p in glob.glob(os.path.join(CM, 'tests', '**', '*.rargs'), recursive=True))
jobs = []
for s in sorted(set(sets)):
    d = os.path.join(CM, 'tests', s)
    for ra in sorted(glob.glob(os.path.join(d, '*.rargs'))):
        name = ra[:-6]
        if PROG.search(os.path.basename(name)):
            jobs.append((d, name))

def norm_trace(ls):
    return [re.sub(r'O: #\d+$', 'O: #', re.sub(r'S\d+ ', 'S ', x)) for x in ls]

def norm_wm(ls):
    return [re.sub(r'^\d+ ', '#ID ', x) for x in ls]

def run(job):
    d, name = job
    r = json.load(open(name + '.rargs'))
    args = [x.replace('.rust.', '.kern.') for x in r['args']]
    env = dict(os.environ, SOAR_KERNEL='new')
    try:
        if r.get('pre'):
            # the pre-run makes the store on the specification port; start from no store, as
            # difft.py does
            for p_ in r.get('dbpaths', []):
                q_ = os.path.join(d, '.rust-db', p_)
                if os.path.exists(q_): os.remove(q_)
            subprocess.run([RUST] + r['pre'], cwd=d, capture_output=True, text=True, timeout=600)
        p = subprocess.run([RUST] + args, cwd=d, capture_output=True, text=True, timeout=600, env=env)
    except subprocess.TimeoutExpired:
        return name, 'TIMEOUT'
    if p.returncode != 0:
        return name, 'ERROR ' + p.stderr.strip()[-300:]
    b = os.path.basename(name)
    if not NORM:
        return name, tolcmp.compare_runs(os.path.join(d, b), '.exe.', '.kern.', 1e-9)
    def rd(x): return open(x).read().splitlines() if os.path.exists(x) else []
    ta, tb = norm_trace(rd(name + '.exe.trace')), norm_trace(rd(name + '.kern.trace'))
    if ta != tb:
        i = next((i for i, (x, y) in enumerate(zip(ta, tb)) if x != y), min(len(ta), len(tb)))
        return name, f'DIFF trace at line {i+1}: {ta[i:i+1]} vs {tb[i:i+1]}'
    ok, near, diff = tolcmp.compare_lines(norm_wm([l for l in rd(name + '.exe.wm') if l.strip()]), norm_wm([l for l in rd(name + '.kern.wm') if l.strip()]), 1e-9)
    return name, 'MATCH' if ok else 'DIFF wm: ' + diff

ok = 0
with ThreadPoolExecutor(int(os.environ.get('JOBS', '4'))) as ex:
    for name, verdict in ex.map(run, jobs):
        if verdict.startswith('MATCH'):
            ok += 1
        else:
            print(os.path.relpath(name, os.path.join(CM, 'tests')), verdict)
print(f'TOTAL {ok} / {len(jobs)}')
