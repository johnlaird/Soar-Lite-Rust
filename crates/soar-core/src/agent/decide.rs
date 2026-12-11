//! The decision procedure over the goal stack, the phases and the cycle (Lean `Cycle.lean`,
//! "The decision procedure over the goal stack", the substate and decision definitions, and
//! "Input, output and the cycle"). Reinforcement learning, episodic memory, working-memory
//! activation and SVS are off; semantic memory's passes come in phase 5.

use super::elab::Phase;
use super::matchglue::{Match, Pend};
use super::prefmem::first_pref;
use super::wm::{is_op_attr, reach};
use super::{state_links, Ev, Firing, Goal, PRec, St, OUTPUT_LINK};
use crate::explore::tie_cands;
use crate::prefs::*;
use crate::sym::{Sym, Wme};
use crate::syntax::*;
use std::collections::HashSet;

/// `defaultChoose`.
pub fn default_choose(l: &[Sym]) -> Sym {
    l.first().cloned().unwrap_or_else(|| Sym::str("nil"))
}

/// `impasseName`.
pub fn impasse_name(k: Impasse) -> &'static str {
    match k {
        Impasse::Tie => "tie",
        Impasse::Conflict => "conflict",
        Impasse::ConstraintFailure => "constraint-failure",
        Impasse::StateNoChange | Impasse::OperatorNoChange => "no-change",
    }
}

/// `impasseTrace`.
pub fn impasse_trace(k: Impasse) -> &'static str {
    match k {
        Impasse::Tie => "operator tie",
        Impasse::Conflict => "operator conflict",
        Impasse::ConstraintFailure => "operator constraint-failure",
        Impasse::StateNoChange => "state no-change",
        Impasse::OperatorNoChange => "operator no-change",
    }
}

/// `choicesName`.
pub fn choices_name(k: Impasse) -> &'static str {
    match k {
        Impasse::Tie | Impasse::Conflict => "multiple",
        _ => "none",
    }
}

fn wv(id: u64, attr: &str, val: Sym) -> Wme {
    Wme { id, attr: Sym::str(attr), val, acc: false, dup: 0 }
}

/// `impasseItems`.
pub fn impasse_items(n: u64, ps: &[Pref], items: &[Sym]) -> Vec<Wme> {
    let mut out: Vec<Wme> = items.iter().map(|o| wv(n, "item", o.clone())).collect();
    if !items.is_empty() {
        out.push(wv(n, "item-count", Sym::int(items.len() as i128)));
    }
    let nn: Vec<&Sym> = items.iter().filter(|o| !has(ps, PrefKind::NumericIndiff, o)).collect();
    if !nn.is_empty() {
        out.extend(nn.iter().map(|o| wv(n, "non-numeric", (*o).clone())));
        out.push(wv(n, "non-numeric-count", Sym::int(nn.len() as i128)));
    }
    out
}

/// `isItemAttr`.
pub fn is_item_attr(a: &Sym) -> bool {
    matches!(a, Sym::Str(x) if matches!(x.as_str(), "item" | "item-count" | "non-numeric" | "non-numeric-count"))
}

fn raw_str(v: &Sym) -> String {
    match v {
        Sym::Str(t) => t.clone().to_string(),
        x => x.to_soar(),
    }
}

/// Where a phase's elaboration loop is, so that it can stop between cycles (`run -e`).
#[derive(Clone, Debug)]
pub struct PhaseRun {
    pub ph: Phase,
    pub prev: u64,
    pub ft: Firing,
    pub n: u64,
    pub iters: u64,
    pub nil0: bool,
    pub next: Option<Next>,
    pub done: bool,
    /// A halt stopped the phase before quiescence.
    pub cut: bool,
}

impl PhaseRun {
    pub fn new(ph: Phase) -> PhaseRun {
        PhaseRun { ph, prev: 0, ft: if ph == Phase::Propose { Firing::Ie } else { Firing::Pe }, n: 0, iters: 0, nil0: false, next: None, done: false, cut: false }
    }
}

/// `Next`: what the control of a phase does next (the state is changed in place).
#[derive(Clone, Debug)]
pub enum Next {
    Stop,
    Fire(u64, Firing, Pend),
}

