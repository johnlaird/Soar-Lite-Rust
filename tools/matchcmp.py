#!/usr/bin/env python3
"""Phase 3 check: compare soar-lite-rust's matcher, condition orders and Rete order with the
Lean reference (`unit-dump match PROG CASE`, tools/lean/UnitDump.lean).

Usage: python3 -I tools/matchcmp.py [SETS…] [-j N] [--rounds R] [--seed S] [--extra K]
SETS are test-set names (default: every in-scope program of tools/inscope.tsv that has a
working-memory file). For each program a case file is made from its final working memory
(PROG.exe.wm) plus K random elements over the program's attributes and values (--extra,
default 12), with every state a goal, some identifiers linked to long-term identifiers and
letters for all identifiers; then the Rete is driven through R rounds (--rounds, default 3) of
removals and re-additions, rules added part way, with the matches (`matchConds` and
`matchCondsIx`) and the Rete's records dumped after each step. Both outputs must agree exactly.
KERNEL=1 compares the new kernel's Rete (unit-dump kmatch) with the Rete model (match)
instead of Lean with Rust.
Environment: CMCSOAR (default reference/cmc/cmcsoar), SOAR_RUST_UNIT.
"""
import os, re, random, struct, subprocess, sys, tempfile
from concurrent.futures import ThreadPoolExecutor

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
CM = os.environ.get("CMCSOAR", os.path.join(ROOT, "reference/cmc/cmcsoar"))
LEAN = os.path.join(CM, ".lake/build/bin/unit-dump")
RUST = os.environ.get("SOAR_RUST_UNIT", os.path.join(ROOT, "target/release/unit-dump"))
TIMEOUT = 120


def tokens(line):
    out, i, n = [], 0, len(line)
    while i < n:
        if line[i] in " \t":
            i += 1
            continue
        if line[i] == "|":
            j = i + 1
            while j < n and not (line[j] == "|" and line[j - 1] != "\\"):
                j += 1
            out.append(line[i:j + 1])
            i = j + 1
        else:
            j = i
            while j < n and line[j] not in " \t":
                j += 1
            out.append(line[i:j])
            i = j
    return out


def enc_str(s):
    return "s" + s.replace("%", "%25").replace(" ", "%20").replace("\t", "%09").replace("\n", "%0A")


def enc(tok):
    m = re.fullmatch(r"#?ID(\d+)|@(\d+)", tok)
    if tok.startswith("#ID") and tok[3:].isdigit():
        return "#" + tok[3:]
    if re.fullmatch(r"[+-]?\d+", tok):
        return "i" + str(int(tok))
    if re.fullmatch(r"[+-]?(\d+\.\d*|\.\d+)([eE][+-]?\d+)?", tok):
        return "f" + str(struct.unpack("<Q", struct.pack("<d", float(tok)))[0])
    if tok.startswith("|") and tok.endswith("|") and len(tok) >= 2:
        return enc_str(tok[1:-1].replace("\\|", "|"))
    return enc_str(tok)


def letter(attr_tok):
    if attr_tok.startswith("s") and len(attr_tok) > 1 and attr_tok[1].isalpha():
        c = attr_tok[1].upper()
        return ord(c) if c != "S" else ord("I")
    return ord("F") if attr_tok.startswith("f") else ord("I")


def make_case(prog, wmfile, r, rounds, extra):
    wmes = []
    seen = {}
    for line in open(wmfile, encoding="utf-8", errors="replace"):
        t = tokens(line.rstrip("\n"))
        if len(t) not in (3, 4) or not t[0].isdigit():
            continue
        if len(t) == 4 and t[3] != "+":
            continue
        a, v = enc(t[1]), enc(t[2])
        acc = "1" if len(t) == 4 else "0"
        key = (t[0], a, v, acc)
        dup = seen.get(key, 0)
        seen[key] = dup + 1
        wmes.append((int(t[0]), a, v, acc, dup))
    ids = sorted({w[0] for w in wmes} | {int(w[2][1:]) for w in wmes if w[2].startswith("#")})
    if not ids:
        ids = [1]
    text = open(prog, encoding="utf-8", errors="replace").read()
    attrs = sorted(set(re.findall(r"\^([A-Za-z][\w-]*)", text))) or ["a"]
    vals = sorted({w[2] for w in wmes if not w[2].startswith("#")}) or ["sx"]
    consts = sorted(set(re.findall(r"\^[\w-]+\s+([A-Za-z][\w-]*|-?\d+)\b", text)))
    for _ in range(extra):
        i = r.choice(ids)
        a = enc_str(r.choice(attrs))
        k = r.random()
        if k < 0.4:
            v = "#" + str(r.choice(ids))
        elif k < 0.7 and consts:
            v = enc(r.choice(consts))
        else:
            v = r.choice(vals)
        wmes.append((i, a, v, r.choice(["0", "0", "0", "1"]), 0))
    lines = []
    for k, (i, a, v, acc, dup) in enumerate(wmes, 1):
        lines.append(f"w {k} {i} {a} {v} {acc} {dup}")
    goals = sorted({w[0] for w in wmes if w[1] == "ssuperstate"})
    for g in goals:
        lines.append(f"goal {g}")
    for i in ids:
        if r.random() < 0.25:
            lines.append(f"lti {i} {r.randint(1, 4)}")
    let = {}
    for g in goals:
        let[g] = ord("S")
    for (i, a, v, acc, dup) in wmes:
        if v.startswith("#") and int(v[1:]) not in let:
            let[int(v[1:])] = letter(a)
    for i in ids:
        lines.append(f"letter {i} {let.get(i, ord('I'))}")
    tts = list(range(1, len(wmes) + 1))
    lines.append("rinit")
    half = r.randint(0, len(tts))
    live = []
    for t in tts[:half]:
        lines.append(f"r+ {t}")
        live.append(t)
    lines.append("rp")
    lines += ["rd", "m"]
    for t in tts[half:]:
        lines.append(f"r+ {t}")
        live.append(t)
    lines += ["rd", "m"]
    for _ in range(rounds):
        gone = [t for t in live if r.random() < 0.3]
        for t in gone:
            lines.append(f"r- {t}")
            live.remove(t)
        lines += ["rd", "m"]
        back = [t for t in gone if r.random() < 0.6]
        r.shuffle(back)
        for t in back:
            lines.append(f"r+ {t}")
            live.append(t)
        lines += ["rd"]
    lines.append("m")
    return "\n".join(lines) + "\n"


