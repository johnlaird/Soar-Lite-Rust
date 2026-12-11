"""Compare a THOR-Soar-style pysoarlib run (thordrive.py on thor-mini.soar) across SML
implementations: Soar 9.6.6 in-process (the reference), Soar-Rust's Python module in-process,
and Soar's own Python client remote to soar-sml (and to a Soar 9.6.6 server).

Env: SOAR966 (Soar's bin dir), PYSOARLIB (pysoarlib's src dir), RUST_PY (a copy of python/
with the Soar-Rust _soarlite module), SOAR_SML (soar-sml, Soar-Rust build).
Usage: python3 tools/thor/thorcmp.py"""
import os, subprocess, sys, tempfile, time, difflib

HERE = os.path.dirname(os.path.abspath(__file__))
S966, PSL = os.environ['SOAR966'], os.environ['PYSOARLIB']
RUST_PY, SML = os.environ.get('RUST_PY'), os.environ.get('SOAR_SML')
DRIVE = os.path.join(HERE, 'thordrive.py')


def run(pypath, *args):
    env = dict(os.environ, PYTHONPATH=pypath)
    r = subprocess.run([sys.executable, DRIVE, PSL, *args], env=env, capture_output=True, text=True, timeout=180)
    # (Soar's remote client warns on stderr when it cannot use a local socket)
    out = r.stdout + r.stderr
    return [l for l in out.splitlines() if 'client local connection socket' not in l]


def server(cmd, env):
    p = subprocess.Popen(cmd, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    p.stdout.readline()
    time.sleep(0.3)
    return p


ref = run(S966)
cases = []
if RUST_PY:
    shim = tempfile.mkdtemp()
    with open(os.path.join(shim, 'Python_sml_ClientInterface.py'), 'w') as f:
        f.write('from soarlite.sml import *\n')
    cases.append(('rust in-process', lambda: run(shim + os.pathsep + RUST_PY)))
if SML:
    def remote():
        p = server([SML, '--port', '12191', '--agent', 'soar1'], os.environ)
        try:
            return run(S966, 'remote', '12191')
        finally:
            p.kill()
    cases.append(('soar-sml remote', remote))
def soar_remote():
    p = server([sys.executable, os.path.join(HERE, 'soarserver.py'), '12192'], dict(os.environ, PYTHONPATH=S966))
    try:
        return run(S966, 'remote', '12192')
    finally:
        p.kill()
cases.append(('soar 9.6.6 remote', soar_remote))
bad = 0
for name, f in cases:
    out = f()
    if out == ref:
        print('%-20s same (%d lines)' % (name, len(ref)))
    else:
        bad += 1
        print('%-20s DIFFERS' % name)
        sys.stdout.writelines(l + '\n' for l in difflib.unified_diff(ref, out, 'soar', name, lineterm='', n=1))
sys.exit(1 if bad else 0)