impl Pend {
    /// `Pend.active`.
    pub fn active(&self, ph: Phase, l: u64) -> bool {
        self.i_act(l) || (ph == Phase::Apply && self.o_act(l))
    }
    /// `Pend.typeAt`.
    pub fn type_at(&self, ph: Phase, l: u64) -> Firing {
        if ph == Phase::Propose || self.i_act(l) {
            Firing::Ie
        } else {
            Firing::Pe
        }
    }
    /// `Pend.minorQ`.
    pub fn minor_q(&self, l: u64, t: Firing) -> bool {
        t == Firing::Ie && !self.i_act(l)
    }
}

/// The environment (`Env`): the input-link contents for a decision cycle, given the decision
/// count and the output-link contents.
pub type InputFn<'a> = dyn Fn(u64, &[Wme]) -> Vec<Wme> + 'a;

pub type Choose<'a> = dyn Fn(&[Sym]) -> Sym + 'a;

impl St {
    /// `St.prefsFor`.
    pub fn prefs_for(&self, g: u64) -> Vec<Pref> {
        self.prefs.iter().filter(|p| p.id == g && is_op_attr(&p.attr)).map(|p| p.to_pref()).collect()
    }

    /// `St.createSubstate0` (no SVS).
    pub fn create_substate(&mut self, g: &Goal, k: Impasse, attr: Sym, items: Vec<Sym>) {
        let n = self.next_id;
        let ps = self.prefs_for(g.id);
        self.arch.extend([
            wv(n, "type", Sym::str("state")),
            wv(n, "superstate", Sym::Id(g.id)),
            wv(n, "impasse", Sym::str(impasse_name(k))),
            wv(n, "choices", Sym::str(choices_name(k))),
            wv(n, "attribute", attr.clone()),
            wv(n, "quiescence", Sym::str("t")),
        ]);
        self.arch.extend(impasse_items(n, &ps, &items));
        self.arch.extend(state_links(n, n + 1, 1));
        let mut ng = Goal::new(n, g.level + 1);
        ng.impasse = Some((k, attr, items));
        self.goals.push(ng);
        self.next_id = n + 8;
    }

    /// `St.nameOf`.
    pub fn name_of(&self, o: &Sym) -> String {
        match o {
            Sym::Id(n) => match self.wm().into_iter().find(|w| w.id == *n && w.attr == Sym::str("name")) {
                Some(w) => w.val.to_soar(),
                None => format!("#{}", n),
            },
            x => x.to_soar(),
        }
    }

    /// `St.opSig`.
    pub fn op_sig(&self, o: &Sym) -> String {
        let wm = self.wm();
        let name_of = |m: u64| -> String {
            match wm.iter().find(|w| w.id == m && w.attr == Sym::str("name") && !w.acc) {
                Some(w) => raw_str(&w.val),
                None => {
                    let mut cs: Vec<String> = wm
                        .iter()
                        .filter(|w| w.id == m && !w.acc && !matches!(w.val, Sym::Id(_)))
                        .map(|w| format!("{}={}", raw_str(&w.attr), raw_str(&w.val)))
                        .collect();
                    if cs.is_empty() {
                        "ID".to_string()
                    } else {
                        cs.sort();
                        format!("{{{}}}", cs.join(","))
                    }
                }
            }
        };
        let attrs_of = |m: u64, val: &dyn Fn(&Sym) -> String| -> String {
            let mut parts: Vec<String> =
                wm.iter().filter(|w| w.id == m && !w.acc).map(|w| format!("{}={}", raw_str(&w.attr), val(&w.val))).collect();
            parts.sort();
            parts.join(",")
        };
        let leaf = |v: &Sym| -> String {
            match v {
                Sym::Id(m) => name_of(*m),
                x => raw_str(x),
            }
        };
        match o {
            Sym::Id(n) => attrs_of(*n, &|v: &Sym| match v {
                Sym::Id(m) => format!("{{{}}}", attrs_of(*m, &leaf)),
                x => raw_str(x),
            }),
            x => x.to_soar(),
        }
    }

    /// `St.hinted`.
    pub fn hinted(&self, choose: &Choose, cands: &[Sym]) -> Sym {
        match self.hints.iter().find(|h| h.0 == self.dc) {
            Some((_, h)) => cands.iter().find(|o| self.op_sig(o) == *h).cloned().unwrap_or_else(|| choose(cands)),
            None => choose(cands),
        }
    }

