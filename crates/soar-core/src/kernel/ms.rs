//! The match set (rete.cpp, "P node routines" and the assertion/retraction lists):
//! `p_node_left_addition`, `p_node_left_removal`, `postpone_assertion`,
//! `get_next_retraction` and their lists per goal.

use super::core::*;
use super::list::{self as dl, Head, NIL};
use super::rete::Kind;
use super::sym::Sym;
use crate::links;

links!(MsAll, MsChange, link);
links!(MsNode, MsChange, nlink);
links!(MsLevel, MsChange, llink);

links!(InstP, Inst, plink);

/// Which assertion list of a goal (`ms_o_assertions`, `ms_i_assertions`, `ms_retractions`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum GList {
    O,
    I,
    R,
}

impl Kernel {
    // ---- list helpers ----

    pub(crate) fn ms_push_all(&mut self, which: GList, m: u32) {
        let mut h = match which {
            GList::O => self.ms_o_assertions,
            GList::I => self.ms_i_assertions,
            GList::R => self.ms_retractions,
        };
        dl::push_front::<MsChange, MsAll>(&mut self.mscs.items, &mut h, m);
        match which {
            GList::O => self.ms_o_assertions = h,
            GList::I => self.ms_i_assertions = h,
            GList::R => self.ms_retractions = h,
        }
    }
    pub(crate) fn ms_remove_all(&mut self, which: GList, m: u32) {
        let mut h = match which {
            GList::O => self.ms_o_assertions,
            GList::I => self.ms_i_assertions,
            GList::R => self.ms_retractions,
        };
        dl::remove::<MsChange, MsAll>(&mut self.mscs.items, &mut h, m);
        match which {
            GList::O => self.ms_o_assertions = h,
            GList::I => self.ms_i_assertions = h,
            GList::R => self.ms_retractions = h,
        }
    }
    pub(crate) fn goal_list(&self, g: Sym, which: GList) -> Head {
        let d = self.idd(g);
        match which {
            GList::O => d.ms_o,
            GList::I => d.ms_i,
            GList::R => d.ms_r,
        }
    }
    pub(crate) fn set_goal_list(&mut self, g: Sym, which: GList, h: Head) {
        let d = self.idm(g);
        match which {
            GList::O => d.ms_o = h,
            GList::I => d.ms_i = h,
            GList::R => d.ms_r = h,
        }
    }
    pub(crate) fn ms_push_goal(&mut self, g: Sym, which: GList, m: u32) {
        let mut h = self.goal_list(g, which);
        dl::push_front::<MsChange, MsLevel>(&mut self.mscs.items, &mut h, m);
        self.set_goal_list(g, which, h);
    }
    pub(crate) fn ms_remove_goal(&mut self, g: Sym, which: GList, m: u32) {
        let mut h = self.goal_list(g, which);
        dl::remove::<MsChange, MsLevel>(&mut self.mscs.items, &mut h, m);
        self.set_goal_list(g, which, h);
    }
    pub(crate) fn ms_push_node(&mut self, prod: u32, retr: bool, m: u32) {
        let p = &mut self.prods[prod as usize];
        let mut h = if retr { p.tentative_retractions } else { p.tentative_assertions };
        dl::push_front::<MsChange, MsNode>(&mut self.mscs.items, &mut h, m);
        let p = &mut self.prods[prod as usize];
        if retr {
            p.tentative_retractions = h;
        } else {
            p.tentative_assertions = h;
        }
    }
    pub(crate) fn ms_remove_node(&mut self, prod: u32, retr: bool, m: u32) {
        let p = &self.prods[prod as usize];
        let mut h = if retr { p.tentative_retractions } else { p.tentative_assertions };
        dl::remove::<MsChange, MsNode>(&mut self.mscs.items, &mut h, m);
        let p = &mut self.prods[prod as usize];
        if retr {
            p.tentative_retractions = h;
        } else {
            p.tentative_assertions = h;
        }
    }
    pub fn prod_insts_push(&mut self, prod: u32, i: u32) {
        let mut h = self.prods[prod as usize].insts;
        dl::push_front::<Inst, InstP>(&mut self.insts.items, &mut h, i);
        self.prods[prod as usize].insts = h;
    }
    pub fn prod_insts_remove(&mut self, prod: u32, i: u32) {
        let mut h = self.prods[prod as usize].insts;
        dl::remove::<Inst, InstP>(&mut self.insts.items, &mut h, i);
        self.prods[prod as usize].insts = h;
    }

