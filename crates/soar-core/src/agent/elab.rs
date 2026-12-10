//! The elaboration cycle (Lean `Cycle.lean`, "The elaboration cycle", with the parts of the
//! chunking section every firing uses: `St.deepCopy`, `St.rstate`, `St.rhsCtx`,
//! `St.instantiateM`). Learning is off (chunking is excluded), so results are justifications.

use super::matchglue::{Match, Pend};
use super::prefmem::{eff_prefs, is_module_attr};
use super::wm::{instantiate, is_op_attr, Effects};
use super::wmphase::Pre;
use super::{Ev, Firing, Inst, PRec, St};
use crate::lean::{erase_dups, qsort};
use crate::matching::Binding;
use crate::rhs::{self, RState, RhsCtx};
use crate::sym::{Sym, Wme};
use crate::syntax::*;
use std::cell::OnceCell;
use std::collections::HashSet;

/// `Phase`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Propose,
    Apply,
}

/// `St.rhsCtx`: what right-hand-side functions see of the agent.
pub struct StCtx<'a> {
    pub s: &'a St,
    wm: OnceCell<Vec<Wme>>,
}

impl<'a> StCtx<'a> {
    pub fn new(s: &'a St) -> StCtx<'a> {
        StCtx { s, wm: OnceCell::new() }
    }
    fn wm(&self) -> &Vec<Wme> {
        self.wm.get_or_init(|| self.s.wm())
    }
}

const IMP_ATTRS: [&str; 11] = [
    "type",
    "superstate",
    "impasse",
    "choices",
    "attribute",
    "quiescence",
    "item",
    "item-count",
    "non-numeric",
    "non-numeric-count",
    "object",
];

impl RhsCtx for StCtx<'_> {
    fn slots(&self, n: u64) -> Vec<(Sym, Vec<Sym>)> {
        let s = self.s;
        let made: HashSet<&Wme> = s.slots.iter().map(|e| &e.w).collect();
        let is_imp = |a: &Sym| matches!(a, Sym::Str(x) if IMP_ATTRS.contains(&x.as_str()));
        let not_slot = |w: &Wme| {
            !made.contains(w)
                && (s.input.contains(w)
                    || (s.is_goal(w.id) && is_imp(&w.attr) && s.arch.contains(w))
                    || (((w.id == 1 && w.attr == Sym::str("io")) || w.id == 2) && s.arch.contains(w)))
        };
        let mine: Vec<&Wme> = self.wm().iter().filter(|w| w.id == n && !w.acc && !not_slot(w)).collect();
        let mut attrs: Vec<Sym> = s.slot_seq.iter().filter(|e| e.0 == n).map(|e| e.1.clone()).collect();
        attrs.reverse();
        let extra: Vec<Sym> = erase_dups(&mine.iter().map(|w| w.attr.clone()).collect::<Vec<_>>());
        for a in extra {
            if !attrs.contains(&a) {
                attrs.push(a);
            }
        }
        attrs
            .into_iter()
            .filter_map(|a| {
                let mut ws: Vec<&Wme> = mine.iter().filter(|w| w.attr == a).copied().collect();
                qsort(&mut ws, &|x: &&Wme, y: &&Wme| s.tt_of(x) > s.tt_of(y));
                let vs: Vec<Sym> = ws.into_iter().map(|w| w.val.clone()).collect();
                if vs.is_empty() {
                    None
                } else {
                    Some((a, vs))
                }
            })
            .collect()
    }
    fn dc(&self) -> u64 {
        self.s.dc
    }
    fn known(&self, t: &str) -> bool {
        let y = Sym::str(t);
        self.s.sym_rank.contains(&y) || self.wm().iter().any(|w| w.attr == y || w.val == y)
    }
    fn lti(&self, n: u64) -> Option<u64> {
        self.s.lti_of_id(n)
    }
}

