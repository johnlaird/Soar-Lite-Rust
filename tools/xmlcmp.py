#!/usr/bin/env python3
"""Phase 6c check for the XML trace (what the Java debugger draws its trace window from): for
each in-scope program as in runcmp.py, run the session
    decide indifferent-selection --first / srand 0 / source NAME.soar / PRE... / run N / CMDS...
in Soar 9.6.6 (embedded SML, smlEVENT_XML_TRACE_OUTPUT) and in soar-lite (--xml FILE), and
compare the XML trace messages each command sent. PRE defaults to 'trace 5'.
Usage: tools/xmlcmp.py [SET-REGEX] [MAX-PER-SET]   (DUMP=DIR keeps both sides' messages)"""
import os, re, subprocess, sys, tempfile
HERE = os.path.dirname(os.path.abspath(__file__))
CM = os.environ['CMCSOAR']
sys.path.insert(0, os.path.join(CM, 'tools')); import soarsel
import soar_sml as sml
RUST = os.environ.get('SOAR_RUST', os.path.join(HERE, '..', 'target', 'release', 'soar-lite'))
pat = re.compile(sys.argv[1] if len(sys.argv) > 1 else '.')
per = int(sys.argv[2]) if len(sys.argv) > 2 else 10**9
EXTRA = [c for c in os.environ.get('CMDS', '').split(';') if c.strip()]
PRE = [c for c in os.environ.get('PRE', 'trace 5').split(';') if c.strip()]
DUMP = os.environ.get('DUMP')
progs, seen = [], {}
for L in open(os.path.join(HERE, 'inscope.tsv')):
    if L.startswith('#'): continue
    f = L.rstrip('\n').split('\t')
    if f[2] != 'in' or not pat.search(f[0]): continue
    base = os.path.join(CM, 'tests', f[0], f[1])
    if not os.path.exists(base + '.n') or os.path.exists(base + '.pre.soar'): continue
    if any(os.path.exists(base + x) for x in ('.input', '.env.py')): continue
    if seen.get(f[0], 0) >= per: continue
    seen[f[0]] = seen.get(f[0], 0) + 1
    if base + '.soar' not in progs: progs.append(base + '.soar')
k = sml.Kernel.CreateKernelInCurrentThread(True, 0)
buf = []
def cb(mid, ud, agent, xml):
    buf.append(xml.GenerateXMLString(True))
def esc(s): return s.replace('\\', '\\\\').replace('\n', '\\n')
import xml.etree.ElementTree as ET
SETTAG = ('adding_wme', 'removing_wme', 'preference')
def norm(msgs):
    """Each message as its top-level elements; adding_wme, removing_wme and preference elements
    compared as sets within each run of them, and their timetags apart from them (as runcmp
    compares the text trace's working-memory and preference lines, John 2026-12-09)."""
    out = []
    if os.environ.get('IDNORM'):
        # identifiers blanked (smem retrieval order, John 2026-12-09), as runcmp's IDNORM
        msgs = [re.sub(r'="[A-Z]\d+"', '="#"', m) for m in msgs]
    # timetags named by the element they were given to (runcmp's ttmap, John 2026-12-10)
    names, seen = {}, {}
    def rename(e):
        for w in e.iter('wme'):
            if 'tag' in w.attrib and w.attrib['tag'] in names: w.attrib['tag'] = names[w.attrib['tag']]
    for m in msgs:
        try:
            kids = list(ET.fromstring(m.replace('\\n', '&#10;')))
        except ET.ParseError:
            out.append(m); continue
        for k in kids:
            if k.tag == 'adding_wme':
                for w in k.iter('wme'):
                    t = w.attrib.get('tag')
                    a = dict(w.attrib); a.pop('tag', None)
                    b = repr(sorted(a.items()))
                    seen[b] = seen.get(b, 0) + 1
                    names[t] = '%s#%d' % (b, seen[b])
            else:
                rename(k)
        i = 0
        while i < len(kids):
            j = i
            while j < len(kids) and kids[j].tag in SETTAG: j += 1
            if j == i:
                out.append(ET.tostring(kids[i], encoding='unicode')); i += 1; continue
            body, tags = [], []
            for k in kids[i:j]:
                rename(k)
                for w in k.iter('wme'):
                    if 'tag' in w.attrib: tags.append(k.tag + w.attrib.pop('tag'))
                body.append(ET.tostring(k, encoding='unicode'))
            out.extend(sorted(body) + sorted(tags))
            i = j
        out.append('--- end of message')
    return out
ok = bad = 0
tmp = tempfile.mkdtemp()
for n, f in enumerate(progs):
    d = os.path.dirname(f)
    N = open(f[:-5] + '.n').read().strip()
    cmds = ['decide indifferent-selection --first', 'srand 0', 'source ' + f] + PRE + ['run ' + N] + EXTRA
    a = k.CreateAgent("r%d" % n)
    a.RegisterForXMLEvent(sml.smlEVENT_XML_TRACE_OUTPUT, cb, None)
    a.ExecuteCommandLine("cd " + d)
    buf.clear()
    soar = []
    for c in cmds:
        a.ExecuteCommandLine(c)
        soar.append([esc(x) for x in buf]); buf.clear()
    k.DestroyAgent(a)
    sc = os.path.join(tmp, 's.txt'); xf = os.path.join(tmp, 'x.txt')
    open(sc, 'w').write("\n".join(cmds) + "\n")
    if os.path.exists(xf): os.remove(xf)
    try:
        subprocess.run([RUST, '--commands', sc, '--xml', xf], capture_output=True, text=True, cwd=d, timeout=300)
        rust = [s.split('\n')[1:-1] for s in re.split(r'(?m)^### ', open(xf).read())[1:]]
    except (subprocess.TimeoutExpired, FileNotFoundError):
        rust = []
    if DUMP:
        os.makedirs(DUMP, exist_ok=True)
        nm = os.path.relpath(f, CM).replace('/', '_')
        for side, v in (('soar', soar), ('rust', rust)):
            open(os.path.join(DUMP, nm + '.' + side), 'w').write(''.join('### %s\n%s' % (c, ''.join(x + '\n' for x in m)) for c, m in zip(cmds, v)))
    diffs = [i for i in range(len(soar)) if i >= len(rust) or norm(soar[i]) != norm(rust[i])]
    if not diffs: ok += 1; continue
    bad += 1
    i = diffs[0]
    sl, rl = norm(soar[i]), norm(rust[i]) if i < len(rust) else ['<missing>']
    j = next((j for j in range(max(len(sl), len(rl))) if (sl[j] if j < len(sl) else None) != (rl[j] if j < len(rl) else None)), 0)
    s1 = sl[j] if j < len(sl) else '<none>'; r1 = rl[j] if j < len(rl) else '<none>'
    c = next((c for c in range(min(len(s1), len(r1))) if s1[c] != r1[c]), min(len(s1), len(r1)))
    print(f"== {os.path.relpath(f, CM)} `{cmds[i]}` element {j+1}/{len(sl)}", flush=True)
    print("   soar| ..." + s1[max(0, c-200):c+200])
    print("   rust| ..." + r1[max(0, c-200):c+200])
k.Shutdown()
print(f"TOTAL {ok} / {ok+bad} programs match")
