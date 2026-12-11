//! `unit-dump rhs|prefs|wix FILE`: unit-level output in the format of the reference
//! `unit-dump` built from the Lean specification (tools/lean/UnitDump.lean); phase 2
//! acceptance compares the two with tools/unitcmp.py.

use soar_core::prefs::{self, Decision, Impasse, Pref};
use soar_core::rand::Mt;
use soar_core::rhs::{self, RState, RhsCtx};
use soar_core::wmix::WIx;
use soar_core::*;
use soar_core::matching::{self, Binding, WmIndex, Wm};
use soar_core::rete::Net;
use std::collections::HashMap;

#[path = "../dump.rs"]
mod dump;

fn q(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        if c == '"' || c == '\\' {
            o.push('\\');
            o.push(c);
        } else if (c as u32) < 0x20 || (c as u32) >= 0x7f {
            o.push_str(&format!("\\u{{{:x}}}", c as u32));
        } else {
            o.push(c);
        }
    }
    o.push('"');
    o
}
fn sym(s: &Sym) -> String {
    match s {
        Sym::Id(n) => format!("(id {})", n),
        Sym::Str(t) => format!("(str {})", q(t)),
        Sym::Int(i) => format!("(int {})", i),
        Sym::Float(x) => format!("(float 0x{:x})", x),
    }
}
fn osym(s: &Option<Sym>) -> String {
    match s {
        None => "none".into(),
        Some(s) => sym(s),
    }
}
fn lst<T>(f: impl Fn(&T) -> String, l: &[T]) -> String {
    format!("({})", l.iter().map(f).collect::<Vec<_>>().join(" "))
}
fn st(s: &str) -> Sym {
    Sym::str(s)
}
fn fl(x: f64) -> Sym {
    Sym::Float(lean::float_to_bits(x))
}

/// The synthetic agent state (UnitDump.lean `U.ctx`).
struct Ctx;
impl RhsCtx for Ctx {
    fn slots(&self, n: u64) -> Vec<(Sym, Vec<Sym>)> {
        use Sym::*;
        match n {
            1 => vec![(st("items"), vec![Id(2), Id(3), Int(soar_core::sym::I128::from(5))]), (st("x"), vec![fl(1.5), Int(soar_core::sym::I128::from(2))]), (st("pts"), vec![Id(4)])],
            2 => vec![(st("v"), vec![Int(soar_core::sym::I128::from(4))]), (st("next"), vec![Id(3)]), (st("x"), vec![Int(soar_core::sym::I128::from(10))]), (st("y"), vec![Int(soar_core::sym::I128::from(3))]), (st("id"), vec![st("two")])],
            3 => vec![
                (st("v"), vec![fl(2.25), Int(soar_core::sym::I128::from(-1))]),
                (st("next"), vec![Id(2)]),
                (st("name"), vec![st("c")]),
                (st("x"), vec![Int(soar_core::sym::I128::from(-4))]),
                (st("y"), vec![Int(soar_core::sym::I128::from(8))]),
                (st("id"), vec![Int(soar_core::sym::I128::from(3))]),
            ],
            4 => vec![(st("p"), vec![Id(2), Id(3), Id(5)])],
            5 => vec![(st("x"), vec![Int(soar_core::sym::I128::from(0))]), (st("y"), vec![Int(soar_core::sym::I128::from(0))]), (st("id"), vec![st("origin")])],
            6 => vec![(st("w"), vec![st("word")]), (st("n"), vec![Int(soar_core::sym::I128::from(9223372036854775807)), Int(soar_core::sym::I128::from(2))])],
            7 => vec![(st("p"), vec![Id(2), Id(6)])],
            _ => vec![],
        }
    }
    fn dc(&self) -> u64 {
        42
    }
    fn known(&self, t: &str) -> bool {
        ["constant", "foo1", "foo2", "x5", "a3"].contains(&t)
    }
    fn lti(&self, n: u64) -> Option<u64> {
        if n % 2 == 0 { Some(n + 100) } else { None }
    }
}

fn binding() -> Vec<(String, Sym)> {
    use Sym::*;
    vec![
        ("s".into(), Id(1)),
        ("a".into(), Int(soar_core::sym::I128::from(3))),
        ("b".into(), fl(2.5)),
        ("c".into(), st("abc")),
        ("n".into(), Int(soar_core::sym::I128::from(-7))),
        ("z".into(), fl(0.0)),
        ("big".into(), Int(soar_core::sym::I128::from(9223372036854775807))),
        ("p".into(), Id(4)),
        ("q".into(), Id(7)),
        ("w".into(), Id(6)),
    ]
}

