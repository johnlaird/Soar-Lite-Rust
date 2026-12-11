#!/usr/bin/env python3
"""Phase 6c check: run a Python SML driver (tools/py/*.py) with Soar 9.6.6's Python client
connected over a socket (KERNEL=soar SML_PORT=N) to a Soar 9.6.6 kernel (tools/sml/soarserver.py)
and to the soar-sml server, and compare the two transcripts as pycmp does (working-memory and
preference lines as sets within each run of them).
Usage: tools/sml/remotecmp.py DRIVER.py [ARGS...]   (needs SOAR966; cargo build --release)"""
import os, socket, subprocess, sys, time
os.environ.setdefault('KJMERGE', '0')  # compare with Soar: Soar-Rust's merge-justifications off
os.environ.setdefault('KMAFIRST', '0')  # compare with Soar: multi-attributes --whole-file off
HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.join(HERE, '..', '..')
sys.path.insert(0, os.path.join(HERE, '..'))
from tracenorm import norm
RUST = os.environ.get('SOAR_SML', os.path.join(ROOT, 'target', 'release', 'soar-sml'))
def free_port():
    s = socket.socket(); s.bind(('127.0.0.1', 0)); p = s.getsockname()[1]; s.close(); return p
def wait(port):
    for _ in range(100):
        try: socket.create_connection(('127.0.0.1', port)).close(); return
        except OSError: time.sleep(0.1)
def run(server):
    port = free_port()
    cmd = [sys.executable, os.path.join(HERE, 'soarserver.py'), str(port)] if server == 'soar' else [RUST, '--port', str(port)]
    srv = subprocess.Popen(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    wait(port)
    try:
        env = dict(os.environ, KERNEL='soar', SML_PORT=str(port))
        return subprocess.run([sys.executable] + sys.argv[1:], capture_output=True, text=True, env=env, timeout=900).stdout
    finally:
        srv.kill()
s, r = run('soar'), run('rust')
if os.environ.get('KEEP'):
    open(os.path.join(os.environ['KEEP'], 'remote.soar'), 'w').write(s)
    open(os.path.join(os.environ['KEEP'], 'remote.rust'), 'w').write(r)
sl, rl = norm(s), norm(r)
if sl == rl:
    print('SAME (%d lines)' % len(sl))
    sys.exit(0)
j = next(j for j in range(max(len(sl), len(rl))) if (sl[j] if j < len(sl) else None) != (rl[j] if j < len(rl) else None))
print('DIFF at normalized line %d' % (j + 1))
for L in sl[max(0, j - 2):j + 4]: print('   soar| ' + L)
for L in rl[max(0, j - 2):j + 4]: print('   rust| ' + L)
sys.exit(1)
