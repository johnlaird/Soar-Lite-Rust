//! What the command line, the embedding interface and the SML server ask of the kernel:
//! identifiers by name, working memory and the goal stack in the specification's value form
//! (`crate::sym::Wme`, identifiers by their kernel numbers), `init-soar`
//! (`reinitialize_soar` + `init_agent_memory`), and input from outside the agent.

use super::core::*;
use super::list::{self as dl, NIL};
use super::wm::WmeS;
use super::sym::Sym;
use crate::sym::{Sym as SSym, Wme as SWme};

impl Kernel {
    /// The semantic store (made empty on first use).
    pub fn smem(&self) -> &crate::smem::SMemDB {
        static EMPTY: std::sync::OnceLock<crate::smem::SMemDB> = std::sync::OnceLock::new();
        match &self.smem_db {
            Some(d) => d,
            None => EMPTY.get_or_init(Default::default),
        }
    }

    pub fn smem_mut(&mut self) -> &mut crate::smem::SMemDB {
        self.smem_db.get_or_insert_with(Default::default)
    }

    /// The kernel symbol of an identifier number (NIL if there is none).
    pub fn gsym(&self, g: u64) -> Sym {
        let s = self.syms.find(&SSym::Id(g));
        if s != NIL && self.is_id(s) {
            s
        } else {
            NIL
        }
    }

    /// An identifier's name as Soar prints it (`S1`).
    pub fn gname(&self, g: u64) -> String {
        let s = self.gsym(g);
        if s == NIL {
            return format!("#ID{}", g);
        }
        let d = self.idd(s);
        format!("{}{}", d.letter as char, d.num)
    }

    /// A value as Soar prints it.
    pub fn sname(&self, y: &SSym) -> String {
        match y {
            SSym::Id(g) => self.gname(*g),
            _ => y.to_soar(),
        }
    }

    /// The number of the identifier a name stands for (`find_identifier`, case-insensitive),
    /// if it is still in use.
    pub fn find_id_name(&self, t: &str) -> Option<u64> {
        let mut cs = t.chars();
        let c = cs.next()?.to_ascii_uppercase();
        if !c.is_ascii_uppercase() {
            return None;
        }
        let num: u64 = cs.as_str().parse().ok()?;
        let s = *self.name_ix.get(&(c as u8, num))?;
        if self.id_in_use(s) {
            Some(self.idd(s).gnum)
        } else {
            None
        }
    }

    /// Whether an identifier is still part of the agent: a state, or in an element in memory.
    pub fn id_in_use(&self, s: Sym) -> bool {
        if self.isa_goal(s) && self.idd(s).level > 0 && (s == self.top_goal || self.idd(s).higher_goal != NIL) {
            return true;
        }
        let mut w = self.all_wmes.first;
        while w != NIL {
            let x = self.wmes.get(w);
            if x.id == s || x.attr == s || x.val == s {
                return true;
            }
            w = x.rete.next;
        }
        false
    }

    /// A kernel element in value form.
    pub fn view_wme(&self, w: u32) -> SWme {
        let x = self.wmes.get(w);
        SWme { id: self.idd(x.id).gnum, attr: self.syms.sym(x.attr).clone(), val: self.syms.sym(x.val).clone(), acc: x.acc, dup: 0 }
    }

    /// Working memory (the elements in the Rete), newest first, with timetags.
    pub fn wm_view(&self) -> Vec<(SWme, u64, u32)> {
        let mut out = vec![];
        let mut w = self.all_wmes.first;
        while w != NIL {
            let x = self.wmes.get(w);
            out.push((self.view_wme(w), x.tt, w));
            w = x.rete.next;
        }
        out
    }

