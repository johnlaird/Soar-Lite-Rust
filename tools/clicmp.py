#!/usr/bin/env python3
"""Phase 6a check: run scripted sessions (tools/cli/*.txt, one command per line) in Soar 9.6.6
(tools/cli/soarrun.py, through SML) and in soar-lite (`--commands`), and compare what each
command printed. Lines Soar fills with times and dates (stats timers, the stats banner) are
left out of the comparison.
Usage: CMCSOAR=... SOAR966=... SOAR_RUST=target/release/soar-lite tools/clicmp.py [SCRIPT...]"""
import glob, os, re, subprocess, sys
os.environ.setdefault('KJMERGE', '0')  # compare with Soar: Soar-Rust's merge-justifications off
os.environ.setdefault('KMAFIRST', '0')  # compare with Soar: multi-attributes --whole-file off

HERE = os.path.dirname(os.path.abspath(__file__))
os.environ['CLIPROGS'] = os.path.join(HERE, 'cli', 'progs')
RUST = os.environ.get('SOAR_RUST', os.path.join(HERE, '..', 'target', 'release', 'soar-lite'))

def sections(text):
    out, cur = [], None
    for L in text.splitlines():
        if L.startswith('### '):
            cur = [L[4:], []]; out.append(cur)
        elif cur is not None:
            cur[1].append(L)
    return out

TIMED = re.compile(r'^(\(.*s\) real$|      Time \(sec\) |Soar.* on .* at |-\s+Soar.* Summary\s+-$|Soar.* Command List:|Kernel:|Input fn:|Outpt fn:|Callbcks:|Totals:| Kernel CPU Time:| Total  CPU Time:)')
SETLINE = re.compile(r'^(=>WM: |<=WM: |[+-] \()')
TT = re.compile(r'^(=>WM: |<=WM: )\((\d+): ')
def setrun(run):
    """A run of working-memory and preference lines as sets: the elements, and apart from
    them the timetags each kind of line carries (Soar numbers a batch of new elements in an
    order of its own lists too)."""
    body, tags = [], []
    for L in run:
        m = TT.match(L)
        if m:
            body.append(m.group(1) + '(' + L[m.end():])
            tags.append(m.group(1) + m.group(2))
        else:
            body.append(L)
    return sorted(body) + sorted(tags)
def norm(lines):
    o = []
    for L in lines:
        if TIMED.match(L): continue
        L = re.sub(r'[\d.]+ msec/', 'X msec/', L)
        o.append(L)
    while o and not o[-1].strip(): o.pop()
    # (trace levels 4 and 5: Soar prints working-memory changes and preferences in the order of
    # its internal lists, which the specification does not model, so these lines are compared
    # as sets within each run of them)
    out, run = [], []
    for L in o:
        if SETLINE.match(L):
            run.append(L)
        else:
            out.extend(setrun(run)); run = []
            out.append(L)
    out.extend(setrun(run))
    return out

scripts = sys.argv[1:] or sorted(glob.glob(os.path.join(HERE, 'cli', '*.txt')))
tot = ok = 0
# files the sessions write (save, smem --export) go to SAVEDIR; each side's are compared too
import shutil, tempfile
SAVE = tempfile.mkdtemp(); os.environ['SAVEDIR'] = SAVE
def take(d):
    shutil.rmtree(d, ignore_errors=True); shutil.copytree(SAVE, d)
    for x in os.listdir(SAVE): os.remove(os.path.join(SAVE, x))
for sc in scripts:
    s = subprocess.run([sys.executable, os.path.join(HERE, 'cli', 'soarrun.py'), sc], capture_output=True, text=True).stdout
    take(SAVE + '.soar')
    r = subprocess.run([RUST, '--commands', sc], capture_output=True, text=True).stdout
    take(SAVE + '.rust')
    for x in sorted(set(os.listdir(SAVE + '.soar')) | set(os.listdir(SAVE + '.rust'))):
        tot += 1
        a, b = os.path.join(SAVE + '.soar', x), os.path.join(SAVE + '.rust', x)
        # (smem --add clauses are compared as a set: Soar orders an export by addresses)
        if os.path.exists(a) and os.path.exists(b) and sorted(open(a).read().split('\n')) == sorted(open(b).read().split('\n')):
            ok += 1
        else:
            print(f"== {os.path.basename(sc)} file {x} DIFF (diff {a} {b})")
    S, R = sections(s), sections(r)
    for k, (cmd, sl) in enumerate(S):
        tot += 1
        rl = R[k][1] if k < len(R) else ['<missing>']
        if norm(sl) == norm(rl):
            ok += 1
        else:
            print(f"== {os.path.basename(sc)} #{k+1} `{cmd}` DIFF")
            if os.environ.get('UDIFF'):
                import difflib
                for L in list(difflib.unified_diff(norm(sl), norm(rl), 'soar', 'rust', lineterm='', n=2))[2:60]: print("   " + L)
            else:
                for L in norm(sl)[:12]: print("   soar| " + L)
                for L in norm(rl)[:12]: print("   rust| " + L)
print(f"TOTAL {ok} / {tot} commands match")
