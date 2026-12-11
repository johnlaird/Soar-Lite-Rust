//! Matching productions against working memory (Lean `Soar/Match.lean`): bindings, tests,
//! the nested-loop matcher and its indexed form, the join order (`joinOrder`), Soar's condition
//! reorderer (`soarCondOrder`), and the condition helpers of `Soar/Cycle.lean` that the Rete
//! and the matcher share (`reteConds`, `reteAssign`, `usesLti`, `usesOrd`).

use crate::lean;
use crate::sym::{IStr, Sym, Wme};
use crate::syntax::*;
use std::collections::HashMap;

/// Variable bindings: the Lean list, stored reversed (the head of the Lean list is the last
/// element), so that consing is a push.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Binding(Vec<(String, Sym)>);

impl Binding {
    pub fn new() -> Binding {
        Binding(Vec::new())
    }
    /// From a list in Lean order (head first).
    pub fn from_list(l: Vec<(String, Sym)>) -> Binding {
        let mut v = l;
        v.reverse();
        Binding(v)
    }
    /// The list in Lean order (head first).
    pub fn to_list(&self) -> Vec<(String, Sym)> {
        self.0.iter().rev().cloned().collect()
    }
    pub fn get(&self, v: &str) -> Option<&Sym> {
        self.0.iter().rev().find(|(n, _)| n == v).map(|(_, s)| s)
    }
    pub fn cons(mut self, v: String, s: Sym) -> Binding {
        self.0.push((v, s));
        self
    }
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    /// `Binding.letter`.
    pub fn letter(&self, n: u64) -> u64 {
        match self.get(&format!("#{}", n)) {
            Some(Sym::Int(c)) => {
                if c.get() < 0 { 0 } else { c.get() as u64 }
            }
            _ => 0,
        }
    }
}

pub fn reserved_key(v: &str) -> bool {
    v.starts_with('#')
}

pub fn lti_key(s: &Sym) -> Option<String> {
    match s {
        Sym::Id(n) => Some(format!("@{}", n)),
        _ => None,
    }
}

/// `Sym.ltiNum`.
pub fn lti_num(s: &Sym, b: &Binding) -> Option<Sym> {
    let k = lti_key(s)?;
    match b.get(&k) {
        Some(Sym::Str(t)) if t == "-" => None,
        x => x.cloned(),
    }
}

pub fn mark_lti(b: Binding, s: &Sym) -> Binding {
    match lti_key(s) {
        Some(k) => {
            if b.get(&k).is_none() {
                b.cons(k, Sym::str("-"))
            } else {
                b
            }
        }
        None => b,
    }
}

pub fn term_value(b: &Binding, t: &Term) -> Option<Sym> {
    match t {
        Term::Var(v) => b.get(v).cloned(),
        Term::Sym(s) => Some(s.clone()),
    }
}

pub fn type_tag(s: &Sym) -> u8 {
    match s {
        Sym::Id(_) => 0,
        Sym::Str(_) => 1,
        Sym::Int(_) => 2,
        Sym::Float(_) => 3,
    }
}

/// `RelOp.holdsL`.
pub fn holds_l(l: &dyn Fn(u64) -> u64, r: RelOp, a: &Sym, b: &Sym) -> bool {
    match r {
        RelOp::Ne => return a != b,
        RelOp::SameType => return type_tag(a) == type_tag(b),
        RelOp::ConstMatch => return a == b && !matches!(a, Sym::Id(_)),
        _ => {}
    }
    if let (Sym::Int(x), Sym::Int(y)) = (a, b) {
        return match r {
            RelOp::Lt => x < y,
            RelOp::Le => x <= y,
            RelOp::Ge => x >= y,
            RelOp::Gt => x > y,
            _ => false,
        };
    }
    match (a.num(), b.num()) {
        (Some(x), Some(y)) => match r {
            RelOp::Lt => x < y,
            RelOp::Le => x <= y,
            RelOp::Ge => x >= y,
            RelOp::Gt => x > y,
            _ => false,
        },
        _ => {
            let c: Option<i128> = match (a, b) {
                (Sym::Str(x), Sym::Str(y)) => Some(if x < y { -1 } else if x == y { 0 } else { 1 }),
                (Sym::Id(x), Sym::Id(y)) => {
                    let (lx, ly) = (l(*x), l(*y));
                    Some(if lx == ly { *x as i128 - *y as i128 } else { lx as i128 - ly as i128 })
                }
                _ => None,
            };
            match c {
                Some(c) => match r {
                    RelOp::Lt => c < 0,
                    RelOp::Le => c <= 0,
                    RelOp::Ge => c >= 0,
                    RelOp::Gt => c > 0,
                    _ => false,
                },
                None => false,
            }
        }
    }
}

/// `STest.run`.
pub fn stest_run(b: Binding, s: &Sym, t: &STest) -> Option<Binding> {
    match t {
        STest::Var(v) => {
            if reserved_key(v) {
                return None;
            }
            match b.get(v) {
                Some(x) => {
                    if x == s { Some(b) } else { None }
                }
                None => Some(b.cons(v.to_string(), s.clone())),
            }
        }
        STest::Const(c) => {
            if c == s { Some(b) } else { None }
        }
        STest::Rel(r, t) => match term_value(&b, t) {
            Some(x) => {
                let ok = holds_l(&|n| b.letter(n), *r, s, &x);
                if ok { Some(b) } else { None }
            }
            None => None,
        },
        STest::Disj(cs) => {
            if cs.contains(s) { Some(b) } else { None }
        }
        STest::Lti(pos) => {
            if lti_num(s, &b).is_some() == *pos { Some(mark_lti(b, s)) } else { None }
        }
        STest::LtiRel(pos, t) => match t {
            Term::Var(v) => match b.get(v).cloned() {
                Some(x) => {
                    let ls = lti_num(s, &b);
                    let ok = (ls.is_some() && ls == lti_num(&x, &b)) == *pos;
                    if ok { Some(mark_lti(mark_lti(b, s), &x)) } else { None }
                }
                None => None,
            },
            Term::Sym(c) => {
                let ls = lti_num(s, &b);
                let ok = (ls.is_some() && ls.as_ref() == Some(c)) == *pos;
                if ok { Some(mark_lti(b, s)) } else { None }
            }
        },
    }
}

pub fn run_test(mut b: Binding, s: &Sym, t: &Test) -> Option<Binding> {
    for st in t {
        b = stest_run(b, s, st)?;
    }
    Some(b)
}

/// `Pat.run`.
pub fn pat_run(b: &Binding, p: &Pat, w: &Wme) -> Option<Binding> {
    if w.acc != p.acc {
        return None;
    }
    let b1 = run_test(b.clone(), &Sym::Id(w.id), &p.id)?;
    let b2 = run_test(b1, &w.attr, &p.attr)?;
    run_test(b2, &w.val, &p.val)
}

/// `NegTree`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NegTree(pub Vec<Pat>, pub Vec<NegTree>);

/// `NegNodes.tree`.
pub fn neg_tree(ns: &[(usize, Vec<Pat>)]) -> NegTree {
    match ns.split_first() {
        None => NegTree(vec![], vec![]),
        Some(((d, ps), rest)) => {
            let body_len = rest.iter().take_while(|x| x.0 > *d).count();
            let mut xs = &rest[..body_len];
            let mut kids = Vec::new();
            while let Some((x, xr)) = xs.split_first() {
                let sub = xr.iter().take_while(|y| y.0 > x.0).count();
                kids.push(neg_tree(&xs[..1 + sub]));
                xs = &xr[sub..];
            }
            NegTree(ps.clone(), kids)
        }
    }
}

/// Working memory with a table of its elements by identifier (`WmIndex`).
pub struct WmIndex<'a> {
    pub wm: &'a [Wme],
    pub tbl: HashMap<u64, Vec<usize>>,
}

impl<'a> WmIndex<'a> {
    pub fn of_list(wm: &'a [Wme]) -> WmIndex<'a> {
        let mut tbl: HashMap<u64, Vec<usize>> = HashMap::new();
        for (i, w) in wm.iter().enumerate() {
            tbl.entry(w.id).or_default().push(i);
        }
        WmIndex { wm, tbl }
    }
}

/// The elements a matcher scans: all of working memory, or (indexed) those on a fixed
/// identifier.
pub enum Wm<'a, 'b> {
    All(&'a [Wme]),
    Ix(&'b WmIndex<'a>),
}

impl<'a, 'b> Wm<'a, 'b> {
    fn all(&self) -> &'a [Wme] {
        match self {
            Wm::All(w) => w,
            Wm::Ix(ix) => ix.wm,
        }
    }
    /// `Pat.cands` (or all of working memory).
    fn cands(&self, b: &Binding, p: &Pat) -> Vec<&'a Wme> {
        match self {
            Wm::All(w) => w.iter().collect(),
            Wm::Ix(ix) => match pat_id_key(b, p) {
                Some(n) => ix.tbl.get(&n).map(|v| v.iter().map(|&i| &ix.wm[i]).collect()).unwrap_or_default(),
                None => ix.wm.iter().collect(),
            },
        }
    }
}