/// `waterfallOk`.
pub fn waterfall_ok(lvl: &dyn Fn(u64) -> u64, change: u64, m: &Match) -> bool {
    m.prod.acts.iter().all(|a| {
        let v = match a {
            Action::Make(i, _, _) | Action::Remove(i, _, _) | Action::Pref(i, _, _, _, _) => Some(i),
            _ => None,
        };
        match v {
            None => true,
            Some(v) => match m.b.get(v) {
                Some(Sym::Id(n)) => lvl(*n) > change,
                _ => true,
            },
        }
    })
}

/// The first action identifier that stops a firing under the waterfall test, with its level
/// (for Soar's `*** Waterfall: aborting firing` trace line).
pub fn waterfall_block(lvl: &dyn Fn(u64) -> u64, change: u64, m: &Match) -> Option<(u64, u64)> {
    for a in &m.prod.acts {
        if let Action::Make(i, _, _) | Action::Remove(i, _, _) | Action::Pref(i, _, _, _, _) = a {
            if let Some(Sym::Id(n)) = m.b.get(i) {
                if lvl(*n) <= change {
                    return Some((*n, lvl(*n)));
                }
            }
        }
    }
    None
}

impl St {
    /// `St.ltiOf?`.
    pub fn lti_of_id(&self, n: u64) -> Option<u64> {
        self.lti_of.iter().find(|e| e.0 == n).map(|e| e.1)
    }

    /// `St.rstate`.
    pub fn rstate(&self) -> RState {
        RState { rng: self.rng.clone(), mcs: self.mcs, made: self.mcs_made.clone(), msgs: vec![] }
    }

    /// `St.deepCopy`: the production with `deep-copy` actions expanded, its binding, the next
    /// free identifier, and the levels of the identifiers made (the explanation parts are
    /// left out: learning is off).
    pub fn deep_copy(&self, p: &Production, b: &Binding, next: u64) -> (Production, Binding, u64, Vec<(u64, u64)>, Vec<(u64, u64)>) {
        let is_dc = |a: &Action| matches!(a, Action::Make(_, _, RVal::Call(f, xs)) if f == "deep-copy" && xs.len() == 1);
        if !p.acts.iter().any(is_dc) {
            return (p.clone(), b.clone(), next, vec![], vec![]);
        }
        let mut copies_of: Vec<(u64, u64)> = vec![];
        let wm = self.wm();
        let arch: HashSet<&Wme> = self.arch.iter().collect();
        let copyable = |n: u64| -> Vec<&Wme> {
            wm.iter()
                .filter(|w| {
                    w.id == n
                        && !w.acc
                        && (!arch.contains(w)
                            || is_op_attr(&w.attr)
                            || is_module_attr(&w.attr)
                            || w.attr == Sym::str("io")
                            || w.attr == Sym::str("input-link")
                            || w.attr == Sym::str("output-link"))
                })
                .collect()
        };
        let mut p = p.clone();
        let mut b = b.clone();
        let mut next = next;
        let mut ls: Vec<(u64, u64)> = vec![];
        let acts0 = p.acts.clone();
        for (j, a) in acts0.iter().enumerate() {
            let Action::Make(i, aa, RVal::Call(f, xs)) = a else { continue };
            if f != "deep-copy" || xs.len() != 1 {
                continue;
            }
            let bl = b.to_list();
            let Some(Sym::Id(root)) = rhs::eval(&bl, &[], &xs[0]) else { continue };
            let ids_of = |w: &Wme| -> Vec<u64> {
                let mut v = vec![];
                if let Sym::Id(m) = w.attr {
                    v.push(m);
                }
                if let Sym::Id(m) = w.val {
                    v.push(m);
                }
                v
            };
            let mut ids = vec![root];
            let mut front = vec![root];
            for _ in 0..=wm.len() {
                let all: Vec<u64> = front.iter().flat_map(|n| copyable(*n)).flat_map(ids_of).collect();
                let nx: Vec<u64> = erase_dups(&all).into_iter().filter(|m| !ids.contains(m)).collect();
                ids.extend(nx.iter().copied());
                front = nx;
            }
            let cv = |m: u64| format!("dcc{}", m);
            let mut nb = bl.clone();
            nb.extend(ids.iter().enumerate().map(|(k, m)| (cv(*m), Sym::Id(next + k as u64))));
            nb.extend(ids.iter().filter(|m| !bl.iter().any(|(_, y)| *y == Sym::Id(**m))).map(|m| (format!("dcs{}", m), Sym::Id(*m))));
            let rv = |y: &Sym| match y {
                Sym::Id(m) => RVal::Var(cv(*m)),
                c => RVal::Sym(c.clone()),
            };
            let copies: Vec<Action> =
                ids.iter().flat_map(|n| copyable(*n)).map(|w| Action::Make(cv(w.id), rv(&w.attr), rv(&w.val))).collect();
            p.acts[j] = Action::Make(i.clone(), aa.clone(), RVal::Var(cv(root)));
            p.acts.extend(copies);
            let lvl = match rhs::eval(&nb, &[], &RVal::Var(i.clone())) {
                Some(Sym::Id(h)) => self.id_level(h),
                _ => 0,
            };
            ls.extend((0..ids.len() as u64).map(|k| (next + k, lvl)));
            copies_of.extend(ids.iter().enumerate().map(|(k, m)| (next + k as u64, if k == 0 { 0 } else { *m })));
            next += ids.len() as u64;
            b = Binding::from_list(nb);
        }
        (p, b, next, ls, copies_of)
    }