    /// The elements on the output link (in the Rete, from the output link's identifier and
    /// those reachable from it), newest first.
    pub fn output_link_wmes(&self) -> Vec<u32> {
        let ol = self.io_header_output;
        if ol == NIL {
            return vec![];
        }
        let mut seen = super::fx::FxSet::default();
        let mut stack = vec![ol];
        let mut out = vec![];
        while let Some(id) = stack.pop() {
            if !seen.insert(id) {
                continue;
            }
            let d = self.idd(id);
            let mut ws = self.wl_vec(&d.impasse_wmes);
            ws.extend(self.wl_vec(&d.input_wmes));
            for sl in self.id_slots(id) {
                ws.extend(self.wl_vec(&self.slots.get(sl).wmes));
                ws.extend(self.wl_vec(&self.slots.get(sl).acc_wmes));
            }
            for w in ws {
                let x = self.wmes.get(w);
                if !x.in_rete {
                    continue;
                }
                out.push(w);
                if self.is_id(x.val) {
                    stack.push(x.val);
                }
            }
        }
        out.sort_by(|a, b| self.wmes.get(*b).tt.cmp(&self.wmes.get(*a).tt));
        out
    }

    /// The goal stack, top first.
    pub fn goal_stack(&self) -> Vec<Sym> {
        let mut v = vec![];
        let mut g = self.top_goal;
        while g != NIL {
            v.push(g);
            g = self.idd(g).lower_goal;
        }
        v
    }

    /// The operator selected for a goal.
    pub fn selected_op(&self, g: Sym) -> Sym {
        let s = self.idd(g).operator_slot;
        if s == NIL {
            return NIL;
        }
        let w = self.slots.get(s).wmes.first;
        if w == NIL {
            NIL
        } else {
            self.wmes.get(w).val
        }
    }

    /// `%v[attr]`: the values of an identifier's attribute, space separated.
    pub fn values_of(&self, id: Sym, attr: Sym) -> Option<String> {
        let vs: Vec<String> = self
            .id_wmes(id)
            .into_iter()
            .filter(|&w| self.wmes.get(w).attr == attr)
            .map(|w| self.sname(self.syms.sym(self.wmes.get(w).val)))
            .collect();
        if vs.is_empty() {
            None
        } else {
            Some(vs.join(" "))
        }
    }

    /// A kernel symbol for a value (identifiers must exist).
    pub fn ksym(&mut self, y: &SSym) -> Sym {
        match y {
            SSym::Id(g) => self.gsym(*g),
            _ => self.syms.intern(y),
        }
    }

    /// `reset_statistics`.
    pub fn reset_statistics(&mut self) {
        self.d_cycle_count = 0;
        self.wma.d_cycle_count = 0;
        self.decision_phases_count = 0;
        self.e_cycle_count = 0;
        self.e_cycles_this_d_cycle = 0;
        self.ebc.chunks_this_d_cycle = 0;
        self.ebc.justifications_this_d_cycle = 0;
        self.production_firing_count = 0;
        self.wme_addition_count = 0;
        self.wme_removal_count = 0;
        self.max_wm_size = 0;
        self.cumulative_wm_size = 0.0;
        self.num_wm_sizes_accumulated = 0;
        self.pe_cycle_count = 0;
        self.pe_cycles_this_d_cycle = 0;
        self.run_phase_count = 0;
        self.run_elaboration_count = 0;
        self.run_last_output_count = 0;
        self.run_generated_output_count = 0;
        self.inner_e_cycle_count = 0;
        for p in self.prods.iter_mut() {
            p.firing_count = 0;
        }
    }

