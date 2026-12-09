#!/usr/bin/env python3
"""Phase 2 check: compare soar-lite-rust's unit-dump with the Lean reference unit-dump.

Usage:
  unitcmp.py gen [SEEDS] [N]   generated cases (tools/unitgen.py), seeds 1..SEEDS (default 5)
  unitcmp.py tests             every right-hand-side value of every production of the
                               in-scope test programs (tools/inscope.tsv)
Environment: CMCSOAR (default reference/cmc/cmcsoar), SOAR_RUST_UNIT (default
target/release/unit-dump). Prints a summary and the first differences; exit 1 on a mismatch.

Every value is compared exactly (a NaN included: Lean's `Float.toBits` gives one NaN, and
`RState.canon` another, as Soar 9.6.6 prints it).
"""
import os, re, subprocess, sys, tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
CM = os.environ.get("CMCSOAR", os.path.join(ROOT, "reference/cmc/cmcsoar"))
LEAN = os.path.join(CM, ".lake/build/bin/unit-dump")
RUST = os.environ.get("SOAR_RUST_UNIT", os.path.join(ROOT, "target/release/unit-dump"))

def run(exe, mode, f):
    p = subprocess.run([exe, mode, f], capture_output=True, text=True, errors="replace")
    return p.stdout.splitlines(), p.returncode


def compare(mode, f, label, show):
    a, ra = run(LEAN, mode, f)
    b, rb = run(RUST, mode, f)
    if a == b and ra == rb:
        return True, len(a)
    if show:
        print(f"DIFF {label} ({mode}): lean {len(a)} lines rc {ra}, rust {len(b)} lines rc {rb}")
        n = 0
        for i in range(max(len(a), len(b))):
            x = a[i] if i < len(a) else "<eof>"
            y = b[i] if i < len(b) else "<eof>"
            if x != y:
                print(f"  lean: {x[:300]}\n  rust: {y[:300]}")
                n += 1
                if n >= 3:
                    break
    return False, len(a)


def sp_blocks(text):
    """The `sp {…}` blocks of a source file (brace depth, `|…|` constants, `#` comments)."""
    out, i, n = [], 0, len(text)
    while True:
        m = re.compile(r"(^|\n)[ \t]*sp[ \t]*\{").search(text, i)
        if not m:
            return out
        j = m.end()
        d, bar, k = 1, False, j
        while k < n and d > 0:
            c = text[k]
            if bar:
                if c == "|" and text[k - 1] != "\\":
                    bar = False
            elif c == "|":
                bar = True
            elif c == "#" and text[k - 1] in " \t\n":
                e = text.find("\n", k)
                k = n if e < 0 else e
                continue
            elif c == "{":
                d += 1
            elif c == "}":
                d -= 1
            k += 1
        out.append(text[m.start():k].lstrip("\n"))
        i = k


def main():
    what = sys.argv[1] if len(sys.argv) > 1 else "gen"
    bad = 0
    total = 0
    if what == "gen":
        seeds = int(sys.argv[2]) if len(sys.argv) > 2 else 5
        n = sys.argv[3] if len(sys.argv) > 3 else "3000"
        with tempfile.TemporaryDirectory() as d:
            for s in range(1, seeds + 1):
                sd = os.path.join(d, str(s))
                subprocess.run([sys.executable, os.path.join(HERE, "unitgen.py"), sd, str(s), n], check=True)
                for mode, f in (("rhs", "rhs-gen.soar"), ("prefs", "prefs.txt"), ("wix", "wix.txt")):
                    ok, lines = compare(mode, os.path.join(sd, f), f"seed {s}", bad < 10)
                    total += lines
                    bad += not ok
                    print(f"seed {s} {mode}: {lines} lines {'same' if ok else 'DIFFERENT'}")
    elif what == "tests":
        progs = []
        for l in open(os.path.join(HERE, "inscope.tsv")):
            if l.startswith("#"):
                continue
            t = l.rstrip("\n").split("\t")
            if len(t) >= 3 and t[2] == "in":
                progs.append((t[0], t[1]))
        nprod = nerr = 0
        with tempfile.TemporaryDirectory() as d:
            for st, pg in progs:
                src = os.path.join(CM, "tests", st, pg + ".soar")
                if not os.path.exists(src):
                    continue
                raw = open(src, "rb").read()
                try:
                    text = raw.decode("utf-8")
                except UnicodeDecodeError:
                    text = raw.decode("latin-1")
                bl = sp_blocks(text)
                if not bl:
                    continue
                f = os.path.join(d, "x.soar")
                open(f, "w").write("\n".join(bl) + "\n")
                ok, lines = compare("rhs", f, f"{st}/{pg}", bad < 10)
                a, _ = run(LEAN, "rhs", f)
                if a and a[0].startswith("parse-error"):
                    nerr += 1
                nprod += len(bl)
                total += lines
                bad += not ok
        print(f"tests: {len(progs)} in-scope programs, {nprod} productions, {total} lines, "
              f"{nerr} files the parser rejects (compared as such), {bad} different")
    print("PASS" if bad == 0 else f"FAIL: {bad} different")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
