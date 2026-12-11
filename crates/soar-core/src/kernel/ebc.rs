//! Justifications (Soar's explanation-based chunker with learning off, ebc_*.cpp): when a
//! rule in a substate makes a result, a ground rule over the superstate elements the result
//! depends on is built, added to the Rete with the new instantiation refracted, and clones of
//! the results at the superstate's level hang off it, so that they keep their support after
//! the substate goes away.

use super::core::*;
use crate::agent::trace::TP;
use crate::agent::Ev;
use super::list::{self as dl, NIL};
use super::rete::{to_rc, Kind, PInfo, RC};
use super::sym::Sym;
use super::wm::{PrefI, PrefAS, SlotL};
use crate::syntax::{Pat, STest, Term};
use std::collections::HashMap;

/// A ground condition (`grounds`) or a local one to trace (`locals`): instantiation and index.
type CRef = (u32, usize);

impl Kernel {
    // ---- the conditions of an instantiation as Soar's condition lists ----

    /// The variable bindings of an instantiation from its positive conditions.
    fn inst_bindings(&self, inst: u32) -> HashMap<String, Sym> {
        let mut b = HashMap::new();
        let i = self.insts.get(inst);
        if i.prod == NIL {
            return b;
        }
        let rcs = self.prods[i.prod as usize].rcs.get_cached(&self.rc_cache);
        for (k, c) in i.conds.iter().enumerate() {
            if c.kind != 0 || c.w == NIL {
                continue;
            }
            if let Some(RC::Pos(p)) = rcs.get(k) {
                let w = self.wmes.get(c.w);
                for (f, t) in [(w.id, &p.id), (w.attr, &p.attr), (w.val, &p.val)] {
                    for st in t {
                        if let STest::Var(v) = st {
                            b.entry(v.clone().to_string()).or_insert(f);
                        }
                    }
                }
            }
        }
        b
    }

    fn subst_test(&self, t: &[STest], b: &HashMap<String, Sym>) -> Vec<STest> {
        t.iter()
            .map(|st| match st {
                STest::Var(v) => match b.get(v.as_str()) {
                    Some(s) => STest::Const(self.syms.sym(*s).clone()),
                    None => st.clone(),
                },
                STest::Rel(op, Term::Var(y)) => match b.get(y.as_str()) {
                    Some(s) => STest::Rel(*op, Term::Sym(self.syms.sym(*s).clone())),
                    None => st.clone(),
                },
                STest::LtiRel(pos, Term::Var(y)) => match b.get(y.as_str()) {
                    Some(s) => STest::LtiRel(*pos, Term::Sym(self.syms.sym(*s).clone())),
                    None => st.clone(),
                },
                x => x.clone(),
            })
            .collect()
    }

    fn subst_rc(&self, rc: &RC, b: &HashMap<String, Sym>) -> RC {
        let sp = |p: &Pat| Pat { id: crate::syntax::Test::from_vec(self.subst_test(&p.id, b)), attr: crate::syntax::Test::from_vec(self.subst_test(&p.attr, b)), val: crate::syntax::Test::from_vec(self.subst_test(&p.val, b)), acc: p.acc, goal: p.goal };
        match rc {
            RC::Pos(p) => RC::Pos(sp(p)),
            RC::Neg(p) => RC::Neg(sp(p)),
            RC::Ncc(v) => RC::Ncc(v.iter().map(|x| self.subst_rc(x, b)).collect()),
        }
    }

    /// The instantiated negated condition `k` of an instantiation.
    fn negated_cond(&self, inst: u32, k: usize, b: &HashMap<String, Sym>) -> RC {
        let p = self.insts.get(inst).prod;
        self.subst_rc(&self.prods[p as usize].rcs.get_cached(&self.rc_cache)[k], b)
    }

    // ---- transitive closures (`add_cond_to_tc`, `cond_is_in_tc`) ----

    fn eq_sym(&self, t: &[STest]) -> Option<Result<Sym, String>> {
        for st in t {
            match st {
                STest::Const(c) => return Some(Ok(self.syms.find(c))),
                STest::Var(v) => return Some(Err(v.clone().to_string())),
                _ => {}
            }
        }
        None
    }