    /// `St.newInst` (learning off, no templates or RL): make the instantiation of one match.
    pub fn new_inst(&mut self, l: u64, m: &Match) -> (Inst, Vec<PRec>) {
        let (p, b, n0, dcl, copies) = self.deep_copy(&m.prod, &m.b, self.next_id);
        // (Soar letters a copy's root `D` and every other copy as its original: printing only)
        for (n, orig) in copies.iter() {
            if *orig == 0 {
                self.name_letters.insert(*n, 'D' as u64);
            } else {
                self.copy_of.insert(*n, *orig);
            }
        }
        let (eff, n2): (Effects, u64) = {
            let ctx = StCtx::new(self);
            let is_goal = |n: u64| self.is_goal(n);
            instantiate(&p, &b, n0, &is_goal, self.rstate(), &ctx)
        };
        let iid = self.i_next;
        self.stats.firings += 1;
        *self.stats.per_prod.entry(m.prod.name.clone()).or_insert(0) += 1;
        let goal = self.goal_of_ws(&m.ws);
        let mut my_ps = eff_prefs(&eff, self.p_next, iid, l, goal, m.osup);
        for q in my_ps.iter_mut() {
            q.pass = self.pass_no;
        }
        let rkey = if self.rete_on { self.rete_key(&self.tt_map(), &m.prod, &m.ws).1 } else { vec![] };
        let mut inst = Inst::new(m.prod.name.clone(), m.ws.clone(), l);
        inst.iid = iid;
        inst.tts = m.tts.clone();
        inst.goal = goal;
        inst.osup = m.osup;
        inst.made = eff.adds.clone();
        inst.prefs = eff.prefs.clone();
        inst.rems = eff.rems.clone();
        inst.rkey = rkey;
        inst.pord = soar_pref_order(&p, &b, &eff, &my_ps);
        inst.negs = m
            .prod
            .conds
            .iter()
            .filter_map(|c| match c {
                Cond::Neg(ps) => Some((ps.clone(), m.b.clone())),
                _ => None,
            })
            .collect();
        let old_next = self.next_id;
        self.next_id = n2;
        self.i_next = iid + 1;
        self.p_next += my_ps.len() as u64;
        self.insts.push(inst.clone());
        self.fresh.extend(my_ps.iter().cloned());
        for (n, c) in &eff.letters {
            self.letters.insert(*n, *c);
        }
        for (n, c) in &eff.name_letters {
            self.name_letters.insert(*n, *c);
        }
        for q in &my_ps {
            self.ever_linked.extend(q.link_ids());
        }
        for w in &eff.adds {
            if let Sym::Id(n) = w.val {
                self.ever_linked.insert(n);
            }
        }
        self.ever_linked.extend(eff.linked_new.iter().copied());
        for k in old_next..n2 {
            self.lv.insert(k, l);
        }
        for (n, k) in &eff.links {
            if self.smem.ltis.contains(k) {
                self.lti_of.retain(|e| e.0 != *n);
                self.lti_of.push((*n, *k));
            } else {
                self.events.push(Ev::Write(vec![
                    Sym::str(&format!("\u{1}Warning: Long-term memory @{} does not exist.  Could not link short-term memory ", k)),
                    Sym::Id(*n),
                    Sym::str(".\n"),
                ]));
            }
        }
        self.halted = self.halted || eff.halt;
        self.out.extend(eff.out.iter().cloned());
        for t in &eff.out_parts {
            if t.iter().any(|x| matches!(x, Sym::Str(c) if c.starts_with('\u{2}'))) {
                let ev = std::mem::take(&mut self.events);
                let sn = std::mem::take(&mut self.cmd_snaps);
                let snap = self.clone();
                self.events = ev;
                self.cmd_snaps = sn;
                self.cmd_snaps.push(snap);
            }
            self.events.push(Ev::Write(t.clone()));
        }
        if let Some(rs) = eff.rs {
            self.rng = rs.rng;
            self.mcs = rs.mcs;
            self.mcs_made = rs.made;
        }
        self.dc_levels.extend(dcl);
        (inst, my_ps)
    }

