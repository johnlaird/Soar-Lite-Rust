#!/usr/bin/env python3
"""Phase 6c check: one raw SML client session (tools/sml/smlclient.py script) against a Soar
9.6.6 kernel (tools/sml/soarserver.py) and against soar-sml, each fresh with agent soar1 that
sourced FILE; every message the kernel sent is compared (message ids left out).
usage: tools/sml/smlcmp.py SCRIPT FILE   (KEEP=DIR keeps both transcripts)"""
import os, re, subprocess, sys, time, socket
os.environ.setdefault('KJMERGE', '0')  # compare with Soar: Soar-Rust's merge-justifications off
os.environ.setdefault('KMAFIRST', '0')  # compare with Soar: multi-attributes --whole-file off
HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.join(HERE, '..', '..')
script, prog = sys.argv[1], os.path.abspath(sys.argv[2])
RUST = os.environ.get('SOAR_SML', os.path.join(ROOT, 'target', 'release', 'soar-sml'))
def free_port():
    s = socket.socket(); s.bind(('127.0.0.1', 0)); p = s.getsockname()[1]; s.close(); return p
def wait(port):
    for _ in range(100):
        try: socket.create_connection(('127.0.0.1', port)).close(); return
        except OSError: time.sleep(0.1)
sys.path.insert(0, os.path.join(HERE, '..'))
import xmlnorm
TIMED = re.compile(r'^(\(.*s\) real$|      Time \(sec\) |Soar.* on .* at |-\s+Soar.* Summary\s+-$|Soar.* Command List:|Kernel:|Input fn:|Outpt fn:|Callbcks:|Totals:| Kernel CPU Time:| Total  CPU Time:)')
def untime(t):
    """Lines Soar fills with times and dates (as clicmp leaves them out)."""
    t = re.sub(r'\d+\.\d+ (msec|sec)', r'T \1', t)
    return '\n'.join('<timed>' if TIMED.match(L.split('<result output="raw">')[-1]) else L for L in t.split('\n'))
def norm(t):
    """Message ids left out; an XML trace compared as xmlcmp compares it (working-memory and
    preference elements as sets within each run of them, timetags by element)."""
    t = re.sub(r' (id|ack)="\d+"', '', t, count=2)
    # (the Soar server's own embedded client connection; connection ids are addresses)
    t = re.sub(r'<connection agent-status="created" id="[^"]*" name="unknown" status="created"></connection>', '', t)
    t = re.sub(r'(<connection [^>]*)id="id_[^"]*"', r'\1id="ID"', t)
    m = re.search(r'<trace>.*</trace>', t, re.S)
    if m:
        t = t[:m.start()] + '\n'.join(xmlnorm.norm([m.group(0).replace('\n', '\\n')])) + t[m.end():]
    return untime(t)
outs = {}
for side in ('soar', 'rust'):
    port = free_port()
    if side == 'soar':
        cmd = [sys.executable, os.path.join(HERE, 'soarserver.py'), str(port), prog]
    else:
        cmd = [RUST, '--port', str(port), '--agent', 'soar1', '--source', prog]
    srv = subprocess.Popen(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, cwd=os.path.dirname(prog))
    wait(port)
    out = os.path.join(os.environ.get('KEEP', '/tmp'), 'smlcmp.' + side)
    subprocess.run([sys.executable, os.path.join(HERE, 'smlclient.py'), str(port), script, out], timeout=120)
    srv.kill()
    outs[side] = [norm(L.replace(f'>{port}<', '>PORT<')) for L in open(out).read().split('\n<sml')]
s, r = outs['soar'], outs['rust']
bad = [i for i in range(max(len(s), len(r))) if (s[i] if i < len(s) else None) != (r[i] if i < len(r) else None)]
for i in bad[:3]:
    print('== message', i + 1)
    print('   soar| ' + (s[i] if i < len(s) else '<none>')[:600])
    print('   rust| ' + (r[i] if i < len(r) else '<none>')[:600])
print(f'{len(s) - len(bad) if len(s) >= len(r) else len(r) - len(bad)} / {max(len(s), len(r))} messages match')
