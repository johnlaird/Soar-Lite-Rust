//! The decider (Soar's decide.cpp): preference semantics, impasses and substates, context and
//! non-context slot decisions, goal-dependency sets, and the preference, working-memory and
//! decision phases.

use super::core::*;
use super::list::{self as dl, Head, NIL};
use super::sym::Sym;
use super::wm::{PrefAG, PrefI, PrefT, SlotC, SlotL, WmeG, WmeS};
use crate::sym::Sym as SSym;

/// `is_module_wme` protection in `decide_non_context_slot` (off: as the 9.6.6 release).
const PROTECT_MODULE_WMES: bool = false;

impl Kernel {
    #[inline]
    fn flag(&self, s: Sym) -> u8 {
        self.syms.get(s).flag
    }
    #[inline]
    fn set_flag(&mut self, s: Sym, f: u8) {
        self.syms.get_mut(s).flag = f;
    }
    #[inline]
    fn pval(&self, p: u32) -> Sym {
        self.prefs.get(p).value
    }
    #[inline]
    fn pnext(&self, p: u32) -> u32 {
        self.prefs.get(p).tlink.next
    }
    #[inline]
    fn ncand(&self, p: u32) -> u32 {
        self.prefs.get(p).next_candidate
    }
    #[inline]
    fn set_ncand(&mut self, p: u32, n: u32) {
        self.prefs.get_mut(p).next_candidate = n;
    }
    #[inline]
    fn sp(&self, s: u32, ty: u8) -> u32 {
        self.slots.get(s).prefs[ty as usize].first
    }

    pub fn int_sym(&mut self, n: i64) -> Sym {
        self.syms.intern(&SSym::int(n as i128))
    }

    /// `run_non_context_preference_semantics`.
    pub fn run_non_context_preference_semantics(&mut self, s: u32) -> u32 {
        let mut candidates = NIL;
        if self.slots.get(s).all_prefs.is_empty() {
            self.mark_slot_for_possible_removal(s);
        } else {
            let mut p = self.sp(s, ACCEPTABLE);
            while p != NIL {
                self.set_flag(self.pval(p), CANDIDATE_DF);
                p = self.pnext(p);
            }
            let mut p = self.sp(s, REJECT);
            while p != NIL {
                self.set_flag(self.pval(p), NOTHING_DF);
                p = self.pnext(p);
            }
            let mut p = self.sp(s, ACCEPTABLE);
            while p != NIL {
                let v = self.pval(p);
                if self.flag(v) == CANDIDATE_DF {
                    self.set_ncand(p, candidates);
                    candidates = p;
                    self.set_flag(v, NOTHING_DF);
                }
                p = self.pnext(p);
            }
        }
        candidates
    }

    /// Unlink candidates whose value's flag fails `keep` (Soar's prev_cand loops).
    fn filter_cands(&mut self, mut candidates: u32, keep: impl Fn(u8) -> bool) -> u32 {
        let mut prev = NIL;
        let mut cand = candidates;
        while cand != NIL {
            let nx = self.ncand(cand);
            if !keep(self.flag(self.pval(cand))) {
                if prev != NIL {
                    self.set_ncand(prev, nx);
                } else {
                    candidates = nx;
                }
            } else {
                prev = cand;
            }
            cand = nx;
        }
        candidates
    }


    // ---- operator selection knowledge (ebc_osk.cpp) ----

    /// `clear_preference_list` on a slot's OSK prefs.
    pub fn clear_slot_osk(&mut self, s: u32) {
        let l = std::mem::take(&mut self.slots.get_mut(s).osk_prefs);
        for p in l {
            self.pref_remove_ref(p);
        }
    }

    /// `add_to_OSK`.
    fn add_to_osk(&mut self, s: u32, p: u32, unique: bool) {
        let (pt, pv, pr) = {
            let x = self.prefs.get(p);
            (x.ty, x.value, x.referent)
        };
        let mut exists = false;
        for &l in &self.slots.get(s).osk_prefs {
            if l == p {
                exists = true;
                break;
            }
            if unique {
                let x = self.prefs.get(l);
                let (lt, lv, lr) = (x.ty, x.value, x.referent);
                exists = if (pt == BETTER || pt == WORSE) && (lt == BETTER || lt == WORSE) {
                    if pt == lt {
                        pv == lv && pr == lr
                    } else {
                        pv == lr && pr == lv
                    }
                } else if pt == BINARY_INDIFFERENT && lt == BINARY_INDIFFERENT {
                    (pv == lv && pr == lr) || (pv == lr && pr == lv)
                } else {
                    pv == lv && pt == lt
                };
                if exists {
                    break;
                }
            }
        }
        if !exists {
            self.slots.get_mut(s).osk_prefs.insert(0, p);
            self.pref_add_ref(p);
        }
    }

    /// `update_proposal_OSK`.
    fn update_proposal_osk(&mut self, s: u32, winner: u32) {
        let t = self.slots.get(s).inst_with_temp_osk;
        if t != NIL {
            let i = self.insts.get_mut(t);
            i.osk_proposal_prefs.clear();
            i.osk_proposal_slot = NIL;
            self.slots.get_mut(s).inst_with_temp_osk = NIL;
        }
        if winner != NIL {
            let wi = self.prefs.get(winner).inst;
            if wi == NIL {
                return;
            }
            self.slots.get_mut(s).inst_with_temp_osk = wi;
            self.insts.get_mut(wi).osk_proposal_slot = s;
            // (`copy_proposal_OSK`: pushed one by one, so reversed)
            if self.add_osk {
                let l = self.slots.get(s).osk_prefs.clone();
                let i = self.insts.get_mut(wi);
                for p in l {
                    i.osk_proposal_prefs.insert(0, p);
                }
            }
        }
    }

    /// `copy_OSK`: the OSK prefs (and prohibits) of the slots this instantiation's conditions
    /// were supported through.
    pub fn copy_osk(&mut self, inst: u32) {
        let mgl = self.insts.get(inst).match_goal_level;
        let mut out: Vec<u32> = vec![];
        let n = self.insts.get(inst).conds.len();
        for k in 0..n {
            let c = &self.insts.get(inst).conds[k];
            if c.kind != 0 || c.trace == NIL {
                continue;
            }
            let (id, acc, tr) = (c.id, c.acc, c.trace);
            let sl = self.prefs.get(tr).slot;
            if sl == NIL {
                continue;
            }
            if self.add_osk && !self.slots.get(sl).osk_prefs.is_empty() && self.level(id) == mgl && !acc {
                for &p in &self.slots.get(sl).osk_prefs {
                    out.insert(0, p);
                }
            }
            let mut p = self.slots.get(sl).prefs[PROHIBIT as usize].first;
            while p != NIL {
                out.insert(0, p);
                p = self.prefs.get(p).tlink.next;
            }
        }
        for &p in &out {
            self.pref_add_ref(p);
        }
        self.insts.get_mut(inst).osk_prefs = out;
    }

    /// The OSK exits of `run_preference_semantics`: clear the slot's set when nothing was
    /// chosen, then record the winner's proposal knowledge.
    fn osk_exit(&mut self, add: bool, s: u32, winner: u32, clear: bool) {
        if !add {
            return;
        }
        if clear && !self.slots.get(s).osk_prefs.is_empty() {
            self.clear_slot_osk(s);
        }
        self.update_proposal_osk(s, winner);
    }

    /// `run_preference_semantics` (no RL). Returns the impasse type and candidates.
    pub fn run_preference_semantics(&mut self, s: u32, consistency: bool) -> (u8, u32) {
        let add = self.add_osk && !consistency && {
            let id = self.slots.get(s).id;
            self.level(id) > TOP_GOAL_LEVEL
        };
        if add && !self.slots.get(s).osk_prefs.is_empty() {
            self.clear_slot_osk(s);
        }
        let (t, c) = self.run_preference_semantics_osk(s, consistency, add);
        (t, c)
    }