    /// `St.logFirings`.
    pub fn log_firings(&mut self, ft: Firing, l: u64, ms: &[Match]) {
        if !self.verbose {
            return;
        }
        self.firings.push(format!("{} L{} {}", self.dc, l, if ft == Firing::Ie { "IE" } else { "PE" }));
        for m in ms {
            self.firings.push(format!("  Firing {}{}", m.prod.name, if m.osup { " :O" } else { "" }));
        }
    }

    /// `St.runCmds` / `St.runCmdLine`: only `interrupt` acts here (the others are learning
    /// and episodic-memory settings, excluded).
    pub fn run_cmds(&mut self, ms: &[Match]) {
        for m in ms {
            for a in &m.prod.acts {
                if let Action::Cmd(ws) = a {
                    let ws: Vec<&String> = ws.iter().filter(|w| !w.is_empty()).collect();
                    if ws.first().map(|w| w.as_str()) == Some("interrupt") {
                        self.stopped = true;
                    }
                }
            }
        }
    }

    /// `St.viewWith` then `St.results` (justifications), keeping only the procedural records
    /// (`St.resultsOf`).
    pub fn results_of(&mut self, l: u64, i: &Inst, ps: &[PRec]) {
        let slot_set: HashSet<Wme> = self.slots.iter().map(|e| e.w.clone()).collect();
        let saved = std::mem::replace(&mut self.prefs, ps.to_vec());
        let own: Vec<_> = self.desired().into_iter().filter(|e| !slot_set.contains(&e.w)).collect();
        self.prefs = saved;
        for p in ps {
            self.ever_linked.extend(p.link_ids());
        }
        if l < 2 {
            return;
        }
        let saved_prefs = self.prefs.clone();
        let saved_slots = self.slots.clone();
        self.prefs.extend(ps.iter().cloned());
        self.slots.extend(own);
        self.make_results(l, std::slice::from_ref(i));
        self.prefs = saved_prefs;
        self.slots = saved_slots;
    }