    /// `St.pickTie` (without the reinforcement-learning record).
    pub fn pick_tie(&mut self, choose: &Choose, ps: &[Pref], g: u64) -> Sym {
        let Some(c) = tie_cands(ps) else { return Sym::str("nil") };
        let c = self.cand_order(g, &c);
        let explore = self.explore;
        if self.hints.iter().any(|h| h.0 == self.dc) {
            let mut r = self.rng.clone();
            explore.select(choose, ps, &c, &mut r);
            let o = self.hinted(choose, &c);
            self.rng = r;
            o
        } else {
            let mut r = self.rng.clone();
            let o = explore.select(choose, ps, &c, &mut r);
            self.rng = r;
            if self.verbose {
                let sigs: Vec<String> = c.iter().map(|x| self.op_sig(x)).collect();
                self.firings.push(format!("{} candidates [{}]", self.dc, sigs.join(", ")));
            }
            o
        }
    }

    /// `St.winPref`.
    pub fn win_pref(&self, g: u64, o: &Sym) -> Option<PRec> {
        let same = |k: PrefKind| self.prefs.iter().filter(move |p| p.id == g && is_op_attr(&p.attr) && p.val == *o && p.kind == k);
        first_pref(same(PrefKind::Require)).or_else(|| first_pref(same(PrefKind::Acceptable))).cloned()
    }

    /// `St.decidable`.
    pub fn decidable(&self, g: &Goal) -> bool {
        self.selected(g.id).is_none() && self.ctx_changed.contains(&g.id)
    }

    /// `St.logImpasse`.
    fn log_impasse(&mut self, k: Impasse) {
        self.log.push(format!("{}: ==>S: S{} ({})", self.dc, self.next_id - 1, impasse_trace(k)));
        let (id, level) = self.goals.iter().max_by_key(|g| g.level).map(|g| (g.id, g.level)).unwrap_or((0, 0));
        self.events.push(Ev::State { dc: self.dc, level, id, what: impasse_trace(k).to_string() });
    }

    /// `St.newImpasse`.
    pub fn new_impasse(&mut self, g: &Goal, k: Impasse, attr: Sym, items: Vec<Sym>) {
        if self.wait_snc && k == Impasse::StateNoChange {
            if let Some((k2, _, _)) = &g.impasse {
                self.log.push(format!("{}: ==>S: S{} ({})", self.dc, g.id, impasse_trace(*k2)));
                self.events.push(Ev::State { dc: self.dc, level: g.level, id: g.id, what: impasse_trace(*k2).to_string() });
            } else {
                // Departure from soar-lean: Soar prints the waiting top state's line too
                // (`print_lowest_slot_in_context_stack`: "==>S: S1 "); trace only, not the log
                self.events.push(Ev::State { dc: self.dc, level: g.level, id: g.id, what: String::new() });
            }
            return;
        }
        self.create_substate(g, k, attr, items);
        self.log_impasse(k);
        if (k == Impasse::StateNoChange || k == Impasse::OperatorNoChange) && g.level + 1 > self.max_goal_depth {
            self.halted = true;
            self.out.push(format!("Goal stack depth exceeded {} on a no-change impasse.", self.max_goal_depth));
            // (printed before the new state's trace line)
            let at = self.events.len().saturating_sub(1);
            // (a trace event, so that it stays ahead of the new state's `=>WM:` lines)
            // (printed whatever the trace settings; a leading `<warning>` marks it so)
            let mut v = super::trace::xml_string("warning", "\nGoal stack depth exceeded on a no-change impasse.\n");
            v.extend(super::trace::xml_string(
                "warning",
                "Soar appears to be in an infinite loop.  \nContinuing to subgoal may cause Soar to \nexceed the program stack of your system.\n",
            ));
            v.push(super::trace::TP::L(format!(
                "\nGoal stack depth exceeded {} on a no-change impasse.\nSoar appears to be in an infinite loop.  \nContinuing to subgoal may cause Soar to \nexceed the program stack of your system.\n",
                self.max_goal_depth
            )));
            self.events.insert(at, Ev::Tr(v));
        }
    }

