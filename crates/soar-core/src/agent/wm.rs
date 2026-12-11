//! Working memory and links, timetags, identifier levels, support, and instantiating a rule's
//! actions (Lean `Soar/Cycle.lean`, "Working memory and links" to "Preference memory").

use super::*;
use crate::graph::closure;
use crate::rhs::{self, RState, RhsCtx};
use crate::wmix::wme_links;

/// `dedupW`: keep the last occurrence of each element.
pub fn dedup_w(ws: &[Wme]) -> Vec<Wme> {
    let mut seen: HashSet<&Wme> = HashSet::with_capacity(ws.len());
    let mut out: Vec<Wme> = Vec::with_capacity(ws.len());
    for w in ws.iter().rev() {
        if seen.insert(w) {
            out.push(w.clone());
        }
    }
    out.reverse();
    out
}

/// `wmeIds`.
pub fn wme_ids(w: &Wme) -> Vec<u64> {
    let mut v = vec![];
    if let Sym::Id(n) = w.attr {
        v.push(n);
    }
    if let Sym::Id(n) = w.val {
        v.push(n);
    }
    v
}

/// `linkMap`: the identifiers each identifier links to (newest element's links first).
pub fn link_map<'a>(wm: impl IntoIterator<Item = &'a Wme>) -> HashMap<u64, Vec<u64>> {
    let mut m: HashMap<u64, Vec<u64>> = HashMap::new();
    for w in wm {
        let mut l = wme_links(w);
        let e = m.entry(w.id).or_default();
        l.extend(e.drain(..));
        *e = l;
    }
    m
}

/// `reach`: the identifiers reachable from `roots`.
pub fn reach<'a>(wm: impl IntoIterator<Item = &'a Wme>, roots: &[u64]) -> HashSet<u64> {
    let adj = link_map(wm);
    let n: usize = adj.values().map(|v| v.len()).sum();
    closure(|i| adj.get(&i).cloned().unwrap_or_default(), roots, 2 * n + 2 * adj.len() + 1)
}

pub fn is_op_attr(a: &Sym) -> bool {
    matches!(a, Sym::Str(s) if s == "operator")
}

/// `varLetter`.
pub fn var_letter(v: &str) -> u64 {
    match v.chars().next() {
        Some(c) => {
            let u = c.to_uppercase().next().unwrap_or(c);
            if c.is_ascii_alphabetic() && u != 'S' { u as u64 } else { 'I' as u64 }
        }
        None => 'I' as u64,
    }
}

/// `Effects`: what one instantiation does.
#[derive(Clone, Debug, Default)]
pub struct Effects {
    pub adds: Vec<Wme>,
    pub rems: Vec<Wme>,
    pub prefs: Vec<Pref>,
    pub halt: bool,
    pub out: Vec<String>,
    /// The values each `write` printed (the command line names identifiers its own way).
    pub out_parts: Vec<Vec<Sym>>,
    pub rs: Option<RState>,
    pub links: Vec<(u64, u64)>,
    pub linked_new: Vec<u64>,
    pub letters: Vec<(u64, u64)>,
    /// The letters Soar names the new identifiers with, where they differ (`ProdMeta.dot_letters`).
    pub name_letters: Vec<(u64, u64)>,
    /// What each action made, by the action's index: identifier, attribute, value, kind
    /// (to print a firing's preferences in Soar's order).
    pub keys: Vec<(usize, u64, Sym, Sym, PrefKind)>,
}

impl St {
    /// `St.raw`: the elements of working memory, linked or not.
    pub fn raw(&self) -> Vec<Wme> {
        let mut v: Vec<Wme> = Vec::with_capacity(self.arch.len() + self.input.len() + self.slots.len());
        v.extend(self.arch.iter().cloned());
        v.extend(self.input.iter().cloned());
        v.extend(self.slots.iter().map(|e| e.w.clone()));
        dedup_w(&v)
    }