    fn run_preference_semantics_osk(&mut self, s: u32, consistency: bool, add: bool) -> (u8, u32) {
        if self.slots.get(s).all_prefs.is_empty() {
            self.osk_exit(add, s, NIL, false);
            return (NONE_IMPASSE, NIL);
        }
        // `select_force` (`decide select`): the operator named, if it is a candidate
        if !consistency && self.select_operator.is_some() {
            let want = self.select_operator.clone().unwrap();
            let mut p = self.sp(s, ACCEPTABLE);
            while p != NIL {
                let v = self.pval(p);
                if self.is_id(v) {
                    let d = self.idd(v);
                    if format!("{}{}", d.letter as char, d.num) == want {
                        self.set_ncand(p, NIL);
                        self.select_operator = None;
                        if !self.predicting && self.rl_on() {
                            self.rl_tabulate_reward_values();
                            self.compute_value_of_candidate(p, s, 0.0);
                            let (v, c) = (self.prefs.get(p).numeric_value, self.prefs.get(p).rl_contribution);
                            let goal = self.slots.get(s).id;
                            self.rl_perform_update(v, c, goal, true);
                        }
                        self.osk_exit(add, s, p, false);
                        return (NONE_IMPASSE, p);
                    }
                }
                p = self.pnext(p);
            }
        }
        if self.sp(s, REQUIRE) != NIL {
            let mut p = self.sp(s, REQUIRE);
            while p != NIL {
                self.set_flag(self.pval(p), NOTHING_DF);
                p = self.pnext(p);
            }
            let mut candidates = NIL;
            let mut p = self.sp(s, REQUIRE);
            while p != NIL {
                let v = self.pval(p);
                if self.flag(v) == NOTHING_DF {
                    self.set_ncand(p, candidates);
                    candidates = p;
                    self.set_flag(v, CANDIDATE_DF);
                }
                p = self.pnext(p);
            }
            if self.ncand(candidates) != NIL {
                self.osk_exit(add, s, NIL, false);
                return (CONSTRAINT_FAILURE_IMPASSE, candidates);
            }
            let value = self.pval(candidates);
            let mut p = self.sp(s, PROHIBIT);
            while p != NIL {
                if self.pval(p) == value {
                    self.osk_exit(add, s, NIL, false);
                    return (CONSTRAINT_FAILURE_IMPASSE, candidates);
                }
                p = self.pnext(p);
            }
            self.rl_update_for_one_candidate(s, consistency, candidates);
            self.osk_exit(add, s, candidates, false);
            return (NONE_IMPASSE, candidates);
        }
        for ty in [ACCEPTABLE] {
            let mut p = self.sp(s, ty);
            while p != NIL {
                self.set_flag(self.pval(p), CANDIDATE_DF);
                p = self.pnext(p);
            }
        }
        for ty in [PROHIBIT, REJECT] {
            let mut p = self.sp(s, ty);
            while p != NIL {
                self.set_flag(self.pval(p), NOTHING_DF);
                p = self.pnext(p);
            }
        }
        let mut candidates = NIL;
        let mut p = self.sp(s, ACCEPTABLE);
        while p != NIL {
            let v = self.pval(p);
            if self.flag(v) == CANDIDATE_DF {
                self.set_ncand(p, candidates);
                candidates = p;
                self.set_flag(v, NOTHING_DF);
            }
            p = self.pnext(p);
        }
        if add && (self.sp(s, PROHIBIT) != NIL || self.sp(s, REJECT) != NIL) {
            for ty in [PROHIBIT, REJECT] {
                let mut p = self.sp(s, ty);
                while p != NIL {
                    self.add_to_osk(s, p, true);
                    p = self.pnext(p);
                }
            }
        }
        if candidates == NIL || self.ncand(candidates) == NIL {
            if candidates != NIL {
                self.rl_update_for_one_candidate(s, consistency, candidates);
            }
            self.osk_exit(add, s, candidates, candidates == NIL);
            return (NONE_IMPASSE, candidates);
        }
        // better/worse
        if self.sp(s, BETTER) != NIL || self.sp(s, WORSE) != NIL {
            for ty in [BETTER, WORSE] {
                let mut p = self.sp(s, ty);
                while p != NIL {
                    let (v, r) = (self.pval(p), self.prefs.get(p).referent);
                    self.set_flag(v, NOTHING_DF);
                    self.set_flag(r, NOTHING_DF);
                    p = self.pnext(p);
                }
            }
            let mut c = candidates;
            while c != NIL {
                self.set_flag(self.pval(c), CANDIDATE_DF);
                c = self.ncand(c);
            }
            for (ty, mark_j) in [(BETTER, false), (WORSE, true)] {
                let mut p = self.sp(s, ty);
                while p != NIL {
                    let (j, k) = (self.pval(p), self.prefs.get(p).referent);
                    if j != k {
                        let (fj, fk) = (self.flag(j), self.flag(k));
                        if fj != 0 && fk != 0 && (fj == CANDIDATE_DF || fk == CANDIDATE_DF) {
                            self.set_flag(if mark_j { j } else { k }, CONFLICTED_DF);
                        }
                    }
                    p = self.pnext(p);
                }
            }
            let mut c = candidates;
            while c != NIL {
                if self.flag(self.pval(c)) == CANDIDATE_DF {
                    break;
                }
                c = self.ncand(c);
            }
            if c == NIL {
                let candidates = self.filter_cands(candidates, |f| f == CONFLICTED_DF);
                self.osk_exit(add, s, NIL, true);
                return (CONFLICT_IMPASSE, candidates);
            }
            candidates = self.filter_cands(candidates, |f| f != CONFLICTED_DF);
            if add {
                let mut c = candidates;
                while c != NIL {
                    let cv = self.pval(c);
                    let mut p = self.sp(s, BETTER);
                    while p != NIL {
                        if self.pval(p) == cv {
                            self.add_to_osk(s, p, true);
                        }
                        p = self.pnext(p);
                    }
                    let mut p = self.sp(s, WORSE);
                    while p != NIL {
                        if self.prefs.get(p).referent == cv {
                            self.add_to_osk(s, p, true);
                        }
                        p = self.pnext(p);
                    }
                    c = self.ncand(c);
                }
            }
        }
        if candidates == NIL || self.ncand(candidates) == NIL {
            if candidates != NIL {
                self.rl_update_for_one_candidate(s, consistency, candidates);
            }
            self.osk_exit(add, s, candidates, candidates == NIL);
            return (NONE_IMPASSE, candidates);
        }
        // best
        if self.sp(s, BEST) != NIL {
            let mut c = candidates;
            while c != NIL {
                self.set_flag(self.pval(c), NOTHING_DF);
                c = self.ncand(c);
            }
            let mut p = self.sp(s, BEST);
            while p != NIL {
                self.set_flag(self.pval(p), BEST_DF);
                p = self.pnext(p);
            }
            let mut prev = NIL;
            let mut c = candidates;
            while c != NIL {
                let nx = self.ncand(c);
                if self.flag(self.pval(c)) == BEST_DF {
                    if add {
                        let cv = self.pval(c);
                        let mut p = self.sp(s, BEST);
                        while p != NIL {
                            if self.pval(p) == cv {
                                self.add_to_osk(s, p, true);
                            }
                            p = self.pnext(p);
                        }
                    }
                    if prev != NIL {
                        self.set_ncand(prev, c);
                    } else {
                        candidates = c;
                    }
                    prev = c;
                }
                c = nx;
            }
            if prev != NIL {
                self.set_ncand(prev, NIL);
            }
        }
        if candidates == NIL || self.ncand(candidates) == NIL {
            if candidates != NIL {
                self.rl_update_for_one_candidate(s, consistency, candidates);
            }
            self.osk_exit(add, s, candidates, candidates == NIL);
            return (NONE_IMPASSE, candidates);
        }
        // worst
        if self.sp(s, WORST) != NIL {
            let mut c = candidates;
            while c != NIL {
                self.set_flag(self.pval(c), NOTHING_DF);
                c = self.ncand(c);
            }
            let mut p = self.sp(s, WORST);
            while p != NIL {
                self.set_flag(self.pval(p), WORST_DF);
                p = self.pnext(p);
            }
            let mut some_not_worst = false;
            if add {
                let mut c = candidates;
                while c != NIL {
                    if self.flag(self.pval(c)) != WORST_DF {
                        some_not_worst = true;
                    }
                    c = self.ncand(c);
                }
            }
            let mut prev = NIL;
            let mut c = candidates;
            while c != NIL {
                let nx = self.ncand(c);
                if self.flag(self.pval(c)) != WORST_DF {
                    if prev != NIL {
                        self.set_ncand(prev, c);
                    } else {
                        candidates = c;
                    }
                    prev = c;
                } else if add && some_not_worst {
                    let cv = self.pval(c);
                    let mut p = self.sp(s, WORST);
                    while p != NIL {
                        if self.pval(p) == cv {
                            self.add_to_osk(s, p, true);
                        }
                        p = self.pnext(p);
                    }
                }
                c = nx;
            }
            if prev != NIL {
                self.set_ncand(prev, NIL);
            }
        }
        if candidates == NIL || self.ncand(candidates) == NIL {
            if candidates != NIL {
                self.rl_update_for_one_candidate(s, consistency, candidates);
            }
            self.osk_exit(add, s, candidates, candidates == NIL);
            return (NONE_IMPASSE, candidates);
        }
        // indifferent
        let mut c = candidates;
        while c != NIL {
            self.set_flag(self.pval(c), NOTHING_DF);
            c = self.ncand(c);
        }
        let mut p = self.sp(s, UNARY_INDIFFERENT);
        while p != NIL {
            self.set_flag(self.pval(p), UNARY_INDIFFERENT_DF);
            p = self.pnext(p);
        }
        let mut p = self.sp(s, NUMERIC_INDIFFERENT);
        while p != NIL {
            self.set_flag(self.pval(p), UNARY_INDIFFERENT_CONSTANT_DF);
            p = self.pnext(p);
        }
        let mut not_all_indifferent = false;
        let mut some_numeric = false;
        let mut cand = candidates;
        while cand != NIL {
            let cv = self.pval(cand);
            let f = self.flag(cv);
            if f == UNARY_INDIFFERENT_DF || f == UNARY_INDIFFERENT_CONSTANT_DF {
                if f == UNARY_INDIFFERENT_CONSTANT_DF {
                    some_numeric = true;
                }
                cand = self.ncand(cand);
                continue;
            }
            let mut p = candidates;
            while p != NIL {
                if p != cand {
                    let pv = self.pval(p);
                    let mut found = false;
                    let mut p2 = self.sp(s, BINARY_INDIFFERENT);
                    while p2 != NIL {
                        let (v2, r2) = (self.pval(p2), self.prefs.get(p2).referent);
                        if (v2 == cv && r2 == pv) || (v2 == pv && r2 == cv) {
                            found = true;
                            break;
                        }
                        p2 = self.pnext(p2);
                    }
                    if !found {
                        not_all_indifferent = true;
                        break;
                    }
                }
                p = self.ncand(p);
            }
            if not_all_indifferent {
                break;
            }
            cand = self.ncand(cand);
        }
        if !not_all_indifferent {
            if !consistency {
                let r = self.choose_according_to_policy(s, candidates);
                self.set_ncand(r, NIL);
                if add {
                    let rv = self.pval(r);
                    if some_numeric {
                        let mut p = self.sp(s, NUMERIC_INDIFFERENT);
                        while p != NIL {
                            if self.pval(p) == rv {
                                self.add_to_osk(s, p, false);
                            }
                            p = self.pnext(p);
                        }
                        let mut p = self.sp(s, BINARY_INDIFFERENT);
                        while p != NIL {
                            let (v, rf) = (self.pval(p), self.prefs.get(p).referent);
                            if (v == rv || rf == rv) && (self.flag(rf) != UNARY_INDIFFERENT_CONSTANT_DF || self.flag(v) != UNARY_INDIFFERENT_CONSTANT_DF) {
                                self.add_to_osk(s, p, true);
                            }
                            p = self.pnext(p);
                        }
                    } else {
                        let mut p = self.sp(s, BINARY_INDIFFERENT);
                        while p != NIL {
                            let (v, rf) = (self.pval(p), self.prefs.get(p).referent);
                            if v == rv || rf == rv {
                                self.add_to_osk(s, p, true);
                            }
                            p = self.pnext(p);
                        }
                    }
                }
                self.osk_exit(add, s, r, false);
                return (NONE_IMPASSE, r);
            }
            self.osk_exit(add, s, candidates, false);
            return (NONE_IMPASSE, candidates);
        }
        self.osk_exit(add, s, NIL, true);
        (TIE_IMPASSE, candidates)
    }

