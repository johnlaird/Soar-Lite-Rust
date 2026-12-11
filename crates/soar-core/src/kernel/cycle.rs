//! The top-level phase loop (Soar's run_soar.cpp), agent start-up (`init_agent_memory`) and
//! the input and output cycles (io_link.cpp).

use super::core::*;
use super::list::{self as dl, NIL};
use super::sym::Sym;
use super::wm::WmeS;
use crate::sym::Sym as SSym;

/// An input-script entry: (decision, add?, parent identifier number, attribute, value), as the
/// specification's runs give it (`--input`).
pub type InputEntry = (u64, bool, u64, SSym, SSym);

/// The specification's number for the input link.
pub const SPEC_INPUT_LINK: u64 = 3;

impl Kernel {
    /// `init_agent_memory`.
    pub fn init_agent_memory(&mut self) {
        if self.top_goal != NIL {
            return;
        }
        self.forced_gnum = 2;
        self.io_header = self.make_id(b'I', TOP_GOAL_LEVEL);
        self.forced_gnum = 3;
        self.io_header_input = self.make_id(b'I', TOP_GOAL_LEVEL);
        self.forced_gnum = 4;
        self.io_header_output = self.make_id(b'I', TOP_GOAL_LEVEL);
        self.forced_gnum = 0;
        self.create_top_goal();
        self.tr_decision();
        self.on_init_context();
        self.current_phase = Phase::Input;
        self.d_cycle_count += 1;
        self.wma.d_cycle_count += 1;
        let (ts, io, il, ol) = (self.top_state, self.io_header, self.io_header_input, self.io_header_output);
        let (a1, a2, a3) = (self.pre.io, self.pre.input_link, self.pre.output_link);
        self.add_input_wme(ts, a1, io);
        self.add_input_wme(io, a2, il);
        self.add_input_wme(io, a3, ol);
        // (an environment's input comes in at run time, not in this first input cycle)
        let script = std::mem::take(&mut self.input_script);
        self.do_input_cycle();
        self.input_script = script;
        self.do_output_cycle();
        self.prev_top_state = self.top_state;
    }

    /// `add_input_wme`.
    pub fn add_input_wme(&mut self, id: Sym, attr: Sym, value: Sym) -> u32 {
        let w = self.make_wme(id, attr, value, false);
        let mut h = self.idd(id).input_wmes;
        dl::push_front::<super::wmem::Wme, WmeS>(&mut self.wmes.items, &mut h, w);
        self.idm(id).input_wmes = h;
        if self.wma_on() {
            self.wma_activate_wme(w, 1, None, false);
        }
        self.add_wme_to_wm(w);
        w
    }

    /// `remove_input_wme`.
    pub fn remove_input_wme(&mut self, w: u32) -> bool {
        let id = self.wmes.get(w).id;
        let mut h = self.idd(id).input_wmes;
        let mut x = h.first;
        while x != NIL && x != w {
            x = self.wmes.get(x).slink.next;
        }
        if x == NIL {
            return false;
        }
        dl::remove::<super::wmem::Wme, WmeS>(&mut self.wmes.items, &mut h, w);
        self.idm(id).input_wmes = h;
        let g = self.wmes.get(w).gds;
        if g != NIL && self.gdss.get(g).goal != NIL {
            self.gds_invalid_so_remove_goal(w);
        }
        self.remove_wme_from_wm(w);
        true
    }

