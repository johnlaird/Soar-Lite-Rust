#!/usr/bin/env python3
"""Phase 6a check: run scripted sessions (tools/cli/*.txt, one command per line) in Soar 9.6.6
(tools/cli/soarrun.py, through SML) and in soar-lite (`--commands`), and compare what each
command printed. Lines Soar fills with times and dates (stats timers, the stats banner) are
left out of the comparison.
Usage: CMCSOAR=... SOAR966=... SOAR_RUST=target/release/soar-lite tools/clicmp.py [SCRIPT...]"""
import glob, os, re, subprocess, sys

HERE = os.path.dirname(os.path.abspath(__file__))
RUST = os.environ.get('SOAR_RUST', os.path.join(HERE, '..', 'target', 'release', 'soar-lite'))

def sections(text):
    out, cur = [], None
    for L in text.splitlines():
        if L.startswith('### '):
            cur = [L[4:], []]; out.append(cur)
        elif cur is not None:
            cur[1].append(L)
    return out

TIMED = re.compile(r'^(Soar \d.* on .* at |Kernel:|Input fn:|Outpt fn:|Callbcks:|Totals:| Kernel CPU Time:| Total  CPU Time:)')
def norm(lines):
    o = []
    for L in lines:
        if TIMED.match(L): continue
        L = re.sub(r'\(([\d.]+) msec/(decision|ec|pe|pf)\)', '(MSEC)', L)
        L = re.sub(r'\(([\d.]+) (msec/[a-z]+)', '(MSEC', L)
        o.append(L)
    while o and not o[-1].strip(): o.pop()
    return o

scripts = sys.argv[1:] or sorted(glob.glob(os.path.join(HERE, 'cli', '*.txt')))
tot = ok = 0
for sc in scripts:
    s = subprocess.run([sys.executable, os.path.join(HERE, 'cli', 'soarrun.py'), sc], capture_output=True, text=True).stdout
    r = subprocess.run([RUST, '--commands', sc], capture_output=True, text=True).stdout
    S, R = sections(s), sections(r)
    for k, (cmd, sl) in enumerate(S):
        tot += 1
        rl = R[k][1] if k < len(R) else ['<missing>']
        if norm(sl) == norm(rl):
            ok += 1
        else:
            print(f"== {os.path.basename(sc)} #{k+1} `{cmd}` DIFF")
            for L in norm(sl)[:12]: print("   soar| " + L)
            for L in norm(rl)[:12]: print("   rust| " + L)
print(f"TOTAL {ok} / {tot} commands match")