    /// `get_symbol_from_rete_loc`.
    #[inline]
    pub fn sym_from_rete_loc(&self, levels_up: u32, field: u8, tok: u32, w: u32) -> Sym {
        let mut tok = tok;
        let mut w = w;
        let mut up = levels_up;
        while up > 0 {
            if tok == NIL {
                return NIL;
            }
            let t = self.toks.get(tok);
            w = t.w;
            tok = t.parent;
            up -= 1;
        }
        if w == NIL {
            NIL
        } else {
            self.wmes.get(w).field(field)
        }
    }

    /// `find_goal_for_match_set_change_assertion`.
    fn goal_for_assertion(&self, tok: u32, w: u32) -> Sym {
        let mut lowest = NIL;
        if w != NIL {
            let id = self.wmes.get(w).id;
            if self.isa_goal(id) {
                lowest = w;
            }
        }
        let mut t = tok;
        while t != NIL && t != 0 {
            let x = self.toks.get(t);
            if x.w != NIL {
                let id = self.wmes.get(x.w).id;
                if self.isa_goal(id) && (lowest == NIL || self.level(id) > self.level(self.wmes.get(lowest).id)) {
                    lowest = x.w;
                }
            }
            t = x.parent;
        }
        if lowest == NIL {
            NIL
        } else {
            self.wmes.get(lowest).id
        }
    }

    /// `p_node_left_addition` (the token is already made).
    pub fn p_node_left_addition(&mut self, node: u32, tok: u32, w: u32, new_tok: u32) {
        let pi = self.nodes[node as usize].prod;
        let prod = self.pinfo[pi as usize].prod;
        if prod == NIL {
            return;
        }
        // a retraction waiting for this same match: cancel it
        let mut found = NIL;
        let mut m = self.prods[prod as usize].tentative_retractions.first;
        while m != NIL {
            let inst = self.mscs.get(m).inst;
            let conds = &self.insts.get(inst).conds;
            let mut ok = true;
            let mut ci = conds.len();
            let mut ct = tok;
            let mut cw = w;
            let mut cn = self.nodes[node as usize].parent;
            while self.nodes[cn as usize].kind != Kind::Dummy {
                ci = ci.wrapping_sub(1);
                if matches!(self.nodes[cn as usize].kind, Kind::Pos | Kind::Mp) && conds.get(ci).map(|c| c.w) != Some(cw) {
                    if self.dbg_ebc {
                        eprintln!("REFRACT-MISMATCH ci={} kind={:?} cond_w={:?} tok_w={}", ci, self.nodes[cn as usize].kind, conds.get(ci).map(|c| (c.kind, c.w)), cw);
                    }
                    ok = false;
                    break;
                }
                cn = self.real_parent(cn);
                let t = self.toks.get(ct);
                cw = t.w;
                ct = t.parent;
            }
            if ok {
                found = m;
                break;
            }
            m = self.mscs.get(m).nlink.next;
        }
        if found != NIL && self.prods[prod as usize].ty == ProdType::Justification {
            if self.prods[prod as usize].already_fired {
                return;
            }
            self.prods[prod as usize].already_fired = true;
        }
        if found != NIL {
            let inst = self.mscs.get(found).inst;
            {
                let i = self.insts.get_mut(inst);
                i.rete_tok = tok;
                i.rete_wme = w;
            }
            self.ms_remove_node(prod, true, found);
            self.ms_remove_all(GList::R, found);
            let g = self.mscs.get(found).goal;
            if g != NIL {
                self.ms_remove_goal(g, GList::R, found);
            } else {
                let mut h = self.nil_goal_retractions;
                dl::remove::<MsChange, MsLevel>(&mut self.mscs.items, &mut h, found);
                self.nil_goal_retractions = h;
            }
            self.mscs.free(found);
            return;
        }
        let goal = self.goal_for_assertion(tok, w);
        let level = if goal != NIL { self.level(goal) } else { 0 };
        let m = self.mscs.alloc(MsChange { p_node: node, prod, tok, w, inst: NIL, goal, level, ..Default::default() });
        let pe = self.classify_assertion(prod, tok, w, new_tok);
        if pe {
            self.ms_push_all(GList::O, m);
            if goal != NIL {
                self.ms_push_goal(goal, GList::O, m);
            }
            self.prods[prod as usize].which_list = 1;
        } else {
            self.ms_push_all(GList::I, m);
            if goal != NIL {
                self.ms_push_goal(goal, GList::I, m);
            }
            self.prods[prod as usize].which_list = 2;
        }
        if self.prods[prod as usize].interrupt > 0 {
            self.prods[prod as usize].interrupt += 1;
            self.stop_soar = true;
            self.reason_for_stopping = ":interrupt".into();
            self.on_interrupt(prod);
        }
        self.ms_push_node(prod, false, m);
    }