KERNEL = os.environ.get("KERNEL")


def run(exe, prog, case, mode="match"):
    try:
        p = subprocess.run([exe, mode, prog, case], capture_output=True, text=True, errors="replace", timeout=TIMEOUT)
        return p.stdout.splitlines(), p.returncode
    except subprocess.TimeoutExpired:
        return None, "timeout"


def one(job):
    st, pg, seed, rounds, extra, d = job
    prog = os.path.join(CM, "tests", st, pg + ".soar")
    wm = os.path.join(CM, "tests", st, pg + ".exe.wm")
    r = random.Random(f"{seed}/{st}/{pg}")
    case = os.path.join(d, f"{st.replace('/', '_')}_{pg}.case")
    open(case, "w").write(make_case(prog, wm, r, rounds, extra))
    if KERNEL:
        a, ra = run(RUST, prog, case)
        if a is not None:
            a = [re.sub(r" tnext \d+$", "", x) for x in a]
    else:
        a, ra = run(LEAN, prog, case)
    if a is None:
        return (st, pg, "timeout", 0, None)
    b, rb = run(RUST, prog, case, "kmatch" if KERNEL else "match")
    if b is None:
        return (st, pg, "rust-timeout", len(a), None)
    if a == b and ra == rb:
        nm = sum(1 for x in a if x.startswith("m "))
        return (st, pg, "same", nm, None)
    for i in range(max(len(a), len(b))):
        x = a[i] if i < len(a) else "<eof>"
        y = b[i] if i < len(b) else "<eof>"
        if x != y:
            return (st, pg, "DIFF", 0, (x[:400], y[:400], case))
    return (st, pg, "DIFF", 0, (f"rc {ra}", f"rc {rb}", case))


def main():
    args = sys.argv[1:]
    jobs_n, rounds, seed, extra, sets = 4, 3, 1, 12, []
    i = 0
    while i < len(args):
        if args[i] == "-j":
            jobs_n = int(args[i + 1]); i += 2
        elif args[i] == "--rounds":
            rounds = int(args[i + 1]); i += 2
        elif args[i] == "--seed":
            seed = int(args[i + 1]); i += 2
        elif args[i] == "--extra":
            extra = int(args[i + 1]); i += 2
        else:
            sets.append(args[i]); i += 1
    progs = []
    for l in open(os.path.join(HERE, "inscope.tsv")):
        if l.startswith("#"):
            continue
        t = l.rstrip("\n").split("\t")
        if len(t) >= 3 and t[2] == "in" and (not sets or t[0] in sets):
            if os.path.exists(os.path.join(CM, "tests", t[0], t[1] + ".exe.wm")):
                progs.append((t[0], t[1]))
    keep = os.environ.get("KEEP")
    d = keep or tempfile.mkdtemp()
    os.makedirs(d, exist_ok=True)
    res = []
    with ThreadPoolExecutor(jobs_n) as ex:
        for x in ex.map(one, [(st, pg, seed, rounds, extra, d) for st, pg in progs]):
            res.append(x)
            if x[2] != "same":
                print(f"{x[2]} {x[0]}/{x[1]}")
                if x[4]:
                    print(f"  lean: {x[4][0]}\n  rust: {x[4][1]}\n  case: {x[4][2]}")
    by = {}
    for st, pg, s, nm, _ in res:
        by.setdefault(st, [0, 0, 0])
        by[st][0] += 1
        by[st][1] += s == "same"
        by[st][2] += nm
    for st in sorted(by):
        print(f"{st}: {by[st][1]}/{by[st][0]} same, {by[st][2]} matches")
    bad = sum(1 for x in res if x[2] != "same")
    print(f"total: {len(res) - bad}/{len(res)} programs identical, {sum(x[3] for x in res if x[2] == 'same')} matches")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