    fn test_in_tc(&self, t: &[STest], tc: u64, vars: &std::collections::HashSet<String>) -> bool {
        match self.eq_sym(t) {
            Some(Ok(s)) => s != NIL && self.is_id(s) && self.syms.get(s).tc == tc,
            Some(Err(v)) => vars.contains(&v),
            None => false,
        }
    }

    fn add_test_to_tc(&mut self, t: &[STest], tc: u64, vars: &mut std::collections::HashSet<String>, ids: &mut Vec<Sym>) {
        match self.eq_sym(t) {
            Some(Ok(s)) if s != NIL && self.is_id(s) => {
                if self.syms.get(s).tc != tc {
                    self.syms.get_mut(s).tc = tc;
                    ids.push(s);
                }
            }
            Some(Err(v)) => {
                vars.insert(v);
            }
            _ => {}
        }
    }

    fn rc_in_tc(&mut self, rc: &RC, tc: u64, vars: &mut std::collections::HashSet<String>) -> bool {
        match rc {
            RC::Pos(p) | RC::Neg(p) => self.test_in_tc(&p.id, tc, vars),
            RC::Ncc(sub) => {
                let mut done = vec![false; sub.len()];
                let mut new_ids: Vec<Sym> = vec![];
                let mut local = vars.clone();
                loop {
                    let mut changed = false;
                    for (i, c) in sub.iter().enumerate() {
                        if !done[i] && self.rc_in_tc(c, tc, &mut local) {
                            if let RC::Pos(p) = c {
                                let (pid, pval) = (p.id.clone(), p.val.clone());
                                self.add_test_to_tc(&pid, tc, &mut local, &mut new_ids);
                                self.add_test_to_tc(&pval, tc, &mut local, &mut new_ids);
                            }
                            done[i] = true;
                            changed = true;
                        }
                    }
                    if !changed {
                        break;
                    }
                }
                for s in new_ids {
                    self.syms.get_mut(s).tc = 0;
                }
                done.iter().all(|x| *x)
            }
        }
    }

    // ---- results ----

    fn add_pref_to_results(&mut self, pref: u32, res: &mut Vec<u32>, mgl: i32, tc: u64, extra: &[u32]) {
        let x = self.prefs.get(pref).clone();
        for &p in res.iter() {
            let y = self.prefs.get(p);
            if y.id != x.id || y.attr != x.attr || y.value != x.value || y.ty != x.ty {
                continue;
            }
            if !pref_is_binary(x.ty) {
                return;
            }
            if y.referent != x.referent {
                continue;
            }
            return;
        }
        let mut pref = pref;
        if self.insts.get(x.inst).match_goal_level != mgl {
            let mut p = x.next_clone;
            while p != NIL && self.insts.get(self.prefs.get(p).inst).match_goal_level != mgl {
                p = self.prefs.get(p).next_clone;
            }
            if p == NIL {
                p = x.prev_clone;
                while p != NIL && self.insts.get(self.prefs.get(p).inst).match_goal_level != mgl {
                    p = self.prefs.get(p).prev_clone;
                }
            }
            if p == NIL {
                return;
            }
            pref = p;
        }
        res.push(pref);
        let (v, r, ty) = (self.prefs.get(pref).value, self.prefs.get(pref).referent, self.prefs.get(pref).ty);
        self.add_results_if_needed(v, res, mgl, tc, extra);
        if pref_is_binary(ty) {
            self.add_results_if_needed(r, res, mgl, tc, extra);
        }
    }