    /// `reinitialize_soar` (run_soar.cpp) with `reinitialize_agent` (agent.cpp): every state
    /// removed and every instantiation retracted with tracing off, identifiers, timetags and
    /// counters reset. The productions stay in the Rete.
    pub fn reinitialize_soar(&mut self) {
        if cfg!(feature = "epmem") {
            self.ep_reinit();
        }
        // (`reinitialize_agent`: the explainer's `re_init` clears its counters)
        self.stat_chunks_attempted = 0;
        self.stat_justifications = 0;
        // (`Explanation_Based_Chunker::reinit`)
        self.justification_counter = 0;
        self.ebc_backtrace_number = 0;
        self.init_count += 1;
        self.rl.init_count += 1;
        let saved = (self.tflags, self.twme);
        self.tflags = 0;
        self.twme = 0;
        // (`SMem->reinit`: nothing for a store kept in memory; the per-command maps go)
        self.lti_to_sti.clear();
        self.sti_to_lti.clear();
        // (activation is off while the goal stack is cleared)
        let wma_was_on = self.wma_on();
        if wma_was_on {
            self.wma_set_activation(false);
        }
        // `clear_goal_stack`
        if self.top_goal != NIL {
            let tg = self.top_goal;
            self.remove_existing_context_and_descendents(tg);
            self.highest_goal_whose_context_changed = NIL;
            self.do_buffered_wm_and_ownership_changes();
            self.top_state = NIL;
            self.active_goal = NIL;
            self.do_input_cycle();
            self.do_output_cycle();
        }
        if wma_was_on {
            self.wma_set_activation(true);
        }
        self.rl.stats = Default::default();
        self.wma.forgotten_wmes = 0;
        self.active_level = 0;
        self.firing_type = IE_PRODS;
        self.do_preference_phase();
        // `reset_wme_timetags`, the identifier table and counters
        self.current_timetag = 1;
        self.syms.forget_ids();
        self.name_ix.clear();
        self.letter_counts = [1; 26];
        self.next_gnum = 1;
        self.top_goal = NIL;
        self.bottom_goal = NIL;
        self.prev_top_state = NIL;
        self.io_header = NIL;
        self.io_header_input = NIL;
        self.io_header_output = NIL;
        self.reset_statistics();
        self.system_halted = false;
        self.stop_soar = false;
        self.reason_for_stopping.clear();
        self.substate_break_level = 0;
        self.goal_stack_depth_exceeded = false;
        self.tflags = saved.0;
        self.twme = saved.1;
        self.input_cycle_flag = true;
        self.current_phase = Phase::Input;
        self.firing_type = IE_PRODS;
    }

    /// `wm add` (`DoAddWME`): an input element on the identifier, added at once. Returns
    /// its timetag.
    pub fn cli_add_wme(&mut self, id: Sym, attr: Sym, val: Sym, acc: bool) -> u64 {
        let w = self.make_wme(id, attr, val, acc);
        let mut h = self.idd(id).input_wmes;
        dl::push_front::<super::wmem::Wme, WmeS>(&mut self.wmes.items, &mut h, w);
        self.idm(id).input_wmes = h;
        if self.wma_on() {
            self.wma_activate_wme(w, 1, None, false);
        }
        self.add_wme_to_wm(w);
        let tt = self.wmes.get(w).tt;
        self.do_buffered_wm_and_ownership_changes();
        tt
    }

    /// Whether Soar would still find a string constant (`find_str_constant`): Soar frees a
    /// symbol when nothing refers to it; here a name is held by a rule of that name or an
    /// element or preference using it.
    pub fn str_constant_in_use(&self, n: &str) -> bool {
        // (justification names are not interned: a rule's name is found through the Rete)
        if let Some(&pi) = self.prod_ix.get(n) {
            let p = self.pinfo[pi as usize].prod;
            if p != NIL && !self.prods[p as usize].excised {
                return true;
            }
        }
        let s = self.syms.find(&SSym::Str(crate::sym::IStr::from(n.to_string())));
        if s == NIL {
            return false;
        }
        if self.prods.iter().any(|p| !p.excised && p.name == n) {
            return true;
        }
        let mut w = self.all_wmes.first;
        while w != NIL {
            let x = self.wmes.get(w);
            if x.attr == s || x.val == s {
                return true;
            }
            w = x.rete.next;
        }
        false
    }

    /// The element in the Rete with this timetag.
    pub fn wme_by_tt(&self, tt: u64) -> Option<u32> {
        let mut w = self.all_wmes.first;
        while w != NIL {
            if self.wmes.get(w).tt == tt {
                return Some(w);
            }
            w = self.wmes.get(w).rete.next;
        }
        None
    }

