#!/usr/bin/env python3
"""Soar-Rust SVS check: the `svs` inspection tree, the viewer stream and svs_query against Soar
9.6.6.

1. Command output: each SETUP/COMMANDS pair below runs in Soar's CLI (SETUP sourced, then each
   command after an `echo` marker) and in Soar-Rust's (`--commands`); what each `svs` command
   printed is compared (`run` lines are skipped: the two CLIs print a run's trace differently
   in scripts).
2. Viewer: v.soar connects to a listener (listen.py) that records every line sent; the two
   recordings are compared.
3. svs_query: query.py through Soar's Python SML client and through soarlite.sml (RUST_PY), and
   through Soar's client connected to soar-sml (SOAR_SML, optional).

Env: SOAR966, CMCSOAR, SOAR_RUST (Soar-Rust soar-lite), RUST_PY (python/ folder with the
Soar-Rust module), SOAR_SML (Soar-Rust soar-sml; optional). Usage: tools/svscli/svsclicmp.py
"""
import json, os, re, subprocess, sys, tempfile, time
os.environ.setdefault('KJMERGE', '0')  # compare with Soar: Soar-Rust's merge-justifications off
os.environ.setdefault('KMAFIRST', '0')  # compare with Soar: multi-attributes --whole-file off

HERE = os.path.dirname(os.path.abspath(__file__))
S966 = os.environ['SOAR966']
RUST = os.environ['SOAR_RUST']
PAIRS = [('a.soar', 'cmds.soar'), ('b.soar', 'c.soar'), ('b2.soar', 'd.soar')]
TMP = tempfile.mkdtemp()
senv = dict(os.environ, LD_LIBRARY_PATH=S966, SOAR_HOME=S966)


def secs(t, rust):
    p = re.split(r'### (.*)\n', t)
    return {p[i]: p[i + 1] for i in range(1, len(p) - 1, 2)}


def soar_cli(setup, cmds):
    s = os.path.join(TMP, 's.soar')
    open(s, 'w').write(''.join('echo "### %s"\n%s\n' % (c, c) for c in cmds) + 'echo "### END"\n')
    return subprocess.run([os.path.join(S966, 'soar'), '-n', '-s', setup, '-s', s], cwd=HERE, env=senv,
                          stdin=subprocess.DEVNULL, capture_output=True, text=True).stdout


def rust_cli(setup, cmds):
    r = os.path.join(TMP, 'r.txt')
    open(r, 'w').write('source %s\n' % setup + ''.join(c + '\n' for c in cmds))
    return subprocess.run([RUST, '--commands', r], cwd=HERE, stdin=subprocess.DEVNULL, capture_output=True, text=True).stdout


bad = 0
n = 0
for setup, cf in PAIRS:
    cmds = [l for l in open(os.path.join(HERE, cf)).read().split('\n') if l and l != 'exit']
    a, b = secs(soar_cli(setup, cmds), False), secs(rust_cli(setup, cmds), True)
    for c in cmds:
        if not c.startswith('svs'):
            continue
        n += 1
        x, y = a.get(c), b.get(c)
        # (an empty result: Soar's CLI prints nothing, Soar-Rust's --commands a newline)
        # (and ends a result without a newline with one)
        if y == '\n' or (x is not None and not x.endswith('\n') and y == x + '\n'):
            y = x if y != '\n' else ''
        if x != y:
            bad += 1
            print('DIFF %s: %s\n  soar %r\n  rust %r' % (cf, c, (x or '')[:300], (y or '')[:300]))
print('svs commands: %d / %d match' % (n - bad, n))


def viewer(cmd, out, port):
    lp = subprocess.Popen([sys.executable, os.path.join(HERE, 'listen.py'), str(port), out])
    time.sleep(0.5)
    cmd()
    time.sleep(1)
    lp.kill()
    lp.wait()
    return open(out).read()


vcmds = [l for l in open(os.path.join(HERE, 'v.soar')).read().split('\n') if l]
port = 47011
vs = viewer(lambda: soar_cli('b2.soar', vcmds), os.path.join(TMP, 'vs.txt'), port)
vr = viewer(lambda: rust_cli('b2.soar', vcmds), os.path.join(TMP, 'vr.txt'), port)
print('viewer stream: %s (%d lines)' % ('identical' if vs == vr and vs else 'DIFFERS', vs.count('\n')))
bad += vs != vr

soar_py = os.path.join(os.environ['CMCSOAR'], 'tools', 'soar966')
qs = json.loads(subprocess.run([sys.executable, os.path.join(HERE, 'query.py'), 'soar'], env=dict(senv, PYTHONPATH=soar_py),
                               capture_output=True, text=True).stdout)
qr = json.loads(subprocess.run([sys.executable, os.path.join(HERE, 'query.py'), 'rust'], capture_output=True, text=True).stdout)
print('svs_query (Python): %s' % ('identical' if qs == qr else 'DIFFERS'))
bad += qs != qr
if os.environ.get('SOAR_SML'):
    sp = subprocess.Popen([os.environ['SOAR_SML'], '--port', '12733', '--agent', 'q'], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    time.sleep(1)
    qm = json.loads(subprocess.run([sys.executable, os.path.join(HERE, 'query.py'), 'remote'], env=dict(senv, PYTHONPATH=soar_py, SML_PORT='12733'),
                                   capture_output=True, text=True).stdout)
    sp.kill()
    print('svs_query (soar-sml): %s' % ('identical' if qs == qm else 'DIFFERS'))
    bad += qs != qm
sys.exit(1 if bad else 0)
