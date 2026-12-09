//! `parse-dump FILE.soar`: what Soar-Lite reads from a source file, in the format of the
//! reference `parse-dump` built from the Lean specification (tools/lean/ParseDump.lean), so
//! the two can be compared line for line (phase 1 acceptance).

use soar_core::config::{self, BaseUpdate, Policy, Reducible, Reduction};
use soar_core::loader;
use soar_core::parse::{self, AddRef, CliVal, SMemOp};
use soar_core::*;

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
fn fl(f: f64) -> String {
    format!("0x{:x}", soar_core::lean::float_to_bits(f))
}
fn b(x: bool) -> &'static str {
    if x { "true" } else { "false" }
}
fn lst<T>(f: impl Fn(&T) -> String, l: &[T]) -> String {
    format!("({})", l.iter().map(f).collect::<Vec<_>>().join(" "))
}
fn opt<T>(f: impl Fn(&T) -> String, o: &Option<T>) -> String {
    match o {
        None => "none".into(),
        Some(x) => format!("(some {})", f(x)),
    }
}
fn sym(s: &Sym) -> String {
    match s {
        Sym::Id(n) => format!("(id {})", n),
        Sym::Str(t) => format!("(str {})", q(t)),
        Sym::Int(i) => format!("(int {})", i),
        Sym::Float(x) => format!("(float 0x{:x})", x),
    }
}
fn rel(r: &RelOp) -> &'static str {
    match r {
        RelOp::Ne => "ne",
        RelOp::SameType => "same-type",
        RelOp::Lt => "lt",
        RelOp::Le => "le",
        RelOp::Ge => "ge",
        RelOp::Gt => "gt",
    }
}
fn term(t: &Term) -> String {
    match t {
        Term::Var(v) => format!("(var {})", q(v)),
        Term::Sym(s) => sym(s),
    }
}
fn stest(t: &STest) -> String {
    match t {
        STest::Var(v) => format!("(var {})", q(v)),
        STest::Const(c) => format!("(const {})", sym(c)),
        STest::Rel(r, t) => format!("(rel {} {})", rel(r), term(t)),
        STest::Disj(cs) => format!("(disj {})", lst(sym, cs)),
        STest::Lti(x) => format!("(lti {})", b(*x)),
        STest::LtiRel(x, t) => format!("(lti-rel {} {})", b(*x), term(t)),
    }
}
fn test(t: &Test) -> String {
    lst(stest, t)
}
fn pat(p: &Pat) -> String {
    format!("(pat {} {} {} {} {})", test(&p.id), test(&p.attr), test(&p.val), b(p.acc), b(p.goal))
}
fn cond(c: &Cond) -> String {
    match c {
        Cond::Pos(p) => format!("(pos {})", pat(p)),
        Cond::Neg(ps) => format!("(neg {})", lst(pat, ps)),
        Cond::Ncc(ps, ns) => format!("(ncc {} {})", lst(pat, ps), lst(|n: &Vec<Pat>| lst(pat, n), ns)),
        Cond::Nccg(ns) => format!("(nccg {})", lst(|(d, ps): &(usize, Vec<Pat>)| format!("({} {})", d, lst(pat, ps)), ns)),
    }
}
fn pk(k: &PrefKind) -> &'static str {
    match k {
        PrefKind::Acceptable => "acceptable",
        PrefKind::Reject => "reject",
        PrefKind::Require => "require",
        PrefKind::Prohibit => "prohibit",
        PrefKind::Best => "best",
        PrefKind::Worst => "worst",
        PrefKind::Better => "better",
        PrefKind::Worse => "worse",
        PrefKind::UnaryIndiff => "unary-indiff",
        PrefKind::BinaryIndiff => "binary-indiff",
        PrefKind::NumericIndiff => "numeric-indiff",
    }
}
fn rval(r: &RVal) -> String {
    match r {
        RVal::Var(v) => format!("(var {})", q(v)),
        RVal::Sym(s) => sym(s),
        RVal::Call(f, args) => format!("(call {} {})", q(f), lst(rval, args)),
    }
}
fn action(a: &Action) -> String {
    match a {
        Action::Make(i, a, v) => format!("(make {} {} {})", q(i), rval(a), rval(v)),
        Action::Remove(i, a, v) => format!("(remove {} {} {})", q(i), rval(a), rval(v)),
        Action::Pref(s, o, k, other, num) => format!("(pref {} {} {} {} {})", q(s), rval(o), pk(k), opt(rval, other), opt(sym, num)),
        Action::Halt => "(halt)".into(),
        Action::Write(vs) => format!("(write {})", lst(rval, vs)),
        Action::Cmd(ws) => format!("(cmd {})", lst(|w: &String| q(w), ws)),
    }
}
fn prod(p: &Production) -> String {
    format!(
        "(prod {} {} {} {} {} {})",
        q(&p.name),
        lst(cond, &p.conds),
        lst(action, &p.acts),
        lst(|w: &String| q(w), &p.lits),
        opt(|x: &bool| b(*x).to_string(), &p.support),
        b(p.template)
    )
}
fn add_ref(r: &AddRef) -> String {
    match r {
        AddRef::Var(v) => format!("(var {})", q(v)),
        AddRef::Lti(n) => format!("(lti {})", n),
        AddRef::Alias(a) => format!("(alias {})", q(a)),
        AddRef::Const(c) => format!("(const {})", sym(c)),
    }
}
fn cli_val(v: &CliVal) -> String {
    match v {
        CliVal::Any => "any".into(),
        CliVal::Const(c) => format!("(const {})", sym(c)),
        CliVal::Lti(n) => format!("(lti {})", n),
        CliVal::Alias(a) => format!("(alias {})", q(a)),
    }
}
fn smem_op(o: &SMemOp) -> String {
    match o {
        SMemOp::Add(cls) => format!(
            "(add {})",
            lst(|c: &parse::AddClause| format!("({} {})", add_ref(&c.id), lst(|(p, a, v): &(AddRef, Sym, AddRef)| format!("({} {} {})", add_ref(p), sym(a), add_ref(v)), &c.augs)), cls)
        ),
        SMemOp::Remove(l, a) => format!("(remove {} {})", cli_val(l), lst(|(a, vs): &(Sym, Vec<CliVal>)| format!("({} {})", sym(a), lst(cli_val, vs)), a)),
        SMemOp::Query(els) => format!("(query {})", lst(|(a, v, p): &(Sym, CliVal, bool)| format!("({} {} {})", sym(a), cli_val(v), b(*p)), els)),
        SMemOp::Clear => "(clear)".into(),
        SMemOp::Backup(f) => format!("(backup {})", q(f)),
        SMemOp::Init => "(init)".into(),
    }
}
fn red(r: &Reducible) -> String {
    format!(
        "({} {} {} {})",
        fl(r.value),
        match r.policy {
            Reduction::Exponential => "exponential",
            Reduction::Linear => "linear",
        },
        fl(r.exp_rate),
        fl(r.lin_rate)
    )
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let Some(file) = args.get(1) else {
        eprintln!("usage: parse-dump FILE.soar");
        std::process::exit(2);
    };
    let ld = match loader::load(file) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("{}", e);
            std::process::exit(1);
        }
    };
    let mut out = String::new();
    if let Some(n) = &ld.cut {
        out.push_str(&format!("cut {}\n", q(n)));
    }
    let src = &ld.src;
    match parse::parse_file(src) {
        Err(e) => out.push_str(&format!("parse-error {}\n", q(&e))),
        Ok(pm) => {
            out.push_str(&format!("productions {}\n", pm.len()));
            for p in &pm {
                out.push_str(&format!("prod {}\n", prod(p)));
            }
            for p in &pm {
                out.push_str(&format!("print {}\n", q(&p.to_soar())));
            }
        }
    }
    match config::smem_config(src) {
        Err(e) => out.push_str(&format!("smem-error {}\n", q(&e))),
        Ok(c) => {
            let bu = match c.base_update {
                BaseUpdate::Stable => "stable",
                BaseUpdate::Naive => "naive",
                BaseUpdate::Incremental => "incremental",
            };
            let lines = vec![
                format!("enabled {}", b(c.enabled)),
                format!("activate-on-query {}", b(c.activate_on_query)),
                format!("frequency {}", b(c.frequency)),
                format!("base-level {}", b(c.base_level)),
                format!("base-decay {}", fl(c.base_decay)),
                format!("base-update {}", bu),
                format!("base-threshes {}", lst(|x: &u64| x.to_string(), &c.base_threshes)),
                format!("base-offset {}", c.base_offset),
                format!("base-inhibition {}", b(c.base_inhibition)),
                format!("thresh {}", c.thresh),
                format!("activate-on-add {}", b(c.activate_on_add)),
                format!("spreading {}", b(c.spreading)),
                format!("sp-baseline {}", fl(c.sp_baseline)),
                format!("sp-continue {}", fl(c.sp_continue)),
                format!("sp-limit {}", c.sp_limit),
                format!("sp-depth {}", c.sp_depth),
                format!("sp-loop {}", b(c.sp_loop)),
                format!("sp-wma-source {}", b(c.sp_wma_source)),
                format!("sp-edge-upd {}", b(c.sp_edge_upd)),
                format!("sp-edge-factor {}", fl(c.sp_edge_factor)),
                format!("database {}", q(&c.database)),
                format!("path {}", q(&c.path)),
                format!("append {}", b(c.append)),
            ];
            for l in lines {
                out.push_str(&format!("smem {}\n", l));
            }
            for o in &c.ops {
                out.push_str(&format!("smem op {}\n", smem_op(o)));
            }
        }
    }
    let a = config::agent_config(src);
    for l in [
        format!("max-elab {}", a.max_elab),
        format!("max-goal-depth {}", a.max_goal_depth),
        format!("wait-snc {}", b(a.wait_snc)),
        format!("keep-top-oprefs {}", b(a.keep_top_oprefs)),
        format!("rl-learning {}", opt(|x: &bool| b(*x).to_string(), &a.rl_learning)),
        format!("alpha {}", fl(a.alpha)),
        format!("gamma {}", fl(a.gamma)),
        format!("temporal-extension {}", b(a.temporal_extension)),
        format!("hrl-discount {}", b(a.hrl_discount)),
        format!("policy {}", q(&a.policy)),
        format!("lambda {}", fl(a.lambda)),
        format!("et-tolerance {}", fl(a.et_tolerance)),
        format!("decay {}", q(&a.decay)),
        format!("eta {}", fl(a.eta)),
        format!("theta {}", fl(a.theta)),
        format!("temporal-discount {}", b(a.temporal_discount)),
    ] {
        out.push_str(&format!("agent {}\n", l));
    }
    let (x, seed) = config::explore_config(src);
    let pol = match x.policy {
        Policy::First => "first",
        Policy::Last => "last",
        Policy::Softmax => "softmax",
        Policy::EpsilonGreedy => "epsilon-greedy",
        Policy::Boltzmann => "boltzmann",
    };
    for l in [
        format!("policy {}", pol),
        format!("epsilon {}", red(&x.epsilon)),
        format!("temperature {}", red(&x.temperature)),
        format!("auto-reduce {}", b(x.auto_reduce)),
        format!("avg {}", b(x.avg)),
        format!("seed {}", opt(|s: &u32| s.to_string(), &seed)),
    ] {
        out.push_str(&format!("explore {}\n", l));
    }
    for (a, n) in config::multi_attributes(src) {
        out.push_str(&format!("multi {} {}\n", q(&a), n));
    }
    for y in config::symbol_order(src) {
        let f17 = match &y {
            Sym::Float(b) => soar_core::sym::fixed_str_bits(*b, 17),
            _ => String::new(),
        };
        out.push_str(&format!("sym {} {} {}\n", sym(&y), q(&y.to_soar()), q(&f17)));
    }
    use std::io::Write;
    std::io::stdout().write_all(out.as_bytes()).unwrap();
}