    /// The input script's working-memory changes for this decision.
    fn script_input(&mut self) {
        if self.input_script.is_empty() || self.top_state == NIL {
            return;
        }
        let dc = self.d_cycle_count;
        let mut want: Vec<(u64, SSym, SSym)> = vec![];
        for (_, add, n, a, v) in self.input_script.iter().filter(|x| x.0 <= dc) {
            let k = (*n, a.clone(), v.clone());
            if *add {
                want.push(k);
            } else if let Some(i) = want.iter().position(|x| *x == k) {
                want.remove(i);
            }
        }
        // removals first, then additions
        let mut have = std::mem::take(&mut self.input_have);
        let mut keep: Vec<((u64, SSym, SSym), u32)> = vec![];
        for (k, w) in have.drain(..) {
            if let Some(i) = want.iter().position(|x| *x == k) {
                want.remove(i);
                keep.push((k, w));
            } else {
                self.remove_input_wme(w);
            }
        }
        for k in want {
            let parent = if k.0 == SPEC_INPUT_LINK { self.io_header_input } else { self.syms.find(&SSym::Id(k.0)) };
            if parent == NIL || !self.is_id(parent) {
                continue;
            }
            let attr = self.syms.intern(&k.1);
            let val = match &k.2 {
                SSym::Id(m) => {
                    let s = self.syms.find(&SSym::Id(*m));
                    if s != NIL && self.is_id(s) {
                        s
                    } else {
                        self.forced_gnum = *m;
                        let s = self.make_id(b'I', TOP_GOAL_LEVEL);
                        self.forced_gnum = 0;
                        s
                    }
                }
                x => self.syms.intern(x),
            };
            let w = self.add_input_wme(parent, attr, val);
            keep.push((k, w));
        }
        self.input_have = keep;
    }

    /// `do_input_cycle`.
    pub fn do_input_cycle(&mut self) {
        if self.prev_top_state != NIL && self.top_state == NIL {
            self.io_header = NIL;
            self.io_header_input = NIL;
            self.io_header_output = NIL;
            self.input_have.clear();
        }
        if self.top_state != NIL {
            self.script_input();
        }
        self.do_buffered_wm_and_ownership_changes();
        self.prev_top_state = self.top_state;
        self.output_link_changed = false;
    }

    /// `do_output_cycle` (no output functions are registered here).
    pub fn do_output_cycle(&mut self) {}