/// `STest.idOf`.
pub fn stest_id_of(b: &Binding, t: &STest) -> Option<u64> {
    match t {
        STest::Var(v) => match b.get(v) {
            Some(Sym::Id(n)) => Some(*n),
            _ => None,
        },
        STest::Const(Sym::Id(n)) => Some(*n),
        _ => None,
    }
}

/// `Pat.idKey`.
pub fn pat_id_key(b: &Binding, p: &Pat) -> Option<u64> {
    p.id.iter().find_map(|t| stest_id_of(b, t))
}

/// `matchPats` / `matchPatsIx`: all ways a conjunction of patterns matches.
pub fn match_pats(wm: &Wm, ps: &[Pat], b: &Binding, out: &mut Vec<Binding>) {
    match ps.split_first() {
        None => out.push(b.clone()),
        Some((p, rest)) => {
            for w in wm.cands(b, p) {
                if let Some(b2) = pat_run(b, p, w) {
                    match_pats(wm, rest, &b2, out);
                }
            }
        }
    }
}

fn match_pats_v(wm: &Wm, ps: &[Pat], b: &Binding) -> Vec<Binding> {
    let mut v = Vec::new();
    match_pats(wm, ps, b, &mut v);
    v
}

/// Does some extension of `b` match the patterns (`!(matchPats …).isEmpty`)?
pub fn any_match(wm: &Wm, ps: &[Pat], b: &Binding) -> bool {
    match ps.split_first() {
        None => true,
        Some((p, rest)) => wm.cands(b, p).into_iter().any(|w| match pat_run(b, p, w) {
            Some(b2) => any_match(wm, rest, &b2),
            None => false,
        }),
    }
}

/// `NegTree.holds` (always against all of working memory).
pub fn neg_holds(wm: &[Wme], t: &NegTree, b: &Binding) -> bool {
    match_pats_v(&Wm::All(wm), &t.0, b).iter().any(|b2| neg_none_hold(wm, &t.1, b2))
}

pub fn neg_none_hold(wm: &[Wme], ns: &[NegTree], b: &Binding) -> bool {
    ns.iter().all(|n| !neg_holds(wm, n, b))
}

/// A match: the bindings and, for each positive condition, the element it matched.
pub type Inst = (Binding, Vec<Wme>);

/// `matchConds` (with `Wm::All`) / `matchCondsIx` (with `Wm::Ix`).
pub fn match_conds(wm: &Wm, cs: &[Cond], b: &Binding) -> Vec<Inst> {
    let mut out = Vec::new();
    let mut ws = Vec::new();
    match_conds_go(wm, cs, b, &mut ws, &mut out);
    out
}

fn match_conds_go(wm: &Wm, cs: &[Cond], b: &Binding, ws: &mut Vec<Wme>, out: &mut Vec<Inst>) {
    let (c, rest) = match cs.split_first() {
        None => {
            out.push((b.clone(), ws.clone()));
            return;
        }
        Some(x) => x,
    };
    match c {
        Cond::Pos(p) => {
            for w in wm.cands(b, p) {
                if let Some(b2) = pat_run(b, p, w) {
                    ws.push(w.clone());
                    match_conds_go(wm, rest, &b2, ws, out);
                    ws.pop();
                }
            }
        }
        Cond::Neg(ps) => {
            if !any_match(wm, ps, b) {
                match_conds_go(wm, rest, b, ws, out);
            }
        }
        Cond::Ncc(ps, ns) => {
            let blocked = match_pats_v(wm, ps, b).iter().any(|b2| ns.iter().all(|n| !any_match(wm, n, b2)));
            if !blocked {
                match_conds_go(wm, rest, b, ws, out);
            }
        }
        Cond::Nccg(ns) => {
            if !neg_holds(wm.all(), &neg_tree(ns), b) {
                match_conds_go(wm, rest, b, ws, out);
            }
        }
    }
}

/// `positives`.
pub fn positives(cs: &[Cond]) -> Vec<Pat> {
    cs.iter()
        .filter_map(|c| match c {
            Cond::Pos(p) => Some(p.clone()),
            _ => None,
        })
        .collect()
}

// ---------------------------------------------------------------------------------------
// Join order

fn stest_eq_vars(t: &STest) -> Option<&IStr> {
    match t {
        STest::Var(v) => Some(v),
        _ => None,
    }
}
fn stest_use_vars(t: &STest) -> Option<&IStr> {
    match t {
        STest::Rel(_, Term::Var(v)) | STest::LtiRel(_, Term::Var(v)) => Some(v),
        _ => None,
    }
}
fn fields(p: &Pat) -> impl Iterator<Item = &STest> {
    p.id.iter().chain(p.attr.iter()).chain(p.val.iter())
}
/// `Pat.eqVars`.
pub fn eq_vars(p: &Pat) -> Vec<IStr> {
    fields(p).filter_map(stest_eq_vars).cloned().collect()
}
/// `Pat.useVars`.
pub fn use_vars(p: &Pat) -> Vec<IStr> {
    fields(p).filter_map(stest_use_vars).cloned().collect()
}

/// `Cond.needs`.
pub fn cond_needs(pv: &[IStr], c: &Cond) -> Vec<IStr> {
    match c {
        Cond::Pos(p) => {
            let e = eq_vars(p);
            use_vars(p).into_iter().filter(|v| !e.contains(v)).collect()
        }
        _ => {
            let all = c.pats();
            let mut l: Vec<IStr> = all.iter().flat_map(|p| eq_vars(p)).collect();
            l.extend(all.iter().flat_map(|p| use_vars(p)));
            l.into_iter().filter(|v| pv.contains(v)).collect()
        }
    }
}

pub fn test_bound(bound: &[IStr], t: &Test) -> bool {
    t.iter().any(|s| match s {
        STest::Const(_) | STest::Disj(_) => true,
        STest::Var(v) => bound.contains(v),
        _ => false,
    })
}

pub fn pat_score(bound: &[IStr], p: &Pat) -> u64 {
    4 * test_bound(bound, &p.id) as u64 + test_bound(bound, &p.attr) as u64 + 2 * test_bound(bound, &p.val) as u64
}

pub fn al_get<'a, B>(l: &'a [(String, B)], k: &str) -> Option<&'a B> {
    l.iter().find(|(a, _)| a == k).map(|(_, b)| b)
}

pub fn multi_cost(multi: &[(String, u64)], bound: &[IStr], p: &Pat) -> u64 {
    if let ([STest::Var(i)], [STest::Const(Sym::Str(a))], [STest::Var(v)]) = (&p.id[..], &p.attr[..], &p.val[..]) {
        if bound.contains(i) && !bound.contains(v) {
            return al_get(multi, a).copied().unwrap_or(1);
        }
    }
    1
}

pub fn recency(bound: &[IStr], p: &Pat) -> u64 {
    match &p.id[..] {
        [STest::Var(v)] => match bound.iter().position(|x| x == v) {
            Some(i) => i as u64 + 1,
            None => 0,
        },
        _ => 0,
    }
}

pub fn rel_inv(r: RelOp) -> RelOp {
    match r {
        RelOp::Lt => RelOp::Gt,
        RelOp::Gt => RelOp::Lt,
        RelOp::Le => RelOp::Ge,
        RelOp::Ge => RelOp::Le,
        r => r,
    }
}

/// `eqTerm?`.
pub fn eq_term(t: &Test) -> Option<Term> {
    t.iter().find_map(|st| match st {
        STest::Var(v) => Some(Term::Var(v.clone())),
        STest::Const(c) => Some(Term::Sym(c.clone())),
        _ => None,
    })
}

/// `splitRel`.
pub fn split_rel(ok: &dyn Fn(&str) -> bool, t: &Test) -> (Test, Vec<(IStr, STest)>) {
    match eq_term(t) {
        None => (t.clone(), vec![]),
        Some(me) => {
            let mut keep = Vec::new();
            let mut moved = Vec::new();
            for st in t {
                match st {
                    STest::Rel(r, Term::Var(y)) => {
                        if ok(y) {
                            keep.push(st.clone())
                        } else {
                            moved.push((y.clone(), STest::Rel(rel_inv(*r), me.clone())))
                        }
                    }
                    STest::LtiRel(b, Term::Var(y)) => {
                        if ok(y) {
                            keep.push(st.clone())
                        } else {
                            moved.push((y.clone(), STest::LtiRel(*b, me.clone())))
                        }
                    }
                    st => keep.push(st.clone()),
                }
            }
            (crate::syntax::Test::from_vec(keep), moved)
        }
    }
}