    /// `exploration_compute_value_of_candidate` (default value 0).
    pub fn candidate_value(&self, s: u32, cand: u32) -> f64 {
        let cv = self.pval(cand);
        let mut total = 0u32;
        let mut v = 0.0f64;
        for ty in [NUMERIC_INDIFFERENT, BINARY_INDIFFERENT] {
            let mut p = self.sp(s, ty);
            while p != NIL {
                if self.pval(p) == cv {
                    total += 1;
                    v += self.sym_number(self.prefs.get(p).referent);
                }
                p = self.pnext(p);
            }
        }
        if total == 0 {
            total = 1;
        }
        if self.explore.avg {
            v /= total as f64;
        }
        v
    }

    pub fn sym_number(&self, s: Sym) -> f64 {
        if s == NIL {
            return 0.0;
        }
        match self.syms.sym(s) {
            SSym::Int(i) => i.get() as f64,
            SSym::Float(b) => f64::from_bits(*b),
            _ => 0.0,
        }
    }

    /// `exploration_choose_according_to_policy`, with the replay hints of the specification
    /// runs (a hint for this decision picks the candidate with that operator signature; the
    /// policy still draws its random numbers).
    fn choose_according_to_policy(&mut self, s: u32, candidates: u32) -> u32 {
        use crate::config::Policy;
        let mut cl = vec![];
        let mut c = candidates;
        while c != NIL {
            cl.push(c);
            c = self.ncand(c);
        }
        let rl = self.rl_on();
        let cv: Vec<(SSym, f64)> = if rl {
            for &c in &cl {
                self.compute_value_of_candidate(c, s, 0.0);
            }
            cl.iter().enumerate().map(|(i, c)| (SSym::int(i as i128), self.prefs.get(*c).numeric_value)).collect()
        } else {
            cl.iter().enumerate().map(|(i, c)| (SSym::int(i as i128), self.candidate_value(s, *c))).collect()
        };
        let policy = self.rl.p.learning_policy;
        let (mut top_value, mut top_rl) = (cv[0].1, rl && self.prefs.get(cl[0]).rl_contribution);
        if rl && policy & super::rl::OFF_POLICY != 0 {
            let mut num_top = 0.0f64;
            for &c in &cl {
                let x = self.prefs.get(c);
                if x.numeric_value > top_value {
                    top_value = x.numeric_value;
                    top_rl = x.rl_contribution;
                    num_top = 1.0;
                } else if x.numeric_value == top_value {
                    num_top += 1.0;
                }
            }
            let degenerate = matches!(self.explore.policy, Policy::First | Policy::Last);
            for &c in &cl {
                let x = self.prefs.get_mut(c);
                x.rl_rho = if degenerate {
                    1.0
                } else if x.numeric_value == top_value {
                    1.0 / num_top
                } else {
                    0.0
                };
            }
        }
        let pick = |k: &Kernel, r: &mut crate::rand::Mt| -> usize {
            let x = match k.explore.policy {
                Policy::First => return 0,
                Policy::Last => return cl.len() - 1,
                Policy::Softmax => crate::explore::pick_softmax(&cv, r),
                Policy::EpsilonGreedy => crate::explore::pick_epsilon_greedy(k.explore.epsilon.value, &cv, r),
                Policy::Boltzmann => crate::explore::pick_boltzmann(k.explore.temperature.value, &cv, r),
            };
            match x {
                SSym::Int(i) => i.get() as usize,
                _ => 0,
            }
        };
        let mut r = self.rstate.rng.clone();
        let i = pick(self, &mut r);
        self.rstate.rng = r;
        let dc = self.d_cycle_count;
        let mut r = cl[i];
        if let Some(h) = self.hints.iter().find(|h| h.0 == dc).map(|h| h.1.clone()) {
            r = cl.iter().copied().find(|&c| self.op_sig(self.pval(c)) == h).unwrap_or(cl[0]);
        }
        if rl {
            use super::rl::{OFF_POLICY, ON_POLICY_GQL, Q_LEARNING};
            // (the selection functions divide each candidate's rho by its probability)
            let n = cl.len() as f64;
            match self.explore.policy {
                Policy::EpsilonGreedy => {
                    let eps = self.explore.epsilon.value;
                    for &c in &cl {
                        let x = self.prefs.get_mut(c);
                        x.rl_rho /= (1.0 - eps) * x.rl_rho + eps / n;
                    }
                }
                Policy::Softmax => {
                    let total: f64 = cl.iter().map(|&c| self.prefs.get(c).numeric_value).filter(|v| *v > 0.0).sum();
                    for &c in &cl {
                        let x = self.prefs.get_mut(c);
                        if total == 0.0 {
                            x.rl_rho /= 1.0 / n;
                        } else if x.numeric_value != 0.0 {
                            x.rl_rho /= x.numeric_value / total;
                        } else if x.rl_rho > 0.0 {
                            x.rl_rho = f64::MAX;
                        } else if x.rl_rho < 0.0 {
                            x.rl_rho = -f64::MAX;
                        }
                    }
                }
                Policy::Boltzmann => {
                    let t = self.explore.temperature.value;
                    let maxq = cl.iter().map(|&c| self.prefs.get(c).numeric_value).fold(f64::NEG_INFINITY, |a, b| if a < b { b } else { a });
                    let ev: Vec<f64> = cl.iter().map(|&c| ((self.prefs.get(c).numeric_value - maxq) / t).exp()).collect();
                    let tot: f64 = ev.iter().sum();
                    for (k, &c) in cl.iter().enumerate() {
                        self.prefs.get_mut(c).rl_rho /= ev[k] / tot;
                    }
                }
                _ => {}
            }
            self.rl_tabulate_reward_values();
            if policy == ON_POLICY_GQL {
                for &c in &cl {
                    self.prefs.get_mut(c).rl_rho = 1.0;
                }
            }
            let goal = self.slots.get(s).id;
            if policy & OFF_POLICY != 0 {
                self.rl_perform_update(top_value, top_rl, goal, true);
                if policy == Q_LEARNING && self.prefs.get(r).numeric_value != top_value {
                    self.rl_watkins_clear(goal);
                }
            } else {
                let (v, c) = (self.prefs.get(r).numeric_value, self.prefs.get(r).rl_contribution);
                self.rl_perform_update(v, c, goal, true);
            }
        }
        r
    }

