#!/usr/bin/env python3
"""Phase 7 benchmark: time `run N` of each agent in Soar 9.6.6 (embedded SML kernel) and in
soar-lite (best of REPS runs; Rust time = run with `run N` minus run without it).
Usage: tools/bench/bench.py [LIST]  (LIST: lines `FILE N [SETTINGS;...]`, default
tools/bench/agents.txt; paths relative to $SOAR966/../../Agents or absolute)."""
import os, sys, time, subprocess, tempfile
CM = os.environ['CMCSOAR']; sys.path.insert(0, os.path.join(CM, 'tools')); import soarsel
import soar_sml as sml
HERE = os.path.dirname(os.path.abspath(__file__))
RUST = os.environ.get('SOAR_RUST', os.path.join(HERE, '..', '..', 'target', 'release', 'soar-lite'))
AG = os.path.join(os.environ['SOAR966'], '..', '..', 'Agents')
REPS = int(os.environ.get('REPS', '3'))
lst = sys.argv[1] if len(sys.argv) > 1 else os.path.join(HERE, 'agents.txt')
k = sml.Kernel.CreateKernelInCurrentThread(True, 0)
print(f"{'agent':40} {'N':>6} {'soar s':>9} {'rust s':>9} {'ratio':>7}")
for L in open(lst):
    L = L.strip()
    if not L or L.startswith('#'): continue
    parts = L.split(None, 2)
    f, n = parts[0], parts[1]
    pre = [c for c in (parts[2].split(';') if len(parts) > 2 else []) if c.strip()]
    if not os.path.isabs(f): f = os.path.normpath(os.path.join(CM, 'tests', f) if f.startswith('t:') is False and os.path.exists(os.path.join(CM, 'tests', f)) else os.path.join(AG, f))
    d = os.path.dirname(f)
    setup = ['chunk never', 'watch 0', 'decide indifferent-selection --first', 'srand 0'] + pre + ['source ' + f]
    best_s = 1e9
    for r in range(REPS):
        a = k.CreateAgent(f"b{r}")
        a.ExecuteCommandLine("cd " + d)
        for c in setup: a.ExecuteCommandLine(c)
        t0 = time.perf_counter(); a.ExecuteCommandLine(f"run {n}"); t1 = time.perf_counter()
        best_s = min(best_s, t1 - t0)
        k.DestroyAgent(a)
    def rust(cmds):
        sc = tempfile.NamedTemporaryFile('w', suffix='.txt', delete=False); sc.write("\n".join(cmds) + "\n"); sc.close()
        t0 = time.perf_counter(); subprocess.run([RUST, '--commands', sc.name], cwd=d, capture_output=True); t1 = time.perf_counter()
        os.unlink(sc.name); return t1 - t0
    best_r = min(rust(setup + [f"run {n}"]) - rust(setup) for _ in range(REPS))
    print(f"{os.path.relpath(f, AG) if f.startswith(os.path.normpath(AG)) else os.path.relpath(f, CM):40.40} {n:>6} {best_s:9.3f} {best_r:9.3f} {best_r/max(best_s,1e-6):7.1f}", flush=True)
k.Shutdown()