    /// `St.decideImpasse`: `true` when the decision continues below (`.inr`).
    pub fn decide_impasse(&mut self, g: &Goal, child: Option<&Goal>, k: Impasse, attr: Sym, items: Vec<Sym>) -> bool {
        if self.selected(g.id).is_none() {
            self.osk.retain(|x| x.0 != g.id);
        }
        match child {
            Some(c) => {
                if c.impasse.as_ref().map(|(k2, a2, _)| (*k2, a2.clone())) == Some((k, attr.clone())) {
                    let cid = c.id;
                    let ps = self.prefs_for(g.id);
                    self.arch.retain(|w| !(w.id == cid && is_item_attr(&w.attr)));
                    self.arch.extend(impasse_items(cid, &ps, &items));
                    if self.rete_on {
                        let is_count = |w: &Wme| w.id == cid && (w.attr == Sym::str("item-count") || w.attr == Sym::str("non-numeric-count"));
                        self.tt.retain(|(w, _)| !is_count(w));
                    }
                    for g2 in self.goals.iter_mut() {
                        if g2.id == cid {
                            g2.impasse = Some((k, attr.clone(), items.clone()));
                        }
                    }
                    true
                } else {
                    let cid = c.id;
                    self.tr(
                        super::trace::TR_CONSIST,
                        vec![super::trace::l("Removing state "), super::trace::TP::S(Sym::Id(cid)), super::trace::l(" because it's the wrong type of impasse.\n")],
                    );
                    self.remove_goals_from(g.level + 1);
                    self.new_impasse(g, k, attr, items);
                    false
                }
            }
            None => {
                self.new_impasse(g, k, attr, items);
                false
            }
        }
    }

    /// `St.decideSelect` (no operator selection knowledge without learning; no RL update).
    pub fn decide_select(&mut self, g: &Goal, o: Sym) {
        let wp = self.win_pref(g.id, &o);
        let uid = wp.as_ref().and_then(|p| self.inst_by_id(p.inst)).map(|i| i.uid.clone());
        if let Some(c) = self.goal_at(g.level + 1) {
            self.tr(
                super::trace::TR_CONSIST,
                vec![super::trace::l("Removing state "), super::trace::TP::S(Sym::Id(c.id)), super::trace::l(" because of a decision.\n")],
            );
        }
        self.remove_goals_from(g.level + 1);
        self.arch.push(wv(g.id, "operator", o.clone()));
        let name = self.name_of(&o);
        self.log.push(format!("{}: O: {}", self.dc, name));
        self.events.push(Ev::Op { dc: self.dc, level: g.level, op: o.clone(), name: name.clone() });
        let osk = std::mem::take(&mut self.osk);
        self.osk = osk.into_iter().filter(|x| x.0 != g.id && self.is_goal(x.0)).collect();
        let mut op = vec![];
        if let Some(p) = &wp {
            op.push((g.id, p.pid));
        }
        op.extend(self.op_pref.iter().filter(|e| e.0 != g.id).cloned());
        self.op_pref = op;
        let mut ou = vec![];
        if let Some(u) = uid {
            ou.push((g.id, u));
        }
        ou.extend(self.op_uid.iter().filter(|e| e.0 != g.id).cloned());
        self.op_uid = ou;
        if self.verbose {
            let sig = self.op_sig(&o);
            self.firings.push(format!("{} selected {}", self.dc, sig));
        }
    }

    /// `St.decideSlot`: `true` when the decision continues below.
    pub fn decide_slot(&mut self, choose: &Choose, g: &Goal, child: Option<&Goal>, dec: bool) -> bool {
        if !dec {
            return if self.selected(g.id).is_some() {
                self.decide_impasse(g, child, Impasse::OperatorNoChange, Sym::str("operator"), vec![])
            } else {
                self.decide_impasse(g, child, Impasse::StateNoChange, Sym::str("state"), vec![])
            };
        }
        let ps = self.prefs_for(g.id);
        // `select_force`: a forced choice among the acceptable candidates wins outright
        if let Some(f) = self.forced.clone() {
            if ps.iter().any(|p| p.kind == PrefKind::Acceptable && p.op == f) {
                self.forced = None;
                self.decide_select(g, f);
                return false;
            }
        }
        let t = self.pick_tie(choose, &ps, g.id);
        match resolve(|_| t.clone(), &ps) {
            Decision::Winner(o) => {
                self.decide_select(g, o);
                false
            }
            Decision::Impasse(Impasse::StateNoChange, _) => self.decide_impasse(g, child, Impasse::StateNoChange, Sym::str("state"), vec![]),
            Decision::Impasse(k, items) => self.decide_impasse(g, child, k, Sym::str("operator"), items),
        }
    }

    fn goal_at(&self, lv: u64) -> Option<Goal> {
        self.goals.iter().find(|g| g.level == lv).cloned()
    }

    /// `St.decide`: the decision phase.
    pub fn decide(&mut self, choose: &Choose) {
        let mut lv = match self.ctx_top {
            Some(t) => t,
            None => self.goals.iter().map(|g| g.level).fold(1, u64::max),
        };
        for _ in 0..self.goals.len() {
            let Some(g) = self.goal_at(lv) else { break };
            let child = self.goal_at(lv + 1);
            let dec = self.decidable(&g);
            if !dec && child.is_some() {
                lv += 1;
                continue;
            }
            self.ctx_changed.retain(|x| *x != g.id);
            if !self.decide_slot(choose, &g, child.as_ref(), dec) {
                break;
            }
            lv += 1;
        }
        self.ctx_top = None;
    }