/// `Pat.addFor`.
pub fn add_for(y: &str, st: &STest, p: &Pat) -> Option<Pat> {
    let yv = Some(Term::Var(IStr::from(y)));
    let has = |t: &Test| eq_term(t) == yv;
    let mut q = p.clone();
    if has(&p.val) {
        q.val.push(st.clone());
    } else if has(&p.id) {
        q.id.push(st.clone());
    } else if has(&p.attr) {
        q.attr.push(st.clone());
    } else {
        return None;
    }
    Some(q)
}

/// `placeRel`.
pub fn place_rel(cs: &[Cond], m: &(IStr, STest)) -> (Vec<Cond>, bool) {
    let mut out = Vec::with_capacity(cs.len());
    let mut done = false;
    for c in cs {
        if done {
            out.push(c.clone());
            continue;
        }
        match c {
            Cond::Pos(q) => match add_for(&m.0, &m.1, q) {
                Some(q2) => {
                    out.push(Cond::Pos(q2));
                    done = true;
                }
                None => out.push(c.clone()),
            },
            c => out.push(c.clone()),
        }
    }
    (out, done)
}

/// `moveRel`.
pub fn move_rel(bound: &[IStr], best: Cond, rest: Vec<Cond>) -> (Cond, Vec<Cond>) {
    match &best {
        Cond::Pos(p) => {
            let ev = eq_vars(p);
            let ok = |y: &str| bound.iter().any(|b| b == y) || ev.iter().any(|b| b == y);
            let (id, m1) = split_rel(&ok, &p.id);
            let (attr, m2) = split_rel(&ok, &p.attr);
            let (val, m3) = split_rel(&ok, &p.val);
            let mut cs = rest.clone();
            let mut all = true;
            for m in m1.iter().chain(m2.iter()).chain(m3.iter()) {
                let (c2, f) = place_rel(&cs, m);
                cs = c2;
                all = all && f;
            }
            if all {
                (Cond::Pos(Pat { id, attr, val, ..p.clone() }), cs)
            } else {
                (best, rest)
            }
        }
        _ => (best, rest),
    }
}

fn pick_best<'c>(multi: &[(String, u64)], bound: &[IStr], b: &'c Cond, c: &'c Cond) -> &'c Cond {
    match (b, c) {
        (Cond::Pos(pb), Cond::Pos(pc)) => {
            let (sb, mb, rb) = (pat_score(bound, pb), multi_cost(multi, bound, pb), recency(bound, pb));
            let (sc, mc, rc) = (pat_score(bound, pc), multi_cost(multi, bound, pc), recency(bound, pc));
            if sc > sb || (sc == sb && (mc < mb || (mc == mb && rc > rb))) { c } else { b }
        }
        _ => b,
    }
}

fn bind_next(bound: &[IStr], c: &Cond) -> Vec<IStr> {
    let mut v = bound.to_vec();
    if let Cond::Pos(p) = c {
        for x in eq_vars(p) {
            if !bound.contains(&x) {
                v.push(x);
            }
        }
    }
    v
}

/// `joinOrder`.
pub fn join_order(cs: &[Cond], multi: &[(String, u64)]) -> Vec<Cond> {
    let pv: Vec<IStr> = cs
        .iter()
        .flat_map(|c| match c {
            Cond::Pos(p) => eq_vars(p),
            _ => vec![],
        })
        .collect();
    let mut rest: Vec<Cond> = cs.to_vec();
    let mut bound: Vec<IStr> = vec![];
    let mut acc: Vec<Cond> = vec![];
    let mut n = cs.len() + 1;
    loop {
        if n == 0 {
            acc.extend(rest);
            return acc;
        }
        n -= 1;
        if rest.is_empty() {
            return acc;
        }
        let ready: Vec<Cond> = rest
            .iter()
            .filter(|c| !matches!(c, Cond::Pos(_)) && cond_needs(&pv, c).iter().all(|v| bound.contains(v)))
            .cloned()
            .collect();
        if !ready.is_empty() {
            rest.retain(|c| !ready.contains(c));
            acc.extend(ready);
            continue;
        }
        let eligible: Vec<&Cond> = rest
            .iter()
            .filter(|c| matches!(c, Cond::Pos(_)) && cond_needs(&pv, c).iter().all(|v| bound.contains(v)))
            .collect();
        let pool: Vec<&Cond> = if eligible.is_empty() {
            rest.iter().filter(|c| matches!(c, Cond::Pos(_))).collect()
        } else {
            eligible.clone()
        };
        if pool.is_empty() {
            acc.extend(rest);
            return acc;
        }
        let mut best = pool[0];
        for c in &pool {
            best = pick_best(multi, &bound, best, c);
        }
        let best = best.clone();
        let mut rest2 = rest.clone();
        if let Some(i) = rest2.iter().position(|c| *c == best) {
            rest2.remove(i);
        }
        let (c, r) = if eligible.is_empty() { move_rel(&bound, best, rest2) } else { (best, rest2) };
        bound = bind_next(&bound, &c);
        acc.push(c);
        rest = r;
    }
}

// ---------------------------------------------------------------------------------------
// Soar's condition reorderer

pub mod reorder {
    use super::*;

    pub const MAX_COST: u64 = 10000005;

    pub fn term_bound(bound: &[IStr], t: &Term) -> bool {
        match t {
            Term::Sym(_) => true,
            Term::Var(v) => bound.contains(v),
        }
    }

    /// `costPos`.
    pub fn cost_pos(multi: &[(String, u64)], bound: &[IStr], roots: &[IStr], p: &Pat) -> u64 {
        let dummy = Term::Var(IStr::default());
        let i = eq_term(&p.id).unwrap_or_else(|| dummy.clone());
        let a = eq_term(&p.attr).unwrap_or_else(|| dummy.clone());
        let v = eq_term(&p.val).unwrap_or(dummy);
        // (after `simplify_test` a field stays a conjunction only with `@+`/`@-` tests or several
        // equality tests: Soar's quick path takes only conditions of three equality tests)
        let eqs = |t: &Test| t.iter().filter(|st| matches!(st, STest::Var(_) | STest::Const(_))).count();
        let ltis = |t: &Test| t.iter().filter(|st| matches!(st, STest::Lti(_))).count();
        let simple = [&p.id, &p.attr, &p.val].iter().all(|t| eqs(t) <= 1 && ltis(t) == 0);
        if roots.is_empty() && simple {
            if !term_bound(bound, &i) {
                return MAX_COST;
            }
            let r = if term_bound(bound, &a) {
                match &a {
                    Term::Sym(Sym::Str(s)) => al_get(multi, s).copied().unwrap_or(1),
                    _ => 1,
                }
            } else {
                8
            };
            if term_bound(bound, &v) { r } else { r * 8 }
        } else {
            // `test_covered_by_bound_vars`: any equality test of the field bound (or a root)
            let cov1 = |t: &Term| {
                term_bound(bound, t)
                    || match t {
                        Term::Var(x) => roots.contains(x),
                        _ => false,
                    }
            };
            let cov = |f: &Test| {
                f.iter().any(|st| match st {
                    STest::Var(x) => cov1(&Term::Var(x.clone())),
                    STest::Const(c) => cov1(&Term::Sym(c.clone())),
                    _ => false,
                })
            };
            let _ = (&i, &a, &v);
            if !cov(&p.id) {
                return MAX_COST;
            }
            let r = if cov(&p.attr) { 1 } else { 8 };
            if cov(&p.val) { r } else { r * 8 }
        }
    }

    #[derive(Clone, Debug, PartialEq)]
    pub enum Item {
        Pos(usize, Pat),
        Neg(Vec<IStr>, usize),
    }

    impl Item {
        pub fn cost(&self, multi: &[(String, u64)], bound: &[IStr], roots: &[IStr]) -> u64 {
            match self {
                Item::Pos(_, p) => cost_pos(multi, bound, roots, p),
                Item::Neg(req, _) => {
                    if req.iter().all(|v| bound.contains(v)) { 1 } else { MAX_COST }
                }
            }
        }
        pub fn is_pos(&self) -> bool {
            matches!(self, Item::Pos(..))
        }
        pub fn vars(&self) -> Vec<IStr> {
            match self {
                Item::Pos(_, p) => eq_vars(p),
                Item::Neg(..) => vec![],
            }
        }
    }