    // ---- impasses ----

    /// `add_impasse_wme`.
    pub fn add_impasse_wme(&mut self, id: Sym, attr: Sym, value: Sym, p: u32) -> u32 {
        let w = self.make_wme(id, attr, value, false);
        let mut h = self.idd(id).impasse_wmes;
        dl::push_front::<super::wmem::Wme, WmeS>(&mut self.wmes.items, &mut h, w);
        self.idm(id).impasse_wmes = h;
        self.wmes.get_mut(w).pref = p;
        self.add_wme_to_wm(w);
        w
    }

    /// `soar_module::add_module_wme`.
    pub fn add_module_wme(&mut self, id: Sym, attr: Sym, value: Sym) -> u32 {
        let s = self.make_slot(id, attr);
        let w = self.make_wme(id, attr, value, false);
        self.slot_wme_push(s, w);
        self.add_wme_to_wm(w);
        self.wmes.get_mut(w).module = true;
        w
    }

    /// `create_new_impasse`. Identifier numbers follow the specification's scheme: a state
    /// takes eight in a row (state, epmem, its command and result, smem, its command and
    /// result, reward-link).
    pub fn create_new_impasse(&mut self, isa_goal: bool, object: Sym, attr: Sym, impasse_type: u8, level: i32) -> Sym {
        let base = if self.next_gnum_fixed != 0 { self.next_gnum_fixed } else { self.next_gnum };
        // (the top state's links come after the three io identifiers)
        let off = if base == 1 { 3 } else { 0 };
        self.forced_gnum = if isa_goal { base } else { 0 };
        let id = self.make_id_p(if isa_goal { b'S' } else { b'I' }, level, false);
        self.post_link_addition(NIL, id);
        let (ty, st, imp) = (self.pre.ty, self.pre.state, self.pre.impasse);
        let w0 = self.add_impasse_wme(id, ty, if isa_goal { st } else { imp }, NIL);
        self.wmes.get_mut(w0).single = 1;
        if isa_goal {
            self.syms.get_mut(id).goal = true;
            let ss = self.pre.superstate;
            let ssw = self.add_impasse_wme(id, ss, object, NIL);
            self.wmes.get_mut(ssw).single = 1;
            self.ebc_superstate_wme(ssw, level);
            self.forced_gnum = base + off + 7;
            let reward = self.make_id(b'R', level);
            let rl = self.pre.reward_link;
            let rw = self.add_module_wme(id, rl, reward);
            self.wmes.get_mut(rw).single = 1;
            if cfg!(feature = "rl") {
                self.idm(id).rl = Some(Box::new(super::rl::RlData::new(reward)));
            }
            self.forced_gnum = base + off + 1;
            let ep = self.make_id(b'E', level);
            let a = self.pre.epmem;
            let ew0 = self.add_module_wme(id, a, ep);
            self.wmes.get_mut(ew0).single = 1;
            self.forced_gnum = base + off + 2;
            let epc = self.make_id(b'C', level);
            let a = self.pre.command;
            let ew1 = self.add_module_wme(ep, a, epc);
            self.forced_gnum = base + off + 3;
            let epr = self.make_id(b'R', level);
            let a = self.pre.result;
            let ew2 = self.add_module_wme(ep, a, epr);
            let one = if cfg!(feature = "epmem") {
                let t = self.ep_time();
                self.syms.intern(&crate::sym::Sym::int(t as i128))
            } else {
                self.pre.one
            };
            let a = self.pre.present_id;
            let ew3 = self.add_module_wme(ep, a, one);
            if cfg!(feature = "epmem") {
                let info = super::epmem::EpInfo { link_w: ew0, cmd_w: ew1, result_w: ew2, time_w: ew3, header: ep, cmd: epc, result: epr, ..Default::default() };
                self.ep_new_state(id, info);
            }
            self.forced_gnum = base + off + 4;
            let sm = self.make_id(b'L', level);
            self.forced_gnum = base + off + 5;
            let smc = self.make_id(b'C', level);
            self.forced_gnum = base + off + 6;
            let smr = self.make_id(b'R', level);
            self.forced_gnum = 0;
            let a = self.pre.smem;
            let w0 = self.add_module_wme(id, a, sm);
            self.wmes.get_mut(w0).single = 1;
            let a = self.pre.command;
            let w1 = self.add_module_wme(sm, a, smc);
            let a = self.pre.result;
            let w2 = self.add_module_wme(sm, a, smr);
            self.idm(id).smem = [sm, smc, smr];
            self.idm(id).smem_w = [w0, w1, w2];
            if self.next_gnum < base + off + 8 {
                self.next_gnum = base + off + 8;
            }
            self.next_gnum_fixed = 0;
        } else {
            let o = self.pre.object;
            let ow = self.add_impasse_wme(id, o, object, NIL);
            self.wmes.get_mut(ow).single = 1;
        }
        if attr != NIL {
            let a = self.pre.attribute;
            let aw = self.add_impasse_wme(id, a, attr, NIL);
            self.wmes.get_mut(aw).single = 1;
        }
        let (ia, ca) = (self.pre.impasse, self.pre.choices);
        let (v1, v2) = match impasse_type {
            CONSTRAINT_FAILURE_IMPASSE => (self.pre.constraint_failure, self.pre.none),
            CONFLICT_IMPASSE => (self.pre.conflict, self.pre.multiple),
            TIE_IMPASSE => (self.pre.tie, self.pre.multiple),
            NO_CHANGE_IMPASSE => (self.pre.no_change, self.pre.none),
            _ => (NIL, NIL),
        };
        if v1 != NIL {
            let iw = self.add_impasse_wme(id, ia, v1, NIL);
            self.wmes.get_mut(iw).single = 1;
            self.add_impasse_wme(id, ca, v2, NIL);
        }
        id
    }

    /// `update_impasse_items`.
    pub fn update_impasse_items(&mut self, id: Sym, items: u32) {
        let isa_goal = self.isa_goal(id);
        for it in 0..2 {
            let (loop_sym, loop_count_sym) = if it == 0 {
                (self.pre.item, self.pre.item_count)
            } else {
                (self.pre.non_numeric, self.pre.non_numeric_count)
            };
            let mut w = self.idd(id).impasse_wmes.first;
            while w != NIL {
                let x = self.wmes.get(w);
                if x.attr == loop_sym {
                    let v = x.val;
                    self.set_flag(v, NOTHING_DF);
                }
                w = self.wmes.get(w).slink.next;
            }
            let mut c = items;
            while c != NIL {
                self.set_flag(self.pval(c), CANDIDATE_DF);
                c = self.ncand(c);
            }
            if it == 1 && items != NIL {
                let s = self.prefs.get(items).slot;
                let mut c = self.sp(s, NUMERIC_INDIFFERENT);
                while c != NIL {
                    self.set_flag(self.pval(c), NOTHING_DF);
                    c = self.pnext(c);
                }
            }
            let mut item_count = 0i64;
            let mut c = items;
            while c != NIL {
                if self.flag(self.pval(c)) == CANDIDATE_DF {
                    item_count += 1;
                }
                c = self.ncand(c);
            }
            let mut w = self.idd(id).impasse_wmes.first;
            while w != NIL {
                let next = self.wmes.get(w).slink.next;
                let (attr, v) = (self.wmes.get(w).attr, self.wmes.get(w).val);
                if attr == loop_sym {
                    if self.flag(v) == CANDIDATE_DF {
                        self.set_flag(v, ALREADY_EXISTING_WME_DF);
                        self.syms.get_mut(v).dwme = w;
                    } else {
                        let mut h = self.idd(id).impasse_wmes;
                        dl::remove::<super::wmem::Wme, WmeS>(&mut self.wmes.items, &mut h, w);
                        self.idm(id).impasse_wmes = h;
                        if isa_goal {
                            let p = self.wmes.get(w).pref;
                            if p != NIL {
                                self.pref_remove_ref(p);
                            }
                        }
                        self.remove_wme_from_wm(w);
                    }
                } else if attr == loop_count_sym {
                    let mut h = self.idd(id).impasse_wmes;
                    dl::remove::<super::wmem::Wme, WmeS>(&mut self.wmes.items, &mut h, w);
                    self.idm(id).impasse_wmes = h;
                    self.remove_wme_from_wm(w);
                }
                w = next;
            }
            let mut c = items;
            while c != NIL {
                let v = self.pval(c);
                if self.flag(v) != NOTHING_DF {
                    let bt = if isa_goal { self.make_arch_inst_for_impasse_item(id, c) } else { c };
                    if self.flag(v) == ALREADY_EXISTING_WME_DF {
                        let dw = self.syms.get(v).dwme;
                        if isa_goal {
                            let p = self.wmes.get(dw).pref;
                            if p != NIL {
                                self.pref_remove_ref(p);
                            }
                        }
                        self.wmes.get_mut(dw).pref = bt;
                    } else {
                        self.add_impasse_wme(id, loop_sym, v, bt);
                    }
                }
                c = self.ncand(c);
            }
            if item_count > 0 {
                let cs = self.int_sym(item_count);
                self.add_impasse_wme(id, loop_count_sym, cs, NIL);
            }
        }
    }