    /// `St.decisionConsistent`.
    pub fn decision_consistent(&self, g: &Goal, choose: &Choose) -> bool {
        let cur = self.selected(g.id);
        let child = self.goal_at(g.level + 1);
        let cur_t: Option<Impasse> = match child.as_ref().and_then(|c| c.impasse.as_ref()) {
            Some((k, _, _)) => {
                if cur.is_some() && (*k == Impasse::OperatorNoChange || *k == Impasse::StateNoChange) {
                    None
                } else {
                    Some(*k)
                }
            }
            None => None,
        };
        let keep_cur = |l: &[Sym]| -> Sym {
            match &cur {
                Some(c) if l.contains(c) => c.clone(),
                _ => choose(l),
            }
        };
        match resolve(keep_cur, &self.prefs_for(g.id)) {
            Decision::Winner(o) => {
                cur_t.is_none()
                    && match &cur {
                        Some(c) => o == *c,
                        None => child.is_none(),
                    }
            }
            Decision::Impasse(Impasse::StateNoChange, _) => cur_t.is_none() && cur.is_none() && child.is_none(),
            Decision::Impasse(k, _) => cur_t == Some(k) && k != Impasse::OperatorNoChange,
        }
    }

    /// `St.consistentThrough`.
    pub fn consistent_through(&mut self, l: u64, choose: &Choose) -> bool {
        let Some(top) = self.ctx_top else { return true };
        let bad = self
            .goals
            .iter()
            .filter(|g| g.level >= top && g.level <= l)
            .find(|g| {
                (self.goals.iter().any(|h| h.level == g.level + 1) || self.selected(g.id).is_some())
                    && self.ctx_changed.contains(&g.id)
                    && !self.decision_consistent(g, choose)
            })
            .cloned();
        match bad {
            Some(g) => {
                if self.tr_on(super::trace::TR_CONSIST) {
                    use super::trace::{l, TP};
                    let gid = TP::S(Sym::Id(g.id));
                    let mut v = vec![l("Removing substates of "), gid.clone(), l(" because the operator last selected in "), gid.clone()];
                    v.push(l(" is not\nconsistent with the current preferences.\n"));
                    if self.selected(g.id).is_none() {
                        v.extend([l("\n       REMOVING CONTEXT SLOT: Slot Identifier ["), gid.clone(), l("] and attribute [operator]\n")]);
                    }
                    v.extend([l("\n          Decision for goal ["), gid, l("] is inconsistent.  Replacing it with....\n")]);
                    self.tr(super::trace::TR_CONSIST, v);
                }
                let snap = self.tr_snap();
                self.remove_operator(&g);
                self.sync(4);
                self.tr_removed(snap);
                false
            }
            None => true,
        }
    }

    /// `St.checkIf`.
    fn check_if(&mut self, c: bool, l: u64, choose: &Choose) -> bool {
        if c { self.consistent_through(l, choose) } else { true }
    }

    fn bottom(&self) -> u64 {
        self.goals.iter().map(|g| g.level).fold(1, u64::max)
    }

    fn highest(&self, pd: &Pend, ph: Phase) -> u64 {
        self.goals.iter().map(|g| g.level).filter(|l| pd.active(ph, *l)).fold(1000000, u64::min)
    }

