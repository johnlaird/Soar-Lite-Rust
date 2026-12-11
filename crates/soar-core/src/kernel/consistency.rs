//! Consistency checking and the choice of the active level (Soar's consistency.cpp).

use crate::agent::trace::{l, TP, TR_CONSIST};
use crate::agent::Ev;
use super::core::*;
use super::list::NIL;
use super::sym::Sym;

impl Kernel {
    /// `remove_operator_if_necessary`.
    pub fn remove_operator_if_necessary(&mut self, s: u32, w: u32) {
        let first = self.slots.get(s).wmes.first;
        if first != NIL && self.wmes.get(first).val == self.wmes.get(w).val {
            if self.tr_on(TR_CONSIST) {
                let mut v = vec![l("\n        REMOVING: Operator from context slot (proposal no longer matches): ")];
                v.extend(self.wme_parts(w));
                self.events.push(Ev::Tr(v));
            }
            self.remove_wmes_for_context_slot(s);
            let id = self.slots.get(s).id;
            let lg = self.idd(id).lower_goal;
            if lg != NIL {
                if self.tr_on(TR_CONSIST) {
                    self.events.push(Ev::Tr(vec![l("Removing state "), TP::S(self.ssym(lg)), l(" because of an operator removal.\n")]));
                }
                self.on_consistency_removal(lg, false);
                self.remove_existing_context_and_descendents(lg);
            }
        }
    }

    /// `decision_consistent_with_current_preferences`.
    fn decision_consistent_with_current_preferences(&mut self, goal: Sym, s: u32) -> bool {
        let os = self.idd(goal).operator_slot;
        let cur = self.slots.get(os).wmes.first;
        let operator_in_slot = cur != NIL;
        let current_impasse_type = if self.idd(goal).lower_goal != NIL {
            let t = self.type_of_existing_impasse(goal);
            if operator_in_slot && t == NO_CHANGE_IMPASSE {
                NONE_IMPASSE
            } else {
                t
            }
        } else {
            NONE_IMPASSE
        };
        let (new_impasse_type, candidates) = self.run_preference_semantics(s, true);
        if current_impasse_type != new_impasse_type {
            return false;
        }
        if new_impasse_type == NONE_IMPASSE {
            if operator_in_slot {
                let cv = self.wmes.get(cur).val;
                let mut c = candidates;
                while c != NIL {
                    if self.prefs.get(c).value == cv {
                        return true;
                    }
                    c = self.prefs.get(c).next_candidate;
                }
                return false;
            }
            if self.idd(goal).lower_goal != NIL {
                return false;
            }
            return true;
        }
        true
    }

    /// `remove_current_decision`.
    fn remove_current_decision(&mut self, s: u32) {
        if self.tr_on(TR_CONSIST) {
            let (id, attr) = (self.ssym(self.slots.get(s).id), self.ssym(self.slots.get(s).attr));
            let mut v = vec![];
            if self.slots.get(s).wmes.is_empty() {
                v.extend([l("\n       REMOVING CONTEXT SLOT: Slot Identifier ["), TP::S(id.clone()), l("] and attribute ["), TP::S(attr), l("]\n")]);
            }
            v.extend([l("\n          Decision for goal ["), TP::S(id), l("] is inconsistent.  Replacing it with....\n")]);
            self.events.push(Ev::Tr(v));
        }
        self.remove_wmes_for_context_slot(s);
        let id = self.slots.get(s).id;
        let lg = self.idd(id).lower_goal;
        if lg != NIL {
            self.remove_existing_context_and_descendents(lg);
        }
        self.do_buffered_wm_and_ownership_changes();
    }

    /// `check_context_slot_decisions`.
    fn check_context_slot_decisions(&mut self, level: i32) -> bool {
        let mut goal = self.highest_goal_whose_context_changed;
        while goal != NIL && self.level(goal) <= level {
            let s = self.idd(goal).operator_slot;
            if (self.idd(goal).lower_goal != NIL || !self.slots.get(s).wmes.is_empty()) && self.slots.get(s).changed && !self.decision_consistent_with_current_preferences(goal, s) {
                if self.tr_on(TR_CONSIST) {
                    let g = TP::S(self.ssym(goal));
                    self.events.push(Ev::Tr(vec![l("Removing substates of "), g.clone(), l(" because the operator last selected in "), g, l(" is not\n"), l("consistent with the current preferences.\n")]));
                }
                self.on_consistency_decision_removal(goal);
                self.remove_current_decision(s);
                return false;
            }
            goal = self.idd(goal).lower_goal;
        }
        true
    }

    fn i_activity_at_goal(&self, goal: Sym) -> bool {
        let d = self.idd(goal);
        !d.ms_i.is_empty() || !d.ms_r.is_empty()
    }

    fn minor_quiescence_at_goal(&self, goal: Sym) -> bool {
        self.firing_type == IE_PRODS && !self.i_activity_at_goal(goal)
    }

    /// `highest_active_goal_propose`.
    pub fn highest_active_goal_propose(&self, start: Sym, none_ok: bool) -> Sym {
        let mut g = start;
        while g != NIL {
            let d = self.idd(g);
            if !d.ms_i.is_empty() || !d.ms_r.is_empty() {
                return g;
            }
            g = d.lower_goal;
        }
        if !self.nil_goal_retractions.is_empty() {
            return NIL;
        }
        if !none_ok {
            panic!("consistency.c: Error: Unable to find an active goal when not at quiescence.");
        }
        NIL
    }