    pub fn canon(rank: &dyn Fn(&Sym) -> u64, t: &Test) -> u64 {
        match eq_term(t) {
            Some(Term::Sym(y)) => rank(&y),
            _ => 0,
        }
    }

    pub fn greater(rank: &dyn Fn(&Sym) -> u64, a: &Item, b: &Item) -> bool {
        match (a, b) {
            (Item::Pos(_, p1), Item::Pos(_, p2)) => {
                let a1 = canon(rank, &p1.attr);
                let a2 = canon(rank, &p2.attr);
                a1 < a2 || (a1 == a2 && canon(rank, &p1.val) < canon(rank, &p2.val))
            }
            _ => false,
        }
    }

    pub fn same_attr_many(rest: &[Item], it: &Item) -> bool {
        match it {
            Item::Pos(_, p) => match (eq_term(&p.id), eq_term(&p.attr)) {
                (Some(i), Some(Term::Sym(Sym::Str(a)))) => {
                    let at = Some(Term::Sym(Sym::Str(a)));
                    let i = Some(i);
                    rest.iter()
                        .filter(|c| match c {
                            Item::Pos(_, q) => eq_term(&q.id) == i && eq_term(&q.attr) == at,
                            Item::Neg(..) => false,
                        })
                        .count()
                        > 1
                }
                _ => false,
            },
            Item::Neg(..) => false,
        }
    }

    pub fn bind_age(newest: &[IStr], it: &Item) -> u64 {
        match it {
            Item::Pos(_, p) => match eq_term(&p.id) {
                Some(Term::Var(v)) => newest.iter().position(|x| *x == v).map(|i| i as u64).unwrap_or(MAX_COST),
                _ => MAX_COST,
            },
            Item::Neg(..) => MAX_COST,
        }
    }

    pub fn look_better(rank: &dyn Fn(&Sym) -> u64, newest: &[IStr], rest: &[Item], old: &Item, new: &Item) -> bool {
        let use_age = same_attr_many(rest, new) || same_attr_many(rest, old);
        let an = if use_age { bind_age(newest, new) } else { 0 };
        let ao = if use_age { bind_age(newest, old) } else { 0 };
        an < ao || (an == ao && greater(rank, old, new))
    }

    /// `choose`.
    pub fn choose(rank: &dyn Fn(&Sym) -> u64, multi: &[(String, u64)], bound: &[IStr], roots: &[IStr], rest: &[Item]) -> usize {
        let mut min_c = 0u64;
        let mut set: Vec<usize> = vec![]; // most recently found first
        for (j, c) in rest.iter().enumerate() {
            let c = c.cost(multi, bound, roots);
            if set.is_empty() || c < min_c {
                min_c = c;
                set = vec![j];
            } else if c == min_c {
                set.insert(0, j);
            }
        }
        match set.len() {
            0 => 0,
            1 => set[0],
            _ => {
                let j0 = set[0];
                if min_c > 1 {
                    let look = |j: usize| -> u64 {
                        let mut b = bound.to_vec();
                        b.extend(rest[j].vars());
                        let mut m = MAX_COST + 1;
                        for (k, c) in rest.iter().enumerate() {
                            if k != j {
                                m = m.min(c.cost(multi, &b, roots));
                            }
                        }
                        m
                    };
                    let newest: Vec<IStr> = bound.iter().rev().cloned().collect();
                    let mut acc: Option<(usize, u64)> = None;
                    for &j in &set {
                        let c = look(j);
                        acc = match acc {
                            None => Some((j, c)),
                            Some((bj, bc)) => {
                                if c < bc {
                                    Some((j, c))
                                } else if c == bc
                                    && rest[j].is_pos()
                                    && rest[bj].is_pos()
                                    && look_better(rank, &newest, rest, &rest[bj], &rest[j])
                                {
                                    Some((j, c))
                                } else {
                                    Some((bj, bc))
                                }
                            }
                        };
                    }
                    acc.map(|x| x.0).unwrap_or(j0)
                } else {
                    let mut bj = j0;
                    for &j in &set {
                        let c = &rest[j];
                        let b = &rest[bj];
                        if c.is_pos() && b.is_pos() && greater(rank, b, c) {
                            bj = j;
                        } else if !c.is_pos() && b.is_pos() {
                            bj = j;
                        }
                    }
                    bj
                }
            }
        }
    }

    /// `order`: the specification's version (`KORDCHK=1` checks `order` against it).
    pub fn order_ref(rank: &dyn Fn(&Sym) -> u64, multi: &[(String, u64)], roots: Vec<IStr>, bound: Vec<IStr>, rest: Vec<Item>, acc: Vec<Item>) -> Vec<Item> {
        let (mut roots, mut bound, mut rest, mut acc) = (roots, bound, rest, acc);
        let mut n = rest.len();
        while n > 0 && !rest.is_empty() {
            n -= 1;
            let j = choose(rank, multi, &bound, &roots, &rest);
            let c = rest[j].clone();
            // (`c.vars.filter (!bound.contains ·)`: against the bound before the step, so a
            // variable twice in the condition is added twice, as in the specification)
            let add: Vec<IStr> = c.vars().into_iter().filter(|v| !bound.contains(v)).collect();
            bound.extend(add);
            if roots.iter().all(|r| bound.contains(r)) {
                roots = vec![];
            }
            rest.remove(j);
            acc.push(c);
        }
        acc
    }

    /// `order` (as `order_ref`) on a compiled form: variables and constants numbered, each
    /// condition's equality terms, ranks and variables worked out once.
    pub fn order(rank: &dyn Fn(&Sym) -> u64, multi: &[(String, u64)], roots: Vec<IStr>, bound: Vec<IStr>, rest: Vec<Item>, acc: Vec<Item>) -> Vec<Item> {
        if { static F: std::sync::OnceLock<bool> = std::sync::OnceLock::new(); *F.get_or_init(|| std::env::var_os("KORDCHK").is_some()) } {
            let a = order_ref(rank, multi, roots.clone(), bound.clone(), rest.clone(), acc.clone());
            let b = order_fast(rank, multi, roots, bound, rest, acc);
            assert_eq!(a, b, "condition order differs from the specification's");
            return b;
        }
        order_fast(rank, multi, roots, bound, rest, acc)
    }

    const KC: u32 = 0x8000_0000;
    type V2 = smallvec::SmallVec<[u32; 2]>;
    type V4 = smallvec::SmallVec<[u32; 4]>;
    /// `order_fast` keeps cost buckets only for rules with more conditions than this.
    const FLAT_MAX: usize = 48;

    struct CItem {
        pos: bool,
        // equality terms (a missing one is the dummy variable "")
        id: u32,
        attr: u32,
        val: u32,
        id_eq: Option<u32>,
        attr_eq: Option<u32>,
        attr_str: bool,
        attr_multi: u64,
        simple: bool,
        // per field: an equality test of a constant, and the equality-tested variables
        cov: [(bool, V2); 3],
        vars: V4,
        req: V4,
        rank_attr: u64,
        rank_val: u64,
    }

    struct Ctx<'a> {
        vars: crate::kernel::fx::FxMap<&'a str, u32>,
        consts: crate::kernel::fx::FxMap<&'a Sym, u32>,
        /// (each name's text address and length: the parser shares one copy of each name)
        at: crate::kernel::fx::FxMap<(usize, usize), u32>,
        /// (the same, scanned while short)
        few: Vec<(usize, usize, u32)>,
        /// (the constants, scanned while short)
        cfew: Vec<(&'a Sym, u32)>,
    }