    /// The support type of a new match (the middle of `p_node_left_addition`): true for
    /// `PE_PRODS`.
    fn classify_assertion(&mut self, prod: u32, tok: u32, w: u32, new_tok: u32) -> bool {
        let ds = self.prods[prod as usize].declared_support;
        if ds == 1 {
            return true;
        }
        if ds == 2 {
            return false;
        }
        let mut pe = false;
        let op = self.pre.operator;
        // operator proposals
        for a in self.prods[prod as usize].actions.iter() {
            if let RAction::Make { id, attr: RhsV::Sym(at), ty, .. } = a {
                if *at == op && *ty == ACCEPTABLE {
                    let l = if tok != NIL && w != NIL {
                        match id {
                            RhsV::Loc(up, f) => self.sym_from_rete_loc(*up, *f, tok, w),
                            _ => NIL,
                        }
                    } else {
                        NIL
                    };
                    if l != NIL && self.isa_goal(l) {
                        return false;
                    }
                }
            }
        }
        let mut op_elab = false;
        let mut lowest_goal_wme = NIL;
        for pass in 0..2 {
            let mut t = new_tok;
            loop {
                while t != NIL && self.toks.get(t).w == NIL {
                    t = self.toks.get(t).parent;
                }
                if t == NIL {
                    break;
                }
                let tw = self.toks.get(t).w;
                let (wid, wattr, wacc, wval) = {
                    let x = self.wmes.get(tw);
                    (x.id, x.attr, x.acc, x.val)
                };
                if pass == 0 {
                    if self.isa_goal(wid) && (lowest_goal_wme == NIL || self.level(wid) > self.level(self.wmes.get(lowest_goal_wme).id)) {
                        lowest_goal_wme = tw;
                    }
                } else if wattr == op && !wacc && lowest_goal_wme != NIL && wid == self.wmes.get(lowest_goal_wme).id {
                    for a in self.prods[prod as usize].actions.iter() {
                        if let RAction::Make { id, .. } = a {
                            match id {
                                RhsV::Sym(s) if *s == wval => op_elab = true,
                                RhsV::Loc(up, f) if wval == self.sym_from_rete_loc(*up, *f, tok, w) => op_elab = true,
                                _ => pe = true,
                            }
                        }
                    }
                }
                t = self.toks.get(t).parent;
            }
            if pe && op_elab {
                // (the warning, unless `output warnings off`)
                let nm = self.sym_str(self.prods[prod as usize].sname);
                let m = format!("WARNING:  Operator elaborations mixed with operator applications\nAssigning i_support to prod {}", nm);
                self.events.push(crate::agent::Ev::Text(m.clone()));
                self.events.push(crate::agent::Ev::Tr(crate::agent::trace::xml_string("warning", &m)));
                pe = false;
                break;
            }
        }
        pe
    }

