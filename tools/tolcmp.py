"""Compare two engines' output files (soar-lean's format) with a numeric tolerance.

Symbols and decision order must match exactly; a number matches a number when
|a-b| <= tol * max(|a|, |b|) (relative tolerance; exact zero must be zero). Identifiers
(#IDn, @n, Sn) are compared up to consistent renaming, as cmcsoar's diff.py does.
Returns a one-line verdict: MATCH, DIFF <first difference>, or NEAR-TIE <...> when the
decision traces differ and some number differed within tolerance (a possible flip between
near-equal values, for review).
"""
import os, re

NUM = re.compile(r'^[-+]?(\d+\.\d*|\.\d+|\d+)([eE][-+]?\d+)?$')

def _tok(line):
    return re.findall(r'\|[^|]*\||\S+', line)

def numeq(a, b, tol):
    """(equal within tol, differed at all)"""
    if a == b: return True, False
    isf = lambda t: bool(NUM.match(t)) and bool(re.search(r'[.eE]', t))
    # floats only: an integer and a float are different symbols in Soar (3 vs 3.0)
    if isf(a) and isf(b):
        x, y = float(a), float(b)
        if x == y: return True, False
        return abs(x - y) <= tol * max(abs(x), abs(y)), True
    return False, False

def _norm_ids(tokens):
    return ['#ID' if re.match(r'^#ID\d+', t) else t for t in tokens]

def compare_lines(la, lb, tol, ids=True):
    """Compare two multisets of lines token by token. Returns (ok, near, first_difference)."""
    if ids:
        la = [' '.join(_norm_ids(_tok(l))) for l in la]
        lb = [' '.join(_norm_ids(_tok(l))) for l in lb]
    la, lb = sorted(la), sorted(lb)
    if len(la) != len(lb): return False, False, f'{len(la)} vs {len(lb)} lines'
    near = False
    for x, y in zip(la, lb):
        tx, ty = _tok(x), _tok(y)
        if len(tx) != len(ty): return False, near, f'{x!r} vs {y!r}'
        for a, b in zip(tx, ty):
            eq, differed = numeq(a, b, tol)
            near |= differed and eq
            if not eq: return False, near, f'{x!r} vs {y!r}'
    return True, near, ''

def compare_runs(name, ea, eb, tol):
    near = False
    def rd(p): return open(p).read().splitlines() if os.path.exists(p) else None
    ta, tb = rd(name + ea + 'trace'), rd(name + eb + 'trace')
    trace_ok = ta == tb
    notes = []
    for ext in ('wm', 'smem', 'rl', 'ep', 'chunks'):
        a, b = rd(name + ea + ext), rd(name + eb + ext)
        if a is None and b is None: continue
        if a is None or b is None: notes.append(f'{ext}: missing'); continue
        ok, n, d = compare_lines([l for l in a if l.strip()], [l for l in b if l.strip()], tol)
        near |= n
        if not ok: notes.append(f'{ext}: {d}')
    if not trace_ok:
        first = next((i for i, (x, y) in enumerate(zip(ta or [], tb or [])) if x != y), min(len(ta or []), len(tb or [])))
        d = f'trace at line {first + 1}: {(ta or [None]*(first+1))[first:first+1]} vs {(tb or [None]*(first+1))[first:first+1]}'
        return ('NEAR-TIE ' if near else 'DIFF ') + d + ('; ' + '; '.join(notes) if notes else '')
    if notes: return 'DIFF ' + '; '.join(notes)
    return 'MATCH' + (' (numbers within tolerance, not identical)' if near else '')