    impl<'a> Ctx<'a> {
        fn var(&mut self, v: &'a str) -> u32 {
            let a = (v.as_ptr() as usize, v.len());
            if self.few.len() < 48 {
                if let Some(x) = self.few.iter().find(|x| x.0 == a.0 && x.1 == a.1) {
                    return x.2;
                }
            } else if let Some(&k) = self.at.get(&a) {
                return k;
            }
            let k = match self.vars.get(v) {
                Some(&k) => k,
                None => {
                    let n = self.vars.len() as u32;
                    self.vars.insert(v, n);
                    n
                }
            };
            if self.few.len() < 48 {
                self.few.push((a.0, a.1, k));
                if self.few.len() == 48 {
                    self.at.extend(self.few.iter().map(|x| ((x.0, x.1), x.2)));
                }
            } else {
                self.at.insert(a, k);
            }
            k
        }
        fn konst(&mut self, c: &'a Sym) -> u32 {
            if self.cfew.len() < 48 {
                let same = |a: &Sym| match (a, c) {
                    (Sym::Str(x), Sym::Str(y)) => {
                        let (x, y) = (x.as_str(), y.as_str());
                        x.len() == y.len() && (x.as_ptr() == y.as_ptr() || x == y)
                    }
                    (a, c) => a == c,
                };
                if let Some(x) = self.cfew.iter().find(|x| same(x.0)) {
                    return KC | x.1;
                }
                let n = self.cfew.len() as u32;
                self.cfew.push((c, n));
                if self.cfew.len() == 48 {
                    self.consts.extend(self.cfew.iter().map(|x| (x.0, x.1)));
                }
                return KC | n;
            }
            if let Some(&k) = self.consts.get(c) {
                return KC | k;
            }
            let n = self.consts.len() as u32;
            self.consts.insert(c, n);
            KC | n
        }
        /// The first equality test's term (`eqTerm?`).
        fn eq(&mut self, t: &'a Test) -> Option<u32> {
            t.iter().find_map(|st| match st {
                STest::Var(v) => Some(self.var(v)),
                STest::Const(c) => Some(self.konst(c)),
                _ => None,
            })
        }
    }