    /// `p_node_left_removal`.
    pub fn p_node_left_removal(&mut self, node: u32, tok: u32, w: u32) {
        let pi = self.nodes[node as usize].prod;
        let prod = self.pinfo[pi as usize].prod;
        if prod == NIL {
            return;
        }
        let mut m = self.prods[prod as usize].tentative_assertions.first;
        while m != NIL {
            let x = self.mscs.get(m);
            if x.tok == tok && x.w == w {
                self.ms_remove_node(prod, false, m);
                if self.prods[prod as usize].interrupt > 1 {
                    self.prods[prod as usize].interrupt -= 1;
                    self.stop_soar = false;
                }
                let g = self.mscs.get(m).goal;
                match self.prods[prod as usize].which_list {
                    1 => {
                        self.ms_remove_all(GList::O, m);
                        if g != NIL {
                            self.ms_remove_goal(g, GList::O, m);
                        }
                    }
                    2 => {
                        self.ms_remove_all(GList::I, m);
                        if g != NIL {
                            self.ms_remove_goal(g, GList::I, m);
                        }
                    }
                    _ => {}
                }
                self.mscs.free(m);
                return;
            }
            m = x.nlink.next;
        }
        let mut i = self.prods[prod as usize].insts.first;
        while i != NIL {
            let x = self.insts.get(i);
            if x.rete_tok == tok && x.rete_wme == w {
                break;
            }
            i = x.plink.next;
        }
        if i != NIL {
            {
                let x = self.insts.get_mut(i);
                x.rete_tok = NIL;
                x.rete_wme = NIL;
            }
            let mg = self.insts.get(i).match_goal;
            let m = self.mscs.alloc(MsChange { p_node: node, prod, tok: NIL, w: NIL, inst: i, goal: NIL, level: 0, ..Default::default() });
            self.ms_push_node(prod, true, m);
            let mut goal = mg;
            let level = if mg != NIL { self.level(mg) } else { 0 };
            if goal != NIL && self.idd(goal).link_count == 0 {
                goal = NIL;
            }
            {
                let x = self.mscs.get_mut(m);
                x.goal = goal;
                x.level = level;
            }
            self.ms_push_all(GList::R, m);
            if self.debug_msc {
                eprintln!("MSC-R {} (tt {})", self.prods[prod as usize].name, self.dbg_wme_tt);
            }
            if goal != NIL {
                self.ms_push_goal(goal, GList::R, m);
            } else {
                let mut h = self.nil_goal_retractions;
                dl::push_front::<MsChange, MsLevel>(&mut self.mscs.items, &mut h, m);
                self.nil_goal_retractions = h;
            }
        }
    }

    /// `any_assertions_or_retractions_ready`.
    pub fn any_assertions_or_retractions_ready(&self) -> bool {
        if !self.nil_goal_retractions.is_empty() {
            return true;
        }
        let mut g = self.bottom_goal;
        while g != NIL {
            let d = self.idd(g);
            if !d.ms_o.is_empty() || !d.ms_i.is_empty() || !d.ms_r.is_empty() {
                return true;
            }
            g = d.higher_goal;
        }
        false
    }