    /// `St.determineIn`.
    #[allow(clippy::too_many_arguments)]
    pub fn determine_in(&mut self, pd: Pend, ph: Phase, prev: u64, ft: Firing, n: u64, max_elab: u64, choose: &Choose) -> Next {
        let after = |ok: bool, h: u64, ft: Firing, pd: Pend| if ok { Next::Fire(h, ft, pd) } else { Next::Stop };
        if !self.goals.iter().any(|g| pd.active(ph, g.level)) {
            let b = self.bottom();
            self.check_if(pd.minor_q(b, ft), b, choose);
            return Next::Stop;
        }
        if n >= max_elab {
            self.log.push(format!("{}: max-elaborations reached", self.dc));
            self.events.push(Ev::Text(format!(
                "\nWarning: reached max-elaborations; proceeding to {} phase.",
                if ph == Phase::Apply { "output" } else { "decide" }
            )));
            return Next::Stop;
        }
        let h = self.highest(&pd, ph);
        let t = pd.type_at(ph, h);
        if prev == 0 {
            Next::Fire(h, t, pd)
        } else if h > prev {
            // `St.lowerStep`
            let ok = self.check_if(ph == Phase::Propose || pd.minor_q(prev, ft), prev, choose);
            if !ok {
                return Next::Stop;
            }
            let saved = self.goal_at(h).and_then(|g| g.saved_ft);
            match (ph, saved) {
                (Phase::Apply, Some(st)) => {
                    let ok = self.check_if(pd.minor_q(h, st), h, choose);
                    after(ok, h, t, pd)
                }
                _ => Next::Fire(h, t, pd),
            }
        } else if h == prev {
            let ok = self.check_if(ph == Phase::Apply && pd.minor_q(h, ft), h, choose);
            after(ok, h, t, pd)
        } else {
            for g in self.goals.iter_mut() {
                if g.level == prev {
                    g.saved_ft = Some(ft);
                }
            }
            let ok = self.consistent_through(h, choose);
            after(ok, h, t, pd)
        }
    }

    /// `St.determine`.
    #[allow(clippy::too_many_arguments)]
    pub fn determine(&mut self, pm: &[Production], ph: Phase, prev: u64, ft: Firing, n: u64, max_elab: u64, choose: &Choose) -> Next {
        self.retag();
        self.rete_sync(pm);
        let pd = self.pending(pm);
        self.rete_note(&pd);
        let pd = self.rete_order(pd);
        self.cur_phase = if ph == Phase::Propose { 1 } else { 3 };
        self.note_interrupts(&pd);
        self.determine_in(pd, ph, prev, ft, n, max_elab, choose)
    }

    /// `St.trackSlots`.
    pub fn track_slots(&mut self) {
        if !self.smem_on {
            return;
        }
        let wm = self.wm();
        let wm_s: HashSet<&Wme> = wm.iter().collect();
        let mut present: Vec<(u64, Sym)> = vec![];
        let mut seen: HashSet<(u64, Sym)> = HashSet::new();
        for w in &wm {
            let k = (w.id, w.attr.clone());
            if seen.insert(k.clone()) {
                present.push(k);
            }
        }
        let kept: Vec<(u64, Sym)> = self.slot_seq.iter().filter(|k| seen.contains(*k)).cloned().collect();
        let kept_s: HashSet<&(u64, Sym)> = kept.iter().collect();
        let mut new: Vec<(u64, Sym)> = present.iter().filter(|k| !kept_s.contains(k)).cloned().collect();
        new.reverse();
        let kept_e: Vec<(Wme, u64)> = self.elem_seq.iter().filter(|p| wm_s.contains(&p.0)).cloned().collect();
        let kept_es: HashSet<&Wme> = kept_e.iter().map(|p| &p.0).collect();
        let new_e: Vec<(Wme, u64)> = wm.iter().filter(|w| !kept_es.contains(w)).map(|w| (w.clone(), self.wave_no)).collect();
        let mut ss = kept;
        ss.extend(new);
        let mut es = kept_e;
        es.extend(new_e);
        self.slot_seq = ss;
        self.elem_seq = es;
        self.wave_no += 1;
    }

    /// `St.phaseLoop`.
    pub fn phase_loop(&mut self, pm: &[Production], ph: Phase, choose: &Choose, max_elab: u64) {
        let mut pr = PhaseRun::new(ph);
        self.phase_advance(pm, &mut pr, choose, max_elab);
        while !pr.done {
            self.phase_fire(pm, &mut pr, choose, max_elab);
        }
    }

    /// The top of one pass of `St.phaseLoop`: the nil-goal cycle if it comes first, then
    /// what fires next. A phase that stops is finished here.
    pub fn phase_advance(&mut self, pm: &[Production], pr: &mut PhaseRun, choose: &Choose, max_elab: u64) {
        let ph = pr.ph;
        if pr.iters >= max_elab + 2 {
            pr.done = true;
            return;
        }
        pr.iters += 1;
        if self.nil_ret && self.nil_first && !self.halted {
            self.nil_cycle(ph);
        }
        pr.nil0 = self.nil_ret;
        match self.determine(pm, ph, pr.prev, pr.ft, pr.n, max_elab, choose) {
            Next::Stop => {
                if pr.nil0 && !self.halted {
                    self.nil_cycle(ph);
                }
                pr.done = true;
            }
            nx => pr.next = Some(nx),
        }
    }