    /// `St.assertFresh`.
    pub fn assert_fresh(&mut self) {
        let n = self.fresh.len() as u64;
        let mut ps: Vec<PRec> = std::mem::take(&mut self.fresh);
        for (k, p) in ps.iter_mut().enumerate() {
            p.aseq = self.a_next + (n - 1 - k as u64);
        }
        let e0 = self.events.len();
        if self.rete_on && !self.keep_top_oprefs {
            let dup_key = |p: &PRec| p.level == 1 && p.osup && p.kind == PrefKind::Acceptable && !self.is_ctx(p.id, &p.attr);
            let keys: Vec<bool> = ps.iter().map(dup_key).collect();
            let keep: Vec<bool> = (0..ps.len())
                .map(|k| {
                    !(keys[k]
                        && (k + 1..ps.len()).any(|j| keys[j] && ps[j].id == ps[k].id && ps[j].attr == ps[k].attr && ps[j].val == ps[k].val))
                })
                .collect();
            if self.tr_on(super::trace::TR_PREFS) {
                for (p, k) in ps.iter().zip(keep.iter()) {
                    if !*k {
                        let mut v = self.pref_parts("+ ", p);
                        v.pop();
                        v.push(super::trace::l(") ALREADY SUPPORTED ON TOP LEVEL.  IGNORING.\n"));
                        self.events.push(Ev::Tr(v));
                    }
                }
            }
            ps = ps.into_iter().zip(keep).filter(|x| x.1).map(|x| x.0).collect();
        }
        self.pass_no += 1;
        self.a_next += n;
        if self.tr_on(super::trace::TR_PREFS) {
            // (a result's reject is an o-reject of its justification: Soar processes that
            // first, and never adds the instantiation's own reject)
            let orej: Vec<(u64, Sym, Sym)> = ps
                .iter()
                .filter(|p| p.kind == PrefKind::Reject && p.osup && self.insts.iter().any(|i| i.iid == p.inst && i.just()))
                .map(|p| (p.id, p.attr.clone(), p.val.clone()))
                .collect();
            for p in ps.iter() {
                if p.kind == PrefKind::Reject && !p.osup && orej.iter().any(|(i, a, v)| *i == p.id && *a == p.attr && *v == p.val) {
                    self.tr_hidden.insert(p.pid);
                }
            }
            // (one already o-supported on the top state by a preference in memory: Soar
            // doesn't add it; the specification keeps it, so this is trace only)
            if self.rete_on && !self.keep_top_oprefs {
                for p in ps.iter().rev() {
                    let dup = p.level == 1
                        && p.osup
                        && p.kind == PrefKind::Acceptable
                        && !self.is_ctx(p.id, &p.attr)
                        && self.prefs.iter().any(|q| q.id == p.id && q.attr == p.attr && q.val == p.val && q.osup && q.level == 1)
                        // (o-rejects go first and take such preferences away)
                        && !ps.iter().any(|r| r.kind == PrefKind::Reject && r.osup && r.id == p.id && r.attr == p.attr && r.val == p.val);
                    if dup {
                        let mut v = self.pref_parts("+ ", p);
                        v.pop();
                        v.push(super::trace::l(") ALREADY SUPPORTED ON TOP LEVEL.  IGNORING.\n"));
                        self.events.push(Ev::Tr(v));
                        self.tr_hidden.insert(p.pid);
                    }
                }
            }
            let mut rs: Vec<PRec> = ps.iter().rev().filter(|p| !(p.kind == PrefKind::Reject && p.osup)).cloned().collect();
            // (Soar asserts the newest instantiation's first, each in its own order)
            let pos = |p: &PRec| -> usize {
                self.insts.iter().rev().find(|i| i.iid == p.inst).and_then(|i| i.pord.iter().position(|x| *x == p.pid)).unwrap_or(usize::MAX)
            };
            rs.sort_by_key(|p| (std::cmp::Reverse(p.inst), pos(p)));
            self.tr_prefs("+ ", &rs);
        }
        // (Soar takes the o-rejects' preferences away before it adds the new ones)
        let traced = self.events.split_off(e0);
        let (orej, rest): (Vec<PRec>, Vec<PRec>) = ps.iter().cloned().partition(|p| p.kind == PrefKind::Reject && p.osup);
        self.assert_prefs(orej, false);
        self.events.extend(traced);
        self.assert_prefs(rest, false);
        for p in ps.iter().rev().filter(|p| !(p.kind == PrefKind::Reject && p.osup)) {
            self.mark_slot(p.id, &p.attr, p.kind);
        }
    }