    /// `postpone_assertion`: the next assertion of the active goal for the firing type,
    /// moved to the postponed list.
    pub fn postpone_assertion(&mut self) -> Option<(u32, u32, u32)> {
        if self.active_goal == NIL {
            return None;
        }
        let g = self.active_goal;
        let which = if self.firing_type == PE_PRODS { GList::O } else { GList::I };
        let m = self.goal_list(g, which).first;
        if m == NIL {
            return None;
        }
        self.ms_remove_all(which, m);
        self.ms_remove_goal(g, which, m);
        let prod = self.mscs.get(m).prod;
        self.ms_remove_node(prod, false, m);
        let mut h = self.postponed_assertions;
        dl::push_front::<MsChange, MsAll>(&mut self.mscs.items, &mut h, m);
        self.postponed_assertions = h;
        let x = self.mscs.get(m);
        Some((prod, x.tok, x.w))
    }

    /// `consume_last_postponed_assertion`.
    pub fn consume_last_postponed_assertion(&mut self) {
        let m = self.postponed_assertions.first;
        let mut h = self.postponed_assertions;
        dl::remove::<MsChange, MsAll>(&mut self.mscs.items, &mut h, m);
        self.postponed_assertions = h;
        self.mscs.free(m);
    }

    /// `restore_postponed_assertions`.
    pub fn restore_postponed_assertions(&mut self) {
        while self.postponed_assertions.first != NIL {
            let m = self.postponed_assertions.first;
            let mut h = self.postponed_assertions;
            dl::remove::<MsChange, MsAll>(&mut self.mscs.items, &mut h, m);
            self.postponed_assertions = h;
            let prod = self.mscs.get(m).prod;
            self.ms_push_node(prod, false, m);
            let g = self.active_goal;
            let which = if self.firing_type == PE_PRODS { GList::O } else { GList::I };
            self.ms_push_goal(g, which, m);
            self.ms_push_all(which, m);
        }
    }

    /// `get_next_retraction`.
    pub fn get_next_retraction(&mut self) -> Option<u32> {
        if self.active_level == 0 || self.active_goal == NIL {
            return None;
        }
        let g = self.active_goal;
        let m = self.idd(g).ms_r.first;
        if m == NIL {
            return None;
        }
        self.ms_remove_all(GList::R, m);
        self.ms_remove_goal(g, GList::R, m);
        let x = self.mscs.get(m);
        let (prod, inst) = (x.prod, x.inst);
        if prod != NIL {
            self.ms_remove_node(prod, true, m);
        }
        self.mscs.free(m);
        Some(inst)
    }

    /// `get_next_nil_goal_retraction`.
    pub fn get_next_nil_goal_retraction(&mut self) -> Option<u32> {
        let m = self.nil_goal_retractions.first;
        if m == NIL {
            return None;
        }
        let mut h = self.nil_goal_retractions;
        dl::remove::<MsChange, MsLevel>(&mut self.mscs.items, &mut h, m);
        self.nil_goal_retractions = h;
        self.ms_remove_all(GList::R, m);
        let x = self.mscs.get(m);
        let (prod, inst) = (x.prod, x.inst);
        if prod != NIL {
            self.ms_remove_node(prod, true, m);
        }
        self.mscs.free(m);
        Some(inst)
    }

    /// `remove_existing_context_and_descendents`' move of a goal's retractions onto the
    /// NIL-goal list (head of the goal's list first, before the existing NIL-goal list).
    pub fn move_goal_retractions_to_nil(&mut self, g: Sym) {
        let head = self.idd(g).ms_r;
        if head.is_empty() {
            return;
        }
        let mut m = head.first;
        while m != NIL {
            self.mscs.get_mut(m).goal = NIL;
            m = self.mscs.get(m).llink.next;
        }
        let nil = self.nil_goal_retractions;
        if !nil.is_empty() {
            self.mscs.get_mut(nil.first).llink.prev = head.last;
            self.mscs.get_mut(head.last).llink.next = nil.first;
            self.nil_goal_retractions = Head { first: head.first, last: nil.last };
        } else {
            self.nil_goal_retractions = head;
        }
        self.idm(g).ms_r = Head::default();
    }
}