    /// The rest of the pass: one elaboration cycle, then the top of the next pass (Soar's
    /// `run -e` step: the cycle and its phase's quiescence test).
    pub fn phase_fire(&mut self, pm: &[Production], pr: &mut PhaseRun, choose: &Choose, max_elab: u64) {
        let ph = pr.ph;
        let Some(Next::Fire(h, ft2, pd)) = pr.next.take() else {
            pr.done = true;
            return;
        };
        if pr.nil0 {
            self.nil_ret = false;
            self.nil_first = false;
            self.nil_defer.clear();
            self.nil_wm.clear();
        }
        self.firing = ft2;
        self.stats.elab_cycles += 1;
        if ft2 == Firing::Pe {
            self.stats.pe_cycles += 1;
        }
        if ph == Phase::Apply && self.tr_on(super::trace::TR_PHASES) {
            let t = if ft2 == Firing::Pe { "PE" } else { "IE" };
            self.tr_fireprods(t, h);
        }
        self.elab_cycle(ph, ft2, h, &pd);
        self.track_slots();
        self.tr_apply = ph == Phase::Apply;
        self.smem_pass(true);
        self.tr_apply = false;
        if self.halted {
            let nx = self.determine(pm, ph, h, ft2, pr.n + 1, max_elab, choose);
            pr.done = true;
            // (Soar leaves a phase that halts with work still to do without ending it)
            pr.cut = !matches!(nx, Next::Stop);
            return;
        }
        pr.prev = h;
        pr.ft = ft2;
        pr.n += 1;
        self.phase_advance(pm, pr, choose, max_elab);
    }

    /// Soar retracts the instantiations of a removed state in a later elaboration cycle
    /// (`nil_goal_retractions`): with whatever else is ready then, or in a cycle of their own
    /// (active level 0) when nothing else is, which is also the case when the retractions take
    /// away results that the specification removed with the state. The specification retracts
    /// them with the state, so this cycle changes nothing but the elaboration count and the
    /// trace.
    fn nil_cycle(&mut self, ph: Phase) {
        use super::trace::{l, TP, TR_WATERFALL};
        self.nil_ret = false;
        self.nil_first = false;
        self.stats.elab_cycles += 1;
        self.stats.inner_cycles += 1;
        if ph == Phase::Apply {
            self.tr_fireprods("IE", 0);
        }
        self.tr(TR_WATERFALL, vec![l("\n--- Inner Elaboration Phase, active level 0 goal # ---\n")]);
        let _ = TP::Fresh;
        if ph == Phase::Apply {
            self.tr_changewm("IE");
        }
        self.tr_nil_wm();
    }

    /// `St.propose`.
    pub fn propose(&mut self, pm: &[Production], choose: &Choose, max_elab: u64) {
        self.phase_begin(Phase::Propose);
        self.phase_loop(pm, Phase::Propose, choose, max_elab);
    }

    /// What `St.propose` and `St.apply` do before their loop.
    pub fn phase_begin(&mut self, ph: Phase) -> PhaseRun {
        for g in self.goals.iter_mut() {
            g.saved_ft = None;
        }
        self.firing = if ph == Phase::Propose { Firing::Ie } else { Firing::Pe };
        PhaseRun::new(ph)
    }

    /// `St.apply`.
    pub fn apply(&mut self, pm: &[Production], choose: &Choose, max_elab: u64) {
        self.phase_begin(Phase::Apply);
        self.phase_loop(pm, Phase::Apply, choose, max_elab);
    }

    /// `St.output`: the output link's structure.
    pub fn output(&self) -> Vec<Wme> {
        let wm = self.wm();
        let ids = reach(wm.iter(), &[OUTPUT_LINK]);
        wm.into_iter().filter(|w| (ids.contains(&w.id) && w.id != OUTPUT_LINK) || w.id == OUTPUT_LINK).collect()
    }

    /// `St.cycleElab`: input and proposal.
    pub fn cycle_elab(&mut self, inp: Vec<Wme>, pm: &[Production], choose: &Choose, max_elab: u64) {
        self.input_phase(inp);
        self.propose(pm, choose, max_elab);
        self.phase_sample();
    }

    /// The input phase of `St.cycleElab` (everything before the proposal loop).
    pub fn input_phase(&mut self, inp: Vec<Wme>) {
        let t_next0 = self.t_next;
        self.input = inp;
        self.dc += 1;
        self.gc();
        self.gds_check();
        if t_next0 == 1 && self.rete_on {
            self.soar_retag(1, &[]);
        }
        // before the first working-memory phase the elements have no timetags yet
        if !self.sample_off {
            let nw = self.wm_size();
            self.stats.sample(nw);
        }
        self.sp_sync();
    }

