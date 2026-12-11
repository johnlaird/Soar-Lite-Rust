#!/usr/bin/env python3
"""Summarize tools/bench/families.py output (JSON lines) as Markdown.

Usage: python3 tools/bench/famsum.py OUT.jsonl [> report.md]

Per (variant, version): whether Soar 9.6.6 and Soar-Lite agree on every seed (decisions, firings,
WM changes, result), the kernel time both report (stats 'Kernel CPU Time', summed over the seeds),
the whole process's CPU time, the time and peak memory of loading the program alone, and the run's
peak resident set size. Ratios are Rust / Soar; the summary gives their geometric means."""
import json, math, sys
from collections import defaultdict

rows = [json.loads(l) for l in open(sys.argv[1]) if l.strip()]
base = {r['engine']: r for r in rows if r.get('kind') == 'baseline'}
R = defaultdict(dict)
for r in rows:
    if r.get('kind') in ('original', 'world-lean'):
        R[(r['family'], r['variant'], r['kind'])][r['engine']] = r

def seeds_key(r):
    out = []
    for s in r.get('seeds', []):
        for e in s.get('episodes', []):
            out.append((s['seed'], e.get('decisions'), e.get('firings'), e.get('wme_changes'), e.get('result')))
    return out

def ksum(r):
    v = [e.get('kernel_cpu_s') for s in r.get('seeds', []) for e in s.get('episodes', [])]
    v = [x for x in v if x is not None]
    return sum(v) if v else None

def dsum(r):
    return sum(e.get('decisions') or 0 for s in r.get('seeds', []) for e in s.get('episodes', []))

def fsum(r):
    return sum(e.get('firings') or 0 for s in r.get('seeds', []) for e in s.get('episodes', []))

def results(r):
    return ','.join(sorted({str(e.get('result')) for s in r.get('seeds', []) for e in s.get('episodes', [])}))

def ratio(a, b):
    if a is None or b is None or b <= 0 or a <= 0:
        return None
    return a / b

def f(x, d=2):
    return '-' if x is None else ('%.*f' % (d, x))

def gm(v):
    v = [x for x in v if x]
    return math.exp(sum(math.log(x) for x in v) / len(v)) if v else None

def mb(kb):
    return None if kb is None else kb / 1024

print('# Soar 9.6.6 vs Soar-Lite (Rust) on the Soar-Lean task families\n')
print('Each run: the families harness (run2.py), seeds 1-3, one episode, chunk never, the caps.json cap. '
      'Kernel = the `stats` Kernel CPU Time summed over the seeds. Process = the whole Python process '
      '(harness, three agents, loading). Memory = peak resident set size of the process. '
      'Baseline processes (Python + kernel + empty agent): Soar %.1f MB, Rust %.1f MB.\n' %
      (mb(base.get('soar', {}).get('maxrss_kb', 0)), mb(base.get('rust', {}).get('maxrss_kb', 0))))

summ = defaultdict(lambda: defaultdict(list))
lines = defaultdict(list)
for (fam, var, kind), e in sorted(R.items()):
    s, r = e.get('soar'), e.get('rust')
    if not s or not r:
        continue
    if s.get('skipped') or r.get('skipped'):
        lines[kind].append('| %s | skipped (%s) |' % (var, s.get('skipped') or r.get('skipped')) + ' |' * 10)
        continue
    if s.get('error') or r.get('error'):
        lines[kind].append('| %s | %s |' % (var, s.get('error') or r.get('error')) + ' |' * 10)
        continue
    same = seeds_key(s) == seeds_key(r) and seeds_key(s) != []
    status = 'same' if same else 'DIFF'
    if s.get('timed_out') or r.get('timed_out'):
        status = 'timeout(%s)' % ('soar' if s.get('timed_out') else 'rust')
    if s.get('rc') or r.get('rc'):
        status += ' rc=%s/%s' % (s.get('rc'), r.get('rc'))
    ks, kr = ksum(s), ksum(r)
    rk, rp = ratio(kr, ks), ratio(r['cpu_s'], s['cpu_s'])
    rl, rm = ratio(r.get('load_cpu_s'), s.get('load_cpu_s')), ratio(r['maxrss_kb'], s['maxrss_kb'])
    for k, v in (('kernel', rk), ('process', rp), ('load', rl), ('mem', rm)):
        summ[kind][k].append(v)
        summ['all'][k].append(v)
    summ[kind]['same'].append(same)
    summ['all']['same'].append(same)
    dec = '%d' % dsum(s) if dsum(s) == dsum(r) else '%d/%d' % (dsum(s), dsum(r))
    fir = '%d' % fsum(s) if fsum(s) == fsum(r) else '%d/%d' % (fsum(s), fsum(r))
    lines[kind].append('| %s | %s | %s | %s | %s | %s / %s (%s) | %s / %s (%s) | %s / %s | %s / %s (%s) |' % (
        var, status, results(s) if results(s) == results(r) else results(s) + ' / ' + results(r), dec, fir,
        f(ks, 3), f(kr, 3), f(rk), f(s['cpu_s']), f(r['cpu_s']), f(rp),
        f(s.get('load_cpu_s'), 3), f(r.get('load_cpu_s'), 3),
        f(mb(s['maxrss_kb']), 1), f(mb(r['maxrss_kb']), 1), f(rm)))

print('## Summary (geometric means of Rust/Soar ratios)\n')
print('| Versions | Runs | Same behaviour | Kernel time | Process CPU | Load CPU | Peak memory |')
print('|---|---|---|---|---|---|---|')
for kind in ('original', 'world-lean', 'all'):
    x = summ[kind]
    if not x['same']:
        continue
    print('| %s | %d | %d | %s | %s | %s | %s |' % (kind, len(x['same']), sum(x['same']), f(gm(x['kernel'])), f(gm(x['process'])),
                                                  f(gm(x['load'])), f(gm(x['mem']))))
print()
hdr = ('| Variant | Behaviour | Result | Decisions | Firings | Kernel s Soar / Rust (x) | Process CPU s Soar / Rust (x) '
       '| Load s Soar / Rust | Peak MB Soar / Rust (x) |\n|---|---|---|---|---|---|---|---|---|')
for kind in ('original', 'world-lean'):
    print('## %s versions\n' % kind)
    print(hdr)
    for l in lines[kind]:
        print(l)
    print()
