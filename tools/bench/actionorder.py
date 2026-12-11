#!/usr/bin/env python3
# KREVACT experiment (2026-12-11): every family variant (seed 1, one episode, CHUNK env, default never) with
# rule actions in Soar's order and with reorder_action_list taking the last legal action instead of the
# first (KREVACT=1); best of 3 kernel times each. Needs a Soar-Rust or Soar-Lite python module at /tmp/py-jd.
# Usage: python3 tools/bench/actionorder.py OUT.jsonl
import json, os, subprocess, sys, concurrent.futures as cf
F='/home/user/soargroup/soar-lean-agents/Tasks/Families'
C=json.load(open(F+'/caps.json'))
CH=os.environ.get('CHUNK','never')
L=[l.split() for l in open(F+'/list.txt') if l.strip()]
def run(d,var,cap,rev):
    env=dict(os.environ, PYTHONPATH='/home/user/soar-lite-rust/tools/bench/rustsml:/tmp/py-jd')
    env.pop('KREVACT',None)
    if rev: env['KREVACT']='1'
    try:
        o=subprocess.run([sys.executable,'/tmp/fam/tools6/tools/run2.py',d,var+'.soar','--seeds','1-1','--episodes','1','--cap',str(cap),'--chunk',CH],cwd=d,env=env,capture_output=True,text=True,timeout=300).stdout
    except subprocess.TimeoutExpired:
        return None
    for l in o.splitlines():
        if l.startswith('{'):
            r=json.loads(l); e=r['episodes']
            return dict(k=sum(x.get('kernel_cpu_s',0) for x in e), dc=sum(x.get('decisions',0) for x in e), res=[x.get('result') for x in e], fir=[x.get('firings') for x in e])
def job(t):
    fam,var,kind=t
    x=C['variants'].get(var,{})
    if CH in x.get('skip_settings',[]): return None
    d=f'{F}/{fam}/{kind}/{var}'
    if not os.path.isdir(d): return None
    cap=x.get('cap',C['default_cap'])
    best={}
    for rep in range(3):
        for rev in (0,1):
            r=run(d,var,cap,rev)
            if r is None: return dict(var=var,kind=kind,err='timeout')
            b=best.get(rev)
            if b is None or r['k']<b['k']: best[rev]=r
    return dict(var=var,kind=kind,fwd=best[0],rev=best[1])
jobs=[(f,v,k) for f,v in L for k in ('original','world-lean')]
with open(sys.argv[1],'w') as out, cf.ThreadPoolExecutor(2) as ex:
    for r in ex.map(job,jobs):
        if r: out.write(json.dumps(r)+'\n'); out.flush()