    /// A statistics sample of working memory's size at the end of a phase.
    pub fn phase_sample(&mut self) {
        if !self.sample_off {
            let nw = self.wm_count();
            self.stats.sample(nw);
        }
    }

    /// `St.cycleDec`: the decision phase and the working-memory phase after it.
    pub fn cycle_dec(&mut self, choose: &Choose) {
        let pre = self.snap();
        self.decide(choose);
        self.wm_phase(&pre);
        self.sp_sync();
        self.phase_sample();
        self.explore = self.explore.update();
    }

    /// `St.cycleApply`: application and output.
    pub fn cycle_apply(&mut self, pm: &[Production], choose: &Choose, max_elab: u64) {
        if self.halted {
            return;
        }
        self.apply(pm, choose, max_elab);
        self.phase_sample();
        self.tr_phase("\n--- END Application Phase ---\n", "apply", true);
        if self.halted || self.stopped {
            return;
        }
        self.output_phase();
    }

    /// The output phase of `St.cycleApply`.
    pub fn output_phase(&mut self) {
        self.tr_phase("\n--- Output Phase ---\n", "output", false);
        self.smem_pass(false);
        self.phase_sample();
        // (`xml_invoke_callback`: the XML trace goes out after the output phase, before its
        // closing line)
        self.events.push(Ev::XFlush);
        self.tr_phase("\n--- END Output Phase ---\n", "output", true);
    }

    /// `St.cycleFrom`.
    pub fn cycle_from(&mut self, inp: Vec<Wme>, pm: &[Production], choose: &Choose, max_elab: u64) {
        self.cycle_elab(inp, pm, choose, max_elab);
        if self.halted || self.stopped {
            return;
        }
        self.cycle_dec(choose);
        let me = self.max_elab;
        self.cycle_apply(pm, choose, me);
    }

    /// `St.cycle`.
    pub fn cycle(&mut self, pm: &[Production], input: &InputFn, choose: &Choose, max_elab: u64) {
        let out = self.output();
        let inp = input(self.dc, &out);
        self.cycle_from(inp, pm, choose, max_elab);
    }

    /// `St.run` (no reinforcement learning, so no update at a halt).
    pub fn run(&mut self, pm: &[Production], input: &InputFn, n: u64, choose: &Choose) {
        for _ in 0..n {
            if self.halted || self.stopped {
                return;
            }
            let me = self.max_elab;
            self.cycle(pm, input, choose, me);
        }
    }
}

impl St {
    /// `p_node_left_addition`'s `:interrupt`: a new match of a rule whose interrupt flag is
    /// set (in the source or by `production break`) stops the agent at the end of the phase.
    /// A match is new when it was not already waiting to fire (a rematch of an instantiation
    /// that has not retracted is not an addition).
    pub fn note_interrupts(&mut self, pd: &Pend) {
        if self.int_prods.is_empty() && self.int_seen.is_empty() {
            return;
        }
        let mut now: HashSet<(String, Vec<u64>)> = HashSet::new();
        // (in the order the matches reached their production nodes)
        let mut ms: Vec<&Match> = pd.o_ass.iter().chain(pd.i_ass.iter()).collect();
        if self.rete_on {
            let tm = self.tt_map();
            ms.sort_by_cached_key(|m| self.rete.live.get(&self.rete_key(&tm, &m.prod, &m.ws)).copied().unwrap_or(0));
        }
        for m in ms {
            if !self.int_prods.contains_key(&m.prod.name) {
                continue;
            }
            let k = m.key();
            now.insert(k.clone());
            if self.int_seen.contains(&k) {
                continue;
            }
            let c = self.int_prods.get_mut(&m.prod.name).unwrap();
            *c += 1;
            let c = *c;
            let at = self.wm_ev0.min(self.events.len());
            self.wm_ev0 = at + 1;
            self.events.insert(at, Ev::Always(format!(
                "\n*** Production match-time interrupt (:interrupt), probably from {}\n    [Phase] (Interrupt, Stop) is [{}] ({},1)\n",
                Sym::Str(crate::sym::IStr::from(m.prod.name.clone())).to_soar(),
                self.cur_phase,
                c
            )));
            self.stopped = true;
            self.stop_reason = Some(":interrupt".into());
        }
        self.int_seen = now;
    }
}