    /// `St.fireLevel`.
    pub fn fire_level(&mut self, ft: Firing, l: u64, ms: &[Match]) {
        if ms.is_empty() {
            return;
        }
        self.log_firings(ft, l, ms);
        self.run_cmds(ms);
        for (k, m) in ms.iter().enumerate() {
            while self.tr_blocked.first().is_some_and(|x| x.0 <= k) {
                let v = self.tr_blocked.remove(0).1;
                self.tr(super::trace::TR_WATERFALL, v);
            }
            let on = self.fire_on(&m.prod.name);
            let detail = self.twme > 0 && on;
            if on {
                use super::trace::TP;
                let mut v = vec![super::trace::l("\nFiring "), TP::XB("firing_production"), TP::XB("production"), TP::XP("prodname", m.prod.name.clone())];
                v.extend([TP::Prod(m.prod.name.clone()), super::trace::l("\n")]);
                if !detail {
                    v.extend([TP::XE, TP::XE]);
                }
                self.events.push(Ev::Tr(v));
            }
            if detail {
                if self.rete_on {
                    let key = self.rete_key(&self.tt_map(), &m.prod, &m.ws).1;
                    let o = self.rete_order_of(&m.prod);
                    self.tr_conds(Some(o), &key, false);
                } else {
                    self.tr_conds(None, &m.tts.clone(), false);
                }
            }
            let (i, ps) = self.new_inst(l, m);
            if detail {
                for pid in &i.pord {
                    if let Some(p) = ps.iter().find(|q| q.pid == *pid) {
                        let v = self.pref_line(p);
                        self.events.push(Ev::Tr(v));
                    }
                }
            }
            self.results_of(l, &i, &ps);
        }
        self.assert_fresh();
    }

    /// `St.retract`.
    pub fn retract(&mut self, is: &[Inst]) {
        if is.is_empty() {
            return;
        }
        let ids: HashSet<u64> = is.iter().map(|i| i.iid).collect();
        if self.verbose {
            for i in is {
                self.firings.push(format!("  Retracting {}", i.name));
            }
        }
        if self.tr_on(super::trace::TR_FIRINGS | super::trace::TR_FIRE_DEFAULT | super::trace::TR_FIRE_JUST | super::trace::TR_PREFS) || !self.pwatch.is_empty() {
            for i in is {
                let ps: Vec<PRec> = self.prefs.iter().filter(|p| p.inst == i.iid && !p.osup).cloned().collect();
                if ps.is_empty() {
                    continue;
                }
                let on = self.fire_on(&i.name);
                let detail = self.twme > 0 && on;
                if on {
                    use super::trace::TP;
                    let mut v = vec![super::trace::l("\nRetracting "), TP::XB("retracting_production"), TP::XB("production"), TP::XP("prodname", i.name.clone())];
                    v.extend([TP::Prod(i.name.clone()), super::trace::l("\n")]);
                    if !detail {
                        // (`deallocate_instantiation`'s marker comes whatever the wme trace)
                        v.extend([TP::XE, TP::XE, TP::XB("actionsidemarker"), TP::XE]);
                    }
                    self.events.push(Ev::Tr(v));
                }
                let mut ps: Vec<PRec> = ps.into_iter().rev().collect();
                let at = |q: &PRec| i.pord.iter().position(|x| *x == q.pid).unwrap_or(usize::MAX);
                ps.sort_by_key(|q| at(q));
                if detail {
                    if i.rkey.is_empty() {
                        self.tr_conds(None, &i.tts.clone(), true);
                    } else {
                        let o = self.ord_cache.get(&i.name).map(|e| e.rord.clone());
                        self.tr_conds(o, &i.rkey.clone(), true);
                    }
                }
                for p in &ps {
                    if detail {
                        let v = self.pref_line(p);
                        self.events.push(Ev::Tr(v));
                    }
                    self.tr_prefs("- ", std::slice::from_ref(p));
                }
            }
            self.tr_mute = true;
        }
        for i in is {
            let ps: Vec<(u64, Sym, PrefKind)> =
                self.prefs.iter().filter(|p| p.inst == i.iid && !p.osup).map(|p| (p.id, p.attr.clone(), p.kind)).collect();
            for (id, a, k) in ps.into_iter().rev() {
                self.mark_slot(id, &a, k);
            }
        }
        self.drop_prefs(|p| ids.contains(&p.inst) && !p.osup, false);
        self.tr_mute = false;
        let live: HashSet<u64> = self.prefs.iter().map(|p| p.inst).collect();
        let insts = std::mem::take(&mut self.insts);
        self.insts = insts
            .into_iter()
            .filter_map(|mut i| {
                if !ids.contains(&i.iid) {
                    Some(i)
                } else if i.level >= 2 || live.contains(&i.iid) {
                    i.in_ms = false;
                    Some(i)
                } else {
                    None
                }
            })
            .collect();
    }