    fn add_results_if_needed(&mut self, s: Sym, res: &mut Vec<u32>, mgl: i32, tc: u64, extra: &[u32]) {
        if !self.is_id(s) || self.level(s) < mgl || self.syms.get(s).tc == tc {
            return;
        }
        self.syms.get_mut(s).tc = tc;
        for w in self.wl_vec(&self.idd(s).input_wmes) {
            let (a, v) = (self.wmes.get(w).attr, self.wmes.get(w).val);
            self.add_results_if_needed(a, res, mgl, tc, extra);
            self.add_results_if_needed(v, res, mgl, tc, extra);
        }
        for sl in dl::to_vec::<Slot, SlotL>(&self.slots.items, &self.idd(s).slots) {
            for p in dl::to_vec::<Pref, PrefAS>(&self.prefs.items, &self.slots.get(sl).all_prefs) {
                self.add_pref_to_results(p, res, mgl, tc, extra);
            }
            for w in self.wl_vec(&self.slots.get(sl).wmes) {
                let (a, v) = (self.wmes.get(w).attr, self.wmes.get(w).val);
                self.add_results_if_needed(a, res, mgl, tc, extra);
                self.add_results_if_needed(v, res, mgl, tc, extra);
            }
        }
        for &p in extra {
            if self.prefs.get(p).id == s {
                self.add_pref_to_results(p, res, mgl, tc, extra);
            }
        }
    }

    // ---- backtracing ----

    #[allow(clippy::too_many_arguments)]
    fn backtrace_through_instantiation(&mut self, pref: u32, bt: u64, gtc: u64, goal_level: i32, grounds: &mut Vec<CRef>, locals: &mut Vec<CRef>, negs: &mut Vec<RC>, flags: &mut [bool; 2]) {
        let inst = self.prefs.get(pref).inst;
        if inst == NIL || self.insts.get(inst).freed {
            return;
        }
        if self.insts.get(inst).backtrace_number == bt {
            return;
        }
        self.insts.get_mut(inst).backtrace_number = bt;
        if self.insts.get(inst).tested_quiescence {
            flags[0] = true;
        }
        if self.insts.get(inst).tested_local_negation {
            flags[1] = true;
        }
        // (`backtrace_through_OSK`: the selection knowledge first, then the conditions)
        let ok = self.insts.get(inst).osk_prefs.clone();
        for p in ok {
            self.backtrace_through_instantiation(p, bt, gtc, goal_level, grounds, locals, negs, flags);
        }
        let ok = self.insts.get(inst).osk_proposal_prefs.clone();
        for p in ok {
            self.backtrace_through_instantiation(p, bt, gtc, goal_level, grounds, locals, negs, flags);
        }
        let n = self.insts.get(inst).conds.len();
        let mut b: Option<HashMap<String, Sym>> = None;
        for k in 0..n {
            let c = &self.insts.get(inst).conds[k];
            if c.kind == 0 {
                let w = c.w;
                let id = self.wmes.get(w).id;
                if self.level(id) <= goal_level {
                    if self.wmes.get(w).tc != gtc {
                        self.wmes.get_mut(w).tc = gtc;
                        grounds.push((inst, k));
                    }
                } else {
                    locals.push((inst, k));
                }
            } else {
                if b.is_none() {
                    b = Some(self.inst_bindings(inst));
                }
                let rc = self.negated_cond(inst, k, b.as_ref().unwrap());
                if !negs.contains(&rc) {
                    negs.push(rc);
                }
            }
        }
    }

    // ---- building the justification ----

