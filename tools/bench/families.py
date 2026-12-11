#!/usr/bin/env python3
"""Soar 9.6.6 vs Soar-Lite on the Soar-Lean-Agents task families (Tasks/Families): every variant in
list.txt, as the original program and as the world-lean version, run by the families harness
(run2.py from families-v6-tools.zip, unchanged) with chunk never, one episode, seeds 1-3 and the caps of
caps.json (variants caps.json skips under chunk never are skipped). Each (variant, version, engine) runs in
its own process: the harness's per-seed results (decisions, firings, WM changes, kernel time, result), the
process's CPU time (os.wait4) and its peak resident set size.

Usage: SOAR966=... python3 tools/bench/families.py FAMILIES_DIR RUN2_PY OUT.jsonl [--only fam,var,...] [J=2]
FAMILIES_DIR must hold <family>/original/<variant> and <family>/world-lean/<variant> (unzip
families-world-lean-2026-12-07.zip there); the world-lean versions load ../../../../../Soar/soar-library.
Summarize with tools/bench/famsum.py OUT.jsonl."""
import json, os, subprocess, sys, time, concurrent.futures as cf
# (performance comparisons run with Soar-Rust's merge-justifications on, its default: John 2026-12-11)

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, '..', '..'))
fam_dir, run2, outp = [os.path.abspath(x) for x in sys.argv[1:4]]
only = sys.argv[sys.argv.index('--only') + 1].split(',') if '--only' in sys.argv else None
TL = int(os.environ.get('TL', 600))
# CHUNK (env) = the learning setting (never by default); EPISODES (env) = episodes per seed
CHUNK = os.environ.get('CHUNK', 'never')
EPISODES = os.environ.get('EPISODES', '1')
SOAR_PATH = os.path.join(ROOT, 'reference', 'cmc', 'cmcsoar', 'tools', 'soar966')
RUST_PATH = os.path.join(HERE, 'rustsml') + os.pathsep + os.environ.get('RUST_PY', os.path.join(ROOT, 'python'))

L = [l.split() for l in open(os.path.join(fam_dir, 'list.txt')) if l.strip()]
if only:
    L = [x for x in L if x[0] in only or x[1] in only]
C = json.load(open(os.path.join(fam_dir, 'caps.json')))

def env_for(engine):
    e = dict(os.environ)
    e['PYTHONPATH'] = SOAR_PATH if engine == 'soar' else RUST_PATH
    return e

def measured(argv, cwd, env, timeout):
    """Like run, with CPU time and peak RSS from wait4."""
    t0 = time.time()
    p = subprocess.Popen(argv, cwd=cwd, env=env, stdout=subprocess.PIPE,
                         stderr=subprocess.PIPE, text=True)
    import threading
    res = {}
    def rd(name, f):
        res[name] = f.read()
    ts = [threading.Thread(target=rd, args=('out', p.stdout)), threading.Thread(target=rd, args=('err', p.stderr))]
    for t in ts:
        t.start()
    deadline = t0 + timeout
    timed_out = False
    while True:
        pid, status, ru = os.wait4(p.pid, os.WNOHANG)
        if pid:
            break
        if time.time() > deadline:
            p.kill()
            pid, status, ru = os.wait4(p.pid, 0)
            timed_out = True
            break
        time.sleep(0.01)
    p.returncode = os.waitstatus_to_exitcode(status)
    for t in ts:
        t.join()
    return dict(stdout=res.get('out', ''), stderr=res.get('err', '')[-400:], rc=p.returncode,
                cpu_s=round(ru.ru_utime + ru.ru_stime, 3), maxrss_kb=ru.ru_maxrss, wall_s=round(time.time() - t0, 3),
                timed_out=timed_out)

BASE = r'''
import soar_sml as S, sys
k = S.Kernel.CreateKernelInNewThread(0); a = k.CreateAgent('a')
if len(sys.argv) > 1:
    import os; os.chdir(sys.argv[1]); a.ExecuteCommandLine('source ' + sys.argv[2])
'''

def baseline(engine):
    """Peak RSS and CPU of a process that only makes a kernel and an agent."""
    r = measured([sys.executable, '-c', BASE], ROOT, env_for(engine), 60)
    return dict(kind='baseline', engine=engine, cpu_s=r['cpu_s'], maxrss_kb=r['maxrss_kb'], rc=r['rc'])

def go(job):
    fam, var, kind, engine = job
    x = C['variants'].get(var, {})
    cap = x.get('cap', C['default_cap'])
    base = dict(family=fam, variant=var, kind=kind, engine=engine, cap=cap)
    if CHUNK in x.get('skip_settings', []):
        return dict(base, skipped='skip_settings in caps.json')
    d = os.path.join(fam_dir, fam, kind, var)
    if not os.path.isdir(d):
        return dict(base, error='missing')
    # load only: the source command's time and memory
    ld = measured([sys.executable, '-c', BASE, d, var + '.soar'], d, env_for(engine), TL)
    r = measured([sys.executable, run2, d, var + '.soar', '--seeds', '1-3', '--episodes', EPISODES, '--cap', str(cap),
                  '--chunk', CHUNK], d, env_for(engine), TL)
    seeds = [json.loads(l) for l in r['stdout'].splitlines() if l.startswith('{')]
    return dict(base, seeds=seeds, rc=r['rc'], cpu_s=r['cpu_s'], maxrss_kb=r['maxrss_kb'], wall_s=r['wall_s'],
                timed_out=r['timed_out'], stderr=r['stderr'] if r['rc'] else '',
                load_cpu_s=ld['cpu_s'], load_maxrss_kb=ld['maxrss_kb'])

jobs = [(f, v, k, e) for f, v in L for k in ('original', 'world-lean') for e in ('soar', 'rust')]
with open(outp, 'w') as o:
    for e in ('soar', 'rust'):
        o.write(json.dumps(baseline(e)) + '\n')
    with cf.ThreadPoolExecutor(int(os.environ.get('J', 2))) as ex:
        for res in ex.map(go, jobs):
            o.write(json.dumps(res) + '\n')
            o.flush()
            print(res['family'], res['variant'], res['kind'], res['engine'], res.get('cpu_s'), res.get('maxrss_kb'),
                  res.get('error') or res.get('skipped') or '', flush=True)