    /// `St.prefLinks`.
    pub fn pref_links(&self) -> Vec<Wme> {
        let mut v = vec![];
        for p in &self.prefs {
            let e = |val: Sym| Wme { id: p.id, attr: Sym::str(""), val, acc: false, dup: 0 };
            if let Sym::Id(_) = p.val {
                v.push(e(p.val.clone()));
            }
            if let Sym::Id(a) = p.attr {
                v.push(e(Sym::Id(a)));
            }
            if let Some(Sym::Id(r)) = p.r#ref {
                v.push(e(Sym::Id(r)));
            }
        }
        v
    }

    /// `St.neverLinkedWith`.
    pub fn never_linked_with(&self, raw: &[Wme]) -> Vec<u64> {
        let mut v: Vec<u64> = raw.iter().filter(|w| !self.ever_linked.contains(&w.id)).map(|w| w.id).collect();
        v.extend(self.prefs.iter().filter(|p| !self.ever_linked.contains(&p.id)).map(|p| p.id));
        v
    }

    /// `St.neverLinked`.
    pub fn never_linked(&self) -> Vec<u64> {
        self.never_linked_with(&self.raw())
    }

    /// `St.noteLinked`.
    pub fn note_linked(&mut self) {
        let raw = self.raw();
        let pl = self.pref_links();
        let mut h = std::mem::take(&mut self.ever_linked);
        for w in raw.iter().chain(pl.iter()) {
            h.extend(wme_links(w));
        }
        for i in &self.insts {
            for w in &i.made {
                h.extend(wme_links(w));
            }
        }
        for p in &self.fresh {
            h.extend(p.link_ids());
        }
        self.ever_linked = h;
    }

    /// The identifiers `St.wm` keeps, given the raw elements.
    pub fn linked_ids(&self, raw: &[Wme]) -> HashSet<u64> {
        let pl = self.pref_links();
        let mut roots: Vec<u64> = self.goals.iter().map(|g| g.id).collect();
        roots.extend(self.never_linked_with(raw));
        reach(raw.iter().chain(pl.iter()), &roots)
    }

    /// `St.wm`: every element linked, directly or indirectly, to a state.
    pub fn wm(&self) -> Vec<Wme> {
        let raw = self.raw();
        let ids = self.linked_ids(&raw);
        raw.into_iter().filter(|w| ids.contains(&w.id)).collect()
    }

    /// The elements of working memory with timetags (Soar's `num_wmes_in_rete`: an element no
    /// longer linked to a state is out of memory, though the specification keeps it).
    pub fn wm_count(&self) -> u64 {
        let raw = self.raw();
        let ids = self.linked_ids(&raw);
        self.tt.iter().filter(|(w, _)| ids.contains(&w.id)).count() as u64
    }

    /// Working memory's size for statistics: before the first working-memory phase the
    /// elements have no timetags yet, and all of the architecture's are counted.
    pub fn wm_size(&self) -> u64 {
        if self.tt.is_empty() {
            self.arch.len() as u64
        } else {
            self.wm_count()
        }
    }

    /// `St.ttOf`: the timetag of an element (0 if none; the first entry wins).
    pub fn tt_of(&self, w: &Wme) -> u64 {
        self.tt.iter().find(|(x, _)| x == w).map(|(_, t)| *t).unwrap_or(0)
    }

    /// `St.noteSyms`.
    pub fn note_syms(&mut self, ws: &[Wme]) {
        for w in ws {
            for y in [&w.attr, &w.val] {
                if matches!(y, Sym::Id(_)) || self.sym_ix.contains_key(y) {
                    continue;
                }
                self.sym_ix.insert(y.clone(), self.sym_rank.len() as u64);
                self.sym_rank.push(y.clone());
            }
        }
    }

    /// `St.ttLast`: the last entry for an element counts.
    pub fn tt_last(&self) -> HashMap<Wme, u64> {
        let mut m = HashMap::with_capacity(self.tt.len());
        for (w, t) in &self.tt {
            m.insert(w.clone(), *t);
        }
        m
    }

    /// `St.ttMap`: the first entry for an element counts.
    pub fn tt_map(&self) -> HashMap<Wme, u64> {
        let mut m = HashMap::with_capacity(self.tt.len());
        for (w, t) in &self.tt {
            m.entry(w.clone()).or_insert(*t);
        }
        m
    }

    /// `St.retagWith`.
    pub fn retag_with(&mut self, r: &[Wme]) {
        let old = self.tt_last();
        let mut n = self.t_next;
        let mut tt = Vec::with_capacity(r.len());
        let mut new = vec![];
        for w in r {
            match old.get(w) {
                Some(t) => tt.push((w.clone(), *t)),
                None => {
                    tt.push((w.clone(), n));
                    n += 1;
                    new.push(w.clone());
                }
            }
        }
        self.tt = tt;
        self.t_next = n;
        self.note_syms(&new);
    }

    /// `St.retag`.
    pub fn retag(&mut self) {
        let r = self.raw();
        if self.tt.len() == r.len() && self.tt.iter().zip(r.iter()).all(|((a, _), b)| a == b) {
            return;
        }
        self.retag_with(&r);
    }

    pub fn is_goal(&self, n: u64) -> bool {
        self.goals.iter().any(|g| g.id == n)
    }

    pub fn goal_level(&self, n: u64) -> Option<u64> {
        self.goals.iter().find(|g| g.id == n).map(|g| g.level)
    }

    /// `St.idLevel`.
    pub fn id_level(&self, n: u64) -> u64 {
        if let Some(l) = self.goal_level(n) {
            return l;
        }
        if let Some(l) = self.lv.get(&n) {
            return *l;
        }
        if let Some((_, l)) = self.dc_levels.iter().find(|x| x.0 == n) {
            return *l;
        }
        1000000
    }

    /// `St.relevel`: promotion and demotion of identifiers.
    pub fn relevel(&mut self) {
        let goal_ids: HashSet<u64> = self.goals.iter().map(|g| g.id).collect();
        let mut adj: HashMap<u64, Vec<u64>> = HashMap::new();
        let add = |m: &mut HashMap<u64, Vec<u64>>, a: u64, v: &Sym| {
            if let Sym::Id(b) = v {
                if !goal_ids.contains(b) {
                    m.entry(a).or_default().insert(0, *b);
                }
            }
        };
        for w in self.raw() {
            add(&mut adj, w.id, &w.attr);
            add(&mut adj, w.id, &w.val);
        }
        for p in &self.prefs {
            add(&mut adj, p.id, &p.attr);
            add(&mut adj, p.id, &p.val);
            if let Some(r) = &p.r#ref {
                add(&mut adj, p.id, r);
            }
        }
        let fuel: usize = adj.values().map(|l| l.len()).sum::<usize>() + self.goals.len() + 1;
        let mut gs: Vec<&Goal> = self.goals.iter().collect();
        gs.sort_by_key(|g| g.level);
        let mut lv = std::mem::take(&mut self.lv);
        let mut seen = goal_ids.clone();
        for g in gs {
            // `walk` (breadth first; `fuel * 4` steps)
            let mut q: std::collections::VecDeque<u64> = std::collections::VecDeque::new();
            q.push_back(g.id);
            let mut n = fuel * 4;
            while n > 0 {
                let x = match q.pop_front() {
                    None => break,
                    Some(x) => x,
                };
                n -= 1;
                let next: Vec<u64> = adj.get(&x).map(|l| l.iter().copied().filter(|y| !seen.contains(y)).collect()).unwrap_or_default();
                for y in &next {
                    seen.insert(*y);
                }
                for y in next {
                    lv.insert(y, g.level);
                    q.push_back(y);
                }
            }
        }
        self.lv = lv;
    }

    /// `St.instLevel`: the deepest tested state.
    pub fn inst_level(&self, ws: &[Wme]) -> u64 {
        ws.iter().filter_map(|w| self.goal_level(w.id)).fold(1, u64::max)
    }

    /// `St.deepestGoal`.
    pub fn deepest_goal(&self, ws: &[Wme]) -> Option<u64> {
        let lvl = self.inst_level(ws);
        self.goals.iter().find(|g| g.level == lvl).map(|g| g.id)
    }

    /// `Production.proposes`.
    pub fn proposes(&self, p: &Production, b: &Binding) -> bool {
        p.acts.iter().any(|a| match a {
            Action::Pref(sv, _, PrefKind::Acceptable, _, _) => match b.get(sv) {
                Some(Sym::Id(n)) => self.is_goal(*n),
                _ => false,
            },
            _ => false,
        })
    }

    /// `St.selectedOps`.
    pub fn selected_ops(&self, ws: &[Wme]) -> Vec<Sym> {
        match self.deepest_goal(ws) {
            Some(g) => ws.iter().filter(|w| w.id == g && is_op_attr(&w.attr) && !w.acc).map(|w| w.val.clone()).collect(),
            None => vec![],
        }
    }

    /// `St.oSupported`.
    pub fn o_supported(&self, p: &Production, b: &Binding, ws: &[Wme]) -> bool {
        let no_proposal = !self.proposes(p, b);
        let sel = self.selected_ops(ws);
        let tests_op = !sel.is_empty();
        match p.support {
            Some(x) => x,
            None => no_proposal && tests_op && changes_wm(p) && !augments(p, b, &sel),
        }
    }

    /// `St.reteSupport`.
    pub fn rete_support(&self, p: &Production, b: &Binding, ws: &[Wme]) -> bool {
        if let Some(x) = p.support {
            return x;
        }
        if self.proposes(p, b) {
            return false;
        }
        let ids: Vec<Option<&Sym>> = p
            .acts
            .iter()
            .filter_map(|a| match a {
                Action::Make(i, _, _) | Action::Remove(i, _, _) | Action::Pref(i, _, _, _, _) => Some(b.get(i)),
                _ => None,
            })
            .collect();
        let sel = self.selected_ops(ws);
        let (mut r1, mut r2) = (false, false);
        for o in &sel {
            for i in &ids {
                if *i == Some(o) {
                    r2 = true;
                } else {
                    r1 = true;
                }
            }
        }
        if r1 && r2 { false } else { r1 }
    }
}