    /// `learn_rule_from_instance` with learning off: a justification for the results of
    /// `inst`, if it has any.
    pub fn learn_rule_from_instance(&mut self, inst: u32) {
        if self.ebc_ids_on() {
            self.ebc_learn_rule_from_instance(inst);
            return;
        }
        let mg = self.insts.get(inst).match_goal;
        if mg == NIL {
            return;
        }
        let mgl = self.insts.get(inst).match_goal_level;
        let own = self.inst_prefs(inst);
        if !own.iter().any(|&p| self.level(self.prefs.get(p).id) < mgl) {
            return;
        }
        // results
        let tc = self.new_tc();
        let mut res: Vec<u32> = vec![];
        for &p in &own {
            let id = self.prefs.get(p).id;
            if self.level(id) < mgl && self.syms.get(id).tc != tc {
                self.add_pref_to_results(p, &mut res, mgl, tc, &own);
            }
        }
        if res.is_empty() {
            return;
        }
        // (`m_results` is pushed at its head: walk it from the most recent)
        res.reverse();
        let iprod = self.insts.get(inst).prod;
        if iprod != NIL {
            let p = &self.prods[iprod as usize];
            if self.d_cycle_count == p.last_duplicate_dc && p.duplicate_chunks_this_cycle >= self.max_dupes {
                return;
            }
        }
        // dependency analysis
        self.ebc_backtrace_number += 1;
        let bt = self.ebc_backtrace_number;
        let gtc = self.new_tc();
        let goal_level = mgl - 1;
        let mut grounds: Vec<CRef> = vec![];
        let mut locals: Vec<CRef> = vec![];
        let mut negs: Vec<RC> = vec![];
        let mut flags = [false; 2];
        for &p in &res {
            self.backtrace_through_instantiation(p, bt, gtc, goal_level, &mut grounds, &mut locals, &mut negs, &mut flags);
        }
        while let Some((li, lk)) = locals.pop() {
            let c = self.insts.get(li).conds[lk].clone();
            let mut btp = NIL;
            if c.trace != NIL {
                btp = if self.prefs.get(c.trace).level != mgl { self.find_clone_for_level(c.trace, mgl) } else { c.trace };
            }
            if btp != NIL {
                self.backtrace_through_instantiation(btp, bt, gtc, goal_level, &mut grounds, &mut locals, &mut negs, &mut flags);
                continue;
            }
            let w = self.wmes.get(c.w);
            if self.isa_goal(w.id) {
                let (a, v, acc) = (w.attr, w.val, w.acc);
                if self.insts.get(li).tested_quiescence || (a == self.pre.quiescence && v == self.pre.t && !acc) {
                    flags[0] = true;
                    self.insts.get_mut(li).tested_quiescence = true;
                }
            }
        }
        // the condition lists: grounds (from the most recent), then the negations whose
        // identifiers the grounds reach
        let ctc = self.new_tc();
        let mut lhs: Vec<RC> = vec![];
        let mut lconds: Vec<ICond> = vec![];
        let mut ids: Vec<Sym> = vec![];
        let mut no_vars = std::collections::HashSet::new();
        for &(gi, gk) in grounds.iter().rev() {
            let c = self.insts.get(gi).conds[gk].clone();
            let w = self.wmes.get(c.w).clone();
            let pat = Pat {
                id: smallvec::smallvec![STest::Const(self.syms.sym(w.id).clone())],
                attr: smallvec::smallvec![STest::Const(self.syms.sym(w.attr).clone())],
                val: smallvec::smallvec![STest::Const(self.syms.sym(w.val).clone())],
                acc: w.acc,
                goal: false,
            };
            lhs.push(RC::Pos(pat));
            lconds.push(c);
            for s in [w.id, w.val] {
                if self.is_id(s) && self.syms.get(s).tc != ctc {
                    self.syms.get_mut(s).tc = ctc;
                    ids.push(s);
                }
            }
        }
        let mut local_neg = false;
        for rc in negs.into_iter().rev() {
            if self.rc_in_tc(&rc, ctc, &mut no_vars) {
                let kind = if matches!(rc, RC::Neg(_)) { 1 } else { 2 };
                lhs.push(rc);
                lconds.push(ICond { kind, w: NIL, trace: NIL, id: NIL, attr: NIL, val: NIL, acc: false, level: 0 });
            } else {
                local_neg = true;
            }
        }
        if local_neg {
            flags[1] = true;
        }
        if lconds.iter().all(|c| c.kind != 0) {
            // (Soar warns about a rule with no conditions)
            self.tr_no_conditions(inst);
            return;
        }
        // goal tests on the states' first conditions
        let gtc2 = self.new_tc();
        for (k, rc) in lhs.iter_mut().enumerate() {
            if let RC::Pos(p) = rc {
                let id = self.wmes.get(lconds[k].w).id;
                if self.isa_goal(id) && self.syms.get(id).tc != gtc2 {
                    p.goal = true;
                    self.syms.get_mut(id).tc = gtc2;
                }
            }
        }
        // the rule
        // (`generate_name_for_new_rule` increments the counter, then
        // `generate_new_str_constant` post-increments it for each name tried)
        self.justification_counter += 1;
        let name = loop {
            let n = format!("justify{}", self.justification_counter);
            self.justification_counter += 1;
            if !self.str_constant_in_use(&n) {
                break n;
            }
        };
        let actions: Vec<RAction> = res
            .iter()
            .map(|&p| {
                let x = self.prefs.get(p);
                RAction::Make {
                    id: RhsV::Sym(x.id),
                    attr: RhsV::Sym(x.attr),
                    value: RhsV::Sym(x.value),
                    ty: x.ty,
                    referent: if pref_is_binary(x.ty) { Some(RhsV::Sym(x.referent)) } else { None },
                    support: 0,
                }
            })
            .collect();
        // (the name is not interned: Soar frees it with the justification)
        let mut pr = Prod::new(name.clone(), NIL, ProdType::Justification);
        self.prod_seq += 1;
        pr.seq = self.prod_seq;
        pr.actions = actions;
        pr.rcs = super::rccodec::Rcs::new(lhs);
        let pi = match self.free_prods.pop() {
            Some(i) => {
                self.prods[i as usize] = pr;
                i
            }
            None => {
                self.prods.push(pr);
                (self.prods.len() - 1) as u32
            }
        };
        // the instantiation
        let ci = self.new_inst(pi, NIL, NIL);
        self.stat_chunks_attempted += 1;
        {
            let (tq, tl) = (self.insts.get(inst).tested_quiescence, self.insts.get(inst).tested_local_negation);
            let x = self.insts.get_mut(ci);
            x.conds = lconds;
            x.in_ms = true;
            x.in_newly_created = false;
            x.tested_quiescence = tq || flags[0];
            x.tested_local_negation = tl || flags[1];
        }
        self.find_match_goal(ci);
        // clones of the results
        let cmgl = self.insts.get(ci).match_goal_level;
        for &r in &res {
            let x = self.prefs.get(r).clone();
            let cp = self.make_pref(x.ty, x.id, x.attr, x.value, x.referent);
            {
                let y = self.prefs.get_mut(cp);
                y.inst = ci;
                y.level = cmgl;
            }
            let mut h = self.insts.get(ci).prefs;
            dl::push_front::<Pref, PrefI>(&mut self.prefs.items, &mut h, cp);
            self.insts.get_mut(ci).prefs = h;
            let pc = x.prev_clone;
            {
                let y = self.prefs.get_mut(cp);
                y.next_clone = r;
                y.prev_clone = pc;
            }
            self.prefs.get_mut(r).prev_clone = cp;
            if pc != NIL {
                self.prefs.get_mut(pc).next_clone = cp;
            }
        }
        self.finalize_instantiation(ci, true);
        self.calculate_support(ci, inst);
        // into the Rete, refracted
        if self.add_justification_to_rete(pi, ci) {
            self.stat_justifications += 1;
            self.newly_created_insts.push(ci);
            self.insts.get_mut(ci).in_newly_created = true;
            self.on_justification(ci);
            if cmgl > TOP_GOAL_LEVEL {
                self.learn_rule_from_instance(ci);
            }
        } else {
            self.insts.get_mut(ci).in_newly_created = false;
            self.excise_production(pi);
            self.free_justification(pi);
            self.insts.get_mut(ci).prod = NIL;
            self.insts.get_mut(ci).in_ms = false;
            for p in self.inst_prefs(ci) {
                self.remove_pref_from_clones_and_deallocate(p);
            }
        }
    }