    /// `St.elabStep`.
    #[allow(clippy::too_many_arguments)]
    fn elab_step(&mut self, lt: &dyn Fn(u64) -> u64, ph: Phase, ft: Firing, h: u64, pd: &Pend, next: u64, l: u64) -> u64 {
        let active = pd.i_act(l) || (ph == Phase::Apply && pd.o_act(l));
        if !self.goals.iter().any(|g| g.level == l) || (l != h && !active) {
            return next;
        }
        // (`inner_e_cycle_count`: one per level the waterfall works at)
        self.stats.inner_cycles += 1;
        let ass: Vec<&Match> = (if ft == Firing::Ie { &pd.i_ass } else { &pd.o_ass }).iter().filter(|m| m.level == l).collect();
        let mut fire: Vec<Match> =
            if l == h { ass.iter().map(|m| (*m).clone()).collect() } else { ass.iter().filter(|m| waterfall_ok(lt, next, m)).map(|m| (*m).clone()).collect() };
        if l != h && self.tr_on(super::trace::TR_WATERFALL) {
            let mut k = 0usize;
            for m in &ass {
                match waterfall_block(lt, next, m) {
                    None => k += 1,
                    Some((n, lv)) => self.tr_blocked.push((
                        k,
                        vec![
                            super::trace::l("*** Waterfall: aborting firing because ("),
                            super::trace::TP::S(Sym::Id(n)),
                            super::trace::TP::L(format!(" * *) level {} is on or higher (lower int) than change level {}\n", lv, next)),
                        ],
                    )),
                }
            }
        }
        if !self.rete_on && self.pass_no == 0 {
            fire.reverse();
        }
        let next2 = if ass.is_empty() { next } else { std::cmp::max(next, l) };
        if self.tr_on(super::trace::TR_WATERFALL) {
            let g = self.goals.iter().find(|g| g.level == l).map(|g| g.id).unwrap_or(0);
            self.tr(
                super::trace::TR_WATERFALL,
                vec![super::trace::TP::L(format!("\n--- Inner Elaboration Phase, active level {} goal ", l)), super::trace::TP::S(Sym::Id(g)), super::trace::l(" ---\n")],
            );
        }
        self.fire_level(ft, l, &fire);
        let rest = std::mem::take(&mut self.tr_blocked);
        for (_, v) in rest {
            self.tr(super::trace::TR_WATERFALL, v);
        }
        next2
    }

