#!/usr/bin/env python3
"""Soar-Rust vs soar-lean on the RL sets: RL rule counts and values (print --rl, six decimals) after
diff.py --rl --explore runs (soar-lean replays Soar's choices from NAME.hints). Usage: SOAR_RUST=BIN tools/rlleancmp.py [SET-REGEX]"""
import os, re, subprocess, sys, tempfile
os.environ.setdefault('KJMERGE', '0')  # compare with Soar: Soar-Rust's merge-justifications off
os.environ.setdefault('KMAFIRST', '0')  # compare with Soar: multi-attributes --whole-file off
ROOT='/home/user/soar-lite-rust'; CM=ROOT+'/reference/cmc/cmcsoar'
LEAN=CM+'/.lake/build/bin/soar-lean'; RUST=os.environ['SOAR_RUST']
pat=re.compile(sys.argv[1] if len(sys.argv)>1 else '.')
progs=[]
for L in open(ROOT+'/tools/inscope.tsv'):
    if L.startswith('#'): continue
    f=L.rstrip('\n').split('\t')
    if f[2]=='in' or not set(f[3].split(','))<={'rl','rl(set option)'}: continue
    if not pat.search(f[0]): continue
    base=os.path.join(CM,'tests',f[0],f[1])
    if not os.path.exists(base+'.n') or os.path.exists(base+'.pre.soar'): continue
    if any(os.path.exists(base+x) for x in ('.input','.env.py')): continue
    if base not in progs: progs.append(base)
S=["decide indifferent-selection --first","srand 0","decide indifferent-selection --epsilon-greedy","decide indifferent-selection --epsilon 0.3","srand 42"]
tmp=tempfile.mkdtemp(); ok=bad=skip=0
def parse(txt,rust=False):
    d={}
    num=re.compile(r'^-?[0-9.e+-]+$')
    for l in txt.splitlines():
        p=l.split()
        if len(p) in (3,5) and all(num.match(x) for x in p[1:]):
            d[p[0]]=(float(p[-2]),float(p[-1]))
    return d
for b in progs:
    d=os.path.dirname(b); n=open(b+'.n').read().strip()
    h=b+'.hints'
    args=[LEAN,b+'.soar','-d',n,'--settings',';'.join(S),'--trace-file',tmp+'/t','--wm-file',tmp+'/w','--rl','--rl-values',tmp+'/rl']+(['--hints',h] if os.path.exists(h) else [])
    if os.path.exists(tmp+'/rl'): os.remove(tmp+'/rl')
    try: subprocess.run(args,cwd=d,capture_output=True,timeout=600)
    except subprocess.TimeoutExpired: pass
    if not os.path.exists(tmp+'/rl'): skip+=1; print('SKIP',b); continue
    lean=parse(open(tmp+'/rl').read())
    cmds=['chunk never','rl --set learning on']+S[:2]+[]+S[2:]+['source '+b+'.soar','run '+n+' -d','run 2 -p','print --rl']
    open(tmp+'/c','w').write('\n'.join(cmds)+'\n')
    out=subprocess.run([RUST,'--commands',tmp+'/c'],cwd=d,capture_output=True,text=True,timeout=600).stdout
    rust=parse(out[out.rfind('### print --rl'):],True)
    bads=[k for k in set(lean)|set(rust) if k not in lean or k not in rust or abs(lean[k][0]-rust[k][0])>1e-9 or abs(lean[k][1]-rust[k][1])>1e-6]
    if bads: bad+=1; print('DIFF',b,len(lean),len(rust),bads[:3],[ (lean.get(k),rust.get(k)) for k in bads[:3]])
    else: ok+=1
print('TOTAL',ok,'same',bad,'differ',skip,'skipped')