    /// `do_one_top_level_phase`.
    pub fn do_one_top_level_phase(&mut self) {
        if self.dbg_msc_from > 0 && self.d_cycle_count >= self.dbg_msc_from {
            self.debug_msc = true;
        }
        if self.system_halted {
            self.events.push(crate::agent::Ev::Always("\nSystem halted.  Use (init-soar) before running Soar again.".into()));
            self.stop_soar = true;
            self.reason_for_stopping = "System halted.".into();
            return;
        }
        match self.current_phase {
            Phase::Input => {
                // (identifiers nothing refers to are freed between decisions; those the trace still
                // to be printed names stay)
                if !self.spec_compat && !self.idgc_off {
                    self.maybe_gc_ids();
                }
                #[cfg(feature = "chunking")]
                self.ebc_maybe_gc_identities();
                self.tr_phase("\n--- Input Phase --- \n", "input", false);
                self.e_cycles_this_d_cycle = 0;
                self.ebc.chunks_this_d_cycle = 0;
                self.ebc.justifications_this_d_cycle = 0;
                if self.input_cycle_flag {
                    if let Some(h) = self.pre_input.clone() {
                        h(self, false);
                    }
                    self.svs_input();
                    if let Some(h) = self.pre_input.clone() {
                        h(self, true);
                    }
                    self.do_input_cycle();
                    self.run_phase_count += 1;
                    self.run_elaboration_count += 1;
                    if self.input_period != 0 {
                        self.input_cycle_flag = false;
                    }
                }
                self.tr_phase("\n--- END Input Phase --- \n", "input", true);
                self.current_phase = Phase::Propose;
            }
            Phase::Propose => {
                if self.e_cycles_this_d_cycle < 1 {
                    self.tr_phase("\n--- Propose Phase ---\n", "propose", false);
                    self.initialize_consistency_calculations_for_new_decision();
                    self.firing_type = IE_PRODS;
                    self.apply_phase = false;
                    self.determine_highest_active_production_level_in_stack_propose();
                    if self.current_phase == Phase::Decide {
                        self.run_elaboration_count += 1;
                    }
                }
                while self.current_phase != Phase::Decide {
                    self.do_preference_phase();
                    self.do_working_memory_phase();
                    self.smem_go(true);
                    self.e_cycle_count += 1;
                    self.e_cycles_this_d_cycle += 1;
                    self.run_elaboration_count += 1;
                    self.determine_highest_active_production_level_in_stack_propose();
                    if self.system_halted || self.go_elaboration {
                        break;
                    }
                }
                if self.current_phase == Phase::Decide {
                    self.current_phase = Phase::Propose;
                    self.tr_phase("\n--- END Propose Phase ---\n", "propose", true);
                    self.current_phase = Phase::Decide;
                    self.run_phase_count += 1;
                }
            }
            Phase::Preference => {
                self.do_preference_phase();
                self.run_phase_count += 1;
                self.run_elaboration_count += 1;
                self.current_phase = Phase::Wm;
            }
            Phase::Wm => {
                self.do_working_memory_phase();
                self.run_phase_count += 1;
                self.run_elaboration_count += 1;
                self.current_phase = Phase::Output;
            }
            Phase::Apply => {
                if self.e_cycles_this_d_cycle < 1 {
                    self.tr_phase("\n--- Application Phase ---\n", "apply", false);
                    self.initialize_consistency_calculations_for_new_decision();
                    self.firing_type = PE_PRODS;
                    self.apply_phase = true;
                    self.determine_highest_active_production_level_in_stack_apply();
                    if self.current_phase == Phase::Output {
                        self.run_elaboration_count += 1;
                    }
                }
                while self.current_phase != Phase::Output {
                    self.do_preference_phase();
                    self.do_working_memory_phase();
                    self.smem_go(true);
                    self.e_cycle_count += 1;
                    self.e_cycles_this_d_cycle += 1;
                    self.run_elaboration_count += 1;
                    if self.firing_type == PE_PRODS {
                        self.pe_cycle_count += 1;
                        self.pe_cycles_this_d_cycle += 1;
                    }
                    self.determine_highest_active_production_level_in_stack_apply();
                    if self.system_halted || self.go_elaboration {
                        break;
                    }
                }
                if self.current_phase == Phase::Output {
                    self.current_phase = Phase::Apply;
                    self.tr_phase("\n--- END Application Phase ---\n", "apply", true);
                    self.current_phase = Phase::Output;
                    self.run_phase_count += 1;
                }
            }
            Phase::Output => {
                self.tr_phase("\n--- Output Phase ---\n", "output", false);
                self.svs_output();
                self.do_output_cycle();
                self.smem_go(false);
                if self.wma_on() {
                    self.wma_go_histories();
                }
                if self.ep_on() && self.ep.p.phase_output {
                    self.wma.d_cycle_count += 1;
                    self.ep_go();
                    self.wma.d_cycle_count -= 1;
                }
                if self.wma_on() {
                    self.wma_go_histories();
                    self.wma_go_forgetting();
                }
                self.run_last_output_count += 1;
                if self.output_link_changed || self.run_last_output_count >= self.max_nil_output_cycles {
                    self.run_last_output_count = 0;
                    self.run_generated_output_count += 1;
                }
                self.run_phase_count += 1;
                self.run_elaboration_count += 1;
                // (`xml_invoke_callback`: the XML trace goes out after the output phase, before
                // its closing line)
                self.events.push(crate::agent::Ev::XFlush);
                self.tr_phase("\n--- END Output Phase ---\n", "output", true);
                self.current_phase = Phase::Input;
                self.d_cycle_count += 1;
                self.wma.d_cycle_count += 1;
            }
            Phase::Decide => {
                self.tr_phase("\n--- Decision Phase ---\n", "decision", false);
                self.decision_phases_count += 1;
                if self.input_period == 0 || self.d_cycle_count % self.input_period == 0 {
                    self.input_cycle_flag = true;
                }
                self.do_decide_phase();
                self.run_phase_count += 1;
                self.run_elaboration_count += 1;
                self.tr_decision();
                self.e_cycles_this_d_cycle = 0;
                self.pe_cycles_this_d_cycle = 0;
                if self.ep_on() && !self.ep.p.phase_output {
                    self.ep_go();
                }
                self.tr_phase("\n--- END Decision Phase ---\n", "decision", true);
                self.apply_phase = true;
                self.firing_type = PE_PRODS;
                self.current_phase = Phase::Apply;
            }
        }
        if self.num_wmes_in_rete > self.max_wm_size {
            self.max_wm_size = self.num_wmes_in_rete;
        }
        self.cumulative_wm_size += self.num_wmes_in_rete as f64;
        self.num_wm_sizes_accumulated += 1;
        if self.system_halted {
            self.stop_soar = true;
            self.reason_for_stopping = "System halted.".into();
            // (to model an episodic task, a last update with next-state value 0)
            self.rl_halt_updates();
        }
        if self.stop_soar && !self.reason_for_stopping.is_empty() {
            let r = format!("\n{}\n", self.reason_for_stopping);
            self.events.push(crate::agent::Ev::Always(r));
        }
    }

