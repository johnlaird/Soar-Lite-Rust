"""Trace normalization shared by tools/runcmp.py and tools/py/pycmp.py: working-memory and
preference lines compared as sets within each run of them, timetags named by the element they
were given to, timing lines dropped (IDNORM, TTNORM: see runcmp)."""
import os, re
SETLINE = re.compile(r'^(=>WM: |<=WM: |[+-] \()')
TIMED = re.compile(r'^(\(.*s\) real$|      Time \(sec\) |Soar.* on .* at |-\s+Soar.* Summary\s+-$|Soar.* Command List:|Kernel:|Input fn:|Outpt fn:|Callbcks:|Totals:| Kernel CPU Time:| Total  CPU Time:)')
TT = re.compile(r'^(=>WM: |<=WM: )\(([^ ]+?): ')
def setrun(run):
    """A run of working-memory and preference lines as sets: the elements, and apart from
    them the timetags each kind of line carries (Soar numbers a batch of new elements in an
    order of its own lists too)."""
    body, tags = [], []
    if os.environ.get('IDNORM'):
        # identifiers blanked: smem retrieval order (and so the names of what is made from a
        # retrieval) follows Soar's pointer-ordered symbol maps, which John accepted as
        # unmatched (2026-12-09); the lines must still agree one for one
        run = [re.sub(r'\b[A-Z]\d+\b', '#', L) for L in run]
    for L in run:
        m = TT.match(L)
        if m:
            body.append(m.group(1) + '(' + L[m.end():])
            tags.append(m.group(1) + m.group(2))
        else:
            body.append(L)
    return sorted(body) + sorted(tags)
CONDTT = re.compile(r'^(?: \d+)+ -->$|^WME with time tag \d+$')
def ttmap(o):
    """Timetags named by the element they were given to (John, 2026-12-10): Soar numbers a
    batch of new elements in an order of its own, so a timetag is replaced by the element's
    text and how many times that text was added before; a later `<=WM:` line or reuse of the
    number then compares through that name."""
    idn = os.environ.get('IDNORM')
    body = lambda L: re.sub(r'\b[A-Z]\d+\b', '#', L) if idn else L
    names, seen, out, i = {}, {}, [], 0
    while i < len(o):
        j = i
        while j < len(o) and SETLINE.match(o[j]): j += 1
        if j == i:
            out.append(o[i]); i += 1; continue
        run = o[i:j]
        adds = sorted((L[m.end():], m.group(2)) for L in run for m in [TT.match(L)] if m and m.group(1) == '=>WM: ')
        for raw, tt in adds:
            b = body(raw)
            seen[b] = seen.get(b, 0) + 1
            names[tt] = b.replace(':', ';').replace(' ', '_') + '@' + str(seen[b])
        for L in run:
            m = TT.match(L)
            out.append(m.group(1) + '(' + names.get(m.group(2), m.group(2)) + ': ' + L[m.end():] if m else L)
        i = j
    return out
def norm(t):
    o = [re.sub(r'[\d.]+ msec/', 'X msec/', L) for L in t.splitlines() if not TIMED.match(L)]
    if os.environ.get('TTNORM'):
        # a firing's matched timetags blanked (trace -t/-f): Soar numbers a batch of new
        # elements in an order of its own, and prints freed elements' timetags when a rule
        # retracts on the top state
        o = [re.sub(r'\d+', '#', L) if CONDTT.match(L) else L for L in o]
    while o and not o[-1].strip(): o.pop()
    o = ttmap(o)
    out, run = [], []
    for L in o:
        if SETLINE.match(L):
            run.append(L)
        else:
            out.extend(setrun(run)); run = []
            out.append(L)
    out.extend(setrun(run))
    if os.environ.get('FIRESET'):
        out = fireset(out)
    return out

FIREHDR = re.compile(r'^(\t?--- |\s+\d+: |### )')
def fireset(o):
    """(FIRESET=1, diagnosis only) the firings and retractions of each elaboration as a set:
    each `Firing`/`Retracting` line with the lines it printed after it, sorted within the run of
    them between trace headers."""
    out, items, cur = [], [], None
    def flush():
        nonlocal items, cur
        if cur is not None: items.append(cur)
        out.extend(L for it in sorted(items) for L in it)
        items, cur = [], None
    for L in o:
        if FIREHDR.match(L):
            flush(); out.append(L)
        elif L.startswith('Firing ') or L.startswith('Retracting '):
            if cur is not None: items.append(cur)
            cur = [L]
        elif cur is not None:
            if L.strip(): cur.append(L)
        else:
            out.append(L)
    flush()
    return out
