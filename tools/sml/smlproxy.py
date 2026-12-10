"""Logging proxy for SML sockets: listens on LPORT, forwards to localhost:RPORT, and writes each
length-prefixed message (4-byte big-endian length + XML) to LOG with its direction.
usage: smlproxy.py LPORT RPORT LOG"""
import socket, struct, sys, threading
lport, rport, log = int(sys.argv[1]), int(sys.argv[2]), sys.argv[3]
lock = threading.Lock()
out = open(log, 'w')

def recvn(s, n):
    b = b''
    while len(b) < n:
        c = s.recv(n - len(b))
        if not c: return None
        b += c
    return b

def pump(a, b, tag):
    while True:
        h = recvn(a, 4)
        if h is None: break
        n = struct.unpack('>I', h)[0]
        body = recvn(a, n) if n else b''
        if body is None: break
        with lock:
            out.write(f'{tag} {body.decode("utf-8", "replace")}\n'); out.flush()
        b.sendall(h + body)
    try: b.shutdown(socket.SHUT_WR)
    except OSError: pass

ls = socket.socket(); ls.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
ls.bind(('127.0.0.1', lport)); ls.listen(5)
while True:
    c, _ = ls.accept()
    s = socket.create_connection(('127.0.0.1', rport))
    threading.Thread(target=pump, args=(c, s, '>'), daemon=True).start()
    threading.Thread(target=pump, args=(s, c, '<'), daemon=True).start()