    // ---- non-context slots ----

    /// `decide_non_context_slot`.
    pub fn decide_non_context_slot(&mut self, s: u32) {
        // (the 9.6.6 release binary has no module-WME protection: a rule's preferences for
        // `^epmem`/`^smem`/`^reward-link` replace the architectural element; checked through
        // SML on the top state and a substate. The source at 2b8dae987 protects them, and so
        // does soar-lean, so the spec-compatible mode keeps it.)
        let mut w = if PROTECT_MODULE_WMES || self.spec_compat { self.slots.get(s).wmes.first } else { NIL };
        while w != NIL {
            if self.wmes.get(w).module {
                let ap = self.slots.get(s).all_prefs.first;
                if ap != NIL {
                    let (sid, sattr) = (self.slots.get(s).id, self.slots.get(s).attr);
                    let (wi, wa, wv) = (self.wmes.get(w).id, self.wmes.get(w).attr, self.wmes.get(w).val);
                    let inst = self.prefs.get(ap).inst;
                    let pname = if inst != NIL && self.insts.get(inst).prod != NIL {
                        Some(self.prods[self.insts.get(inst).prod as usize].name.clone())
                    } else {
                        None
                    };
                    let msg = match pname {
                        Some(n) => format!(
                            "Warning: Production {} attempted to modify architectural module slot ({} ^{}); module WME ({} ^{} {}) is protected.\n",
                            n,
                            self.sym_str(sid),
                            self.sym_str(sattr),
                            self.sym_str(wi),
                            self.sym_str(wa),
                            self.sym_str(wv)
                        ),
                        None => format!(
                            "Warning: Attempted to modify architectural module slot ({} ^{}); module WME ({} ^{} {}) is protected.\n",
                            self.sym_str(sid),
                            self.sym_str(sattr),
                            self.sym_str(wi),
                            self.sym_str(wa),
                            self.sym_str(wv)
                        ),
                    };
                    self.events.push(crate::agent::Ev::Always(msg));
                }
                return;
            }
            w = self.wmes.get(w).slink.next;
        }
        let candidates = self.run_non_context_preference_semantics(s);
        let mut w = self.slots.get(s).wmes.first;
        while w != NIL {
            let v = self.wmes.get(w).val;
            self.set_flag(v, NOTHING_DF);
            w = self.wmes.get(w).slink.next;
        }
        let mut c = candidates;
        while c != NIL {
            self.set_flag(self.pval(c), CANDIDATE_DF);
            c = self.ncand(c);
        }
        let mut w = self.slots.get(s).wmes.first;
        while w != NIL {
            let next = self.wmes.get(w).slink.next;
            let v = self.wmes.get(w).val;
            if self.flag(v) == CANDIDATE_DF {
                self.set_flag(v, ALREADY_EXISTING_WME_DF);
                self.syms.get_mut(v).dwme = w;
            } else {
                self.slot_wme_remove(s, w);
                let g = self.wmes.get(w).gds;
                if g != NIL && self.gdss.get(g).goal != NIL {
                    self.gds_invalid_so_remove_goal(w);
                }
                self.remove_wme_from_wm(w);
            }
            w = next;
        }
        let mut c = candidates;
        while c != NIL {
            let v = self.pval(c);
            if self.flag(v) == ALREADY_EXISTING_WME_DF {
                let dw = self.syms.get(v).dwme;
                self.wmes.get_mut(dw).pref = c;
            } else {
                let (id, attr) = (self.prefs.get(c).id, self.prefs.get(c).attr);
                let w = self.make_wme(id, attr, v, false);
                self.slot_wme_push(s, w);
                self.wmes.get_mut(w).pref = c;
                if self.wma_on() {
                    self.wma_new_slot_wme(s, w);
                }
                self.parent_list.clear();
                // (the 9.6.6 release binary, built before the source's #32 fix: no level guard,
                // and every pass of the first loop reads the WME's first preference)
                {
                    let mut highest = LOWEST_POSSIBLE_GOAL_LEVEL;
                    let mut hgoal = NIL;
                    let x = self.prefs.get(c);
                    let (il, ig) = (self.insts.get(x.inst).match_goal_level, self.insts.get(x.inst).match_goal);
                    if x.o_supported && x.level != TOP_GOAL_LEVEL && il < highest {
                        highest = il;
                        hgoal = ig;
                    }
                    if hgoal != NIL && self.idd(hgoal).gds == NIL {
                        self.create_gds_for_goal(hgoal);
                    }
                    let mut p = c;
                    while p != NIL {
                        let inst = self.prefs.get(p).inst;
                        let i = self.insts.get(inst);
                        if !i.gds_evaluated && i.match_goal_level == highest {
                            self.uniquely_add_to_parent_list(inst);
                            self.insts.get_mut(inst).gds_evaluated = true;
                        }
                        p = self.prefs.get(p).tlink.next;
                    }
                    if !self.parent_list.is_empty() {
                        self.elaborate_gds();
                    }
                }
                self.add_wme_to_wm(w);
            }
            c = self.ncand(c);
        }
    }

    pub fn sym_str(&self, s: Sym) -> String {
        if s == NIL {
            return "nil".into();
        }
        if self.is_id(s) {
            let d = self.idd(s);
            return format!("{}{}", d.letter as char, d.num);
        }
        self.syms.sym(s).to_soar()
    }

    /// `decide_non_context_slots`.
    pub fn decide_non_context_slots(&mut self) {
        while self.changed_slots.first != NIL {
            let s = self.changed_slots.first;
            let mut h = self.changed_slots;
            dl::remove::<Slot, SlotC>(&mut self.slots.items, &mut h, s);
            self.changed_slots = h;
            self.decide_non_context_slot(s);
            self.slots.get_mut(s).changed = false;
        }
    }

    // ---- context slots ----

    pub fn context_slot_is_decidable(&self, s: u32) -> bool {
        let x = self.slots.get(s);
        if x.wmes.is_empty() {
            return x.changed;
        }
        false
    }

    /// `remove_wmes_for_context_slot`.
    pub fn remove_wmes_for_context_slot(&mut self, s: u32) {
        let w = self.slots.get(s).wmes.first;
        if w == NIL {
            return;
        }
        let p = self.wmes.get(w).pref;
        if p != NIL {
            self.pref_remove_ref(p);
        }
        self.remove_wme_from_wm(w);
        let x = self.slots.get_mut(s);
        x.wmes = Head::default();
    }

    /// `remove_existing_context_and_descendents`.
    pub fn remove_existing_context_and_descendents(&mut self, goal: Sym) {
        let was_top = self.idd(goal).higher_goal == NIL;
        let lg = self.idd(goal).lower_goal;
        if lg != NIL {
            self.remove_existing_context_and_descendents(lg);
        }
        self.on_goal_removed(goal);
        if goal != self.top_goal && self.rl_on() {
            self.rl_tabulate_reward_value_for_goal(goal);
            self.rl_perform_update(0.0, true, goal, false);
            self.rl_clear_refs(goal);
        }
        if goal == self.top_goal {
            self.top_goal = NIL;
            self.bottom_goal = NIL;
        } else {
            let hg = self.idd(goal).higher_goal;
            self.bottom_goal = hg;
            self.idm(hg).lower_goal = NIL;
        }
        // preferences from the goal, from the tail
        let mut p = self.idd(goal).prefs_from_goal.last;
        while p != NIL {
            let pn = self.prefs.get(p).aglink.prev;
            let mut h = self.idd(goal).prefs_from_goal;
            dl::remove::<Pref, PrefAG>(&mut self.prefs.items, &mut h, p);
            self.idm(goal).prefs_from_goal = h;
            self.prefs.get_mut(p).on_goal_list = false;
            if !self.remove_pref_from_clones_and_deallocate(p) && self.prefs.get(p).in_tm {
                self.remove_pref_from_tm(p);
            }
            p = pn;
        }
        let os = self.idd(goal).operator_slot;
        self.remove_wmes_for_context_slot(os);
        self.update_impasse_items(goal, NIL);
        self.ep_reset(goal);
        self.smem_reset_goal(goal);
        let h = self.idd(goal).impasse_wmes;
        self.remove_wme_list_from_wm(h);
        self.idm(goal).impasse_wmes = Head::default();
        let g = self.idd(goal).gds;
        if g != NIL {
            self.gdss.get_mut(g).goal = NIL;
        }
        self.move_goal_retractions_to_nil(goal);
        self.svs_state_removed(was_top);
        if cfg!(feature = "chunking") {
            self.ebc.chunky.retain(|&g| g != goal);
            self.ebc.chunk_free.retain(|&g| g != goal);
        }
        self.post_link_removal(NIL, goal);
        self.ep_free_state(goal);
        if self.idd(goal).level <= self.substate_break_level {
            self.stop_soar = true;
            self.substate_break_level = 0;
            self.reason_for_stopping = "Stopped due to substate (goal) retraction.".into();
        }
    }