    /// `St.elabCycle`: one elaboration cycle and the working-memory phase that follows.
    pub fn elab_cycle(&mut self, ph: Phase, ft: Firing, h: u64, pd: &Pend) {
        let pre: Pre = self.snap();
        let mut levels: Vec<u64> = self.goals.iter().map(|g| g.level).filter(|l| *l >= h).collect();
        levels.sort();
        // the waterfall test reads the identifiers' levels before the cycle (`s.idLevel`)
        let lv0 = self.lv.clone();
        let dcl0 = self.dc_levels.clone();
        let goals0: Vec<(u64, u64)> = self.goals.iter().map(|g| (g.id, g.level)).collect();
        let lt = move |n: u64| -> u64 {
            if let Some(g) = goals0.iter().find(|g| g.0 == n) {
                return g.1;
            }
            if let Some(l) = lv0.get(&n) {
                return *l;
            }
            dcl0.iter().find(|x| x.0 == n).map(|x| x.1).unwrap_or(1000000)
        };
        let mut next = h;
        for l in levels {
            next = self.elab_step(&lt, ph, ft, h, pd, next, l);
        }
        let retr: Vec<Inst> = pd.retr.iter().filter(|i| i.level == h && self.insts.iter().any(|j| j.iid == i.iid)).cloned().collect();
        self.retract(&retr);
        if ph == Phase::Apply && self.tr_on(super::trace::TR_PHASES) {
            let t = if ft == Firing::Pe { "PE" } else { "IE" };
            self.tr_changewm(t);
        }
        self.wm_phase(&pre);
        self.sp_sync();
    }
}

/// The order of a rule's actions when Soar executes them (`reorder_action_list`: the first
/// action whose identifier, and function calls' arguments, are bound, again and again).
pub fn soar_act_order(p: &Production, b: &Binding) -> Vec<usize> {
    use crate::rhs::rval_vars;
    let mut bound: HashSet<String> = HashSet::new();
    let is_b = |bound: &HashSet<String>, v: &String| b.get(v).is_some() || bound.contains(v);
    let call_ok = |bound: &HashSet<String>, r: &RVal| match r {
        RVal::Call(..) => rval_vars(r).iter().all(|v| is_b(bound, v)),
        _ => true,
    };
    let mut left: Vec<usize> = (0..p.acts.len()).collect();
    let mut out = vec![];
    while !left.is_empty() {
        let pick = left.iter().position(|&k| match &p.acts[k] {
            Action::Make(i, a, v) | Action::Remove(i, a, v) => is_b(&bound, i) && call_ok(&bound, a) && call_ok(&bound, v),
            Action::Pref(i, o, _, o2, _) => is_b(&bound, i) && call_ok(&bound, o) && o2.as_ref().is_none_or(|q| call_ok(&bound, q)),
            Action::Write(vs) => vs.iter().all(|r| rval_vars(r).iter().all(|v| is_b(&bound, v))),
            Action::Halt | Action::Cmd(_) => true,
        });
        let Some(j) = pick else {
            out.extend(left.iter().copied());
            break;
        };
        let k = left.remove(j);
        bound.extend(crate::rhs::action_vars(&p.acts[k]));
        out.push(k);
    }
    out
}

/// A firing's preferences as Soar lists them (`preferences_generated`: the last made first).
fn soar_pref_order(p: &Production, b: &Binding, eff: &Effects, ps: &[PRec]) -> Vec<u64> {
    let ord = soar_act_order(p, b);
    let mut used: HashSet<u64> = HashSet::new();
    let mut out = vec![];
    for k in ord {
        for (_, n, a, v, kind) in eff.keys.iter().filter(|e| e.0 == k) {
            if let Some(q) = ps.iter().find(|q| !used.contains(&q.pid) && q.id == *n && q.attr == *a && q.val == *v && q.kind == *kind) {
                used.insert(q.pid);
                out.push(q.pid);
            }
        }
    }
    out.extend(ps.iter().filter(|q| !used.contains(&q.pid)).map(|q| q.pid));
    out.reverse();
    out
}