/// `Production.changesWM`.
pub fn changes_wm(p: &Production) -> bool {
    p.acts.iter().any(|a| matches!(a, Action::Make(..) | Action::Remove(..) | Action::Pref(..)))
}

/// `Production.augments`.
pub fn augments(p: &Production, b: &Binding, ops: &[Sym]) -> bool {
    p.acts.iter().any(|a| match a {
        Action::Make(i, _, _) | Action::Remove(i, _, _) | Action::Pref(i, _, _, _, _) => match b.get(i) {
            Some(x) => ops.contains(x),
            None => false,
        },
        _ => false,
    })
}

/// `instantiate`: a rule's actions, in order, each one's fields in the order identifier,
/// attribute, value, referent (the order in which `rand-int` and `rand-float` draw).
pub fn instantiate(p: &Production, b: &Binding, next: u64, is_goal: &dyn Fn(u64) -> bool, rs0: RState, ctx: &dyn RhsCtx) -> (Effects, u64) {
    let all_vars: Vec<String> = p.acts.iter().flat_map(rhs::action_vars).collect();
    let unbound: Vec<String> = crate::lean::erase_dups(&all_vars).into_iter().filter(|v| b.get(v).is_none()).collect();
    let fresh: Vec<(String, u64)> = unbound.iter().cloned().zip(next..).collect();
    let bl = b.to_list();
    let mut rs = rs0;
    let id_of = |v: &str| match rhs::eval(&bl, &fresh, &RVal::Var(v.to_string())) {
        Some(Sym::Id(n)) => Some(n),
        _ => None,
    };
    let mut e = Effects::default();
    // (a call action Soar runs for its effect, `(log …)`, `(trace …)` or a value function, is
    // kept by the parser only as its text; `calls` holds the calls in order)
    let is_call = |a: &Action| matches!(a, Action::Halt | Action::Write(_) | Action::Cmd(_));
    let calls: Vec<RVal> = if p.acts.iter().any(|a| matches!(a, Action::Cmd(ws) if ws.is_empty())) {
        let c = crate::parse::prod_meta(&p.name).calls;
        if c.len() == p.acts.iter().filter(|a| is_call(a)).count() { c } else { vec![] }
    } else {
        vec![]
    };
    let mut ci = 0;
    for (ai, a) in p.acts.iter().enumerate() {
        let n_out = e.out_parts.len();
        let this_call = if is_call(a) {
            ci += 1;
            calls.get(ci - 1)
        } else {
            None
        };
        match a {
            Action::Make(i, aa, v) => {
                let x = rhs::eval_r(ctx, &bl, &fresh, aa, &mut rs);
                let y = rhs::eval_r(ctx, &bl, &fresh, v, &mut rs);
                if let (Some(n), Some(x), Some(y)) = (id_of(i), x, y) {
                    e.keys.push((ai, n, x.clone(), y.clone(), PrefKind::Acceptable));
                    if is_op_attr(&x) && is_goal(n) {
                        e.prefs.push(Pref { state: n, op: y.clone(), kind: PrefKind::Acceptable, other: None, num: None });
                        e.adds.push(Wme { id: n, attr: x, val: y, acc: true, dup: 0 });
                    } else {
                        e.adds.push(Wme { id: n, attr: x, val: y, acc: false, dup: 0 });
                    }
                }
            }
            Action::Remove(i, aa, v) => {
                let x = rhs::eval_r(ctx, &bl, &fresh, aa, &mut rs);
                let y = rhs::eval_r(ctx, &bl, &fresh, v, &mut rs);
                if let (Some(n), Some(x), Some(y)) = (id_of(i), x, y) {
                    e.keys.push((ai, n, x.clone(), y.clone(), PrefKind::Reject));
                    e.rems.push(Wme { id: n, attr: x, val: y, acc: false, dup: 0 });
                }
            }
            Action::Pref(sv, o, k, o2, num) => {
                let x = rhs::eval_r(ctx, &bl, &fresh, o, &mut rs);
                let v = match o2 {
                    Some(q) => rhs::eval_r(ctx, &bl, &fresh, q, &mut rs),
                    None => None,
                };
                if let (Some(n), Some(x)) = (id_of(sv), x) {
                    let pr = match (k, v) {
                        (PrefKind::BinaryIndiff, Some(v)) => {
                            if v.num().is_some() {
                                Pref { state: n, op: x.clone(), kind: PrefKind::NumericIndiff, other: None, num: Some(v) }
                            } else {
                                Pref { state: n, op: x.clone(), kind: *k, other: Some(v), num: num.clone() }
                            }
                        }
                        (_, other) => Pref { state: n, op: x.clone(), kind: *k, other, num: num.clone() },
                    };
                    e.keys.push((ai, n, Sym::str("operator"), x.clone(), pr.kind));
                    e.prefs.push(pr);
                    if *k == PrefKind::Acceptable {
                        e.adds.push(Wme { id: n, attr: Sym::str("operator"), val: x, acc: is_goal(n), dup: 0 });
                    }
                }
            }
            Action::Halt => e.halt = true,
            Action::Cmd(ws) if ws.is_empty() => {
                // Departure from soar-lean (John, 2026-12-10): Soar runs these, printing the
                // functions' messages and what `log`/`trace` print.
                match this_call {
                    Some(RVal::Call(f, args)) if f == "log" || f == "trace" => {
                        let vs: Vec<Option<Sym>> = args.iter().map(|x| rhs::eval_r(ctx, &bl, &fresh, x, &mut rs)).collect();
                        if vs.iter().all(|x| x.is_some()) && !vs.is_empty() {
                            let mut parts = vec![Sym::Str(crate::sym::IStr::from(format!("\u{4}{}", f)))];
                            parts.extend(vs.into_iter().flatten());
                            e.out_parts.push(parts);
                        }
                    }
                    // (`count`, `wait`, `exec`: their arguments' messages; Soar's parser
                    // refuses value functions as actions)
                    Some(RVal::Call(f, args)) if !crate::rhsfns::is_value_fn(f) => {
                        for x in args {
                            let _ = rhs::eval_r(ctx, &bl, &fresh, x, &mut rs);
                        }
                    }
                    _ => {}
                }
            }
            Action::Cmd(ws) => {
                if ws.len() == 3 && ws[0] == "link-stm-to-ltm" {
                    let v = &ws[1];
                    let inner: String = {
                        let cs: Vec<char> = v.chars().collect();
                        if cs.len() >= 2 { cs[1..cs.len() - 1].iter().collect() } else { String::new() }
                    };
                    if let (Some(n), Some(l)) = (id_of(&inner), crate::lean::to_nat(&ws[2])) {
                        e.links.push((n, l as u64));
                    }
                }
            }
            Action::Write(vs) => {
                let mut s = String::new();
                let mut parts = vec![];
                let mut missing = false;
                for v in vs {
                    // (`cmd` runs a command line; the command line prints its result in place)
                    let cmd = match v {
                        RVal::Call(f, args) if f == "cmd" => {
                            // (the arguments are evaluated again below: their messages once)
                            let m0 = rs.msgs.len();
                            let mut ws = vec![];
                            for a in args {
                                match rhs::eval_r(ctx, &bl, &fresh, a, &mut rs) {
                                    Some(Sym::Str(t)) => ws.push(t),
                                    Some(x) => ws.push(crate::sym::IStr::from(x.to_soar())),
                                    None => {}
                                }
                            }
                            rs.msgs.truncate(m0);
                            Some(ws.join(" "))
                        }
                        _ => None,
                    };
                    let r = rhs::eval_r(ctx, &bl, &fresh, v, &mut rs);
                    if let Some(c) = cmd {
                        if let Some(Sym::Str(t)) = &r {
                            s.push_str(t);
                        }
                        parts.push(Sym::Str(crate::sym::IStr::from(format!("\u{2}{}", c))));
                        continue;
                    }
                    match r {
                        Some(Sym::Str(t)) => {
                            s.push_str(&t);
                            parts.push(Sym::Str(t));
                        }
                        Some(x) => {
                            s.push_str(&x.to_soar());
                            parts.push(x);
                        }
                        None => missing = true,
                    }
                }
                if missing {
                    // Departure from soar-lean (John, 2026-12-10): Soar does not call a
                    // function with an argument that has no value (`instantiate_rhs_value`), so
                    // `write` prints nothing; its arguments were still evaluated (`cmd` ran).
                    s = String::new();
                    parts.retain(|x| matches!(x, Sym::Str(t) if t.starts_with('\u{2}')));
                    // (`\u{3}`: no `write` happened, so no `<rhs_write>` either)
                    parts.insert(0, Sym::Str("\u{3}".into()));
                }
                e.out.push(s);
                e.out_parts.push(parts);
            }
        }
        // (the functions' messages come before what the action itself prints)
        if !rs.msgs.is_empty() {
            let ms = std::mem::take(&mut rs.msgs);
            e.out_parts.splice(n_out..n_out, ms);
        }
    }
    let val_vars: Vec<String> = p
        .acts
        .iter()
        .flat_map(|a| match a {
            Action::Make(_, _, v) => rhs::rval_vars(v),
            Action::Pref(_, o, _, o2, _) => {
                let mut l = rhs::rval_vars(o);
                if let Some(q) = o2 {
                    l.extend(rhs::rval_vars(q));
                }
                l
            }
            _ => vec![],
        })
        .collect();
    e.linked_new = fresh.iter().filter(|(v, _)| val_vars.contains(v)).map(|(_, n)| *n).collect();
    e.letters = fresh.iter().map(|(v, n)| (*n, var_letter(v))).collect();
    if fresh.iter().any(|(v, _)| v.starts_with("_r")) {
        let dl = crate::parse::prod_meta(&p.name).dot_letters;
        e.name_letters = fresh.iter().filter_map(|(v, n)| dl.iter().find(|x| x.0 == *v).map(|x| (*n, x.1))).collect();
    }
    e.rs = Some(rs);
    (e, next + unbound.len() as u64)
}