    /// `run_for_n_decision_cycles`.
    pub fn run_for_n_decision_cycles(&mut self, n: u64) {
        self.stop_soar = false;
        self.reason_for_stopping.clear();
        let mut start = self.d_cycle_count;
        if start == 0 {
            start += 1;
        }
        while !self.stop_soar {
            if n == self.d_cycle_count - start {
                break;
            }
            self.do_one_top_level_phase();
            if self.sml_interrupt {
                self.sml_interrupt = false;
                break;
            }
        }
    }

    // ---- the specification's run outputs ----

    /// The working-memory lines of the specification's runs (`--wm-file`): the elements
    /// reachable from a state or from an identifier never linked, or all with `all`.
    pub fn spec_wm_lines(&self, all: bool) -> Vec<String> {
        let mut ws: Vec<u32> = vec![];
        for (i, w) in self.wmes.items.iter().enumerate() {
            if w.in_rete {
                ws.push(i as u32);
            }
        }
        let shown: std::collections::HashSet<Sym> = if all {
            ws.iter().map(|&w| self.wmes.get(w).id).collect()
        } else {
            let mut seen: std::collections::HashSet<Sym> = std::collections::HashSet::new();
            let mut stack: Vec<Sym> = vec![];
            let mut g = self.top_goal;
            while g != NIL {
                stack.push(g);
                g = self.idd(g).lower_goal;
            }
            for &w in &ws {
                let id = self.wmes.get(w).id;
                if !self.idd(id).ever_linked {
                    stack.push(id);
                }
            }
            let mut by_id: std::collections::HashMap<Sym, Vec<u32>> = std::collections::HashMap::new();
            for &w in &ws {
                by_id.entry(self.wmes.get(w).id).or_default().push(w);
            }
            while let Some(x) = stack.pop() {
                if !seen.insert(x) {
                    continue;
                }
                if let Some(l) = by_id.get(&x) {
                    for &w in l {
                        // (the specification's `reach` follows attribute identifiers too)
                        for v in [self.wmes.get(w).val, self.wmes.get(w).attr] {
                            if self.is_id(v) && !seen.contains(&v) {
                                stack.push(v);
                            }
                        }
                    }
                }
            }
            seen
        };
        ws.iter()
            .filter(|&&w| shown.contains(&self.wmes.get(w).id))
            .map(|&w| {
                let x = self.wmes.get(w);
                let id = match self.syms.sym(x.id) {
                    SSym::Id(n) => n.to_string(),
                    o => o.to_soar(),
                };
                format!("{} {} {}{}", id, self.syms.sym(x.attr).to_soar(), self.syms.sym(x.val).to_soar(), if x.acc { " +" } else { "" })
            })
            .collect()
    }

    /// The specification's name for an operator in the decision trace (`St.nameOf`).
    pub fn spec_name_of(&self, o: Sym) -> String {
        if !self.is_id(o) {
            return self.syms.sym(o).to_soar();
        }
        for w in self.id_wmes(o) {
            if self.wmes.get(w).attr == self.pre.name {
                return self.syms.sym(self.wmes.get(w).val).to_soar();
            }
        }
        format!("#{}", self.idd(o).gnum)
    }
}