    /// `wm remove` (`DoRemoveWME`): the element with this timetag, from whatever list holds it.
    pub fn cli_remove_wme(&mut self, tt: u64) -> bool {
        let mut w = self.all_wmes.first;
        while w != NIL && self.wmes.get(w).tt != tt {
            w = self.wmes.get(w).rete.next;
        }
        if w == NIL {
            return false;
        }
        let id = self.wmes.get(w).id;
        let on = |k: &Kernel, h: &super::list::Head| k.wl_vec(h).contains(&w);
        let h = self.idd(id).input_wmes;
        if on(self, &h) {
            let mut h = h;
            dl::remove::<super::wmem::Wme, WmeS>(&mut self.wmes.items, &mut h, w);
            self.idm(id).input_wmes = h;
        }
        let h = self.idd(id).impasse_wmes;
        if on(self, &h) {
            let mut h = h;
            dl::remove::<super::wmem::Wme, WmeS>(&mut self.wmes.items, &mut h, w);
            self.idm(id).impasse_wmes = h;
        }
        for s in self.id_slots(id) {
            if self.wl_vec(&self.slots.get(s).wmes).contains(&w) {
                self.slot_wme_remove(s, w);
            }
            if self.wl_vec(&self.slots.get(s).acc_wmes).contains(&w) {
                self.slot_acc_remove(s, w);
            }
        }
        let g = self.wmes.get(w).gds;
        if g != NIL && self.gdss.get(g).goal != NIL {
            self.gds_invalid_so_remove_goal(w);
        }
        self.remove_wme_from_wm(w);
        self.do_buffered_wm_and_ownership_changes();
        true
    }
}

impl Kernel {
    /// Sizes of the kernel's tables (for memory diagnosis: `KMEM=1`).
    pub fn mem_report(&self) -> String {
        macro_rules! a {
            ($($n:ident),*) => {{
                let mut s = String::new();
                $( s += &format!("{} {}/{} ({}B each)\n", stringify!($n), self.$n.items.len(), self.$n.free_len(), std::mem::size_of_val(&self.$n.items[..]) / self.$n.items.len().max(1)); )*
                s
            }};
        }
        let mut s = a!(ids, wmes, rms, toks, slots, prefs, insts, mscs, gdss);
        s += &format!(
            "syms {} nodes {}/{} ams {} prods {} log {} out {} events {} cmd_snaps {} dc_wmes {} messages {} hints {}\n",
            self.syms.syms.len(),
            self.nodes.len(),
            self.free_nodes.len(),
            self.ams.len(),
            self.prods.len(),
            self.log.len(),
            self.out.len(),
            self.events.len(),
            self.cmd_snaps.len(),
            self.dc_wmes.len(),
            self.messages.len(),
            self.hints.len()
        );
        {
            let n = self.syms.syms.len();
            let (mut ids, mut strs, mut ints, mut fl) = (0, 0, 0, 0);
            for d in &self.syms.syms {
                match &d.s {
                    SSym::Id(_) => ids += 1,
                    SSym::Str(_) => strs += 1,
                    SSym::Int(_) => ints += 1,
                    _ => fl += 1,
                }
            }
            s += &format!("sym kinds: ids {} strs {} ints {} floats {}; last: {:?}\n", ids, strs, ints, fl, self.syms.syms[n.saturating_sub(8)..].iter().map(|d| d.s.to_soar()).collect::<Vec<_>>());
        }
        let mut kinds: std::collections::BTreeMap<String, usize> = Default::default();
        for n in &self.nodes {
            *kinds.entry(format!("{:?}", n.kind)).or_default() += 1;
        }
        s += &format!("{:?}\n", kinds);
        let leaves = self.nodes.iter().filter(|n| !matches!(n.kind, super::rete::Kind::Dead | super::rete::Kind::P | super::rete::Kind::Cnp | super::rete::Kind::Dummy) && n.children.is_empty()).count();
        s += &format!("childless non-P nodes {}\n", leaves);
        s
    }
}
