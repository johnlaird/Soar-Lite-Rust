//! Goal removal, unlinked elements, and the working-memory phase (Lean `Cycle.lean`,
//! "Goal removal, unlinked elements, and the working-memory phase").

use super::wm::is_op_attr;
use super::{Goal, St, WEnt};
use crate::sym::Wme;
use std::collections::{HashMap, HashSet};

impl St {
    /// `St.removeGoalsFrom`: remove every goal at level `lvl` or below (RL and SVS parts are
    /// inert here).
    pub fn remove_goals_from(&mut self, lvl: u64) {
        let gone: HashSet<u64> = self.goals.iter().filter(|g| g.level >= lvl).map(|g| g.id).collect();
        if self.tr_on(super::trace::TR_PREFS) {
            let ps: Vec<super::PRec> = self.prefs.iter().filter(|p| gone.contains(&p.goal) || p.level >= lvl).cloned().collect();
            self.tr_prefs("- ", &ps);
        }
        self.goals.retain(|g| g.level < lvl);
        self.arch.retain(|w| !gone.contains(&w.id));
        if self.insts.iter().any(|i| i.level >= lvl && i.in_ms) {
            self.nil_ret = true;
            // (results of the removed states: Soar takes them away in that cycle)
            let dead = |p: &super::PRec| gone.contains(&p.goal) || p.level >= lvl;
            let lost_ps: Vec<(u64, crate::sym::Sym, crate::sym::Sym)> = self
                .prefs
                .iter()
                .filter(|p| {
                    dead(p)
                        && self.id_level(p.id) < lvl
                        && !self.prefs.iter().any(|q| !dead(q) && q.id == p.id && q.attr == p.attr && q.val == p.val && q.kind == p.kind)
                })
                .map(|p| (p.id, p.attr.clone(), p.val.clone()))
                .collect();
            let lost = !lost_ps.is_empty();
            if lost && !self.gds_removing {
                self.nil_defer.extend(lost_ps);
            }
            // (a state removed for its dependency set retracts them with the next cycle)
            if lost && !self.gds_removing {
                self.nil_first = true;
            }
        }
        self.insts.retain(|i| i.level < lvl);
        self.prefs.retain(|p| !gone.contains(&p.goal) && p.level < lvl);
        self.dc_levels.retain(|e| e.1 < lvl);
        self.op_pref.retain(|e| !gone.contains(&e.0));
        self.op_uid.retain(|e| !gone.contains(&e.0));
        self.ctx_changed.retain(|g| !gone.contains(g));
        if let Some(t) = self.ctx_top {
            if t >= lvl {
                self.ctx_top = None;
            }
        }
    }

    /// `St.removeOperator`.
    pub fn remove_operator(&mut self, g: &Goal) {
        self.arch.retain(|w| !(w.id == g.id && is_op_attr(&w.attr) && !w.acc));
        self.op_pref.retain(|e| e.0 != g.id);
        self.op_uid.retain(|e| e.0 != g.id);
        self.remove_goals_from(std::cmp::max(2, g.level + 1));
    }

    /// `St.syncPlan`: (kept, new, gone).
    pub fn sync_plan(&self) -> (Vec<WEnt>, Vec<WEnt>, Vec<WEnt>) {
        let d = self.desired();
        let mut dm: HashMap<&Wme, &WEnt> = HashMap::new();
        for e in &d {
            dm.insert(&e.w, e);
        }
        let olds: HashSet<&Wme> = self.slots.iter().map(|e| &e.w).collect();
        let kept = self.slots.iter().filter_map(|e| dm.get(&e.w).map(|x| (*x).clone())).collect();
        let new = d.iter().filter(|e| !olds.contains(&e.w)).cloned().collect();
        let gone = self.slots.iter().filter(|e| !dm.contains_key(&e.w)).cloned().collect();
        (kept, new, gone)
    }

    /// `St.syncLost`.
    pub fn sync_lost(&self, gone: &[WEnt]) -> Option<Goal> {
        self.goals
            .iter()
            .find(|g| {
                gone.iter().any(|e| {
                    e.w.acc && is_op_attr(&e.w.attr) && e.w.id == g.id && self.selected(g.id).as_ref() == Some(&e.w.val)
                })
            })
            .cloned()
    }

