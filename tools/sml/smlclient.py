"""Minimal raw SML socket client for differential tests.
usage: smlclient.py PORT SCRIPT OUT
SCRIPT lines: `reg EVENTID [agent]`, `cmd LINE` (cmdline on soar1, raw output),
`raw <command .../>` (any command element), `# comment`.
Every message from the kernel is written to OUT (event calls are acked at once).
"""
import socket, struct, sys, re, html
port, script, outp = int(sys.argv[1]), sys.argv[2], sys.argv[3]
s = socket.create_connection(('127.0.0.1', port))
out = open(outp, 'w')
nid = [0]

def send(body):
    b = body.encode()
    s.sendall(struct.pack('>I', len(b)) + b)

def recv():
    def n(k):
        b = b''
        while len(b) < k:
            c = s.recv(k - len(b))
            if not c: raise EOFError
            b += c
        return b
    ln = struct.unpack('>I', n(4))[0]
    return n(ln).decode('utf-8', 'replace') if ln else ''

def call(cmd):
    i = nid[0]; nid[0] += 1
    send(f'<sml doctype="call" id="{i}" smlversion="9.6.50">{cmd}</sml>')
    while True:
        m = recv()
        out.write(m + '\n')
        if f'ack="{i}"' in m and 'doctype="response"' in m: return m
        mi = re.search(r' id="(\d+)"', m)
        if 'doctype="call"' in m and mi:
            send(f'<sml ack="{mi.group(1)}" doctype="response" id="{nid[0]}" smlversion="9.6.50"></sml>'); nid[0] += 1

def arg(p, v): return f'<arg param="{p}">{html.escape(v, quote=False)}</arg>'

for line in open(script):
    line = line.rstrip('\n')
    if not line.strip() or line.startswith('#'): continue
    op, _, rest = line.partition(' ')
    if op == 'reg':
        ev, _, ag = rest.partition(' ')
        call('<command name="register_for_event">' + (arg('agent', ag) if ag else '') + arg('eventid', ev) + '</command>')
    elif op == 'cmd':
        call('<command name="cmdline" output="raw">' + arg('agent', 'soar1') + arg('line', rest) + arg('echo', 'false') + arg('nofilter', 'false') + '</command>')
    elif op == 'raw':
        call(rest)
    else: sys.exit('bad line: ' + line)
s.close()
