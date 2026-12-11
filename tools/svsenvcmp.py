#!/usr/bin/env python3
"""Phase 15 check for SVS input from an environment: each program of cmcsoar tests/svsenv
(NAME.soar, NAME.n, and NAME.input or NAME.env.py) run in Soar 9.6.6 (its Python SML) and in
Soar-Rust (soarlite.sml from RUST_PY, a python/ folder with the Soar-Rust extension), each in
a process of its own, driven by cmcsoar tools/simenv.py (`Agent::SendSVSInput` and input-link
changes before each input phase). The command session is that of runcmp.py
    decide indifferent-selection --first / srand 0 / source NAME.soar / PRE... / run N / CMDS...
(default PRE='trace 3', CMDS='print -i (* ^* *)'); what each command printed is compared.
SOAR_SML=<soar-sml binary>: the Soar-Rust side is Soar 9.6.6's Python client connected to the
soar-sml server instead. Usage: tools/svsenvcmp.py [PROG-REGEX]"""
import os, re, subprocess, sys, json
os.environ.setdefault('KJMERGE', '0')  # compare with Soar: Soar-Rust's merge-justifications off
os.environ.setdefault('KMAFIRST', '0')  # compare with Soar: multi-attributes --whole-file off
HERE = os.path.dirname(os.path.abspath(__file__))
CM = os.environ['CMCSOAR']

def run_one(kernel, f):
    """Run one program on one kernel; print a JSON list of the commands' outputs."""
    sys.path.insert(0, os.path.join(CM, 'tools'))
    if kernel in ('soar', 'remote'):
        import soarsel
        import soar_sml as sml
    else:
        sys.path.insert(0, os.environ['RUST_PY'])
        import soarlite.sml as sml
        sys.modules['soar_sml'] = sml
    import simenv
    N = open(f[:-5] + '.n').read().strip()
    PRE = [c for c in os.environ.get('PRE', 'trace 3').split(';') if c.strip()]
    EXTRA = [c for c in os.environ.get('CMDS', 'print -i (* ^* *)').split(';') if c.strip()]
    cmds = ['decide indifferent-selection --first', 'srand 0', 'source ' + f] + PRE
    if kernel == 'remote':
        k = sml.Kernel.CreateRemoteConnection(True, '127.0.0.1', int(os.environ['SML_PORT']))
    else:
        k = sml.Kernel.CreateKernelInCurrentThread(True, 0)
    buf = []
    def cb(mid, ud, agent, msg): buf.append(msg)
    a = k.CreateAgent("r0")
    a.RegisterForPrintEvent(sml.smlEVENT_PRINT, cb, None)
    a.ExecuteCommandLine("cd " + os.path.dirname(f))
    out = []
    for c in cmds:
        r = a.ExecuteCommandLine(c)
        out.append("".join(buf) + r); buf.clear()
    drv, _ = simenv.load(f[:-5], a, int(N))
    for c in ['run ' + N] + EXTRA:
        r = a.ExecuteCommandLine(c)
        out.append("".join(buf) + r); buf.clear()
    k.Shutdown()
    print(json.dumps(out))

if len(sys.argv) > 2 and sys.argv[1] == '--one':
    run_one(sys.argv[2], sys.argv[3]); sys.exit(0)

sys.path.insert(0, HERE)
from tracenorm import norm
pat = re.compile(sys.argv[1] if len(sys.argv) > 1 else '.')
d = os.path.join(CM, 'tests', 'svsenv')
progs = sorted(os.path.join(d, x) for x in os.listdir(d) if x.endswith('.soar') and pat.search(x[:-5]) and os.path.exists(os.path.join(d, x[:-5] + '.n')))
ok = 0
for f in progs:
    res = {}
    for kern in ('soar', 'rust'):
        srv = None
        env = dict(os.environ)
        if kern == 'rust' and os.environ.get('SOAR_SML'):
            # (Soar 9.6.6's Python client on the soar-sml server)
            import socket, time
            sk = socket.socket(); sk.bind(('127.0.0.1', 0)); port = sk.getsockname()[1]; sk.close()
            srv = subprocess.Popen([os.environ['SOAR_SML'], '--port', str(port)], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            for _ in range(100):
                try: socket.create_connection(('127.0.0.1', port)).close(); break
                except OSError: time.sleep(0.1)
            env['SML_PORT'] = str(port)
        r = subprocess.run([sys.executable, os.path.abspath(__file__), '--one', 'remote' if srv else kern, f], capture_output=True, text=True, timeout=600, env=env)
        if srv: srv.kill(); srv.wait()
        try:
            res[kern] = json.loads(r.stdout.strip().splitlines()[-1])
        except Exception:
            res[kern] = ['<failed> ' + r.stderr[-500:]]
    s, t = res['soar'], res['rust']
    diffs = [i for i in range(max(len(s), len(t))) if i >= len(s) or i >= len(t) or norm(s[i]) != norm(t[i])]
    if not diffs: ok += 1; continue
    i = diffs[0]
    sl = norm(s[i]) if i < len(s) else ['<missing>']
    rl = norm(t[i]) if i < len(t) else ['<missing>']
    j = next((j for j in range(max(len(sl), len(rl))) if (sl[j] if j < len(sl) else None) != (rl[j] if j < len(rl) else None)), 0)
    print(f"== {os.path.relpath(f, CM)} command {i} line {j+1}", flush=True)
    for L in sl[max(0, j-2):j+4]: print("   soar| " + L)
    for L in rl[max(0, j-2):j+4]: print("   rust| " + L)
print(f"TOTAL {ok} / {len(progs)} programs match")