    /// `create_new_context`.
    pub fn create_new_context(&mut self, attr_of_impasse: Sym, impasse_type: u8, is_onc: bool) {
        let id;
        if self.bottom_goal != NIL {
            let bg = self.bottom_goal;
            let lvl = self.level(bg) + 1;
            id = self.create_new_impasse(true, bg, attr_of_impasse, impasse_type, lvl);
            self.idm(id).higher_goal = bg;
            self.idm(bg).lower_goal = id;
            self.bottom_goal = id;
            let (q, t) = (self.pre.quiescence, self.pre.t);
            self.add_impasse_wme(id, q, t, NIL);
            if impasse_type == NO_CHANGE_IMPASSE {
                self.idm(id).impasse_type = if is_onc { ONC_IMPASSE } else { SNC_IMPASSE };
                if (self.max_goal_depth as i64) < self.level(id) as i64 {
                    // (printed whatever the trace settings; a leading `<warning>` marks it so)
                    use crate::agent::trace::{xml_string, TP};
                    let mut v = xml_string("warning", "\nGoal stack depth exceeded on a no-change impasse.\n");
                    v.extend(xml_string("warning", "Soar appears to be in an infinite loop.  \nContinuing to subgoal may cause Soar to \nexceed the program stack of your system.\n"));
                    v.push(TP::L(format!(
                        "\nGoal stack depth exceeded {} on a no-change impasse.\nSoar appears to be in an infinite loop.  \nContinuing to subgoal may cause Soar to \nexceed the program stack of your system.\n",
                        self.max_goal_depth
                    )));
                    self.events.push(crate::agent::Ev::Tr(v));
                    self.stop_soar = true;
                    self.system_halted = true;
                    self.reason_for_stopping = "Max Goal Depth exceeded.".into();
                    self.goal_stack_depth_exceeded = true;
                }
            } else {
                self.idm(id).impasse_type = impasse_type;
            }
        } else {
            self.next_gnum_fixed = 1;
            let nil = self.pre.nil;
            id = self.create_new_impasse(true, nil, NIL, NONE_IMPASSE, TOP_GOAL_LEVEL);
            self.top_goal = id;
            self.bottom_goal = id;
            self.top_state = id;
            self.idm(id).higher_goal = NIL;
            self.idm(id).lower_goal = NIL;
        }
        self.syms.get_mut(id).goal = true;
        let op = self.pre.operator;
        let s = self.make_slot(id, op);
        self.idm(id).operator_slot = s;
        self.idm(id).allow_bottom_up_chunks = true;
        self.on_new_context(id);
        self.svs_state_created(id);
    }

    /// `type_of_existing_impasse`.
    pub fn type_of_existing_impasse(&self, goal: Sym) -> u8 {
        let lg = self.idd(goal).lower_goal;
        if lg == NIL {
            return NONE_IMPASSE;
        }
        let mut w = self.idd(lg).impasse_wmes.first;
        while w != NIL {
            let x = self.wmes.get(w);
            if x.attr == self.pre.impasse {
                let v = x.val;
                if v == self.pre.no_change {
                    return NO_CHANGE_IMPASSE;
                }
                if v == self.pre.tie {
                    return TIE_IMPASSE;
                }
                if v == self.pre.constraint_failure {
                    return CONSTRAINT_FAILURE_IMPASSE;
                }
                if v == self.pre.conflict {
                    return CONFLICT_IMPASSE;
                }
                if v == self.pre.none {
                    return NONE_IMPASSE;
                }
                panic!("decide.c: Internal error: bad type of existing impasse.");
            }
            w = x.slink.next;
        }
        panic!("decide.c: Internal error: couldn't find type of existing impasse.");
    }

    /// `attribute_of_existing_impasse`.
    pub fn attribute_of_existing_impasse(&self, goal: Sym) -> Sym {
        let lg = self.idd(goal).lower_goal;
        if lg == NIL {
            return NIL;
        }
        let mut w = self.idd(lg).impasse_wmes.first;
        while w != NIL {
            let x = self.wmes.get(w);
            if x.attr == self.pre.attribute {
                return x.val;
            }
            w = x.slink.next;
        }
        panic!("decide.c: Internal error: couldn't find attribute of existing impasse.");
    }

    /// `decide_context_slot` (with `predict` = `self.predicting`).
    pub fn decide_context_slot(&mut self, goal: Sym, s: u32) -> bool {
        let (mut impasse_type, candidates);
        if !self.context_slot_is_decidable(s) {
            impasse_type = NO_CHANGE_IMPASSE;
            candidates = NIL;
            if self.predicting {
                self.prediction = "none".into();
                return true;
            }
        } else {
            let (t, c) = self.run_preference_semantics(s, false);
            impasse_type = t;
            candidates = c;
            if self.predicting {
                self.prediction = match t {
                    CONSTRAINT_FAILURE_IMPASSE => "constraint".into(),
                    CONFLICT_IMPASSE => "conflict".into(),
                    TIE_IMPASSE => "tie".into(),
                    NO_CHANGE_IMPASSE => "none".into(),
                    _ => {
                        let v = if c == NIL { NIL } else { self.pval(c) };
                        if v == NIL || !self.is_id(v) {
                            "none".into()
                        } else {
                            let d = self.idd(v);
                            format!("{}{}", d.letter as char, d.num)
                        }
                    }
                };
                return true;
            }
            self.remove_wmes_for_context_slot(s);
            if impasse_type == NONE_IMPASSE {
                if candidates == NIL {
                    impasse_type = NO_CHANGE_IMPASSE;
                } else if self.ncand(candidates) != NIL {
                    panic!("decide.c: Internal error: more than one winner for context slot");
                }
            }
        }
        self.slots.get_mut(s).changed = false;
        let attribute_of_impasse = if impasse_type == NO_CHANGE_IMPASSE {
            if !self.slots.get(s).wmes.is_empty() {
                self.slots.get(s).attr
            } else {
                self.pre.state
            }
        } else {
            self.slots.get(s).attr
        };
        if attribute_of_impasse == self.pre.state {
            let os = self.idd(goal).operator_slot;
            self.remove_wmes_for_context_slot(os);
        }
        if impasse_type == NONE_IMPASSE {
            let mut t = candidates;
            while t != NIL {
                self.pref_add_ref(t);
                t = self.ncand(t);
            }
            let lg = self.idd(goal).lower_goal;
            if lg != NIL {
                self.tr_state_removal(lg, " because of a decision.\n");
                self.on_consistency_removal(lg, true);
                self.remove_existing_context_and_descendents(lg);
            }
            let (sid, sattr) = (self.slots.get(s).id, self.slots.get(s).attr);
            let v = self.pval(candidates);
            let w = self.make_wme(sid, sattr, v, false);
            self.slot_wme_push(s, w);
            self.wmes.get_mut(w).pref = candidates;
            self.pref_add_ref(candidates);
            self.add_wme_to_wm(w);
            let mut t = candidates;
            while t != NIL {
                let nx = self.ncand(t);
                self.pref_remove_ref(t);
                t = nx;
            }
            if self.rl_on() {
                self.rl_store_data(goal, candidates);
            }
            self.on_operator_selected(goal, v);
            return true;
        }
        if impasse_type == self.type_of_existing_impasse(goal) && attribute_of_impasse == self.attribute_of_existing_impasse(goal) {
            let lg = self.idd(goal).lower_goal;
            self.update_impasse_items(lg, candidates);
            return false;
        }
        let mut t = candidates;
        while t != NIL {
            self.pref_add_ref(t);
            t = self.ncand(t);
        }
        let lg = self.idd(goal).lower_goal;
        if lg != NIL {
            self.tr_state_removal(lg, " because it's the wrong type of impasse.\n");
            self.on_consistency_removal(lg, true);
            self.remove_existing_context_and_descendents(lg);
        }
        if !self.waitsnc || impasse_type != NO_CHANGE_IMPASSE || attribute_of_impasse != self.pre.state {
            let op = self.pre.operator;
            self.create_new_context(attribute_of_impasse, impasse_type, attribute_of_impasse == op);
            let lg = self.idd(goal).lower_goal;
            self.update_impasse_items(lg, candidates);
            self.on_new_impasse(goal, impasse_type, attribute_of_impasse);
        } else {
            self.on_wait_snc(goal);
        }
        let mut t = candidates;
        while t != NIL {
            let nx = self.ncand(t);
            self.pref_remove_ref(t);
            t = nx;
        }
        true
    }

