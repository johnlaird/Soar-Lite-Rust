//! Preference memory and the decision procedure (Lean `Soar/Prefs.lean`).

use crate::sym::Sym;
use crate::syntax::PrefKind;

/// A preference for the operator of a state.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Pref {
    pub state: u64,
    pub op: Sym,
    pub kind: PrefKind,
    pub other: Option<Sym>,
    pub num: Option<Sym>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Impasse {
    Tie,
    Conflict,
    ConstraintFailure,
    StateNoChange,
    OperatorNoChange,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Decision {
    Winner(Sym),
    Impasse(Impasse, Vec<Sym>),
}

/// `dedup`: remove duplicates, keeping the last occurrence.
pub fn dedup(l: &[Sym]) -> Vec<Sym> {
    let mut out = Vec::new();
    for (i, x) in l.iter().enumerate() {
        if !l[i + 1..].contains(x) {
            out.push(x.clone());
        }
    }
    out
}

pub fn has(ps: &[Pref], k: PrefKind, o: &Sym) -> bool {
    ps.iter().any(|p| p.kind == k && &p.op == o)
}

pub fn has_bin(ps: &[Pref], k: PrefKind, o: &Sym, o2: &Sym) -> bool {
    ps.iter().any(|p| p.kind == k && &p.op == o && p.other.as_ref() == Some(o2))
}

pub fn worse_than(ps: &[Pref], o: &Sym, o2: &Sym) -> bool {
    o != o2 && (has_bin(ps, PrefKind::Better, o2, o) || has_bin(ps, PrefKind::Worse, o, o2))
}

/// `opsOf`: operators with a preference of kind `k`, first occurrence order.
pub fn ops_of(ps: &[Pref], k: PrefKind) -> Vec<Sym> {
    let mut l: Vec<Sym> = ps.iter().filter(|p| p.kind == k).map(|p| p.op.clone()).collect();
    l.reverse();
    let mut d = dedup(&l);
    d.reverse();
    d
}

pub fn mutually_indifferent(ps: &[Pref], cs: &[Sym]) -> bool {
    cs.iter().all(|o| {
        has(ps, PrefKind::UnaryIndiff, o)
            || has(ps, PrefKind::NumericIndiff, o)
            || cs.iter().all(|o2| {
                o2 == o
                    || has_bin(ps, PrefKind::BinaryIndiff, o, o2)
                    || has_bin(ps, PrefKind::BinaryIndiff, o2, o)
            })
    })
}

pub fn required(ps: &[Pref]) -> Vec<Sym> {
    ops_of(ps, PrefKind::Require)
}
pub fn acceptables(ps: &[Pref]) -> Vec<Sym> {
    ops_of(ps, PrefKind::Acceptable)
}
pub fn after_reject(ps: &[Pref]) -> Vec<Sym> {
    acceptables(ps)
        .into_iter()
        .filter(|o| !has(ps, PrefKind::Prohibit, o))
        .filter(|o| !has(ps, PrefKind::Reject, o))
        .collect()
}
pub fn after_better_worse(ps: &[Pref], c: &[Sym]) -> Vec<Sym> {
    c.iter().filter(|o| !c.iter().any(|o2| worse_than(ps, o, o2))).cloned().collect()
}
pub fn after_best(ps: &[Pref], c: &[Sym]) -> Vec<Sym> {
    let f: Vec<Sym> = c.iter().filter(|o| has(ps, PrefKind::Best, o)).cloned().collect();
    if f.is_empty() { c.to_vec() } else { f }
}
pub fn after_worst(ps: &[Pref], c: &[Sym]) -> Vec<Sym> {
    let f: Vec<Sym> = c.iter().filter(|o| !has(ps, PrefKind::Worst, o)).cloned().collect();
    if f.is_empty() { c.to_vec() } else { f }
}

fn stage5<F: FnMut(&[Sym]) -> Sym>(choose: &mut F, ps: &[Pref], c5: Vec<Sym>) -> Decision {
    match c5.len() {
        0 => Decision::Impasse(Impasse::StateNoChange, vec![]),
        1 => Decision::Winner(c5[0].clone()),
        _ => {
            if mutually_indifferent(ps, &c5) {
                Decision::Winner(choose(&c5))
            } else {
                Decision::Impasse(Impasse::Tie, c5)
            }
        }
    }
}
fn stage4<F: FnMut(&[Sym]) -> Sym>(choose: &mut F, ps: &[Pref], c4: Vec<Sym>) -> Decision {
    match c4.len() {
        0 => Decision::Impasse(Impasse::StateNoChange, vec![]),
        1 => Decision::Winner(c4[0].clone()),
        _ => stage5(choose, ps, after_worst(ps, &c4)),
    }
}
fn stage3<F: FnMut(&[Sym]) -> Sym>(choose: &mut F, ps: &[Pref], c2: Vec<Sym>) -> Decision {
    let c3 = after_better_worse(ps, &c2);
    match c3.len() {
        0 => Decision::Impasse(Impasse::Conflict, c2),
        1 => Decision::Winner(c3[0].clone()),
        _ => stage4(choose, ps, after_best(ps, &c3)),
    }
}
fn stage2<F: FnMut(&[Sym]) -> Sym>(choose: &mut F, ps: &[Pref]) -> Decision {
    let c2 = after_reject(ps);
    match c2.len() {
        0 => Decision::Impasse(Impasse::StateNoChange, vec![]),
        1 => Decision::Winner(c2[0].clone()),
        _ => stage3(choose, ps, c2),
    }
}

/// `resolve`: preference resolution ([Man] §2.4.2). `choose` picks among mutually
/// indifferent candidates.
pub fn resolve<F: FnMut(&[Sym]) -> Sym>(mut choose: F, ps: &[Pref]) -> Decision {
    let r = required(ps);
    match r.len() {
        1 => {
            if has(ps, PrefKind::Prohibit, &r[0]) {
                Decision::Impasse(Impasse::ConstraintFailure, r)
            } else {
                Decision::Winner(r[0].clone())
            }
        }
        0 => stage2(&mut choose, ps),
        _ => Decision::Impasse(Impasse::ConstraintFailure, r),
    }
}

/// `oskEquiv`.
pub fn osk_equiv(p: &Pref, q: &Pref) -> bool {
    let bw = |k: PrefKind| k == PrefKind::Better || k == PrefKind::Worse;
    if bw(p.kind) && bw(q.kind) {
        if p.kind == q.kind {
            p.op == q.op && p.other == q.other
        } else {
            Some(&p.op) == q.other.as_ref() && p.other.as_ref() == Some(&q.op)
        }
    } else if p.kind == PrefKind::BinaryIndiff && q.kind == PrefKind::BinaryIndiff {
        (p.op == q.op && p.other == q.other)
            || (Some(&p.op) == q.other.as_ref() && p.other.as_ref() == Some(&q.op))
    } else {
        p.op == q.op && p.kind == q.kind
    }
}

/// `oskAdd`.
pub fn osk_add<A: PartialEq + Clone>(unique: bool, acc: &mut Vec<(Pref, A)>, x: &(Pref, A)) {
    if acc.iter().any(|y| (y.0 == x.0 && y.1 == x.1) || (unique && osk_equiv(&y.0, &x.0))) {
        return;
    }
    acc.push(x.clone());
}

fn add_all<A: PartialEq + Clone>(u: bool, acc: &mut Vec<(Pref, A)>, xs: &[(Pref, A)]) {
    for x in xs {
        osk_add(u, acc, x);
    }
}

/// `oskSelect`: the operator selection knowledge for the selection of `w`.
pub fn osk_select<A: PartialEq + Clone>(objs: &[(Pref, A)], w: &Sym) -> Vec<(Pref, A)> {
    let ps: Vec<Pref> = objs.iter().map(|x| x.0.clone()).collect();
    let ps = &ps[..];
    let of = |k: PrefKind| -> Vec<(Pref, A)> { objs.iter().filter(|x| x.0.kind == k).cloned().collect() };
    if !required(ps).is_empty() {
        return vec![];
    }
    let mut o = Vec::new();
    let mut pr = of(PrefKind::Prohibit);
    pr.extend(of(PrefKind::Reject));
    add_all(true, &mut o, &pr);
    let c2 = after_reject(ps);
    if c2.len() <= 1 {
        return o;
    }
    let c3 = after_better_worse(ps, &c2);
    let better = of(PrefKind::Better);
    let worse = of(PrefKind::Worse);
    for c in &c3 {
        let mut xs: Vec<(Pref, A)> = better.iter().filter(|x| &x.0.op == c).cloned().collect();
        xs.extend(worse.iter().filter(|x| x.0.other.as_ref() == Some(c)).cloned());
        add_all(true, &mut o, &xs);
    }
    if c3.len() <= 1 {
        return o;
    }
    let c4 = after_best(ps, &c3);
    let best = of(PrefKind::Best);
    for c in &c3 {
        if has(ps, PrefKind::Best, c) {
            let xs: Vec<(Pref, A)> = best.iter().filter(|x| &x.0.op == c).cloned().collect();
            add_all(true, &mut o, &xs);
        }
    }
    if c4.len() <= 1 {
        return o;
    }
    let c5 = after_worst(ps, &c4);
    if c4.iter().any(|c| !has(ps, PrefKind::Worst, c)) {
        let worst = of(PrefKind::Worst);
        for c in &c4 {
            if has(ps, PrefKind::Worst, c) {
                let xs: Vec<(Pref, A)> = worst.iter().filter(|x| &x.0.op == c).cloned().collect();
                add_all(true, &mut o, &xs);
            }
        }
    }
    if c5.len() <= 1 {
        return o;
    }
    let num = |s: &Sym| has(ps, PrefKind::NumericIndiff, s);
    let bin: Vec<(Pref, A)> = of(PrefKind::BinaryIndiff)
        .into_iter()
        .filter(|x| &x.0.op == w || x.0.other.as_ref() == Some(w))
        .collect();
    if c5.iter().any(|s| num(s)) {
        let nx: Vec<(Pref, A)> = of(PrefKind::NumericIndiff).into_iter().filter(|x| &x.0.op == w).collect();
        add_all(false, &mut o, &nx);
        let bx: Vec<(Pref, A)> = bin
            .into_iter()
            .filter(|x| !num(&x.0.op) || !x.0.other.as_ref().map(|s| num(s)).unwrap_or(false))
            .collect();
        add_all(true, &mut o, &bx);
        o
    } else {
        add_all(true, &mut o, &bin);
        o
    }
}
