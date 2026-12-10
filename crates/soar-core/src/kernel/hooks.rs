//! Hooks the rest of the kernel calls at observable events: the decision trace, interrupts,
//! output, justifications and semantic memory. Filled in as later milestones land.

use super::core::*;
use super::list::NIL;
use super::sym::Sym;

impl Kernel {
    pub fn on_firing(&mut self, inst: u32) {
        if self.debug_trace {
            let p = self.insts.get(inst).prod;
            eprintln!("[k] dc {} fire {}", self.d_cycle_count, if p != NIL { self.prods[p as usize].name.as_str() } else { "-" });
        }
    }
    pub fn on_retraction(&mut self, inst: u32) {
        if self.debug_trace {
            let p = self.insts.get(inst).prod;
            eprintln!("[k] dc {} retract {}", self.d_cycle_count, if p != NIL { self.prods[p as usize].name.as_str() } else { "-" });
        }
    }
    pub fn on_interrupt(&mut self, _prod: u32) {}
    pub fn inform_output_module(&mut self, _adds: &[u32], _rems: &[u32]) {}
    pub fn justification_inst_freed(&mut self, _prod: u32) {}
    pub fn on_justification(&mut self, _inst: u32) {}
    pub fn on_goal_removed(&mut self, _goal: Sym) {}
    pub fn on_new_context(&mut self, _goal: Sym) {}
    pub fn on_init_context(&mut self) {}
    pub fn on_consistency_removal(&mut self, _goal: Sym, _decision: bool) {}
    pub fn on_consistency_decision_removal(&mut self, _goal: Sym) {}
    pub fn on_gds_removal(&mut self, _w: u32, _goal: Sym) {}
    pub fn smem_reset_goal(&mut self, _goal: Sym) {}
    pub fn smem_go(&mut self, _store_only: bool) {}

    /// The specification's text for a state's impasse.
    fn spec_impasse_text(&self, ty: u8, attr: Sym) -> &'static str {
        match ty {
            TIE_IMPASSE => "operator tie",
            CONFLICT_IMPASSE => "operator conflict",
            CONSTRAINT_FAILURE_IMPASSE => "operator constraint-failure",
            ONC_IMPASSE => "operator no-change",
            SNC_IMPASSE => "state no-change",
            _ => {
                if attr == self.pre.state {
                    "state no-change"
                } else {
                    "operator no-change"
                }
            }
        }
    }

    pub fn on_operator_selected(&mut self, _goal: Sym, o: Sym) {
        let n = self.spec_name_of(o);
        self.log.push(format!("{}: O: {}", self.d_cycle_count, n));
    }

    pub fn on_new_impasse(&mut self, _goal: Sym, ty: u8, attr: Sym) {
        let g = self.bottom_goal;
        let n = self.idd(g).gnum + 7;
        let t = self.spec_impasse_text(ty, attr);
        self.log.push(format!("{}: ==>S: S{} ({})", self.d_cycle_count, n, t));
    }

    pub fn on_wait_snc(&mut self, goal: Sym) {
        if goal == self.top_goal {
            return;
        }
        let ty = self.idd(goal).impasse_type;
        let t = self.spec_impasse_text(ty, NIL_SYM);
        let n = self.idd(goal).gnum;
        self.log.push(format!("{}: ==>S: S{} ({})", self.d_cycle_count, n, t));
    }

    pub fn on_max_elaborations(&mut self) {
        self.log.push(format!("{}: max-elaborations reached", self.d_cycle_count));
    }
}

const NIL_SYM: Sym = super::list::NIL;