    /// `find_match_goal`.
    pub fn find_match_goal(&mut self, inst: u32) {
        let mut lowest_goal = NIL;
        let mut lowest_level = -1;
        let mut lowest_id_level = -1;
        for c in &self.insts.get(inst).conds {
            if c.kind != 0 {
                continue;
            }
            let id = self.wmes.get(c.w).id;
            if self.isa_goal(id) && c.level > lowest_level {
                lowest_goal = id;
                lowest_level = c.level;
            }
            if self.level(id) > lowest_id_level {
                lowest_id_level = c.level;
            }
        }
        let (g, l) = if lowest_goal != NIL {
            (lowest_goal, lowest_level)
        } else {
            let mut g = self.top_goal;
            while g != NIL && self.level(g) != lowest_id_level {
                g = self.idd(g).lower_goal;
            }
            (g, lowest_id_level)
        };
        let x = self.insts.get_mut(inst);
        x.match_goal = g;
        x.match_goal_level = l;
    }

    /// `calculate_support_for_instantiation_preferences` (for a justification; `orig` is the
    /// instantiation it was built from).
    pub fn calculate_support(&mut self, inst: u32, orig: u32) {
        let prod = self.insts.get(inst).prod;
        let mut o_support = false;
        let mut op_elab = false;
        let mut proposal = false;
        let oprod = self.insts.get(orig).prod;
        let (otok, ow) = (self.insts.get(orig).rete_tok, self.insts.get(orig).rete_wme);
        if ow != NIL && oprod != NIL {
            for a in &self.prods[oprod as usize].actions {
                if let RAction::Make { id, attr: RhsV::Sym(at), ty, .. } = a {
                    if *at != self.pre.operator || *ty != ACCEPTABLE {
                        continue;
                    }
                    let s = match id {
                        RhsV::Loc(up, f) => self.sym_from_rete_loc(*up, *f, otok, ow),
                        RhsV::Sym(s) => *s,
                        _ => NIL,
                    };
                    if s != NIL && self.isa_goal(s) {
                        proposal = true;
                        break;
                    }
                }
            }
        }
        if !proposal {
            let mut lowest = NIL;
            for c in &self.insts.get(inst).conds {
                if c.kind == 0 {
                    let id = self.wmes.get(c.w).id;
                    if self.isa_goal(id) && (lowest == NIL || self.level(id) > self.level(self.wmes.get(lowest).id)) {
                        lowest = c.w;
                    }
                }
            }
            if lowest != NIL {
                let lid = self.wmes.get(lowest).id;
                for c in &self.insts.get(inst).conds {
                    if c.kind != 0 {
                        continue;
                    }
                    let w = self.wmes.get(c.w);
                    if w.attr == self.pre.operator && !w.acc && w.id == lid {
                        for a in &self.prods[prod as usize].actions {
                            if let RAction::Make { id, .. } = a {
                                match id {
                                    RhsV::Sym(s) if *s == w.val => op_elab = true,
                                    _ => o_support = true,
                                }
                            }
                        }
                    }
                }
            }
        }
        if o_support && op_elab {
            let nm = self.sym_str(self.prods[prod as usize].sname);
            let m = format!("WARNING:  Operator elaborations mixed with operator applications\nAssigning i_support to prod {}", nm);
            self.events.push(crate::agent::Ev::Text(format!("\n{}", m)));
            self.events.push(crate::agent::Ev::Tr(crate::agent::trace::xml_string("warning", &m)));
            o_support = false;
        }
        for p in self.inst_prefs(inst) {
            self.prefs.get_mut(p).o_supported = o_support;
        }
    }