    /// Whether a test has a constant, and its variables.
    fn cov_of<'a>(cx: &mut Ctx<'a>, t: &'a Test) -> (bool, V2) {
        let mut k = false;
        let mut vs = V2::new();
        for st in t {
            match st {
                STest::Var(x) => vs.push(cx.var(x)),
                STest::Const(_) => k = true,
                _ => {}
            }
        }
        (k, vs)
    }

    /// The first equality test's symbol, if a constant.
    fn eq_const(t: &Test) -> Option<&Sym> {
        t.iter().find_map(|st| match st {
            STest::Var(_) => Some(None),
            STest::Const(c) => Some(Some(c)),
            _ => None,
        }).flatten()
    }

    fn order_fast(rank: &dyn Fn(&Sym) -> u64, multi: &[(String, u64)], roots: Vec<IStr>, bound: Vec<IStr>, rest: Vec<Item>, acc: Vec<Item>) -> Vec<Item> {
        let mut cx = Ctx { vars: Default::default(), consts: Default::default(), at: Default::default(), few: Vec::with_capacity(48), cfew: Vec::new() };
        let dummy = cx.var("");
        let items: Vec<CItem> = rest
            .iter()
            .map(|it| match it {
                Item::Pos(_, p) => {
                    let eqs = |t: &Test| t.iter().filter(|st| matches!(st, STest::Var(_) | STest::Const(_))).count();
                    let ltis = |t: &Test| t.iter().filter(|st| matches!(st, STest::Lti(_))).count();
                    let simple = [&p.id, &p.attr, &p.val].iter().all(|t| eqs(t) <= 1 && ltis(t) == 0);
                    let id_eq = cx.eq(&p.id);
                    let attr_eq = cx.eq(&p.attr);
                    let val_eq = cx.eq(&p.val);
                    let ac = eq_const(&p.attr);
                    let attr_str = matches!(ac, Some(Sym::Str(_)));
                    let attr_multi = match ac {
                        Some(Sym::Str(a)) => al_get(multi, a).copied().unwrap_or(1),
                        _ => 1,
                    };
                    let cov = [cov_of(&mut cx, &p.id), cov_of(&mut cx, &p.attr), cov_of(&mut cx, &p.val)];
                    let mut vars = V4::new();
                    for st in [&p.id, &p.attr, &p.val].into_iter().flat_map(|t| t.iter()) {
                        if let Some(v) = stest_eq_vars(st) {
                            vars.push(cx.var(v));
                        }
                    }
                    let rk = |t: Option<&Sym>| t.map(rank).unwrap_or(0);
                    CItem {
                        pos: true,
                        id: id_eq.unwrap_or(dummy),
                        attr: attr_eq.unwrap_or(dummy),
                        val: val_eq.unwrap_or(dummy),
                        id_eq,
                        attr_eq,
                        attr_str,
                        attr_multi,
                        simple,
                        cov,
                        vars,
                        req: V4::new(),
                        rank_attr: rk(ac),
                        rank_val: rk(eq_const(&p.val)),
                    }
                }
                Item::Neg(req, _) => CItem {
                    pos: false,
                    id: dummy,
                    attr: dummy,
                    val: dummy,
                    id_eq: None,
                    attr_eq: None,
                    attr_str: false,
                    attr_multi: 1,
                    simple: true,
                    cov: [(false, V2::new()), (false, V2::new()), (false, V2::new())],
                    vars: V4::new(),
                    req: req.iter().map(|v| cx.var(v)).collect(),
                    rank_attr: 0,
                    rank_val: 0,
                },
            })
            .collect();
        let roots: Vec<u32> = roots.iter().map(|v| cx.var(v)).collect();
        let mut blist: Vec<u32> = bound.iter().map(|v| cx.var(v)).collect();
        let nv = cx.vars.len();
        let mut bset = vec![false; nv];
        for &v in &blist {
            bset[v as usize] = true;
        }
        let mut rset = vec![false; nv];
        for &v in &roots {
            rset[v as usize] = true;
        }
        let mut roots_on = !roots.is_empty();
        let tb = |bs: &[bool], t: u32| t & KC != 0 || bs[t as usize];
        let cost = |bs: &[bool], ron: bool, c: &CItem| -> u64 {
            if !c.pos {
                return if c.req.iter().all(|&v| bs[v as usize]) { 1 } else { MAX_COST };
            }
            if !ron && c.simple {
                if !tb(bs, c.id) {
                    return MAX_COST;
                }
                let r = if tb(bs, c.attr) { if c.attr_str { c.attr_multi } else { 1 } } else { 8 };
                if tb(bs, c.val) { r } else { r * 8 }
            } else {
                let cov = |f: &(bool, V2)| f.0 || f.1.iter().any(|&x| bs[x as usize] || (ron && rset[x as usize]));
                if !cov(&c.cov[0]) {
                    return MAX_COST;
                }
                let r = if cov(&c.cov[1]) { 1 } else { 8 };
                if cov(&c.cov[2]) { r } else { r * 8 }
            }
        };
        let greater = |a: &CItem, b: &CItem| -> bool {
            a.pos && b.pos && (a.rank_attr < b.rank_attr || (a.rank_attr == b.rank_attr && a.rank_val < b.rank_val))
        };
        // (`has_multiple_same_attr_conds`: the remaining positive conditions of each
        // (identifier, attribute) pair are counted, not scanned)
        let mut group: Vec<u32> = vec![u32::MAX; items.len()];
        let mut gcount: Vec<u32> = vec![];
        {
            let mut gix: crate::kernel::fx::FxMap<(u32, u32), u32> = Default::default();
            for (k, q) in items.iter().enumerate() {
                if let (true, Some(i), Some(a)) = (q.pos, q.id_eq, q.attr_eq) {
                    let g = *gix.entry((i, a)).or_insert_with(|| {
                        gcount.push(0);
                        gcount.len() as u32 - 1
                    });
                    group[k] = g;
                    gcount[g as usize] += 1;
                }
            }
        }
        let same_attr_many = |gcount: &[u32], k: usize| -> bool {
            let c = &items[k];
            c.pos && c.id_eq.is_some() && c.attr_str && gcount[group[k] as usize] > 1
        };
        let bind_age = |bl: &[u32], c: &CItem| -> u64 {
            match c.id_eq {
                Some(v) if c.pos && v & KC == 0 => match bl.iter().rposition(|&x| x == v) {
                    Some(i) => (bl.len() - 1 - i) as u64,
                    None => MAX_COST,
                },
                _ => MAX_COST,
            }
        };
        // (each condition's cost is kept until a variable it tests becomes bound, so a chunk
        // of thousands of conditions is ordered without costing every condition each step)
        // (flat: the conditions of variable v are var_list[var_at[v]..var_at[v + 1]])
        let each_var = |c: &CItem, f: &mut dyn FnMut(u32)| {
            for v in [c.id, c.attr, c.val] {
                f(v);
            }
            for fl in &c.cov {
                for &v in &fl.1 {
                    f(v);
                }
            }
            for &v in &c.req {
                f(v);
            }
        };
        let mut var_at: Vec<u32> = vec![0; nv + 1];
        let mut last: Vec<u32> = vec![u32::MAX; nv];
        for (k, c) in items.iter().enumerate() {
            each_var(c, &mut |v| {
                if v & KC == 0 && (v as usize) < nv && last[v as usize] != k as u32 {
                    last[v as usize] = k as u32;
                    var_at[v as usize + 1] += 1;
                }
            });
        }
        for v in 0..nv {
            var_at[v + 1] += var_at[v];
        }
        let mut var_list: Vec<u32> = vec![0; var_at[nv] as usize];
        {
            let mut fill: Vec<u32> = var_at[..nv].to_vec();
            last.iter_mut().for_each(|x| *x = u32::MAX);
            for (k, c) in items.iter().enumerate() {
                each_var(c, &mut |v| {
                    if v & KC == 0 && (v as usize) < nv && last[v as usize] != k as u32 {
                        last[v as usize] = k as u32;
                        var_list[fill[v as usize] as usize] = k as u32;
                        fill[v as usize] += 1;
                    }
                });
            }
        }
        let var_items = |v: u32| &var_list[var_at[v as usize] as usize..var_at[v as usize + 1] as usize];
        // (the remaining conditions sit in buckets by cost, kept up to date as variables
        // become bound; the rest's order is the conditions' order, and Soar's tie list is
        // that order reversed)
        use std::cmp::Reverse;
        #[derive(Default)]
        struct Bucket {
            all: std::collections::BTreeSet<u32>,
            neg: std::collections::BTreeSet<u32>,
            pos: std::collections::BTreeSet<(Reverse<u64>, Reverse<u64>, Reverse<u32>)>,
        }
        // (a rule of a few dozen conditions keeps no buckets: each step scans the costs)
        let flat = items.len() <= FLAT_MAX;
        let mut buckets: std::collections::BTreeMap<u64, Bucket> = Default::default();
        let put = |buckets: &mut std::collections::BTreeMap<u64, Bucket>, k: usize, c: u64| {
            if flat {
                return;
            }
            let b = buckets.entry(c).or_default();
            b.all.insert(k as u32);
            let it = &items[k];
            if it.pos {
                b.pos.insert((Reverse(it.rank_attr), Reverse(it.rank_val), Reverse(k as u32)));
            } else {
                b.neg.insert(k as u32);
            }
        };
        let take = |buckets: &mut std::collections::BTreeMap<u64, Bucket>, k: usize, c: u64| {
            if flat {
                return;
            }
            if let Some(b) = buckets.get_mut(&c) {
                b.all.remove(&(k as u32));
                let it = &items[k];
                if it.pos {
                    b.pos.remove(&(Reverse(it.rank_attr), Reverse(it.rank_val), Reverse(k as u32)));
                } else {
                    b.neg.remove(&(k as u32));
                }
                if b.all.is_empty() {
                    buckets.remove(&c);
                }
            }
        };
        let mut cc: Vec<u64> = vec![0; items.len()];
        for k in 0..items.len() {
            cc[k] = cost(&bset, roots_on, &items[k]);
            put(&mut buckets, k, cc[k]);
        }
        let mut aff: Vec<u32> = vec![0; items.len()];
        let mut done: Vec<u32> = vec![0; items.len()];
        let mut in_rest: Vec<bool> = vec![true; items.len()];
        let mut stamp = 0u32;
        let mut out_ix: Vec<usize> = vec![];
        let mut set: Vec<usize> = vec![];
        let mut newly: Vec<u32> = vec![];
        let mut ties: Vec<usize> = vec![];
        let mut add: Vec<u32> = vec![];
        let mut direct: Option<usize>;
        loop {
            direct = None;
            // (the cheapest cost and its conditions, in condition order)
            ties.clear();
            let min_c = if flat {
                let mut m = u64::MAX;
                for x in 0..items.len() {
                    if in_rest[x] {
                        if cc[x] < m {
                            m = cc[x];
                            ties.clear();
                        }
                        if cc[x] == m {
                            ties.push(x);
                        }
                    }
                }
                if ties.is_empty() {
                    break;
                }
                m
            } else {
                match buckets.iter().next() {
                    Some((&c, b)) => {
                        if b.all.len() > 1 && c <= 1 {
                            // (as below, from the bucket's own sets)
                            direct = Some(match b.neg.iter().next_back() {
                                Some(&x) => x as usize,
                                None => b.pos.iter().next().unwrap().2 .0 as usize,
                            });
                        } else {
                            ties.extend(b.all.iter().map(|&x| x as usize));
                        }
                        c
                    }
                    None => break,
                }
            };
            // `choose`
            let k = if let Some(k) = direct {
                k
            } else if ties.len() == 1 {
                ties[0]
            } else if min_c <= 1 {
                // (the first negation in the tie list, else its positive condition of the
                // greatest canonical rank)
                match ties.iter().rev().find(|&&x| !items[x].pos) {
                    Some(&x) => x,
                    None => *ties.iter().max_by_key(|&&x| (items[x].rank_attr, items[x].rank_val, x)).unwrap(),
                }
            } else {
                set.clear();
                set.extend(ties.iter().rev().copied());
                let mut acc: Option<(usize, u64)> = None;
                for &me in &set {
                    // (the cheapest other condition once this one's variables are bound: the
                    // conditions that test a newly bound variable are costed again; the rest
                    // keep their costs, the least of which is the tie's own unless every other
                    // tie was costed again)
                    newly.clear();
                    stamp += 1;
                    for &v in &items[me].vars {
                        if !bset[v as usize] {
                            bset[v as usize] = true;
                            newly.push(v);
                            for &x in var_items(v) {
                                aff[x as usize] = stamp;
                            }
                        }
                    }
                    let mut m = MAX_COST + 1;
                    for &v in &newly {
                        for &x in var_items(v) {
                            let x = x as usize;
                            if x != me && in_rest[x] && done[x] != stamp {
                                done[x] = stamp;
                                m = m.min(cost(&bset, roots_on, &items[x]));
                            }
                        }
                    }
                    if m > min_c {
                        if set.iter().any(|&t| t != me && aff[t] != stamp) {
                            m = min_c;
                        } else {
                            if flat {
                                for x in 0..items.len() {
                                    if in_rest[x] && cc[x] < m && x != me && aff[x] != stamp {
                                        m = cc[x];
                                    }
                                }
                            } else {
                                'scan: for (&c, bk) in buckets.iter() {
                                    if c >= m {
                                        break;
                                    }
                                    for &x in bk.all.iter() {
                                        let x = x as usize;
                                        if x != me && aff[x] != stamp {
                                            m = c;
                                            break 'scan;
                                        }
                                    }
                                }
                            }
                        }
                    }
                    for &v in &newly {
                        bset[v as usize] = false;
                    }
                    let c = m;
                    acc = match acc {
                        None => Some((me, c)),
                        Some((bk, bc)) => {
                            let (cj, cb) = (&items[me], &items[bk]);
                            if c < bc {
                                Some((me, c))
                            } else if c == bc && cj.pos && cb.pos && {
                                // `look_better`
                                let use_age = same_attr_many(&gcount, me) || same_attr_many(&gcount, bk);
                                let an = if use_age { bind_age(&blist, cj) } else { 0 };
                                let ao = if use_age { bind_age(&blist, cb) } else { 0 };
                                an < ao || (an == ao && greater(cb, cj))
                            } {
                                Some((me, c))
                            } else {
                                Some((bk, bc))
                            }
                        }
                    };
                }
                acc.map(|x| x.0).unwrap_or(set[0])
            };
            take(&mut buckets, k, cc[k]);
            in_rest[k] = false;
            if group[k] != u32::MAX {
                gcount[group[k] as usize] -= 1;
            }
            out_ix.push(k);
            add.clear();
            add.extend(items[k].vars.iter().copied().filter(|&v| !bset[v as usize]));
            for &v in &add {
                bset[v as usize] = true;
            }
            let all_again = roots_on && roots.iter().all(|&r| bset[r as usize]);
            if all_again {
                roots_on = false;
                for x in 0..items.len() {
                    if in_rest[x] {
                        let c = cost(&bset, roots_on, &items[x]);
                        if c != cc[x] {
                            take(&mut buckets, x, cc[x]);
                            cc[x] = c;
                            put(&mut buckets, x, c);
                        }
                    }
                }
            } else {
                stamp += 1;
                for &v in &add {
                    for &x in var_items(v) {
                        let x = x as usize;
                        if in_rest[x] && done[x] != stamp {
                            done[x] = stamp;
                            let c = cost(&bset, roots_on, &items[x]);
                            if c != cc[x] {
                                take(&mut buckets, x, cc[x]);
                                cc[x] = c;
                                put(&mut buckets, x, c);
                            }
                        }
                    }
                }
            }
            blist.extend_from_slice(&add);
        }
        let mut slots: Vec<Option<Item>> = rest.into_iter().map(Some).collect();
        let mut acc = acc;
        for k in out_ix {
            acc.push(slots[k].take().unwrap());
        }
        acc
    }

    /// `placeField`.
    pub fn place_field(bound: &[IStr], saved: &[(Term, STest)], t: &Test) -> (Test, Vec<(Term, STest)>) {
        let e = match eq_term(t) {
            None => return (t.clone(), saved.to_vec()),
            Some(e) => e,
        };
        let mut t = t.clone();
        let mut keep = Vec::new();
        let add = |t: &mut Test, x: STest| {
            if !t.contains(&x) {
                t.push(x)
            }
        };
        for (sv, st) in saved {
            match st {
                STest::Rel(r, rf) => {
                    if e == *sv && (term_bound(bound, rf) || rf == sv) {
                        add(&mut t, st.clone());
                    } else if *rf == e && (term_bound(bound, sv) || rf == sv) {
                        add(&mut t, STest::Rel(rel_inv(*r), sv.clone()));
                    } else {
                        keep.push((sv.clone(), st.clone()));
                    }
                }
                STest::LtiRel(b, rf) => {
                    if e == *sv && (term_bound(bound, rf) || rf == sv) {
                        add(&mut t, st.clone());
                    } else if *rf == e && (term_bound(bound, sv) || rf == sv) {
                        add(&mut t, STest::LtiRel(*b, sv.clone()));
                    } else {
                        keep.push((sv.clone(), st.clone()));
                    }
                }
                st => {
                    if e == *sv {
                        add(&mut t, st.clone());
                    } else {
                        keep.push((sv.clone(), st.clone()));
                    }
                }
            }
        }
        (t, keep)
    }

    /// A term's hash (never 0), for a quick filter before comparing terms.
    fn term_key(t: &Term) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = crate::kernel::fx::FxHasher::default();
        t.hash(&mut h);
        h.finish() | 1
    }

    /// `place_field` with the saved tests updated in place (`keys` = each saved test's
    /// term and referent keys, 0 for no referent).
    fn place_field_mut(bound: &[IStr], saved: &mut Vec<(Term, STest)>, keys: &mut Vec<(u64, u64)>, t: Test) -> Test {
        if saved.is_empty() {
            return t;
        }
        let e = match eq_term(&t) {
            None => return t,
            Some(e) => e,
        };
        let ek = term_key(&e);
        let mut t = t;
        let add = |t: &mut Test, x: STest| {
            if !t.contains(&x) {
                t.push(x)
            }
        };
        // 0 keep, 1 add as is, 2 add with the referent swapped (inverted relation)
        let mut i = 0;
        while i < saved.len() {
            let (svk, rfk) = keys[i];
            if svk != ek && rfk != ek {
                i += 1;
                continue;
            }
            let (sv, st) = &saved[i];
            let how = match st {
                STest::Rel(_, rf) | STest::LtiRel(_, rf) => {
                    if e == *sv && (term_bound(bound, rf) || rf == sv) {
                        1
                    } else if *rf == e && (term_bound(bound, sv) || rf == sv) {
                        2
                    } else {
                        0
                    }
                }
                _ => {
                    if e == *sv {
                        1
                    } else {
                        0
                    }
                }
            };
            if how == 0 {
                i += 1;
                continue;
            }
            let (sv, st) = saved.remove(i);
            keys.remove(i);
            match (how, st) {
                (2, STest::Rel(r, _)) => add(&mut t, STest::Rel(rel_inv(r), sv)),
                (2, STest::LtiRel(b, _)) => add(&mut t, STest::LtiRel(b, sv)),
                (_, st) => add(&mut t, st),
            }
        }
        t
    }

    /// `restore`.
    pub fn restore(saved: Vec<(Term, STest)>, ps: Vec<(usize, Pat)>) -> Vec<(usize, Pat)> {
        let mut out = Vec::with_capacity(ps.len());
        let mut bound: Vec<IStr> = vec![];
        let mut saved = saved;
        let mut keys: Vec<(u64, u64)> = saved
            .iter()
            .map(|(sv, st)| {
                let rk = match st {
                    STest::Rel(_, rf) | STest::LtiRel(_, rf) => term_key(rf),
                    _ => 0,
                };
                (term_key(sv), rk)
            })
            .collect();
        for (i, p) in ps {
            let push_vars = |bound: &mut Vec<IStr>, t: &Test| {
                for s in t {
                    if let STest::Var(v) = s {
                        bound.push(v.clone());
                    }
                }
            };
            let it = place_field_mut(&bound, &mut saved, &mut keys, p.id);
            push_vars(&mut bound, &it);
            let at = place_field_mut(&bound, &mut saved, &mut keys, p.attr);
            push_vars(&mut bound, &at);
            let vt = place_field_mut(&bound, &mut saved, &mut keys, p.val);
            push_vars(&mut bound, &vt);
            out.push((i, Pat { id: it, attr: at, val: vt, acc: p.acc, goal: p.goal }));
        }
        out
    }

    /// `stripTests`, with `saved` kept in reverse (Lean's head is the end of the vector).
    fn strip_tests_rev(saved: &mut Vec<(Term, STest)>, dummy: impl FnOnce() -> String, t: Test) -> Test {
        match eq_term(&t) {
            None => {
                if t.is_empty() {
                    t
                } else {
                    let dummy: IStr = dummy().into();
                    for st in t {
                        saved.push((Term::Var(dummy.clone()), st));
                    }
                    smallvec::smallvec![STest::Var(dummy)]
                }
            }
            Some(e) => {
                if t.iter().all(|st| matches!(st, STest::Var(_) | STest::Const(_))) {
                    return t;
                }
                let mut kept = Vec::new();
                for st in t {
                    match st {
                        STest::Var(_) | STest::Const(_) => kept.push(st),
                        st => saved.push((e.clone(), st)),
                    }
                }
                crate::syntax::Test::from_vec(kept)
            }
        }
    }

    pub fn is_dummy_var(v: &str) -> bool {
        v.starts_with('·')
    }

    pub fn strip_pats(pos: Vec<(usize, Pat)>) -> (Vec<(Term, STest)>, Vec<(usize, Pat)>) {
        let mut saved = Vec::new();
        let mut out = Vec::with_capacity(pos.len());
        for (i, p) in pos {
            let it = strip_tests_rev(&mut saved, || format!("·{}i", i), p.id);
            let at = strip_tests_rev(&mut saved, || format!("·{}a", i), p.attr);
            let vt = strip_tests_rev(&mut saved, || format!("·{}v", i), p.val);
            out.push((i, Pat { id: it, attr: at, val: vt, acc: p.acc, goal: p.goal }));
        }
        saved.reverse();
        (saved, out)
    }

    pub fn dummy_refs(p: &Pat) -> Vec<IStr> {
        fields(p)
            .filter_map(|st| match st {
                STest::Rel(_, Term::Var(d)) | STest::LtiRel(_, Term::Var(d)) => {
                    if is_dummy_var(d) { Some(d.clone()) } else { None }
                }
                _ => None,
            })
            .collect()
    }

    pub fn drop_dummies(mut ps: Vec<(usize, Pat)>) -> Vec<(usize, Pat)> {
        let has = |t: &Test| t.iter().any(|st| matches!(st, STest::Var(d) if is_dummy_var(d)));
        if !ps.iter().any(|(_, p)| has(&p.id) || has(&p.attr) || has(&p.val)) {
            return ps;
        }
        let refs: Vec<IStr> = ps.iter().flat_map(|x| dummy_refs(&x.1)).collect();
        let keep = |st: &STest| match st {
            STest::Var(d) => !is_dummy_var(d) || refs.contains(d),
            _ => true,
        };
        for (_, p) in ps.iter_mut() {
            p.id.retain(|x| keep(x));
            p.attr.retain(|x| keep(x));
            p.val.retain(|x| keep(x));
        }
        ps
    }

    /// `build_items` taking the simplified patterns over.
    pub fn build_items_owned(simp: Vec<(usize, Pat)>, pos_vars: &[IStr], cs: &[Cond]) -> Vec<Item> {
        let mut items = Vec::new();
        let mut it = simp.into_iter();
        for (idx, c) in cs.iter().enumerate() {
            match c {
                Cond::Pos(_) => {
                    if let Some((i, p)) = it.next() {
                        items.push(Item::Pos(i, p));
                    }
                }
                c => {
                    let all = c.pats();
                    let vs: Vec<IStr> = all
                        .iter()
                        .flat_map(|q| {
                            let mut v = eq_vars(q);
                            v.extend(use_vars(q));
                            v
                        })
                        .filter(|v| pos_vars.contains(v))
                        .collect();
                    items.push(Item::Neg(lean::erase_dups(&vs), idx));
                }
            }
        }
        items
    }

    pub fn build_items(simp: &[(usize, Pat)], pos_vars: &[IStr], cs: &[Cond]) -> Vec<Item> {
        let mut items = Vec::new();
        let mut k = 0;
        for (idx, c) in cs.iter().enumerate() {
            match c {
                Cond::Pos(_) => {
                    if let Some((i, p)) = simp.get(k) {
                        items.push(Item::Pos(*i, p.clone()));
                        k += 1;
                    }
                }
                c => {
                    let all = c.pats();
                    let vs: Vec<IStr> = all
                        .iter()
                        .flat_map(|q| {
                            let mut v = eq_vars(q);
                            v.extend(use_vars(q));
                            v
                        })
                        .filter(|v| pos_vars.contains(v))
                        .collect();
                    items.push(Item::Neg(lean::erase_dups(&vs), idx));
                }
            }
        }
        items
    }
}

