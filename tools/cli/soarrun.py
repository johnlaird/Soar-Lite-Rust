"""Run a scripted session (one command per line) in Soar 9.6.6 through SML, printing each
command line and what it printed (print events, then the command's result). Needs CMCSOAR and
SOAR966."""
import os, sys
sys.path.insert(0, os.path.join(os.environ['CMCSOAR'], 'tools')); import soarsel
import soar_sml as sml
k = sml.Kernel.CreateKernelInCurrentThread(True, 0)
a = k.CreateAgent("soar")
buf = []
def cb(mid, ud, agent, msg): buf.append(msg)
a.RegisterForPrintEvent(sml.smlEVENT_PRINT, cb, None)
for line in open(sys.argv[1]).read().splitlines():
    line = os.path.expandvars(line)
    if not line.strip(): continue
    print(f"### {line}")
    r = a.ExecuteCommandLine(line)
    print("".join(buf) + r, end="" if (("".join(buf)+r).endswith("\n")) else "\n"); buf.clear()
k.Shutdown()
