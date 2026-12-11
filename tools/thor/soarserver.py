"""Soar 9.6.6 as an SML server for thorcmp's remote runs: one agent (soar1) on PORT."""
import sys, time
import Python_sml_ClientInterface as sml
port = int(sys.argv[1]) if len(sys.argv) > 1 else 12121
k = sml.Kernel.CreateKernelInNewThread(port)
a = k.CreateAgent("soar1")
print("ready", flush=True)
while True:
    time.sleep(0.5)