/// `soarCondOrder`.
pub fn soar_cond_order(rank: &dyn Fn(&Sym) -> u64, multi: &[(String, u64)], cs: &[Cond]) -> Vec<(Option<usize>, Cond)> {
    soar_cond_order_owned(rank, multi, cs.to_vec())
}

/// `soarCondOrder`, taking the conditions.
pub fn soar_cond_order_owned(rank: &dyn Fn(&Sym) -> u64, multi: &[(String, u64)], mut cs: Vec<Cond>) -> Vec<(Option<usize>, Cond)> {
    use reorder::*;
    // (the positive patterns move out; `build_items_owned` reads only the others)
    let pos: Vec<(usize, Pat)> = cs
        .iter_mut()
        .filter_map(|c| match c {
            Cond::Pos(p) => Some(std::mem::replace(p, Pat { id: smallvec::smallvec![], attr: smallvec::smallvec![], val: smallvec::smallvec![], acc: false, goal: false })),
            _ => None,
        })
        .enumerate()
        .collect();
    let (saved, simp) = strip_pats(pos);
    let var_of = |t: &Test| match eq_term(t) {
        Some(Term::Var(v)) => Some(v),
        _ => None,
    };
    let val_vars: Vec<IStr> = simp.iter().filter_map(|(_, p)| var_of(&p.val)).collect();
    let ids: Vec<IStr> = simp.iter().filter_map(|(_, p)| var_of(&p.id)).collect();
    let roots0: Vec<IStr> = lean::erase_dups(&ids).into_iter().filter(|v| !val_vars.contains(v)).collect();
    let roots: Vec<IStr> = if roots0.is_empty() {
        simp.iter().find(|(_, p)| p.goal).and_then(|(_, p)| var_of(&p.id)).into_iter().collect()
    } else {
        roots0
    };
    let pos_vars: Vec<IStr> = simp.iter().flat_map(|(_, p)| eq_vars(p)).collect();
    let items = build_items_owned(simp, &pos_vars, &cs);
    let ordered = order(rank, multi, roots, vec![], items, vec![]);
    // (the order as positions; the positive patterns move on to `restore`)
    let mut seq: Vec<(bool, usize)> = Vec::with_capacity(ordered.len());
    let mut ps: Vec<(usize, Pat)> = Vec::new();
    for it in ordered {
        match it {
            Item::Pos(i, p) => {
                seq.push((true, i));
                ps.push((i, p));
            }
            Item::Neg(_, k) => seq.push((false, k)),
        }
    }
    let restored = drop_dummies(restore(saved, ps));
    let mut by_ix: Vec<Option<Pat>> = Vec::new();
    for (i, p) in restored {
        if by_ix.len() <= i {
            by_ix.resize(i + 1, None);
        }
        if by_ix[i].is_none() {
            by_ix[i] = Some(p);
        }
    }
    seq.into_iter()
        .filter_map(|(is_pos, k)| {
            if is_pos {
                by_ix.get_mut(k).and_then(|x| x.take()).map(|p| (Some(k), Cond::Pos(p)))
            } else {
                cs.get_mut(k).map(|c| (None, std::mem::replace(c, Cond::Neg(vec![]))))
            }
        })
        .collect()
}

