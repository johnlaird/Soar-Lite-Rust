#!/usr/bin/env python3
"""Random rules against random working memories: the phase 3 comparison (tools/matchcmp.py)
on generated programs. Usage: python3 -I tools/matchfuzz.py N [SEED] [-j J]
Each program has random rules over a small vocabulary (relational tests, disjunctions,
negations, conjunctive negations nested up to three deep, `@` tests, acceptable-preference
tests, `state` and goal tests, multi-attributes) and a random working memory."""
import os, random, sys, tempfile
from concurrent.futures import ThreadPoolExecutor
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import matchcmp as M

ATTRS = ["a", "b", "c", "d", "next", "name"]
VALS = ["x", "y", "z", "1", "2", "3", "2.5", "|p q|"]


def val(r, vs):
    k = r.random()
    if k < 0.35 and vs:
        return r.choice(vs)
    if k < 0.45:
        return "<" + r.choice(["n1", "n2", "n3"]) + ">"
    if k < 0.55:
        return "<< " + " ".join(r.sample(VALS[:6], 2)) + " >>"
    if k < 0.65:
        op = r.choice(["<", ">", "<=", ">=", "<>", "<=>"])
        tgt = r.choice(VALS[3:6] + (vs if vs else []))
        return "{ " + (r.choice(vs) + " " if vs and r.random() < 0.5 else "") + op + " " + tgt + " }"
    return r.choice(VALS)


def cond(r, ids, vs, depth, allow_new=True):
    i = r.choice(ids)
    a = r.choice(ATTRS) if r.random() < 0.85 else "<at>"
    v = val(r, vs)
    if allow_new and r.random() < 0.5:
        nv = "<v%d>" % r.randint(1, 9)
        v = nv
    acc = " +" if r.random() < 0.08 else ""
    lti = ""
    if r.random() < 0.05:
        lti = r.choice(["@+ ", "@- "])
        v = "{ " + lti + v + " }" if not v.startswith("{") else v
    return f"({i} ^{a} {v}{acc})"


def neg(r, ids, vs, depth):
    k = r.random()
    if k < 0.5 or depth >= 3:
        return "-" + cond(r, ids, vs, depth, allow_new=r.random() < 0.3)
    inner = [cond(r, ids, vs, depth) for _ in range(r.randint(1, 3))]
    if r.random() < 0.5:
        inner.append(neg(r, ids, vs, depth + 1))
    return "-{" + " ".join(inner) + "}"


def rule(r, k):
    ids = ["<s>"]
    vs = []
    conds = ["(state <s> ^superstate nil)" if r.random() < 0.5 else "(state <s> ^type state)"]
    for _ in range(r.randint(1, 5)):
        c = cond(r, ids, vs, 0)
        conds.append(c)
        for tok in c.replace("(", " ").replace(")", " ").split():
            if tok.startswith("<v") and tok.endswith(">"):
                if tok not in ids:
                    ids.append(tok)
                if tok not in vs:
                    vs.append(tok)
    for _ in range(r.randint(0, 2)):
        conds.insert(r.randint(1, len(conds)), neg(r, ids, vs, 1))
    return f"sp {{r{k}\n   " + "\n   ".join(conds) + f"\n-->\n   (<s> ^out {k})\n}}\n"


def program(r):
    out = []
    if r.random() < 0.3:
        out.append("multi-attributes a %d" % r.randint(2, 20))
    for k in range(r.randint(2, 8)):
        out.append(rule(r, k))
    return "\n".join(out)


def wm(r):
    ids = list(range(1, r.randint(3, 9)))
    lines = ["1 superstate nil", "1 type state"]
    for _ in range(r.randint(5, 30)):
        i = r.choice(ids)
        a = r.choice(ATTRS)
        k = r.random()
        v = "#ID%d" % r.choice(ids) if k < 0.4 else r.choice(VALS)
        lines.append(f"{i} {a} {v}" + (" +" if r.random() < 0.08 else ""))
    return "\n".join(lines) + "\n"


def main():
    n = int(sys.argv[1]) if len(sys.argv) > 1 else 200
    seed = int(sys.argv[2]) if len(sys.argv) > 2 and not sys.argv[2].startswith("-") else 1
    j = int(sys.argv[sys.argv.index("-j") + 1]) if "-j" in sys.argv else 4
    d = os.environ.get("KEEP") or tempfile.mkdtemp()
    os.makedirs(d, exist_ok=True)
    r = random.Random(seed)
    jobs = []
    for k in range(n):
        p = os.path.join(d, f"g{k}.soar")
        open(p, "w").write(program(r))
        open(os.path.join(d, f"g{k}.exe.wm"), "w").write(wm(r))
        jobs.append(k)

    def one(k):
        prog = os.path.join(d, f"g{k}.soar")
        case = os.path.join(d, f"g{k}.case")
        open(case, "w").write(M.make_case(prog, os.path.join(d, f"g{k}.exe.wm"), random.Random(k + 1000 * seed), 4, 10))
        if M.KERNEL:
            a, ra = M.run(M.RUST, prog, case)
            a = a and [M.re.sub(r" tnext \d+$", "", x) for x in a]
            b, rb = M.run(M.RUST, prog, case, "kmatch")
        else:
            a, ra = M.run(M.LEAN, prog, case)
            b, rb = M.run(M.RUST, prog, case)
        if a is None or b is None:
            return (k, "timeout", 0, None)
        if a and a[0].startswith("parse-error"):
            return (k, "parse-error", 0, a[0])
        if a == b:
            return (k, "same", sum(1 for x in a if x.startswith("m ")), sum(1 for x in a if " join " in x and x.startswith("order")))
        for i in range(max(len(a), len(b))):
            x = a[i] if i < len(a) else "<eof>"
            y = b[i] if i < len(b) else "<eof>"
            if x != y:
                return (k, "DIFF", 0, (x[:400], y[:400]))
        return (k, "DIFF", 0, (ra, rb))

    res = list(ThreadPoolExecutor(j).map(one, jobs))
    bad = [x for x in res if x[1] == "DIFF" or x[1] == "timeout"]
    for x in bad[:5]:
        print(x)
    pe = [x for x in res if x[1] == "parse-error"]
    if pe:
        print("parse errors:", len(pe), pe[0][3][:200])
    print(f"rules loaded: {sum(x[3] or 0 for x in res if x[1] == 'same')}")
    print(f"{sum(1 for x in res if x[1] == 'same')}/{n} identical ({len(pe)} rejected by the parser), "
          f"{sum(x[2] for x in res)} matches; dir {d}")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