    /// `add_production_to_rete` for a justification with its instantiation refracted. False
    /// when it duplicates a rule (never for justifications: the old one is excised).
    fn add_justification_to_rete(&mut self, prod: u32, inst: u32) -> bool {
        self.add_learned_to_rete(prod, inst, false, false) != 0
    }

    /// `add_production_to_rete` for a learned rule with its instantiation refracted: 0 when a
    /// chunk duplicates a rule (a duplicate justification replaces the old one), 1 when the
    /// refracted instantiation matched, 2 when it did not.
    pub fn add_learned_to_rete(&mut self, prod: u32, inst: u32, chunk: bool, warn: bool) -> u8 {
        loop {
            let name = self.prods[prod as usize].name.clone();
            let rcs = std::mem::take(&mut self.prods[prod as usize].rcs);
            let (bottom, pnode_existing) = self.build_for_rcs(&rcs.get());
            self.prods[prod as usize].rcs = rcs;
            let mut dup = NIL;
            for &ch in &pnode_existing {
                let pi = self.nodes[ch as usize].prod;
                let op = self.pinfo[pi as usize].prod;
                if op != NIL && (if chunk { self.same_chunk_rhs(op, prod) } else { self.same_rhs(op, prod) }) {
                    dup = op;
                    break;
                }
            }
            if dup != NIL && chunk {
                if warn {
                    let (a, b) = (name.clone(), self.prods[dup as usize].name.clone());
                    self.events.push(Ev::Tr(vec![TP::XB("warning"), TP::XT("message", vec![TP::L("\nIgnoring ".into()), TP::Prod(a.clone()), TP::L(" because it is a duplicate of ".into()), TP::Prod(b.clone()), TP::L(" ".into())]), TP::XE, TP::L("\nIgnoring ".into()), TP::Prod(a), TP::L(" because it is a duplicate of ".into()), TP::Prod(b), TP::L(" ".into())]));
                }
                return 0;
            }
            if dup != NIL {
                if warn {
                    let (a, b) = (self.prods[dup as usize].name.clone(), name.clone());
                    self.events.push(Ev::Tr(vec![TP::XB("warning"), TP::XT("message", vec![TP::L("\nExcising justification ".into()), TP::Prod(a.clone()), TP::L(" to replace with duplicate ".into()), TP::Prod(b.clone()), TP::L(" ".into())]), TP::XE, TP::L("\nExcising justification ".into()), TP::Prod(a), TP::L(" to replace with duplicate ".into()), TP::Prod(b), TP::L(" ".into())]));
                }
                // (a duplicate justification: the old one goes)
                self.excise_production(dup);
                continue;
            }
            let pnode = self.make_p_node(&name, bottom, prod);
            if !self.prods[prod as usize].depths.is_empty() {
                let pi = self.nodes[pnode as usize].prod;
                self.pinfo[pi as usize].depths = super::rete::depths_of(std::mem::take(&mut self.prods[prod as usize].depths));
            }
            // the refracted instantiation waits as a retraction until its match comes in
            self.prod_insts_push(prod, inst);
            {
                let x = self.insts.get_mut(inst);
                x.rete_tok = NIL;
                x.rete_wme = NIL;
            }
            let m = self.mscs.alloc(MsChange { p_node: pnode, prod, inst, goal: NIL, level: NO_WME_LEVEL, ..Default::default() });
            let mut h = self.nil_goal_retractions;
            dl::push_front::<MsChange, super::ms::MsLevel>(&mut self.mscs.items, &mut h, m);
            self.nil_goal_retractions = h;
            self.prods[prod as usize].already_fired = false;
            self.ms_push_all(super::ms::GList::R, m);
            self.ms_push_node(prod, true, m);
            self.update_p_node_from_above(pnode);
            self.prod_insts_remove(prod, inst);
            let m = self.prods[prod as usize].tentative_retractions.first;
            if m != NIL {
                // did not match working memory
                self.prods[prod as usize].tentative_retractions = Default::default();
                self.ms_remove_all(super::ms::GList::R, m);
                let g = self.mscs.get(m).goal;
                if g != NIL {
                    self.ms_remove_goal(g, super::ms::GList::R, m);
                } else {
                    let mut h = self.nil_goal_retractions;
                    dl::remove::<MsChange, super::ms::MsLevel>(&mut self.mscs.items, &mut h, m);
                    self.nil_goal_retractions = h;
                }
                self.mscs.free(m);
                self.insts.get_mut(inst).in_ms = false;
                return 2;
            }
            return 1;
        }
    }