    /// `St.sync`.
    pub fn sync(&mut self, n: u32) {
        for _ in 0..n {
            let (mut kept, new, gone) = self.sync_plan();
            kept.extend(new);
            self.slots = kept;
            match self.sync_lost(&gone) {
                Some(g) => {
                    // (Soar removes a state whose dependency set changed first, as the
                    // elements go, and then finds the operator gone)
                    let gds_hit = if self.goals.iter().any(|h| h.level > g.level && !h.gds.is_empty()) {
                        let tm = self.tt_map();
                        let wmset: HashSet<Wme> = self.wm().into_iter().collect();
                        self.goals
                            .iter()
                            .filter(|h| h.level > g.level)
                            .find_map(|h| h.gds.iter().find(|(w, t)| !wmset.contains(w) || tm.get(w).copied().unwrap_or(0) != *t).map(|(w, t)| (h.id, h.level, w.clone(), *t)))
                    } else {
                        None
                    };
                    let lower_gone = gds_hit.as_ref().is_some_and(|x| x.1 == g.level + 1);
                    if self.tr_on(super::trace::TR_CONSIST | super::trace::TR_GDS) {
                        if let Some((hid, _, w, t)) = &gds_hit {
                            let (hid, w, t) = (*hid, w.clone(), *t);
                            self.tr_gds(hid, &w, t);
                            // (Soar removes that state then and there: its preferences go
                            // before the operator's removal is noticed)
                            if self.tr_on(super::trace::TR_PREFS) {
                                let hl = gds_hit.as_ref().map(|x| x.1).unwrap_or(0);
                                let gone_g: HashSet<u64> = self.goals.iter().filter(|h| h.level >= hl).map(|h| h.id).collect();
                                let ps: Vec<super::PRec> = self.prefs.iter().filter(|p| gone_g.contains(&p.goal) || p.level >= hl).cloned().collect();
                                self.tr_prefs("- ", &ps);
                                self.tr_hidden.extend(ps.iter().map(|p| p.pid));
                            }
                        }
                        let sel = self.selected(g.id);
                        if let Some(e) = gone.iter().find(|e| e.w.acc && is_op_attr(&e.w.attr) && e.w.id == g.id && sel.as_ref() == Some(&e.w.val)) {
                            let t = self.tt_of(&e.w);
                            let mut v = vec![super::trace::l("\n        REMOVING: Operator from context slot (proposal no longer matches): ")];
                            v.extend(super::trace::wme_parts(&e.w, t));
                            self.tr(super::trace::TR_CONSIST, v);
                        }
                        if let Some(c) = self.goals.iter().find(|h| h.level == g.level + 1 && !lower_gone).map(|h| h.id) {
                            self.tr(
                                super::trace::TR_CONSIST,
                                vec![super::trace::l("Removing state "), super::trace::TP::S(crate::sym::Sym::Id(c)), super::trace::l(" because of an operator removal.\n")],
                            );
                        }
                    }
                    self.gds_removing = lower_gone;
                    self.remove_operator(&g);
                    self.gds_removing = false;
                }
                None => {
                    self.retag();
                    return;
                }
            }
        }
    }

    /// `St.gc`: remove the preferences of identifiers no longer linked to a state.
    pub fn gc(&mut self) {
        self.relevel();
        self.note_linked();
        let raw = self.raw();
        let ids = self.linked_ids(&raw);
        let n = self.prefs.len();
        if self.tr_on(super::trace::TR_PREFS) {
            let gone: Vec<super::PRec> = self.prefs.iter().filter(|p| !ids.contains(&p.id)).cloned().collect();
            self.tr_prefs("- ", &gone);
        }
        self.prefs.retain(|p| ids.contains(&p.id));
        if self.prefs.len() != n {
            self.sync(4);
        }
    }

    /// `St.gdsCheck`: remove the highest substate whose dependency set has changed.
    pub fn gds_check(&mut self) {
        let gds_any = self.goals.iter().any(|g| g.level >= 2 && !g.gds.is_empty());
        if !gds_any {
            return;
        }
        let wmset: HashSet<Wme> = self.wm().into_iter().collect();
        let tm = self.tt_map();
        let hit = self
            .goals
            .iter()
            .find(|g| g.level >= 2 && g.gds.iter().any(|(w, t)| !wmset.contains(w) || tm.get(w).copied().unwrap_or(0) != *t))
            .cloned();
        if let Some(g) = hit {
            if self.tr_on(super::trace::TR_GDS) {
                if let Some((w, t)) = g.gds.iter().find(|(w, t)| !wmset.contains(w) || tm.get(w).copied().unwrap_or(0) != *t) {
                    let (w, t) = (w.clone(), *t);
                    self.tr_gds(g.id, &w, t);
                }
            }
            let snap = self.tr_snap();
            let above = self.goals.iter().find(|h| h.level + 1 == g.level).map(|h| h.id);
            let top0 = self.ctx_top;
            self.gds_removing = true;
            self.remove_goals_from(g.level);
            self.gds_removing = false;
            if let Some(a) = above {
                match top0 {
                    Some(t) => self.ctx_top = Some(if t >= g.level { g.level - 1 } else { t }),
                    None => {
                        self.ctx_top = Some(g.level - 1);
                        if !self.ctx_changed.contains(&a) {
                            self.ctx_changed.push(a);
                        }
                    }
                }
            }
            self.sync(4);
            self.gc();
            self.tr_removed(snap);
        }
    }
}

