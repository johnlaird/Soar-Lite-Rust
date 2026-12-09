#!/usr/bin/env python3
"""Generate phase 2 unit cases for unit-dump (tools/lean/UnitDump.lean and the Rust bin).

Usage: unitgen.py OUTDIR [SEED] [N]
Writes OUTDIR/rhs-gen.soar (random right-hand-side value trees), OUTDIR/prefs.txt (random
preference sets) and OUTDIR/wix.txt (random working-memory add/remove sequences).
"""
import random, sys, os

FNS = ["+", "*", "-", "/", "div", "mod", "abs", "sqrt", "sin", "cos", "atan2", "int", "float",
       "compute-range", "compute-heading", "round-off-heading", "round-off", "extrapolate-x-position",
       "extrapolate-y-position", "haversine", "compute-dice-probability", "concat", "crlf", "min",
       "max", "capitalize-symbol", "strlen", "trim", "string", "ifeq", "dc", "@", "size", "sum",
       "product", "set-count", "set-sum", "set-multiply", "set-min", "set-max", "set-range",
       "set-mean", "set-stdev", "select-point-closest-to-vector", "make-constant-symbol",
       "timestamp", "accept", "rand-int", "rand-float", "deep-copy", "link-stm-to-ltm",
       "from-st-xml", "count", "no-such-fn"]
VARS = ["<s>", "<a>", "<b>", "<c>", "<n>", "<z>", "<big>", "<p>", "<q>", "<w>", "<new>", "<unb>"]
INTS = ["0", "1", "-1", "2", "3", "7", "-13", "100", "360", "-360", "1000", "65536",
        "2147483647", "-2147483648", "4294967296", "9223372036854775807", "-9223372036854775808",
        "9223372036854775806", "18446744073709551616", "45", "90", "180", "270", "6"]
FLOATS = ["0.0", "-0.0", "1.5", "-2.25", "3.14159", "1e308", "-1e308", "1e-320", "0.1", "2.5",
          "100.0", "-0.5", "45.0", "359.9", "1.0e10", "9.5", "123456789.123", "1e20", "-7.75"]
STRS = ["abc", "foo", "x", "a3", "|hello world|", "|0x1A|", "| 12abc|", "|1e5|", "|inf|", "|nan|",
        "|-0x1p-3|", "|+42|", "|-0|", "|0x|", "|1.5e|", "|  -7|", "|0xFFFFFFFFFFFFFFFFF|",
        "|99999999999999999999|", "|3.0|", "|.5|", "|5.|", "items", "next", "v", "x", "y", "name",
        "|a\\|b|", "pts", "p", "w", "n", "id", "|Hello|", "|  pad  |", "constant", "foo"]


def const(r):
    k = r.random()
    if k < 0.4:
        return r.choice(INTS)
    if k < 0.7:
        return r.choice(FLOATS)
    return r.choice(STRS)


NUMFNS = ["+", "*", "-", "/", "div", "mod", "abs", "sqrt", "sin", "cos", "atan2", "int", "float",
          "compute-range", "compute-heading", "round-off-heading", "round-off", "extrapolate-x-position",
          "extrapolate-y-position", "haversine", "min", "max", "rand-int", "rand-float"]
NUMVARS = ["<a>", "<b>", "<n>", "<z>", "<big>"]


def nval(r, depth):
    """A tree of numeric functions over numbers (so that fewer calls fail on types)."""
    if depth <= 0 or r.random() < 0.4:
        k = r.random()
        return r.choice(INTS) if k < 0.45 else r.choice(FLOATS) if k < 0.85 else r.choice(NUMVARS)
    f = r.choice(NUMFNS)
    n = {"abs": 1, "sqrt": 1, "sin": 1, "cos": 1, "int": 1, "float": 1, "atan2": 2, "mod": 2, "div": 2,
         "compute-range": 4, "compute-heading": 4, "round-off-heading": 2, "round-off": 2,
         "extrapolate-x-position": 4, "extrapolate-y-position": 4, "haversine": 4,
         "rand-int": r.choice([0, 1]), "rand-float": r.choice([0, 1])}.get(f, r.choice([1, 2, 2, 3]))
    return "(" + f + (" " if n else "") + " ".join(nval(r, depth - 1) for _ in range(n)) + ")"