fn rvals_of(a: &Action) -> Vec<&RVal> {
    match a {
        Action::Make(_, a, v) | Action::Remove(_, a, v) => vec![a, v],
        Action::Pref(_, o, _, o2, _) => {
            let mut v = vec![o];
            if let Some(x) = o2 {
                v.push(x);
            }
            v
        }
        Action::Write(vs) => vs.iter().collect(),
        _ => vec![],
    }
}

fn do_rhs(src: &str) {
    let ps = match parse::parse_file(src) {
        Err(e) => {
            println!("parse-error {}", q(&e));
            return;
        }
        Ok(p) => p,
    };
    let b = binding();
    let fresh = vec![("new".to_string(), 99u64)];
    let mut state = RState::new(Mt::seed(7));
    for p in &ps {
        let mut k = 0;
        for a in &p.acts {
            for r in rvals_of(a) {
                let e = rhs::eval(&b, &fresh, r);
                let v = rhs::eval_r(&Ctx, &b, &fresh, r, &mut state);
                println!(
                    "{} {} {} {} {} {} {}",
                    q(&p.name),
                    k,
                    osym(&e),
                    osym(&v),
                    state.mcs,
                    state.made.len(),
                    q(state.made.first().map(|s| s.as_str()).unwrap_or(""))
                );
                k += 1;
            }
        }
    }
    println!("rng {}", state.rng.rand_int());
}

fn dec_sym(t: &str) -> Option<Sym> {
    let mut cs = t.chars();
    let c = cs.next()?;
    let r = cs.as_str();
    match c {
        '-' if r.is_empty() => None,
        'i' => Some(Sym::int(lean::to_int(r).unwrap_or(0) as i128)),
        '#' => Some(Sym::Id(lean::to_nat_bang(r) as u64)),
        's' => Some(Sym::Str(r.into())),
        'f' => Some(Sym::Float(lean::to_nat_bang(r) as u64)),
        _ => None,
    }
}
fn dec_kind(k: &str) -> PrefKind {
    match k {
        "acceptable" => PrefKind::Acceptable,
        "reject" => PrefKind::Reject,
        "require" => PrefKind::Require,
        "prohibit" => PrefKind::Prohibit,
        "best" => PrefKind::Best,
        "worst" => PrefKind::Worst,
        "better" => PrefKind::Better,
        "worse" => PrefKind::Worse,
        "unary" => PrefKind::UnaryIndiff,
        "binary" => PrefKind::BinaryIndiff,
        _ => PrefKind::NumericIndiff,
    }
}
fn imp(i: &Impasse) -> &'static str {
    match i {
        Impasse::Tie => "tie",
        Impasse::Conflict => "conflict",
        Impasse::ConstraintFailure => "constraint-failure",
        Impasse::StateNoChange => "state-no-change",
        Impasse::OperatorNoChange => "operator-no-change",
    }
}
fn dec(d: &Decision) -> String {
    match d {
        Decision::Winner(o) => format!("(winner {})", sym(o)),
        Decision::Impasse(i, l) => format!("(impasse {} {})", imp(i), lst(sym, l)),
    }
}
fn is_blank(l: &str) -> bool {
    l.chars().all(|c| c.is_ascii_whitespace())
}

