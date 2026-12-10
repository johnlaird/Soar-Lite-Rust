"""Water Jug (the Agents/water-jug-* agents of Soar 9.6.6) run from Python as an SML client: the
agent's trace through the print event, until it halts or 200 decisions.
Usage: KERNEL=soar|rust waterjug.py AGENT.soar [SEED]"""
import os, sys
from kernelsel import sml
f = os.path.abspath(sys.argv[1])
d = os.path.dirname(f)
seed = sys.argv[2] if len(sys.argv) > 2 else '1'
k = sml.Kernel.CreateKernelInCurrentThread(True, 0)
a = k.CreateAgent('soar')
out = []
a.RegisterForPrintEvent(sml.smlEVENT_PRINT, lambda i, u, ag, m: out.append(m), None)
a.ExecuteCommandLine('srand %s' % seed)
a.ExecuteCommandLine('cd {%s}' % d)
print('load:', a.LoadProductions(os.path.basename(f)))
# (chunking is out of scope: agents that turn it on run without it)
if os.environ.get('NOCHUNK'):
    a.ExecuteCommandLine('chunk never')
a.ExecuteCommandLine('watch 1')
a.RunSelf(200)
sys.stdout.write(''.join(out))
k.Shutdown()
