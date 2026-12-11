# SML overhead split: for each family task (seed 1) and engine, kernel CPU time of
#  H  = the families harness (RunSelf(1) per decision, trace 1, command checks between steps)
#  S  = SML, one RunSelf(N) call, trace 1, print callback
#  C  = command line, run N, trace 1
# usage: smlov.py FAMRESULTS.jsonl OUT.jsonl [MIN_S MAX_S]
import json, os, re, subprocess, sys, tempfile
# (performance comparisons run with Soar-Rust's merge-justifications on, its default: John 2026-12-11)
ROOT='/home/user/soar-lite-rust'; F='/home/user/soargroup/soar-lean-agents/Tasks/Families'
BIN=os.environ['SOAR966']; RUST=os.environ.get('SOAR_RUST','/tmp/sl-final')
lo,hi=(float(sys.argv[3]),float(sys.argv[4])) if len(sys.argv)>4 else (0.05,30)
PY={'soar':os.path.join(ROOT,'reference/cmc/cmcsoar/tools/soar966'),'rust':os.path.join(ROOT,'tools/bench/rustsml')+':'+os.path.join(ROOT,'python')}
SML=r'''
import soar_sml as S, sys, re
d,f,n=sys.argv[1],sys.argv[2],int(sys.argv[3])
import os; os.chdir(d)
k=S.Kernel.CreateKernelInNewThread(0); a=k.CreateAgent('a1'); out=[]
a.RegisterForPrintEvent(S.smlEVENT_PRINT, lambda m,u,ag,msg: out.append(msg), None)
a.ExecuteCommandLine('source '+f); a.ExecuteCommandLine('chunk never'); a.ExecuteCommandLine('srand 1'); a.ExecuteCommandLine('trace 1')
s0=a.ExecuteCommandLine('stats')
a.RunSelf(n)
print(a.ExecuteCommandLine('stats'))
'''
K=lambda t: float(re.search(r'Kernel CPU Time:\s+([\d.]+)',t).group(1))
FI=lambda t: int(re.search(r'(\d+) production firings',t).group(1))
DC=lambda t: int(re.search(r'(\d+) decisions',t).group(1))
tmp=tempfile.mkdtemp()
def cli(engine,d,f,n):
    cm=['chunk never','srand 1','trace 1',f'run {n}','stats']
    if engine=='soar':
        s=os.path.join(tmp,'s.soar'); open(s,'w').write('\n'.join(cm)+'\n')
        o=subprocess.run([os.path.join(BIN,'soar'),'-n','-s',f,'-s',s],cwd=d,stdin=subprocess.DEVNULL,capture_output=True,text=True,errors='replace',env=dict(os.environ,LD_LIBRARY_PATH=BIN,SOAR_HOME=BIN)).stdout
    else:
        s=os.path.join(tmp,'r.txt'); open(s,'w').write('\n'.join(['source '+f]+cm)+'\n')
        o=subprocess.run([RUST,'--commands',s],cwd=d,stdin=subprocess.DEVNULL,capture_output=True,text=True,errors='replace').stdout
    st=o[o.rfind('Kernel CPU Time')-3000:]
    return K(st),FI(st),DC(st)
def sml(engine,d,f,n):
    o=subprocess.run([sys.executable,'-c',SML,d,f,str(n)],cwd=d,capture_output=True,text=True,env=dict(os.environ,PYTHONPATH=PY[engine])).stdout
    return K(o),FI(o),DC(o)
rows=[json.loads(l) for l in open(sys.argv[1])]
H={}
for r in rows:
    if r.get('seeds') and r['seeds'][0].get('episodes'):
        e=r['seeds'][0]['episodes'][0]; H[(r['family'],r['variant'],r['kind'],r['engine'])]=e
out=open(sys.argv[2],'w')
for (fam,var,kind,eng),e in sorted(H.items()):
    if eng!='soar' or (os.environ.get('ONLY') and not re.search(os.environ['ONLY'],fam+'/'+var+'/'+kind)): continue
    er=H.get((fam,var,kind,'rust'))
    if not er or e['kernel_cpu_s'] is None or not (lo<=e['kernel_cpu_s']<=hi): continue
    if (e['decisions'],e['firings'])!=(er['decisions'],er['firings']): continue
    d=os.path.join(F,fam,kind,var); f=var+'.soar'; n=e['decisions']
    rec=dict(family=fam,variant=var,kind=kind,n=n,firings=e['firings'],H=dict(soar=e['kernel_cpu_s'],rust=er['kernel_cpu_s']))
    for m,fn in (('S',sml),('C',cli)):
        rec[m]={}
        for eng2 in ('soar','rust'):
            best=None
            for _ in range(3):
                k,fi,dc=fn(eng2,d,f,n); best=k if best is None else min(best,k)
            rec[m][eng2]=best; rec[m][eng2+'_fir']=fi; rec[m][eng2+'_dc']=dc
    out.write(json.dumps(rec)+'\n'); out.flush(); print(fam,var,kind,n,rec['H'],rec['S'],rec['C'],flush=True)