    /// `decide_context_slots`.
    pub fn decide_context_slots(&mut self) {
        let mut goal = if self.highest_goal_whose_context_changed != NIL {
            self.highest_goal_whose_context_changed
        } else {
            self.bottom_goal
        };
        let mut s = self.idd(goal).operator_slot;
        loop {
            loop {
                if self.context_slot_is_decidable(s) {
                    break;
                }
                if s == self.idd(goal).operator_slot || self.slots.get(s).wmes.is_empty() {
                    let lg = self.idd(goal).lower_goal;
                    if lg == NIL {
                        break;
                    }
                    goal = lg;
                    s = self.idd(goal).operator_slot;
                }
            }
            if self.decide_context_slot(goal, s) {
                break;
            }
        }
        self.highest_goal_whose_context_changed = NIL;
    }

    /// `do_buffered_wm_and_ownership_changes`.
    pub fn do_buffered_wm_and_ownership_changes(&mut self) {
        self.do_buffered_acceptable_preference_wme_changes();
        self.do_buffered_link_changes();
        self.do_buffered_wm_changes();
        self.remove_garbage_slots();
    }

    // ---- the preference phase ----

    /// `assert_new_preferences`.
    pub fn assert_new_preferences(&mut self, bufdeallo: &mut Vec<u32>) {
        // (the list is pushed at its head: walk it from the most recent)
        let insts: Vec<u32> = self.newly_created_insts.iter().rev().copied().collect();
        let mut o_rejects: Vec<u32> = vec![];
        for &inst in &insts {
            let mut p = self.insts.get(inst).prefs.first;
            while p != NIL {
                let x = self.prefs.get(p);
                if x.ty == REJECT && x.o_supported {
                    o_rejects.push(p);
                }
                p = x.ilink.next;
            }
        }
        if !o_rejects.is_empty() {
            // (Soar pushes each at the head of its list)
            o_rejects.reverse();
            self.process_o_rejects(&o_rejects, bufdeallo);
        }
        for &inst in &insts {
            if self.insts.get(inst).in_newly_deleted {
                continue;
            }
            if self.insts.get(inst).in_ms {
                let prod = self.insts.get(inst).prod;
                if prod != NIL {
                    self.insts.get_mut(inst).in_newly_created = false;
                    self.prod_insts_push(prod, inst);
                } else {
                    self.insts.get_mut(inst).in_ms = false;
                }
            }
            let in_ms = self.insts.get(inst).in_ms;
            let mut p = self.insts.get(inst).prefs.first;
            while p != NIL {
                let next = self.prefs.get(p).ilink.next;
                let (ty, os) = (self.prefs.get(p).ty, self.prefs.get(p).o_supported);
                if ty == REJECT && os {
                } else if in_ms || os {
                    if !self.add_pref_to_tm(p) {
                        self.pref_add_ref(p);
                        self.pref_remove_ref(p);
                    } else if self.wma_on() {
                        self.wma_activate_wmes_in_pref(p);
                    }
                } else {
                    let (nc, pc) = (self.prefs.get(p).next_clone, self.prefs.get(p).prev_clone);
                    if nc != NIL {
                        self.prefs.get_mut(nc).prev_clone = pc;
                    }
                    if pc != NIL {
                        self.prefs.get_mut(pc).next_clone = nc;
                    }
                    let x = self.prefs.get_mut(p);
                    x.next_clone = NIL;
                    x.prev_clone = NIL;
                    self.pref_add_ref(p);
                    self.pref_remove_ref(p);
                }
                p = next;
            }
        }
        if !self.keep_top_oprefs && !self.newly_deleted_insts.is_empty() {
            for inst in std::mem::take(&mut self.newly_deleted_insts) {
                let x = self.insts.get_mut(inst);
                x.in_newly_created = false;
                x.in_newly_deleted = false;
                self.deallocate_instantiation(inst);
            }
        }
    }

    /// `shouldCreateInstantiation`.
    fn should_create_instantiation(&mut self, prod: u32, tok: u32, w: u32) -> bool {
        if self.active_level == self.highest_active_level {
            return true;
        }
        let mut bad = NIL;
        for a in &self.prods[prod as usize].actions {
            let RAction::Make { id, .. } = a else { continue };
            let sym = match id {
                RhsV::Unbound(..) => continue,
                RhsV::Sym(s) => *s,
                RhsV::Loc(up, f) => self.sym_from_rete_loc(*up, *f, tok, w),
                RhsV::Call(..) => continue,
            };
            if self.is_id(sym) && self.level(sym) <= self.change_level {
                bad = sym;
                break;
            }
        }
        if bad == NIL {
            return true;
        }
        self.tr_waterfall_abort(bad);
        false
    }

    /// `do_preference_phase`.
    pub fn do_preference_phase(&mut self) {
        self.tr_fireprods();
        if self.wma_on() {
            self.wma_activate_wmes_tested_in_prods();
        }
        self.highest_active_level = self.active_level;
        self.highest_active_goal = self.active_goal;
        self.change_level = self.highest_active_level;
        self.next_change_level = self.highest_active_level;
        let mut bufdeallo: Vec<u32> = vec![];
        loop {
            self.change_level = self.next_change_level;
            self.tr_inner();
            self.newly_created_insts.clear();
            let mut assertions_exist = false;
            while let Some((prod, tok, w)) = self.postpone_assertion() {
                assertions_exist = true;
                if self.prods[prod as usize].ty == ProdType::Justification {
                    self.consume_last_postponed_assertion();
                    continue;
                }
                if self.should_create_instantiation(prod, tok, w) {
                    self.consume_last_postponed_assertion();
                    self.create_instantiation(prod, tok, w);
                }
            }
            if assertions_exist && self.active_level > self.next_change_level {
                self.next_change_level = self.active_level;
            }
            self.restore_postponed_assertions();
            self.assert_new_preferences(&mut bufdeallo);
            self.inner_e_cycle_count += 1;
            if self.active_goal == NIL {
                break;
            }
            let lg = self.idd(self.active_goal).lower_goal;
            if lg == NIL {
                break;
            }
            self.active_goal = if self.current_phase == Phase::Apply {
                self.highest_active_goal_apply(lg, true)
            } else {
                self.highest_active_goal_propose(lg, true)
            };
            if self.active_goal != NIL {
                self.active_level = self.level(self.active_goal);
            } else {
                break;
            }
        }
        for p in bufdeallo {
            self.pref_remove_ref(p);
        }
        self.active_level = self.highest_active_level;
        self.active_goal = self.highest_active_goal;
        while let Some(inst) = self.get_next_retraction() {
            self.retract_instantiation(inst);
        }
        if !self.nil_goal_retractions.is_empty() {
            while let Some(inst) = self.get_next_nil_goal_retraction() {
                self.retract_instantiation(inst);
            }
        }
    }

    /// `do_working_memory_phase`.
    pub fn do_working_memory_phase(&mut self) {
        self.tr_changewm();
        self.decide_non_context_slots();
        self.do_buffered_wm_and_ownership_changes();
    }

    /// `do_decide_phase`.
    pub fn do_decide_phase(&mut self) {
        self.predict_srand_restore_snapshot(true);
        self.decide_context_slots();
        self.do_buffered_wm_and_ownership_changes();
        self.decide_non_context_slots();
        self.do_buffered_wm_and_ownership_changes();
        self.explore = self.explore.update();
    }

    /// `predict_srand_restore_snapshot`.
    fn predict_srand_restore_snapshot(&mut self, clear: bool) {
        if self.predict_seed != 0 {
            self.rstate.rng = crate::rand::Mt::seed(self.predict_seed);
        }
        if clear {
            self.predict_seed = 0;
            self.prediction.clear();
        }
    }

    /// `predict_get`: store a seed snapshot, then run the decide phase in predict mode.
    pub fn predict_get(&mut self) -> String {
        let mut v = 0;
        while v == 0 {
            v = self.rstate.rng.rand_int();
        }
        self.predict_seed = v;
        self.predict_srand_restore_snapshot(false);
        self.predicting = true;
        self.decide_context_slots();
        self.predicting = false;
        self.prediction.clone()
    }

    /// `create_top_goal`.
    pub fn create_top_goal(&mut self) {
        self.create_new_context(NIL, NONE_IMPASSE, false);
        self.highest_goal_whose_context_changed = NIL;
        self.do_buffered_wm_and_ownership_changes();
    }

    // ---- goal dependency sets ----

    /// `uniquely_add_to_head_of_dll` (the parent list is kept head first).
    fn uniquely_add_to_parent_list(&mut self, inst: u32) {
        if self.parent_list.contains(&inst) {
            return;
        }
        self.parent_list.insert(0, inst);
    }