    /// `highest_active_goal_apply`.
    pub fn highest_active_goal_apply(&self, start: Sym, none_ok: bool) -> Sym {
        let mut g = start;
        while g != NIL {
            let d = self.idd(g);
            if !d.ms_i.is_empty() || !d.ms_o.is_empty() || !d.ms_r.is_empty() {
                return g;
            }
            g = d.lower_goal;
        }
        if !self.nil_goal_retractions.is_empty() {
            return NIL;
        }
        if !none_ok {
            panic!("consistency.c: Error: Unable to find an active goal when not at quiescence.");
        }
        NIL
    }

    fn active_production_type_at_goal(&self, goal: Sym) -> u8 {
        if self.i_activity_at_goal(goal) {
            IE_PRODS
        } else {
            PE_PRODS
        }
    }

    fn goal_stack_consistent_through_goal(&mut self, goal: Sym) -> bool {
        let l = self.level(goal);
        self.check_context_slot_decisions(l)
    }

    /// `initialize_consistency_calculations_for_new_decision`.
    pub fn initialize_consistency_calculations_for_new_decision(&mut self) {
        self.active_level = 0;
        self.active_goal = NIL;
        let mut g = self.top_goal;
        while g != NIL {
            self.idm(g).saved_firing_type = NO_SAVED_PRODS;
            g = self.idd(g).lower_goal;
        }
    }

    /// The level change between the previous and the new active goal.
    fn level_change(&self) -> u8 {
        if self.active_goal == NIL {
            0
        } else if self.previous_active_level == 0 {
            1
        } else {
            let diff = self.active_level - self.previous_active_level;
            if diff == 0 {
                2
            } else if diff > 0 {
                3
            } else {
                4
            }
        }
    }

    /// `determine_highest_active_production_level_in_stack_apply`.
    pub fn determine_highest_active_production_level_in_stack_apply(&mut self) {
        if !self.any_assertions_or_retractions_ready() {
            let bg = self.bottom_goal;
            if self.minor_quiescence_at_goal(bg) {
                self.goal_stack_consistent_through_goal(bg);
            }
            self.current_phase = Phase::Output;
            return;
        }
        if self.e_cycles_this_d_cycle >= self.max_elaborations {
            self.events.push(Ev::Text("\nWarning: reached max-elaborations; proceeding to output phase.".into()));
            self.on_max_elaborations();
            self.current_phase = Phase::Output;
            return;
        }
        self.previous_active_goal = self.active_goal;
        self.previous_active_level = self.active_level;
        let tg = self.top_goal;
        self.active_goal = self.highest_active_goal_apply(tg, false);
        self.active_level = if self.active_goal != NIL { self.level(self.active_goal) } else { 0 };
        match self.level_change() {
            0 => self.firing_type = IE_PRODS,
            1 => self.firing_type = self.active_production_type_at_goal(self.active_goal),
            3 => {
                let pg = self.previous_active_goal;
                if self.minor_quiescence_at_goal(pg) && !self.goal_stack_consistent_through_goal(pg) {
                    self.current_phase = Phase::Output;
                    return;
                }
                let g = self.active_goal;
                let sft = self.idd(g).saved_firing_type;
                if sft != NO_SAVED_PRODS {
                    self.firing_type = sft as u8;
                    self.determine_highest_active_production_level_in_stack_apply();
                    return;
                }
                self.firing_type = self.active_production_type_at_goal(g);
            }
            2 => {
                let g = self.active_goal;
                if self.minor_quiescence_at_goal(g) && !self.goal_stack_consistent_through_goal(g) {
                    self.current_phase = Phase::Output;
                    return;
                }
                self.firing_type = self.active_production_type_at_goal(g);
            }
            _ => {
                let pg = self.previous_active_goal;
                let ft = self.firing_type as i8;
                self.idm(pg).saved_firing_type = ft;
                let g = self.active_goal;
                if !self.goal_stack_consistent_through_goal(g) {
                    self.current_phase = Phase::Output;
                    return;
                }
                self.firing_type = self.active_production_type_at_goal(g);
            }
        }
    }

    /// `determine_highest_active_production_level_in_stack_propose`.
    pub fn determine_highest_active_production_level_in_stack_propose(&mut self) {
        if self.ms_retractions.is_empty() && self.ms_i_assertions.is_empty() {
            let bg = self.bottom_goal;
            if self.minor_quiescence_at_goal(bg) {
                self.goal_stack_consistent_through_goal(bg);
                self.current_phase = Phase::Decide;
                return;
            }
        }
        if self.e_cycles_this_d_cycle >= self.max_elaborations {
            self.events.push(Ev::Text("\nWarning: reached max-elaborations; proceeding to decide phase.".into()));
            self.on_max_elaborations();
            self.current_phase = Phase::Decide;
            return;
        }
        self.previous_active_goal = self.active_goal;
        self.previous_active_level = self.active_level;
        let tg = self.top_goal;
        self.active_goal = self.highest_active_goal_propose(tg, false);
        self.active_level = if self.active_goal != NIL { self.level(self.active_goal) } else { 0 };
        match self.level_change() {
            0 | 1 | 2 => self.firing_type = IE_PRODS,
            3 => {
                let pg = self.previous_active_goal;
                if !self.goal_stack_consistent_through_goal(pg) {
                    self.current_phase = Phase::Decide;
                    return;
                }
                self.firing_type = IE_PRODS;
            }
            _ => {
                let pg = self.previous_active_goal;
                let ft = self.firing_type as i8;
                self.idm(pg).saved_firing_type = ft;
                let g = self.active_goal;
                if !self.goal_stack_consistent_through_goal(g) {
                    self.current_phase = Phase::Decide;
                    return;
                }
                self.firing_type = IE_PRODS;
            }
        }
    }
}