    /// `same_rhs` for a chunk; with Soar-RL's `chunk-stop` on, two one-action rules whose
    /// numeric preference values differ are the same rule.
    fn same_chunk_rhs(&self, a: u32, b: u32) -> bool {
        let (x, y) = (&self.prods[a as usize].actions, &self.prods[b as usize].actions);
        if format!("{:?}", x) == format!("{:?}", y) {
            return true;
        }
        if !(cfg!(feature = "rl") && self.rl.p.chunk_stop) || x.len() != 1 || y.len() != 1 {
            return false;
        }
        let num = |r: &Option<RhsV>| match r {
            Some(RhsV::Sym(s)) => matches!(self.syms.sym(*s), crate::sym::Sym::Int(_) | crate::sym::Sym::Float(_)),
            _ => false,
        };
        match (&x[0], &y[0]) {
            (
                RAction::Make { id: i1, attr: a1, value: v1, ty: t1, referent: r1, .. },
                RAction::Make { id: i2, attr: a2, value: v2, ty: t2, referent: r2, .. },
            ) => {
                t1 == t2
                    && super::core::pref_is_binary(*t1)
                    && num(r1)
                    && num(r2)
                    && format!("{:?}{:?}{:?}", i1, a1, v1) == format!("{:?}{:?}{:?}", i2, a2, v2)
            }
            _ => false,
        }
    }