def rval(r, depth):
    if r.random() < 0.3:
        return nval(r, depth)
    k = r.random()
    if depth <= 0 or k < 0.35:
        return const(r) if r.random() < 0.6 else r.choice(VARS)
    f = r.choice(FNS)
    n = r.choice([0, 1, 1, 2, 2, 2, 3, 4])
    if f in ("compute-dice-probability",):
        n = 4
        args = [r.choice(["1", "2", "3", "4", "0", "-1", "1.5"]), r.choice(["6", "4", "2", "0", "3"]),
                r.choice(["0", "1", "2", "3", "5", "-1"]), r.choice(["eq", "ne", "lt", "gt", "le", "ge", "xx"])]
        return "(" + f + " " + " ".join(args) + ")"
    if f == "select-point-closest-to-vector":
        args = [r.choice(INTS[:8]), r.choice(INTS[:8]), r.choice(["0", "45", "90", "180", "270", "359"]),
                r.choice(["<p>", "<q>", "<s>", "<w>", "3"])]
        return "(" + f + " " + " ".join(args) + ")"
    if f.startswith("set-") or f in ("size", "sum", "product"):
        first = r.choice(["<s>", "<p>", "<q>", "<w>", "<a>", "<new>"])
        attrs = [r.choice(["items", "x", "pts", "p", "v", "next", "name", "id", "n", "w", "zz"]) for _ in range(r.choice([0, 1, 1, 2, 3, 4]))]
        return "(" + f + " " + " ".join([first] + attrs) + ")"
    args = [rval(r, depth - 1) for _ in range(n)]
    return "(" + f + (" " if args else "") + " ".join(args) + ")"


def gen_rhs(r, n):
    out = []
    for i in range(n):
        acts = []
        for _ in range(r.choice([1, 1, 2, 3])):
            acts.append(f"(<s> ^r {rval(r, 3)})")
        if r.random() < 0.15:
            acts.append(f"(write {rval(r, 2)} {rval(r, 2)})")
        out.append(f"sp {{u{i} (state <s> ^type state) --> " + " ".join(acts) + "}")
    return "\n".join(out) + "\n"


KINDS = ["acceptable"] * 4 + ["reject", "require", "prohibit", "best", "worst", "better", "worse",
                              "unary", "binary", "numeric"]


def psym(r):
    return r.choice(["#1", "#2", "#3", "#4", "#5", "sa", "i3"])


def gen_prefs(r, n):
    lines = []
    for _ in range(n):
        ops = ["#1", "#2", "#3", "#4", "#5", "sa", "i3"][: r.randint(1, 7)]
        gs = []
        for _ in range(r.randint(0, 14)):
            k = r.choice(KINDS)
            if k == "require" and r.random() < 0.7:
                k = "acceptable"
            o = r.choice(ops)
            other = r.choice(ops) if k in ("better", "worse", "binary") else "-"
            num = r.choice(["i1", "i-2", "f4607182418800017408", "-"]) if k == "numeric" else "-"
            gs.append(f"{k} {o} {other} {num}")
            if r.random() < 0.1 and gs:
                gs.append(r.choice(gs))  # an exact duplicate
        lines.append(" ; ".join(gs) if gs else "acceptable #1 - -")
    return "\n".join(lines) + "\n"


def gen_wix(r, n):
    lines = []
    for _ in range(n):
        live = []
        gs = []
        for _ in range(r.randint(1, 25)):
            if live and r.random() < 0.3:
                w = r.choice(live)
                if r.random() < 0.9:
                    live.remove(w)
                gs.append("- " + w)
            else:
                i = r.randint(1, 6)
                a = r.choice(["sa", "sb", "#" + str(r.randint(1, 6)), "i1"])
                v = r.choice(["sx", "i2", "#" + str(r.randint(1, 8)), "f4611686018427387904"])
                w = f"{i} {a} {v} {r.choice(['0', '0', '1'])} {r.choice(['0', '0', '1'])}"
                live.append(w)
                gs.append("+ " + w)
        lines.append(" ; ".join(gs))
    return "\n".join(lines) + "\n"


def main():
    out = sys.argv[1]
    seed = int(sys.argv[2]) if len(sys.argv) > 2 else 1
    n = int(sys.argv[3]) if len(sys.argv) > 3 else 2000
    r = random.Random(seed)
    os.makedirs(out, exist_ok=True)
    open(os.path.join(out, "rhs-gen.soar"), "w").write(gen_rhs(r, n))
    open(os.path.join(out, "prefs.txt"), "w").write(gen_prefs(r, n))
    open(os.path.join(out, "wix.txt"), "w").write(gen_wix(r, n))


if __name__ == "__main__":
    main()
