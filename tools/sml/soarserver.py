"""Run a Soar 9.6.6 kernel that listens on PORT; with FILE, also an agent soar1 that sources it.
usage: SOAR966=... soarserver.py PORT [FILE]"""
import os, sys, time
sys.path.insert(0, os.environ['SOAR966'])
import Python_sml_ClientInterface as sml
k = sml.Kernel.CreateKernelInNewThread(int(sys.argv[1]))
if len(sys.argv) > 2:
    a = k.CreateAgent('soar1')
    print(a.ExecuteCommandLine('source ' + sys.argv[2]))
print('ready', flush=True)
while True: time.sleep(1)