fn do_prefs(src: &str) {
    let mut n = 0;
    for line in src.split('\n') {
        if is_blank(line) {
            continue;
        }
        let ps: Vec<Pref> = line
            .split(" ; ")
            .filter_map(|g| {
                let t: Vec<&str> = g.trim_matches(|c: char| c.is_ascii_whitespace()).split(' ').collect();
                if t.len() != 4 {
                    return None;
                }
                let op = dec_sym(t[1])?;
                Some(Pref { state: 1, op, kind: dec_kind(t[0]), other: dec_sym(t[2]), num: dec_sym(t[3]) })
            })
            .collect();
        let ar = prefs::after_reject(&ps);
        let bw = prefs::after_better_worse(&ps, &ar);
        let r1 = prefs::resolve(|l| l.first().cloned().unwrap_or(st("?")), &ps);
        let r2 = prefs::resolve(|l| l.last().cloned().unwrap_or(st("?")), &ps);
        let objs: Vec<(Pref, usize)> = ps.iter().cloned().enumerate().map(|(i, p)| (p, i / 2)).collect();
        let w = match &r1 {
            Decision::Winner(o) => o.clone(),
            _ => prefs::acceptables(&ps).first().cloned().unwrap_or(st("none")),
        };
        let osk = prefs::osk_select(&objs, &w);
        let idx: Vec<usize> = osk.iter().map(|x| objs.iter().position(|y| y == x).unwrap_or(999)).collect();
        let ops: Vec<Sym> = ps.iter().map(|p| p.op.clone()).collect();
        println!(
            "case {} req {} acc {} ar {} bw {} best {} worst {} mi {} dd {}",
            n,
            lst(sym, &prefs::required(&ps)),
            lst(sym, &prefs::acceptables(&ps)),
            lst(sym, &ar),
            lst(sym, &bw),
            lst(sym, &prefs::after_best(&ps, &bw)),
            lst(sym, &prefs::after_worst(&ps, &bw)),
            prefs::mutually_indifferent(&ps, &ar),
            lst(sym, &prefs::dedup(&ops))
        );
        println!(
            "case {} r1 {} r2 {} osk {} {} {}",
            n,
            dec(&r1),
            dec(&r2),
            sym(&w),
            lst(|i: &usize| i.to_string(), &idx),
            lst(|x: &(Pref, usize)| x.1.to_string(), &osk)
        );
        n += 1;
    }
}

fn wme(w: &Wme) -> String {
    format!("{} {} {} {} {}", w.id, sym(&w.attr), sym(&w.val), w.acc, w.dup)
}

fn do_wix(src: &str) {
    let mut n = 0;
    for line in src.split('\n') {
        if is_blank(line) {
            continue;
        }
        let mut x = WIx::default();
        let mut adds: Vec<Wme> = vec![];
        for g in line.split(" ; ") {
            let t: Vec<&str> = g.trim_matches(|c: char| c.is_ascii_whitespace()).split(' ').collect();
            if t.len() != 6 {
                continue;
            }
            if let (Some(a), Some(v)) = (dec_sym(t[2]), dec_sym(t[3])) {
                let w = Wme { id: lean::to_nat_bang(t[1]) as u64, attr: a, val: v, acc: t[4] == "1", dup: lean::to_nat_bang(t[5]) as u64 };
                if t[0] == "+" {
                    x.add(&w);
                    adds.push(w);
                } else {
                    x.rem(&w);
                }
            }
        }
        let mut out: Vec<String> = vec![];
        for (w, c) in &x.cnt {
            out.push(format!("c {} {}", wme(w), c));
        }
        for (i, c) in &x.nid {
            out.push(format!("n {} {}", i, c));
        }
        for (i, m) in &x.lk {
            for (j, c) in m {
                out.push(format!("l {} {} {}", i, j, c));
            }
        }
        for i in x.lk.keys() {
            let mut s = x.succ(*i);
            s.sort();
            out.push(format!("s {} {}", i, lst(|v: &u64| v.to_string(), &s)));
        }
        let bx = WIx::build(&adds);
        out.push(format!("nd {} build-nd {} build-size {} {} {}", x.nd, bx.nd, bx.cnt.len(), bx.nid.len(), bx.lk.len()));
        out.sort();
        for l in out {
            println!("case {} {}", n, l);
        }
        n += 1;
    }
}

fn dec_tok(t: &str) -> Option<Sym> {
    match dec_sym(t) {
        Some(Sym::Str(s)) => Some(Sym::Str(s.replace("%20", " ").replace("%09", "\t").replace("%0A", "\n").replace("%25", "%").into())),
        x => x,
    }
}

fn bnd(b: &Binding) -> String {
    lst(|(v, s): &(String, Sym)| format!("({} {})", q(v), sym(s)), &b.to_list())
}

fn opt_us(o: &Option<usize>) -> String {
    match o {
        None => "none".into(),
        Some(i) => format!("(some {})", i),
    }
}

