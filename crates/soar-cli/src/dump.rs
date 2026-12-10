//! S-expression printers shared by the dump tools (the format of tools/lean/SLCommon.lean).
#![allow(dead_code)]

use soar_core::config::{Reducible, Reduction};
use soar_core::parse::{AddRef, CliVal, SMemOp};
use soar_core::*;

pub fn q(s: &str) -> String {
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
pub fn fl(f: f64) -> String {
    format!("0x{:x}", soar_core::lean::float_to_bits(f))
}
pub fn b(x: bool) -> &'static str {
    if x { "true" } else { "false" }
}
pub fn lst<T>(f: impl Fn(&T) -> String, l: &[T]) -> String {
    format!("({})", l.iter().map(f).collect::<Vec<_>>().join(" "))
}
pub fn opt<T>(f: impl Fn(&T) -> String, o: &Option<T>) -> String {
    match o {
        None => "none".into(),
        Some(x) => format!("(some {})", f(x)),
    }
}
pub fn sym(s: &Sym) -> String {
    match s {
        Sym::Id(n) => format!("(id {})", n),
        Sym::Str(t) => format!("(str {})", q(t)),
        Sym::Int(i) => format!("(int {})", i),
        Sym::Float(x) => format!("(float 0x{:x})", x),
    }
}
pub fn rel(r: &RelOp) -> &'static str {
    match r {
        RelOp::Ne => "ne",
        RelOp::SameType => "same-type",
        RelOp::ConstMatch => "const-match",
        RelOp::Lt => "lt",
        RelOp::Le => "le",
        RelOp::Ge => "ge",
        RelOp::Gt => "gt",
    }
}
pub fn term(t: &Term) -> String {
    match t {
        Term::Var(v) => format!("(var {})", q(v)),
        Term::Sym(s) => sym(s),
    }
}
pub fn stest(t: &STest) -> String {
    match t {
        STest::Var(v) => format!("(var {})", q(v)),
        STest::Const(c) => format!("(const {})", sym(c)),
        STest::Rel(r, t) => format!("(rel {} {})", rel(r), term(t)),
        STest::Disj(cs) => format!("(disj {})", lst(sym, cs)),
        STest::Lti(x) => format!("(lti {})", b(*x)),
        STest::LtiRel(x, t) => format!("(lti-rel {} {})", b(*x), term(t)),
    }
}
pub fn test(t: &Test) -> String {
    lst(stest, t)
}
pub fn pat(p: &Pat) -> String {
    format!("(pat {} {} {} {} {})", test(&p.id), test(&p.attr), test(&p.val), b(p.acc), b(p.goal))
}
pub fn cond(c: &Cond) -> String {
    match c {
        Cond::Pos(p) => format!("(pos {})", pat(p)),
        Cond::Neg(ps) => format!("(neg {})", lst(pat, ps)),
        Cond::Ncc(ps, ns) => format!("(ncc {} {})", lst(pat, ps), lst(|n: &Vec<Pat>| lst(pat, n), ns)),
        Cond::Nccg(ns) => format!("(nccg {})", lst(|(d, ps): &(usize, Vec<Pat>)| format!("({} {})", d, lst(pat, ps)), ns)),
    }
}
pub fn pk(k: &PrefKind) -> &'static str {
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
pub fn rval(r: &RVal) -> String {
    match r {
        RVal::Var(v) => format!("(var {})", q(v)),
        RVal::Sym(s) => sym(s),
        RVal::Call(f, args) => format!("(call {} {})", q(f), lst(rval, args)),
    }
}
pub fn action(a: &Action) -> String {
    match a {
        Action::Make(i, a, v) => format!("(make {} {} {})", q(i), rval(a), rval(v)),
        Action::Remove(i, a, v) => format!("(remove {} {} {})", q(i), rval(a), rval(v)),
        Action::Pref(s, o, k, other, num) => format!("(pref {} {} {} {} {})", q(s), rval(o), pk(k), opt(rval, other), opt(sym, num)),
        Action::Halt => "(halt)".into(),
        Action::Write(vs) => format!("(write {})", lst(rval, vs)),
        Action::Cmd(ws) => format!("(cmd {})", lst(|w: &String| q(w), ws)),
    }
}
pub fn prod(p: &Production) -> String {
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
pub fn add_ref(r: &AddRef) -> String {
    match r {
        AddRef::Var(v) => format!("(var {})", q(v)),
        AddRef::Lti(n) => format!("(lti {})", n),
        AddRef::Alias(a) => format!("(alias {})", q(a)),
        AddRef::Const(c) => format!("(const {})", sym(c)),
    }
}
pub fn cli_val(v: &CliVal) -> String {
    match v {
        CliVal::Any => "any".into(),
        CliVal::Const(c) => format!("(const {})", sym(c)),
        CliVal::Lti(n) => format!("(lti {})", n),
        CliVal::Alias(a) => format!("(alias {})", q(a)),
    }
}
pub fn smem_op(o: &SMemOp) -> String {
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
pub fn red(r: &Reducible) -> String {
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

