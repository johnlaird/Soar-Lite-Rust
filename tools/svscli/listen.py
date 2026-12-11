import socket,sys,threading
port=int(sys.argv[1]); out=sys.argv[2]
s=socket.socket(); s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR,1); s.bind(('127.0.0.1',port)); s.listen(5)
s.settimeout(60)
f=open(out,'w')
n=0
try:
    while True:
        c,_=s.accept(); n+=1
        f.write('#CONNECT %d\n'%n); f.flush()
        c.settimeout(30)
        while True:
            try: d=c.recv(65536)
            except Exception: break
            if not d: break
            f.write(d.decode()); f.flush()
        f.write('#CLOSE\n'); f.flush()
except Exception as e:
    pass