fn do_match(prog: &str, case: &str, kern: bool) {
    let ld = match soar_core::loader::load(prog) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("{}", e);
            std::process::exit(1);
        }
    };
    let src = &ld.src;
    let pm = match parse::parse_file(src) {
        Err(e) => {
            println!("parse-error {}", q(&e));
            return;
        }
        Ok(p) => p,
    };
    let multi = soar_core::config::multi_attributes(src);
    let order = soar_core::config::symbol_order(src);
    let mut rank_map: HashMap<Sym, u64> = HashMap::new();
    for (i, y) in order.iter().enumerate() {
        rank_map.entry(y.clone()).or_insert(i as u64 + 1);
    }
    let rank = |y: &Sym| -> u64 { rank_map.get(y).copied().unwrap_or(1000000) };
    let pair = |(i, c): &(Option<usize>, Cond)| format!("({} {})", opt_us(i), dump::cond(c));
    for p in &pm {
        let jo = matching::join_order(&p.conds, &multi);
        println!("order {} join {}", q(&p.name), lst(dump::cond, &jo));
        println!("order {} soar {}", q(&p.name), lst(pair, &matching::soar_cond_order(&rank, &multi, &p.conds)));
        let rc = matching::rete_conds(&p.conds);
        println!("order {} rete {}", q(&p.name), lst(pair, &matching::soar_cond_order(&rank, &multi, &rc)));
        println!(
            "order {} assign {} {} {}",
            q(&p.name),
            lst(opt_us, &matching::rete_assign(&matching::positives(&rc), &matching::positives(&jo))),
            matching::uses_lti(p),
            matching::uses_ord(p)
        );
    }
    let mut ws: Vec<(u64, Wme)> = vec![];
    let mut cur: Vec<(u64, Wme)> = vec![];
    let mut goals: Vec<u64> = vec![];
    let mut ltis: Vec<(u64, u64)> = vec![];
    let mut letters: Vec<(u64, u64)> = vec![];
    let mut net = Net::default();
    let mut kr = soar_core::kernel::Kernel::new();
    let mut kw: HashMap<u64, u32> = HashMap::new();
    let n = |t: &str| lean::to_nat_bang(t) as u64;
    let text = std::fs::read_to_string(case).expect("read");
    for line in text.split('\n') {
        let t: Vec<&str> = line.split(' ').filter(|x| !x.is_empty()).collect();
        match t.as_slice() {
            ["w", tt, i, a, v, acc, dup] => {
                if let (Some(a), Some(v)) = (dec_tok(a), dec_tok(v)) {
                    ws.push((n(tt), Wme { id: n(i), attr: a, val: v, acc: *acc == "1", dup: n(dup) }));
                }
            }
            ["goal", x] => goals.push(n(x)),
            ["lti", x, l] => ltis.push((n(x), n(l))),
            ["letter", x, l] => letters.push((n(x), n(l))),
            ["rinit"] => {
                net = Net::default();
                net.goals = goals.clone();
                net.ltis = ltis.clone();
                if pm.iter().any(matching::uses_ord) {
                    // (`Std.HashMap.ofList`: a later entry for a key replaces an earlier one)
                    net.letters = letters.iter().copied().collect();
                }
                if kern {
                    kr = soar_core::kernel::Kernel::new();
                    kr.track = true;
                    kw.clear();
                    for g in &goals {
                        let s = kr.syms.intern(&Sym::Id(*g));
                        kr.syms.get_mut(s).goal = true;
                    }
                    for (x, l) in &ltis {
                        let s = kr.syms.intern(&Sym::Id(*x));
                        kr.syms.get_mut(s).lti = *l;
                    }
                    kr.letters = net.letters.iter().map(|(a, b)| (*a, *b)).collect();
                }
            }
            ["r+", tt] => {
                if let Some((t, w)) = ws.iter().find(|x| x.0 == n(tt)).cloned() {
                    cur.push((t, w.clone()));
                    if kern {
                        let x = kr.make_wme_s(&Sym::Id(w.id), &w.attr, &w.val, w.acc, t);
                        kw.insert(t, x);
                        kr.add_wme(x);
                    }
                    net.add_wme(t, w);
                }
            }
            ["r-", tt] => {
                cur.retain(|x| x.0 != n(tt));
                if kern {
                    if let Some(x) = kw.remove(&n(tt)) {
                        kr.remove_wme(x);
                        kr.free_wme(x);
                    }
                }
                net.remove_wme(n(tt));
            }
            ["rp"] => {
                for p in &pm {
                    let rc = matching::rete_conds(&p.conds);
                    let o = matching::soar_cond_order(&rank, &multi, &rc);
                    if kern {
                        kr.add_prod(&p.name, &o);
                    }
                    net.add_prod(&p.name, &o);
                }
            }
            ["rd"] if kern => {
                println!("rete step {} nodes {} ams {} toks {}", kr.step, kr.nodes.len(), kr.ams.len(), kr.token_count() + 1);
                let nm = |i: &u32| kr.pinfo[*i as usize].name.clone();
                let mut ls: Vec<String> = kr
                    .live
                    .iter()
                    .map(|((p, ts), k)| format!("live {} {} {}", q(&nm(p)), lst(|x: &u64| x.to_string(), ts), k))
                    .chain(kr.gone.iter().map(|((p, ts), k)| format!("gone {} {} {}", q(&nm(p)), lst(|x: &u64| x.to_string(), ts), k)))
                    .collect();
                ls.sort();
                for l in ls {
                    println!("{}", l);
                }
            }
            ["rd"] => {
                println!("rete step {} nodes {} ams {} toks {} tnext {}", net.step, net.nodes.len(), net.ams.len(), net.toks.len(), net.t_next);
                let mut ls: Vec<String> = net
                    .live
                    .iter()
                    .map(|((nm, ts), k)| format!("live {} {} {}", q(nm), lst(|x: &u64| x.to_string(), ts), k))
                    .chain(net.gone.iter().map(|((nm, ts), k)| format!("gone {} {} {}", q(nm), lst(|x: &u64| x.to_string(), ts), k)))
                    .collect();
                ls.sort();
                for l in ls {
                    println!("{}", l);
                }
            }
            ["m"] => {
                let wm: Vec<Wme> = cur.iter().map(|x| x.1.clone()).collect();
                let ix = WmIndex::of_list(&wm);
                let lti_b: Vec<(String, Sym)> = ltis.iter().map(|(n, l)| (format!("@{}", n), Sym::int(*l as i128))).collect();
                let let_b: Vec<(String, Sym)> = letters.iter().map(|(n, l)| (format!("#{}", n), Sym::int(*l as i128))).collect();
                let tt = |w: &Wme| cur.iter().find(|x| x.1 == *w).map(|x| x.0).unwrap_or(0);
                for p in &pm {
                    let cs = matching::join_order(&p.conds, &multi);
                    let mut b0 = vec![];
                    if matching::uses_lti(p) {
                        b0.extend(lti_b.iter().cloned());
                    }
                    if matching::uses_ord(p) {
                        b0.extend(let_b.iter().cloned());
                    }
                    let b0 = Binding::from_list(b0);
                    let pos = matching::positives(&cs);
                    let ok = |r: &(Binding, Vec<Wme>)| pos.iter().zip(r.1.iter()).all(|(pt, w)| !pt.goal || goals.contains(&w.id));
                    let a: Vec<_> = matching::match_conds(&Wm::All(&wm), &cs, &b0).into_iter().filter(|r| ok(r)).collect();
                    let bix: Vec<_> = matching::match_conds(&Wm::Ix(&ix), &cs, &b0).into_iter().filter(|r| ok(r)).collect();
                    println!("matches {} {} {}", q(&p.name), a.len(), bix.len());
                    for (b, ws) in &a {
                        println!("m {} {} {}", q(&p.name), bnd(b), lst(|x: &u64| x.to_string(), &ws.iter().map(tt).collect::<Vec<_>>()));
                    }
                    for (b, ws) in &bix {
                        println!("x {} {} {}", q(&p.name), bnd(b), lst(|x: &u64| x.to_string(), &ws.iter().map(tt).collect::<Vec<_>>()));
                    }
                }
            }
            _ => {}
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() == 4 && (args[1] == "match" || args[1] == "kmatch") {
        do_match(&args[2], &args[3], args[1] == "kmatch");
        return;
    }
    if args.len() != 3 {
        eprintln!("usage: unit-dump rhs|prefs|wix FILE");
        std::process::exit(1);
    }
    let src = std::fs::read_to_string(&args[2]).expect("read");
    match args[1].as_str() {
        "rhs" => do_rhs(&src),
        "prefs" => do_prefs(&src),
        "wix" => do_wix(&src),
        _ => {
            eprintln!("unknown mode");
            std::process::exit(1);
        }
    }
}
