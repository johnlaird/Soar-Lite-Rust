#!/usr/bin/env python3
"""Phase 6b check: run a Python SML driver on Soar 9.6.6 (KERNEL=soar) and on Soar-Lite
(KERNEL=rust) and compare the transcripts, with working-memory and preference lines compared
as sets within each run of them (tools/tracenorm.py, as runcmp does).
Usage: tools/py/pycmp.py DRIVER.py [ARGS...]   (needs SOAR966; build soarlite with tools/build_py.sh)"""
import os, subprocess, sys
os.environ.setdefault('KJMERGE', '0')  # compare with Soar: Soar-Rust's merge-justifications off
os.environ.setdefault('KMAFIRST', '0')  # compare with Soar: multi-attributes --whole-file off
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, '..'))
from tracenorm import norm
def run(kernel):
    env = dict(os.environ, KERNEL=kernel)
    return subprocess.run([sys.executable] + sys.argv[1:], capture_output=True, text=True, env=env, timeout=600).stdout
s, r = run('soar'), run('rust')
sl, rl = norm(s), norm(r)
if sl == rl:
    print('SAME (%d lines)' % len(sl))
    sys.exit(0)
j = next(j for j in range(max(len(sl), len(rl))) if (sl[j] if j < len(sl) else None) != (rl[j] if j < len(rl) else None))
print('DIFF at normalized line %d' % (j + 1))
for L in sl[max(0, j - 2):j + 4]: print('   soar| ' + L)
for L in rl[max(0, j - 2):j + 4]: print('   rust| ' + L)
sys.exit(1)