    /// `add_wme_to_gds`.
    fn add_wme_to_gds(&mut self, gds: u32, w: u32) {
        self.wmes.get_mut(w).gds = gds;
        let mut h = self.gdss.get(gds).wmes;
        dl::push_front::<super::wmem::Wme, WmeG>(&mut self.wmes.items, &mut h, w);
        self.gdss.get_mut(gds).wmes = h;
    }

    /// Move `w` into the match goal's set (the two branches of `elaborate_gds`).
    fn gds_move(&mut self, w: u32, mg: Sym, mgl: i32) {
        let g = self.wmes.get(w).gds;
        let new_gds = self.idd(mg).gds;
        if g != NIL {
            let gg = self.gdss.get(g).goal;
            if gg == NIL || self.level(gg) > mgl {
                let mut h = self.gdss.get(g).wmes;
                dl::remove::<super::wmem::Wme, WmeG>(&mut self.wmes.items, &mut h, w);
                self.gdss.get_mut(g).wmes = h;
                if h.is_empty() {
                    if gg != NIL {
                        self.idm(gg).gds = NIL;
                    }
                    self.gdss.free(g);
                }
                self.add_wme_to_gds(new_gds, w);
            }
        } else {
            self.add_wme_to_gds(new_gds, w);
        }
    }

    /// `elaborate_gds`.
    fn elaborate_gds(&mut self) {
        loop {
            let pass = std::mem::take(&mut self.parent_list);
            for &inst in &pass {
                let (mg, mgl) = (self.insts.get(inst).match_goal, self.insts.get(inst).match_goal_level);
                let n = self.insts.get(inst).conds.len();
                for k in 0..n {
                    let c = &self.insts.get(inst).conds[k];
                    if c.kind != 0 {
                        continue;
                    }
                    let (w, mut wgl) = (c.w, c.level);
                    let mut pref = self.wmes.get(w).pref;
                    if pref != NIL && self.prefs.get(pref).level != mgl {
                        let cl = self.find_clone_for_level(pref, mgl);
                        if cl != NIL {
                            pref = cl;
                            if self.prefs.get(cl).o_supported {
                                wgl = self.prefs.get(cl).level;
                            }
                        }
                    }
                    if pref == NIL || wgl < mgl {
                        self.gds_move(w, mg, mgl);
                    } else if self.prefs.get(pref).o_supported || mgl == 1 {
                        continue;
                    } else {
                        let (pid, pattr) = (self.prefs.get(pref).id, self.prefs.get(pref).attr);
                        let s = self.find_slot(pid, pattr);
                        if s == NIL {
                            let pi = self.prefs.get(pref).inst;
                            let fw = self.insts.get(pi).conds[0].w;
                            self.gds_move(fw, mg, mgl);
                        } else {
                            let wv = self.wmes.get(w).val;
                            let mut p = self.sp(s, ACCEPTABLE);
                            while p != NIL {
                                if self.pval(p) == wv {
                                    let mut support = NIL;
                                    let pl = self.prefs.get(p).level;
                                    if pl <= mgl {
                                        support = self.prefs.get(p).inst;
                                        if pl < mgl {
                                            let lc = self.find_clone_for_level(p, mgl);
                                            if lc != NIL {
                                                support = self.prefs.get(lc).inst;
                                            }
                                        }
                                    } else {
                                        let cl = self.find_clone_for_level(p, mgl);
                                        if cl != NIL {
                                            support = self.prefs.get(cl).inst;
                                        }
                                    }
                                    if support != NIL && !self.insts.get(support).gds_evaluated {
                                        self.uniquely_add_to_parent_list(support);
                                        self.insts.get_mut(support).gds_evaluated = true;
                                    }
                                }
                                p = self.pnext(p);
                            }
                        }
                    }
                }
            }
            if self.parent_list.is_empty() {
                break;
            }
        }
    }

    /// `gds_invalid_so_remove_goal`.
    pub fn gds_invalid_so_remove_goal(&mut self, w: u32) {
        let g = self.gdss.get(self.wmes.get(w).gds).goal;
        self.tr_gds(g, w);
        self.on_gds_removal(w, g);
        let h = self.highest_goal_whose_context_changed;
        if h != NIL {
            if self.level(h) >= self.level(g) {
                self.highest_goal_whose_context_changed = self.idd(g).higher_goal;
            }
        } else {
            let hg = self.idd(g).higher_goal;
            self.highest_goal_whose_context_changed = hg;
            for s in self.id_slots(hg) {
                let x = self.slots.get_mut(s);
                if x.isa_context && !x.changed {
                    x.changed = true;
                }
            }
        }
        self.remove_existing_context_and_descendents(g);
    }

    /// `create_gds_for_goal`.
    pub fn create_gds_for_goal(&mut self, goal: Sym) {
        let g = self.gdss.alloc(Gds { goal, wmes: Head::default() });
        self.idm(goal).gds = g;
    }

    /// The signature the specification's replay hints name an operator by (`St.opSig`).
    pub fn op_sig(&self, o: Sym) -> String {
        if !self.is_id(o) {
            return self.syms.sym(o).to_soar();
        }
        let raw = |k: &Kernel, v: Sym| -> String {
            match k.syms.sym(v) {
                SSym::Str(t) => t.clone().to_string(),
                x => x.to_soar(),
            }
        };
        let name_of = |k: &Kernel, m: Sym| -> String {
            let ws = k.id_wmes(m);
            if let Some(&w) = ws.iter().find(|&&w| k.wmes.get(w).attr == k.pre.name && !k.wmes.get(w).acc) {
                return raw(k, k.wmes.get(w).val);
            }
            let mut cs: Vec<String> = ws
                .iter()
                .filter(|&&w| !k.wmes.get(w).acc && !k.is_id(k.wmes.get(w).val))
                .map(|&w| format!("{}={}", raw(k, k.wmes.get(w).attr), raw(k, k.wmes.get(w).val)))
                .collect();
            if cs.is_empty() {
                "ID".to_string()
            } else {
                cs.sort();
                format!("{{{}}}", cs.join(","))
            }
        };
        let attrs_of = |k: &Kernel, m: Sym, deep: bool| -> String {
            let mut parts: Vec<String> = k
                .id_wmes(m)
                .iter()
                .filter(|&&w| !k.wmes.get(w).acc)
                .map(|&w| {
                    let v = k.wmes.get(w).val;
                    let vs = if k.is_id(v) { if deep { String::new() } else { name_of(k, v) } } else { raw(k, v) };
                    (w, v, vs)
                })
                .map(|(w, v, vs)| {
                    let vs = if deep && k.is_id(v) { format!("{{{}}}", k.op_sig_inner(v)) } else { vs };
                    format!("{}={}", raw(k, k.wmes.get(w).attr), vs)
                })
                .collect();
            parts.sort();
            parts.join(",")
        };
        attrs_of(self, o, true)
    }

    fn op_sig_inner(&self, m: Sym) -> String {
        let raw = |v: Sym| -> String {
            match self.syms.sym(v) {
                SSym::Str(t) => t.clone().to_string(),
                x => x.to_soar(),
            }
        };
        let mut parts: Vec<String> = self
            .id_wmes(m)
            .iter()
            .filter(|&&w| !self.wmes.get(w).acc)
            .map(|&w| {
                let v = self.wmes.get(w).val;
                let vs = if self.is_id(v) {
                    let ws = self.id_wmes(v);
                    if let Some(&x) = ws.iter().find(|&&x| self.wmes.get(x).attr == self.pre.name && !self.wmes.get(x).acc) {
                        raw(self.wmes.get(x).val)
                    } else {
                        let mut cs: Vec<String> = ws
                            .iter()
                            .filter(|&&x| !self.wmes.get(x).acc && !self.is_id(self.wmes.get(x).val))
                            .map(|&x| format!("{}={}", raw(self.wmes.get(x).attr), raw(self.wmes.get(x).val)))
                            .collect();
                        if cs.is_empty() {
                            "ID".to_string()
                        } else {
                            cs.sort();
                            format!("{{{}}}", cs.join(","))
                        }
                    }
                } else {
                    raw(v)
                };
                format!("{}={}", raw(self.wmes.get(w).attr), vs)
            })
            .collect();
        parts.sort();
        parts.join(",")
    }

    /// Every element in working memory with identifier `id` (slots, impasse and input lists).
    pub fn id_wmes(&self, id: Sym) -> Vec<u32> {
        let mut out = vec![];
        if !self.is_id(id) {
            return out;
        }
        for s in self.id_slots(id) {
            out.extend(self.wl_vec(&self.slots.get(s).wmes));
            out.extend(self.wl_vec(&self.slots.get(s).acc_wmes));
        }
        out.extend(self.wl_vec(&self.idd(id).impasse_wmes));
        out.extend(self.wl_vec(&self.idd(id).input_wmes));
        out
    }
}

#[allow(dead_code)]
fn _unused(_: PrefI, _: SlotL, _: PrefT) {}