    /// `same_rhs` for justifications (symbols only).
    fn same_rhs(&self, a: u32, b: u32) -> bool {
        let (x, y) = (&self.prods[a as usize].actions, &self.prods[b as usize].actions);
        if x.len() != y.len() {
            return false;
        }
        for (p, q) in x.iter().zip(y.iter()) {
            match (p, q) {
                (
                    RAction::Make { id: RhsV::Sym(i1), attr: RhsV::Sym(a1), value: RhsV::Sym(v1), ty: t1, referent: r1, .. },
                    RAction::Make { id: RhsV::Sym(i2), attr: RhsV::Sym(a2), value: RhsV::Sym(v2), ty: t2, referent: r2, .. },
                ) => {
                    let rs = |r: &Option<RhsV>| match r {
                        Some(RhsV::Sym(s)) => *s,
                        _ => NIL,
                    };
                    if i1 != i2 || a1 != a2 || v1 != v2 || t1 != t2 || rs(r1) != rs(r2) {
                        return false;
                    }
                }
                _ => return false,
            }
        }
        true
    }

    /// `excise_production` (with `excise_production_from_rete`).
    /// The live justifications, newest first (`all_productions_of_type[JUSTIFICATION]`).
    pub fn live_justifications(&self) -> Vec<String> {
        let mut v: Vec<&Prod> =
            self.prods.iter().filter(|p| p.ty == ProdType::Justification && !p.excised && p.p_node != NIL && !p.name.is_empty()).collect();
        v.sort_by(|a, b| b.seq.cmp(&a.seq));
        v.into_iter().map(|p| p.name.clone()).collect()
    }
    pub fn excise_production(&mut self, prod: u32) {
        if self.prods[prod as usize].excised {
            return;
        }
        self.prods[prod as usize].excised = true;
        self.tmpl_seen.clear();
        if self.prods[prod as usize].rl.rule {
            self.rl_remove_refs_for_prod(prod);
        }
        let pnode = self.prods[prod as usize].p_node;
        if pnode == NIL {
            return;
        }
        self.prods[prod as usize].p_node = NIL;
        let pi = self.nodes[pnode as usize].prod;
        let name = self.pinfo[pi as usize].name.clone();
        if self.prod_ix.get(&name) == Some(&pi) {
            self.prod_ix.remove(&name);
        }
        self.excise_p_node(pnode);
        self.pinfo[pi as usize] = PInfo { name: String::new(), depths: Box::new([]), node: NIL, prod: NIL };
        self.free_pinfo.push(pi);
        let mut m = self.prods[prod as usize].tentative_retractions.first;
        while m != NIL {
            self.mscs.get_mut(m).p_node = NIL;
            m = self.mscs.get(m).nlink.next;
        }
        let _ = Kind::P;
    }
}

impl Prod {
    pub fn new(name: String, sname: Sym, ty: ProdType) -> Prod {
        Prod {
            name,
            sname,
            ty,
            seq: 0,
            naming_depth: 0,
            declared_support: 0,
            rcs: Default::default(),
            actions: vec![],
            n_unbound: 0,
            p_node: NIL,
            insts: Default::default(),
            firing_count: 0,
            trace_firings: false,
            interrupt: 0,
            already_fired: false,
            which_list: 0,
            tentative_assertions: Default::default(),
            tentative_retractions: Default::default(),
            excised: false,
            last_duplicate_dc: 0,
            duplicate_chunks_this_cycle: 0,
            rl: Default::default(),
            original_name: None,
            depths: vec![],
        }
    }
}

#[allow(dead_code)]
fn _rc(c: &crate::syntax::Cond) -> RC {
    to_rc(c)
}