/// `soarOrder`.
pub fn soar_order(rank: &dyn Fn(&Sym) -> u64, multi: &[(String, u64)], cs: &[Cond]) -> Vec<(usize, Pat)> {
    soar_cond_order(rank, multi, cs)
        .into_iter()
        .filter_map(|(i, c)| match (i, c) {
            (Some(i), Cond::Pos(p)) => Some((i, p)),
            _ => None,
        })
        .collect()
}

// ---------------------------------------------------------------------------------------
// Condition helpers from Soar/Cycle.lean

fn rete_merges(p: &Pat, q: &Pat) -> bool {
    p.goal
        && p.attr.len() == 1
        && matches!(&p.attr[0], STest::Const(Sym::Str(a)) if a == "type")
        && p.val.len() == 1
        && matches!(&p.val[0], STest::Const(Sym::Str(v)) if v == "state")
        && q.id == p.id
}

/// `reteConds`, taking the conditions.
pub fn rete_conds_owned(cs: Vec<Cond>) -> Vec<Cond> {
    let mut out = Vec::with_capacity(cs.len());
    let mut it = cs.into_iter().peekable();
    while let Some(c) = it.next() {
        if let (Cond::Pos(p), Some(Cond::Pos(q))) = (&c, it.peek()) {
            if rete_merges(p, q) {
                if let Some(Cond::Pos(q)) = it.next() {
                    out.push(Cond::Pos(Pat { goal: true, ..q }));
                }
                continue;
            }
        }
        out.push(c);
    }
    out
}

/// `reteConds`.
pub fn rete_conds(cs: &[Cond]) -> Vec<Cond> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < cs.len() {
        if let (Cond::Pos(p), Some(Cond::Pos(q))) = (&cs[i], cs.get(i + 1)) {
            if p.goal
                && p.attr[..] == [STest::Const(Sym::str("type"))]
                && p.val[..] == [STest::Const(Sym::str("state"))]
                && q.id == p.id
            {
                out.push(Cond::Pos(Pat { goal: true, ..q.clone() }));
                i += 2;
                continue;
            }
        }
        out.push(cs[i].clone());
        i += 1;
    }
    out
}

/// `Pat.dropLti`.
pub fn drop_lti(p: &Pat) -> Pat {
    let f = |t: &Test| -> Test { t.iter().filter(|s| !matches!(s, STest::Lti(_) | STest::LtiRel(..))).cloned().collect() };
    Pat { id: f(&p.id), attr: f(&p.attr), val: f(&p.val), ..p.clone() }
}

/// `reteAssign`.
pub fn rete_assign(rs: &[Pat], qs: &[Pat]) -> Vec<Option<usize>> {
    let norm = |p: &Pat| Pat { goal: false, ..drop_lti(p) };
    let strip = |p: &Pat| {
        let f = |t: &Test| -> Test { t.iter().filter(|s| !matches!(s, STest::Rel(..) | STest::LtiRel(..))).cloned().collect() };
        Pat { id: f(&p.id), attr: f(&p.attr), val: f(&p.val), ..p.clone() }
    };
    let qn: Vec<Pat> = qs.iter().map(norm).collect();
    let qst: Vec<Pat> = qn.iter().map(strip).collect();
    let mut out = Vec::new();
    let mut taken: Vec<usize> = Vec::new();
    for r in rs {
        let r = norm(r);
        let pick = qn
            .iter()
            .enumerate()
            .find(|(i, q)| !taken.contains(i) && **q == r)
            .map(|(i, _)| i)
            .or_else(|| {
                let sr = strip(&r);
                qst.iter().enumerate().find(|(i, q)| !taken.contains(i) && **q == sr).map(|(i, _)| i)
            });
        out.push(pick);
        if let Some(i) = pick {
            taken.push(i);
        }
    }
    out
}

/// `Production.usesLti`.
pub fn uses_lti(p: &Production) -> bool {
    p.conds.iter().any(|c| c.pats().iter().any(|q| fields(q).any(|s| matches!(s, STest::Lti(_) | STest::LtiRel(..)))))
}

/// `Production.usesOrd`.
pub fn uses_ord(p: &Production) -> bool {
    p.conds.iter().any(|c| {
        c.pats().iter().any(|q| {
            fields(q).any(|s| matches!(s, STest::Rel(r, _) if matches!(r, RelOp::Lt | RelOp::Gt | RelOp::Le | RelOp::Ge)))
        })
    })
}
