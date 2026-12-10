#!/usr/bin/env python3
# Summarize tools/bench/smlov.py output: Rust/Soar kernel-time ratios per mode and the SML/harness overhead.
import json,math,sys
R=[json.loads(l) for l in open(sys.argv[1])]
R=[r for r in R if abs(r['S']['soar_fir']-r['firings'])<=5 and r['S']['soar_fir']==r['C']['soar_fir']==r['S']['rust_fir']==r['C']['rust_fir']]
g=lambda v: math.exp(sum(map(math.log,v))/len(v))
def ratio(m): return g([r[m]['rust']/r[m]['soar'] for r in R if r[m]['soar']>0 and r[m]['rust']>0])
print('tasks',len(R))
for m,name in (('H','harness: RunSelf(1) per decision'),('S','SML: one RunSelf(N)'),('C','command line: run N')):
    print('%-36s Rust/Soar %.2f'%(name,ratio(m)))
for e in ('soar','rust'):
    print(e,'harness/CLI %.2f  oneSML/CLI %.2f'%(g([r['H'][e]/r['C'][e] for r in R if r['C'][e]>0]),g([r['S'][e]/r['C'][e] for r in R if r['C'][e]>0])))
    print(e,'per-decision harness extra (ms/1000 DC) %.2f'%(sum(r['H'][e]-r['C'][e] for r in R)/sum(r['n'] for r in R)*1e6/1000))
for k in ('original','world-lean'):
    S=[r for r in R if r['kind']==k]
    print(k,len(S),' '.join('%s %.2f'%(m,g([r[m]['rust']/r[m]['soar'] for r in S if r[m]['soar']>0])) for m in 'HSC'))
