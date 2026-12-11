//! Working memory (working_memory.cpp), slots (slot.cpp), preference memory (preference.cpp)
//! and the link counts with promotion, demotion and garbage collection of identifiers
//! (decide.cpp, "Link Addition and Removal").

use super::core::*;
use super::list::{self as dl, Head, NIL};
use super::sym::Sym;
use super::wmem::Wme;
use crate::links;

links!(WmeS, Wme, slink);
links!(WmeG, Wme, glink);
links!(SlotL, Slot, link);
links!(SlotC, Slot, clink);
links!(PrefT, Pref, tlink);
links!(PrefAS, Pref, aslink);
links!(PrefAG, Pref, aglink);
links!(PrefI, Pref, ilink);
links!(IdUL, IdData, ul_link);

impl Kernel {
    // ---- list helpers over heads stored in other records ----

    pub fn wl_push(&mut self, h: &mut Head, w: u32) {
        dl::push_front::<Wme, WmeS>(&mut self.wmes.items, h, w);
    }
    pub fn wl_remove(&mut self, h: &mut Head, w: u32) {
        dl::remove::<Wme, WmeS>(&mut self.wmes.items, h, w);
    }
    pub fn wl_vec(&self, h: &Head) -> Vec<u32> {
        dl::to_vec::<Wme, WmeS>(&self.wmes.items, h)
    }
    /// Push onto a slot's wme list.
    pub fn slot_wme_push(&mut self, s: u32, w: u32) {
        let mut h = self.slots.get(s).wmes;
        self.wl_push(&mut h, w);
        self.slots.get_mut(s).wmes = h;
    }
    pub fn slot_wme_remove(&mut self, s: u32, w: u32) {
        let mut h = self.slots.get(s).wmes;
        self.wl_remove(&mut h, w);
        self.slots.get_mut(s).wmes = h;
    }
    pub fn slot_acc_push(&mut self, s: u32, w: u32) {
        let mut h = self.slots.get(s).acc_wmes;
        self.wl_push(&mut h, w);
        self.slots.get_mut(s).acc_wmes = h;
    }
    pub fn slot_acc_remove(&mut self, s: u32, w: u32) {
        let mut h = self.slots.get(s).acc_wmes;
        self.wl_remove(&mut h, w);
        self.slots.get_mut(s).acc_wmes = h;
    }
    pub fn pref_vec(&self, h: &Head) -> Vec<u32> {
        dl::to_vec::<Pref, PrefT>(&self.prefs.items, h)
    }
    pub fn slot_prefs(&self, s: u32, ty: u8) -> Vec<u32> {
        self.pref_vec(&self.slots.get(s).prefs[ty as usize])
    }
    pub fn slot_all_prefs(&self, s: u32) -> Vec<u32> {
        dl::to_vec::<Pref, PrefAS>(&self.prefs.items, &self.slots.get(s).all_prefs)
    }
    pub fn id_slots(&self, id: Sym) -> Vec<u32> {
        dl::to_vec::<Slot, SlotL>(&self.slots.items, &self.idd(id).slots)
    }
    pub fn inst_prefs(&self, i: u32) -> Vec<u32> {
        dl::to_vec::<Pref, PrefI>(&self.prefs.items, &self.insts.get(i).prefs)
    }
    pub fn goal_prefs(&self, g: Sym) -> Vec<u32> {
        dl::to_vec::<Pref, PrefAG>(&self.prefs.items, &self.idd(g).prefs_from_goal)
    }

    // ---- working memory ----

    /// `make_wme`.
    pub fn make_wme(&mut self, id: Sym, attr: Sym, val: Sym, acc: bool) -> u32 {
        let tt = self.current_timetag;
        self.current_timetag += 1;
        self.wmes.alloc(Wme::new(id, attr, val, acc, tt))
    }

    /// `add_wme_to_wm`.
    pub fn add_wme_to_wm(&mut self, w: u32) {
        self.wmes_to_add.push(w);
        let x = self.wmes.get(w);
        let (id, attr, val) = (x.id, x.attr, x.val);
        if self.is_id(val) {
            self.post_link_addition(id, val);
            if attr == self.pre.operator && self.isa_goal(id) {
                self.idm(val).isa_operator += 1;
            }
        }
        if self.is_id(attr) {
            self.post_link_addition(id, attr);
        }
    }

    /// `remove_wme_from_wm`.
    pub fn remove_wme_from_wm(&mut self, w: u32) {
        self.wmes_to_remove.push(w);
        self.wmes.get_mut(w).removed = true;
        let x = self.wmes.get(w);
        let (id, attr, val, gds) = (x.id, x.attr, x.val, x.gds);
        if self.is_id(val) {
            self.post_link_removal(id, val);
            if attr == self.pre.operator && self.isa_goal(id) {
                let d = self.idm(val);
                d.isa_operator = d.isa_operator.saturating_sub(1);
            }
        }
        if self.is_id(attr) {
            self.post_link_removal(id, attr);
        }
        if gds != NIL {
            let mut h = self.gdss.get(gds).wmes;
            dl::remove::<Wme, WmeG>(&mut self.wmes.items, &mut h, w);
            self.gdss.get_mut(gds).wmes = h;
            self.wmes.get_mut(w).gds = NIL;
            if h.is_empty() {
                let g = self.gdss.get(gds).goal;
                if g != NIL {
                    self.idm(g).gds = NIL;
                }
                self.gdss.free(gds);
            }
        }
    }

    /// `remove_wme_list_from_wm`: every element of a list, from its head.
    pub fn remove_wme_list_from_wm(&mut self, h: Head) {
        let mut w = h.first;
        while w != NIL {
            let next = self.wmes.get(w).slink.next;
            self.remove_wme_from_wm(w);
            w = next;
        }
    }

    pub fn wme_add_ref(&mut self, w: u32) {
        self.wmes.get_mut(w).refs += 1;
    }

    pub fn wme_remove_ref(&mut self, w: u32) {
        let x = self.wmes.get_mut(w);
        if x.refs > 0 {
            x.refs -= 1;
        }
        if x.refs == 0 {
            if cfg!(feature = "wma") && !self.wma.el_of.is_empty() {
                self.wma_remove_decay_element(w);
            }
            self.wmes.free(w);
        }
    }

    /// `do_buffered_wm_changes`: additions then removals into the Rete, each list from its
    /// head (the most recently pushed first).
    pub fn do_buffered_wm_changes(&mut self) {
        if self.wmes_to_add.is_empty() && self.wmes_to_remove.is_empty() {
            return;
        }
        let adds = std::mem::take(&mut self.wmes_to_add);
        let rems = std::mem::take(&mut self.wmes_to_remove);
        self.inform_output_module(&adds, &rems);
        for &w in adds.iter().rev() {
            if cfg!(feature = "chunking") {
                let at = self.wmes.get(w).attr;
                self.ebc_auto_singleton(at);
            }
            self.add_wme(w);
        }
        for &w in rems.iter().rev() {
            self.remove_wme(w);
        }
        for &w in adds.iter().rev() {
            self.tr_wme(w, true);
            self.wme_add_ref(w);
            self.wme_addition_count += 1;
        }
        for &w in rems.iter().rev() {
            self.tr_wme(w, false);
            self.wmes.get_mut(w).pref = NIL;
            self.wme_remove_ref(w);
            self.wme_removal_count += 1;
        }
    }

    // ---- slots ----

    /// `find_slot`.
    pub fn find_slot(&self, id: Sym, attr: Sym) -> u32 {
        if id == NIL || !self.is_id(id) {
            return NIL;
        }
        let mut s = self.idd(id).slots.first;
        while s != NIL {
            let x = self.slots.get(s);
            if x.attr == attr {
                return s;
            }
            s = x.link.next;
        }
        NIL
    }

    /// `make_slot`.
    pub fn make_slot(&mut self, id: Sym, attr: Sym) -> u32 {
        let f = self.find_slot(id, attr);
        if f != NIL {
            return f;
        }
        let isa_context = self.isa_goal(id) && attr == self.pre.operator;
        let s = self.slots.alloc(Slot {
            link: Default::default(),
            id,
            attr,
            wmes: Head::default(),
            acc_wmes: Head::default(),
            all_prefs: Head::default(),
            prefs: [Head::default(); NUM_PREF_TYPES],
            impasse_id: NIL,
            isa_context,
            impasse_type: NONE_IMPASSE,
            marked_for_removal: false,
            changed: false,
            clink: Default::default(),
            acc_changed: false,
            osk_prefs: vec![],
            inst_with_temp_osk: NIL,
        });
        let mut h = self.idd(id).slots;
        dl::push_front::<Slot, SlotL>(&mut self.slots.items, &mut h, s);
        self.idm(id).slots = h;
        s
    }

    /// `mark_slot_as_changed`.
    pub fn mark_slot_as_changed(&mut self, s: u32) {
        let x = self.slots.get(s);
        if x.isa_context {
            let id = x.id;
            let h = self.highest_goal_whose_context_changed;
            if h == NIL || self.level(id) < self.level(h) {
                self.highest_goal_whose_context_changed = id;
            }
            self.slots.get_mut(s).changed = true;
        } else if !x.changed {
            self.slots.get_mut(s).changed = true;
            let mut h = self.changed_slots;
            dl::push_front::<Slot, SlotC>(&mut self.slots.items, &mut h, s);
            self.changed_slots = h;
        }
    }

    /// `mark_slot_for_possible_removal`.
    pub fn mark_slot_for_possible_removal(&mut self, s: u32) {
        if self.slots.get(s).marked_for_removal {
            return;
        }
        self.slots.get_mut(s).marked_for_removal = true;
        self.slots_for_possible_removal.push(s);
    }

    /// `remove_garbage_slots`.
    pub fn remove_garbage_slots(&mut self) {
        while let Some(s) = self.slots_for_possible_removal.pop() {
            let x = self.slots.get(s);
            if !x.wmes.is_empty() || !x.all_prefs.is_empty() {
                self.slots.get_mut(s).marked_for_removal = false;
                continue;
            }
            if !x.osk_prefs.is_empty() {
                self.clear_slot_osk(s);
            }
            let t = self.slots.get(s).inst_with_temp_osk;
            if t != NIL {
                let i = self.insts.get_mut(t);
                i.osk_proposal_prefs.clear();
                i.osk_proposal_slot = NIL;
            }
            let x = self.slots.get(s);
            if x.changed && !x.isa_context {
                let mut h = self.changed_slots;
                dl::remove::<Slot, SlotC>(&mut self.slots.items, &mut h, s);
                self.changed_slots = h;
            }
            let id = self.slots.get(s).id;
            let mut h = self.idd(id).slots;
            dl::remove::<Slot, SlotL>(&mut self.slots.items, &mut h, s);
            self.idm(id).slots = h;
            if self.idd(id).operator_slot == s {
                self.idm(id).operator_slot = NIL;
            }
            if cfg!(feature = "wma") {
                self.wma.slot_refs.remove(&s);
            }
            self.slots.free(s);
        }
    }

    // ---- preferences ----

    pub fn make_pref(&mut self, ty: u8, id: Sym, attr: Sym, value: Sym, referent: Sym) -> u32 {
        self.prefs.alloc(Pref::new(ty, id, attr, value, referent))
    }

    #[inline]
    pub fn pref_add_ref(&mut self, p: u32) {
        self.prefs.get_mut(p).refs += 1;
    }

    /// `preference_remove_ref`.
    pub fn pref_remove_ref(&mut self, p: u32) -> bool {
        let x = self.prefs.get_mut(p);
        if x.refs != 0 {
            x.refs -= 1;
        }
        if x.refs == 0 {
            return self.possibly_deallocate_pref_and_clones(p);
        }
        false
    }

    /// `possibly_deallocate_preference_and_clones`.
    pub fn possibly_deallocate_pref_and_clones(&mut self, p: u32) -> bool {
        if self.prefs.get(p).refs != 0 {
            return false;
        }
        let mut c = self.prefs.get(p).next_clone;
        while c != NIL {
            if self.prefs.get(c).refs != 0 {
                return false;
            }
            c = self.prefs.get(c).next_clone;
        }
        let mut c = self.prefs.get(p).prev_clone;
        while c != NIL {
            if self.prefs.get(c).refs != 0 {
                return false;
            }
            c = self.prefs.get(c).prev_clone;
        }
        let mut c = self.prefs.get(p).next_clone;
        while c != NIL {
            let next = self.prefs.get(c).next_clone;
            self.deallocate_pref(c);
            c = next;
        }
        let mut c = self.prefs.get(p).prev_clone;
        while c != NIL {
            let next = self.prefs.get(c).prev_clone;
            self.deallocate_pref(c);
            c = next;
        }
        self.deallocate_pref(p);
        true
    }

    /// `deallocate_preference`.
    pub fn deallocate_pref(&mut self, p: u32) {
        if self.prefs.get(p).in_tm {
            self.remove_pref_from_tm(p);
        }
        let x = self.prefs.get(p);
        let inst = x.inst;
        if x.on_goal_list {
            let g = self.insts.get(inst).match_goal;
            let mut h = self.idd(g).prefs_from_goal;
            dl::remove::<Pref, PrefAG>(&mut self.prefs.items, &mut h, p);
            self.idm(g).prefs_from_goal = h;
        }
        if inst != NIL {
            let mut h = self.insts.get(inst).prefs;
            dl::remove::<Pref, PrefI>(&mut self.prefs.items, &mut h, p);
            self.insts.get_mut(inst).prefs = h;
            self.possibly_deallocate_inst(inst);
        }
        if cfg!(feature = "wma") && !self.wma.oset.is_empty() {
            self.wma_remove_pref_o_set(p);
        }
        self.prefs.free(p);
    }

    /// `add_preference_to_tm`.
    pub fn add_pref_to_tm(&mut self, p: u32) -> bool {
        let (id, attr, value, ty, inst, o_sup) = {
            let x = self.prefs.get(p);
            (x.id, x.attr, x.value, x.ty, x.inst, x.o_supported)
        };
        let s = self.make_slot(id, attr);
        let mg = self.insts.get(inst).match_goal;
        if !self.keep_top_oprefs && mg == self.top_state && o_sup && !self.slots.get(s).isa_context && ty == ACCEPTABLE {
            let mut q = self.slots.get(s).all_prefs.first;
            while q != NIL {
                let y = self.prefs.get(q);
                if y.value == value && y.o_supported && self.insts.get(y.inst).match_goal == self.top_state {
                    if self.tr_on(crate::agent::trace::TR_PREFS) {
                        use crate::agent::trace::{l, TP};
                        let mut v = vec![TP::Fresh, l("+ ")];
                        v.extend(self.pref_parts(p));
                        v.extend([l(" ("), TP::Prod(self.inst_name(inst)), l(") ALREADY SUPPORTED ON TOP LEVEL.  IGNORING.\n")]);
                        self.events.push(crate::agent::Ev::Tr(v));
                    }
                    return false;
                }
                q = y.aslink.next;
            }
        }
        self.prefs.get_mut(p).slot = s;
        {
            let mut h = self.slots.get(s).all_prefs;
            dl::push_front::<Pref, PrefAS>(&mut self.prefs.items, &mut h, p);
            self.slots.get_mut(s).all_prefs = h;
        }
        let mgl = self.insts.get(inst).match_goal_level;
        let mut h = self.slots.get(s).prefs[ty as usize];
        if h.is_empty() || self.insts.get(self.prefs.get(h.first).inst).match_goal_level >= mgl {
            dl::push_front::<Pref, PrefT>(&mut self.prefs.items, &mut h, p);
        } else {
            let mut p2 = h.first;
            loop {
                let nx = self.prefs.get(p2).tlink.next;
                if nx == NIL || self.insts.get(self.prefs.get(nx).inst).match_goal_level >= mgl {
                    break;
                }
                p2 = nx;
            }
            let nx = self.prefs.get(p2).tlink.next;
            {
                let y = self.prefs.get_mut(p);
                y.tlink.next = nx;
                y.tlink.prev = p2;
            }
            self.prefs.get_mut(p2).tlink.next = p;
            if nx != NIL {
                self.prefs.get_mut(nx).tlink.prev = p;
            } else {
                h.last = p;
            }
        }
        self.slots.get_mut(s).prefs[ty as usize] = h;
        self.prefs.get_mut(p).in_tm = true;
        self.pref_add_ref(p);
        let was_changed = self.slots.get(s).changed;
        self.mark_slot_as_changed(s);
        if self.wma_on() && !self.slots.get(s).isa_context {
            self.wma_slot_pref_added(s, p, was_changed);
        }
        let referent = self.prefs.get(p).referent;
        if self.is_id(value) {
            self.post_link_addition(id, value);
        }
        if self.is_id(attr) {
            self.post_link_addition(id, attr);
        }
        if pref_is_binary(ty) && self.is_id(referent) {
            self.post_link_addition(id, referent);
        }
        if self.slots.get(s).isa_context && (ty == ACCEPTABLE || ty == REQUIRE) {
            self.mark_context_slot_as_acceptable_preference_changed(s);
        }
        self.tr_pref("+ ", p);
        true
    }

    /// `remove_preference_from_tm`.
    pub fn remove_pref_from_tm(&mut self, p: u32) {
        let (s, ty, id, attr, value, referent) = {
            let x = self.prefs.get(p);
            (x.slot, x.ty, x.id, x.attr, x.value, x.referent)
        };
        {
            let mut h = self.slots.get(s).all_prefs;
            dl::remove::<Pref, PrefAS>(&mut self.prefs.items, &mut h, p);
            self.slots.get_mut(s).all_prefs = h;
            let mut h = self.slots.get(s).prefs[ty as usize];
            dl::remove::<Pref, PrefT>(&mut self.prefs.items, &mut h, p);
            self.slots.get_mut(s).prefs[ty as usize] = h;
        }
        {
            let x = self.prefs.get_mut(p);
            x.in_tm = false;
            x.slot = NIL;
        }
        self.mark_slot_as_changed(s);
        if self.slots.get(s).isa_context && (ty == ACCEPTABLE || ty == REQUIRE) {
            self.mark_context_slot_as_acceptable_preference_changed(s);
        }
        if self.is_id(value) {
            self.post_link_removal(id, value);
        }
        if self.is_id(attr) {
            self.post_link_removal(id, attr);
        }
        if pref_is_binary(ty) && self.is_id(referent) {
            self.post_link_removal(id, referent);
        }
        self.tr_pref("- ", p);
        self.pref_remove_ref(p);
    }

    /// `process_o_rejects_and_deallocate_them`.
    pub fn process_o_rejects(&mut self, o_rejects: &[u32], bufdeallo: &mut Vec<u32>) {
        for &p in o_rejects {
            self.pref_add_ref(p);
        }
        for &p in o_rejects {
            let (id, attr, value) = {
                let x = self.prefs.get(p);
                (x.id, x.attr, x.value)
            };
            let s = self.find_slot(id, attr);
            if s != NIL {
                let mut q = self.slots.get(s).all_prefs.first;
                while q != NIL {
                    let nx = self.prefs.get(q).aslink.next;
                    if self.prefs.get(q).value == value {
                        self.pref_add_ref(q);
                        bufdeallo.push(q);
                        self.remove_pref_from_tm(q);
                    }
                    q = nx;
                }
            }
            self.pref_remove_ref(p);
        }
    }

    // ---- acceptable-preference wmes for context slots ----

    pub fn mark_context_slot_as_acceptable_preference_changed(&mut self, s: u32) {
        if self.slots.get(s).acc_changed {
            return;
        }
        self.slots.get_mut(s).acc_changed = true;
        self.context_slots_with_changed_accept_prefs.push(s);
    }

    /// `do_acceptable_preference_wme_changes_for_slot`.
    pub fn do_acceptable_preference_wme_changes_for_slot(&mut self, s: u32) {
        for w in self.wl_vec(&self.slots.get(s).acc_wmes) {
            let v = self.wmes.get(w).val;
            self.syms.get_mut(v).flag = NOTHING_DF;
        }
        for ty in [REQUIRE, ACCEPTABLE] {
            for p in self.slot_prefs(s, ty) {
                let v = self.prefs.get(p).value;
                self.syms.get_mut(v).flag = CANDIDATE_DF;
            }
        }
        let mut w = self.slots.get(s).acc_wmes.first;
        while w != NIL {
            let next = self.wmes.get(w).slink.next;
            let v = self.wmes.get(w).val;
            if self.syms.get(v).flag == CANDIDATE_DF {
                let d = self.syms.get_mut(v);
                d.flag = ALREADY_EXISTING_WME_DF;
                d.dwme = w;
                self.wmes.get_mut(w).pref = NIL;
            } else {
                self.slot_acc_remove(s, w);
                self.remove_operator_if_necessary(s, w);
                self.remove_wme_from_wm(w);
            }
            w = next;
        }
        for ty in [REQUIRE, ACCEPTABLE] {
            for p in self.slot_prefs(s, ty) {
                let (id, attr, v) = {
                    let x = self.prefs.get(p);
                    (x.id, x.attr, x.value)
                };
                if self.syms.get(v).flag == ALREADY_EXISTING_WME_DF {
                    let w = self.syms.get(v).dwme;
                    if self.wmes.get(w).pref == NIL {
                        self.wmes.get_mut(w).pref = p;
                    }
                } else {
                    let w = self.make_wme(id, attr, v, true);
                    self.slot_acc_push(s, w);
                    self.wmes.get_mut(w).pref = p;
                    self.add_wme_to_wm(w);
                    let d = self.syms.get_mut(v);
                    d.flag = ALREADY_EXISTING_WME_DF;
                    d.dwme = w;
                }
            }
        }
    }

    /// `do_buffered_acceptable_preference_wme_changes`.
    pub fn do_buffered_acceptable_preference_wme_changes(&mut self) {
        while let Some(s) = self.context_slots_with_changed_accept_prefs.pop() {
            self.do_acceptable_preference_wme_changes_for_slot(s);
            self.slots.get_mut(s).acc_changed = false;
        }
    }

    // ---- link counts ----

    /// `post_link_addition`.
    pub fn post_link_addition(&mut self, from: Sym, to: Sym) {
        let (tg, ti) = (self.syms.get(to).goal, self.idd(to).isa_impasse);
        if (tg || ti) && from != NIL {
            return;
        }
        self.idm(to).link_count += 1;
        self.idm(to).ever_linked = true;
        if from == NIL {
            return;
        }
        let (fp, tp) = (self.idd(from).promotion_level, self.idd(to).promotion_level);
        if fp == tp {
            return;
        }
        if fp > tp {
            self.idm(to).could_be_a_link_from_below = true;
            return;
        }
        self.idm(to).promotion_level = fp;
        self.promoted_ids.push(to);
    }

    /// `promote_id_and_tc`.
    pub fn promote_id_and_tc(&mut self, id: Sym, new_level: i32) {
        let mut stack = vec![id];
        // (recursion made iterative in the same visiting order)
        while let Some(id) = stack.pop() {
            if !self.is_id(id) {
                continue;
            }
            let d = self.idd(id);
            if d.level <= new_level || d.promotion_level < new_level {
                continue;
            }
            {
                let d = self.idm(id);
                d.level = new_level;
                d.promotion_level = new_level;
                d.could_be_a_link_from_below = true;
            }
            let base = stack.len();
            let mut w = self.idd(id).input_wmes.first;
            while w != NIL {
                let x = self.wmes.get(w);
                stack.push(x.attr);
                stack.push(x.val);
                w = x.slink.next;
            }
            let mut sl = self.idd(id).slots.first;
            while sl != NIL {
                let sx = self.slots.get(sl);
                let mut p = sx.all_prefs.first;
                while p != NIL {
                    let x = self.prefs.get(p);
                    stack.push(x.attr);
                    stack.push(x.value);
                    if pref_is_binary(x.ty) {
                        stack.push(x.referent);
                    }
                    p = x.aslink.next;
                }
                let mut w = sx.wmes.first;
                while w != NIL {
                    let x = self.wmes.get(w);
                    stack.push(x.attr);
                    stack.push(x.val);
                    w = x.slink.next;
                }
                sl = sx.link.next;
            }
            stack[base..].reverse();
        }
    }

    /// `do_promotion`.
    pub fn do_promotion(&mut self) {
        while let Some(to) = self.promoted_ids.pop() {
            let l = self.idd(to).promotion_level;
            self.promote_id_and_tc(to, l);
        }
    }

    fn ul_push(&mut self, which: u8, id: Sym) {
        let idx = self.syms.get(id).idx;
        let mut h = if which == UL_UNKNOWN { self.ids_with_unknown_level } else { self.disconnected_ids };
        dl::push_front::<IdData, IdUL>(&mut self.ids.items, &mut h, idx);
        if which == UL_UNKNOWN {
            self.ids_with_unknown_level = h;
        } else {
            self.disconnected_ids = h;
        }
        self.ids.get_mut(idx).ul = which;
    }

    fn ul_remove(&mut self, id: Sym) {
        let idx = self.syms.get(id).idx;
        let which = self.ids.get(idx).ul;
        let mut h = if which == UL_UNKNOWN { self.ids_with_unknown_level } else { self.disconnected_ids };
        dl::remove::<IdData, IdUL>(&mut self.ids.items, &mut h, idx);
        if which == UL_UNKNOWN {
            self.ids_with_unknown_level = h;
        } else {
            self.disconnected_ids = h;
        }
        self.ids.get_mut(idx).ul = UL_NONE;
    }

    /// The identifier symbol of an identifier record.
    fn id_sym(&self, idx: u32) -> Sym {
        self.ids.get(idx).sym
    }

    /// `post_link_removal`.
    pub fn post_link_removal(&mut self, from: Sym, to: Sym) {
        let (tg, ti) = (self.syms.get(to).goal, self.idd(to).isa_impasse);
        if (tg || ti) && from != NIL {
            return;
        }
        {
            let d = self.idm(to);
            d.link_count = d.link_count.saturating_sub(1);
        }
        match self.link_mode {
            LinkMode::JustCount => return,
            LinkMode::DisconnectedList if self.idd(to).link_count == 0 => {
                if self.idd(to).ul != UL_NONE {
                    self.ul_remove(to);
                }
                self.ul_push(UL_DISCONNECTED, to);
                return;
            }
            _ => {}
        }
        if from != NIL && self.level(from) != self.level(to) {
            return;
        }
        if self.idd(to).ul == UL_NONE {
            self.ul_push(UL_UNKNOWN, to);
        }
    }

    /// `garbage_collect_id`.
    pub fn garbage_collect_id(&mut self, id: Sym) {
        let h = self.idd(id).input_wmes;
        self.remove_wme_list_from_wm(h);
        self.idm(id).input_wmes = Head::default();
        for s in self.id_slots(id) {
            let h = self.slots.get(s).wmes;
            self.remove_wme_list_from_wm(h);
            self.slots.get_mut(s).wmes = Head::default();
            let mut p = self.slots.get(s).all_prefs.first;
            while p != NIL {
                let next = self.prefs.get(p).aslink.next;
                self.remove_pref_from_tm(p);
                p = next;
            }
            self.mark_slot_for_possible_removal(s);
        }
    }

    /// `mark_id_and_tc_as_unknown_level`.
    fn mark_id_and_tc_as_unknown_level(&mut self, root: Sym) {
        let mut walk = vec![root];
        while let Some(id) = walk.pop() {
            if self.syms.get(id).tc == self.mark_tc {
                continue;
            }
            let lvl = self.level(id);
            if lvl < self.level_at_which_marking_started {
                continue;
            }
            self.syms.get_mut(id).tc = self.mark_tc;
            if lvl < self.highest_level_anything_could_fall_from {
                self.highest_level_anything_could_fall_from = lvl;
            }
            if lvl > self.lowest_level_anything_could_fall_to {
                self.lowest_level_anything_could_fall_to = lvl;
            }
            if self.idd(id).could_be_a_link_from_below {
                self.lowest_level_anything_could_fall_to = LOWEST_POSSIBLE_GOAL_LEVEL;
            }
            if self.idd(id).ul == UL_NONE {
                self.ul_push(UL_UNKNOWN, id);
            }
            self.push_linked_ids(id, &mut walk, false);
        }
    }

    /// The identifiers an identifier links to (`mark_id_and_tc_as_unknown_level` /
    /// `walk_and_update_levels`), pushed in Soar's order: input elements, then per slot
    /// its preferences, impasse and elements. With `walk`, only those whose levels still
    /// need updating (and a referent only after its value).
    fn push_linked_ids(&self, id: Sym, out: &mut Vec<Sym>, walk: bool) {
        let ok = |s: Sym| if walk { self.level_update_needed(s) } else { self.is_id(s) };
        let mut w = self.idd(id).input_wmes.first;
        while w != NIL {
            let x = self.wmes.get(w);
            if ok(x.attr) {
                out.push(x.attr);
            }
            if ok(x.val) {
                out.push(x.val);
            }
            w = x.slink.next;
        }
        let mut sl = self.idd(id).slots.first;
        while sl != NIL {
            let sx = self.slots.get(sl);
            let mut p = sx.all_prefs.first;
            while p != NIL {
                let x = self.prefs.get(p);
                if ok(x.attr) {
                    out.push(x.attr);
                }
                if walk {
                    if ok(x.value) {
                        out.push(x.value);
                        if pref_is_binary(x.ty) && ok(x.referent) {
                            out.push(x.referent);
                        }
                    }
                } else {
                    if ok(x.value) {
                        out.push(x.value);
                    }
                    if pref_is_binary(x.ty) && ok(x.referent) {
                        out.push(x.referent);
                    }
                }
                p = x.aslink.next;
            }
            let imp = sx.impasse_id;
            if imp != NIL && ok(imp) {
                out.push(imp);
            }
            let mut w = sx.wmes.first;
            while w != NIL {
                let x = self.wmes.get(w);
                if ok(x.attr) {
                    out.push(x.attr);
                }
                if ok(x.val) {
                    out.push(x.val);
                }
                w = x.slink.next;
            }
            sl = sx.link.next;
        }
    }

    #[inline]
    fn level_update_needed(&self, s: Sym) -> bool {
        self.is_id(s) && self.syms.get(s).tc != self.walk_tc
    }

    /// `walk_and_update_levels`.
    fn walk_and_update_levels(&mut self, root: Sym) {
        let mut walk = vec![root];
        let mut first = true;
        while let Some(id) = walk.pop() {
            // (each identifier once, as in Soar's recursive walk; the result does not
            // depend on the visiting order)
            if !first && self.syms.get(id).tc == self.walk_tc {
                continue;
            }
            first = false;
            self.syms.get_mut(id).tc = self.walk_tc;
            if self.idd(id).ul == UL_NONE && self.level(id) < self.walk_level {
                continue;
            }
            if self.idd(id).ul != UL_NONE {
                self.ul_remove(id);
                let wl = self.walk_level;
                let d = self.idm(id);
                d.level = wl;
                d.promotion_level = wl;
            }
            self.push_linked_ids(id, &mut walk, true);
        }
    }

    /// `do_demotion`.
    fn do_demotion(&mut self) {
        let mut dc = self.ids_with_unknown_level.first;
        while dc != NIL {
            let next = self.ids.get(dc).ul_link.next;
            if self.ids.get(dc).link_count == 0 {
                let id = self.id_sym(dc);
                self.ul_remove(id);
                self.ul_push(UL_DISCONNECTED, id);
            }
            dc = next;
        }
        self.link_mode = LinkMode::DisconnectedList;
        while self.disconnected_ids.first != NIL {
            let idx = self.disconnected_ids.first;
            let id = self.id_sym(idx);
            self.ul_remove(id);
            self.garbage_collect_id(id);
        }
        self.link_mode = LinkMode::Normally;
        if self.ids_with_unknown_level.is_empty() {
            return;
        }
        self.highest_level_anything_could_fall_from = LOWEST_POSSIBLE_GOAL_LEVEL;
        self.lowest_level_anything_could_fall_to = -1;
        self.mark_tc = self.new_tc();
        let mut dc = self.ids_with_unknown_level.first;
        while dc != NIL {
            let id = self.id_sym(dc);
            self.level_at_which_marking_started = self.ids.get(dc).level;
            self.mark_id_and_tc_as_unknown_level(id);
            dc = self.ids.get(dc).ul_link.next;
        }
        let mut g = self.top_goal;
        while g != NIL {
            let gl = self.level(g);
            if gl > self.lowest_level_anything_could_fall_to {
                break;
            }
            if gl >= self.highest_level_anything_could_fall_from {
                self.walk_level = gl;
                self.walk_tc = self.new_tc();
                self.walk_and_update_levels(g);
            }
            g = self.idd(g).lower_goal;
        }
        self.link_mode = LinkMode::JustCount;
        while self.ids_with_unknown_level.first != NIL {
            let idx = self.ids_with_unknown_level.first;
            let id = self.id_sym(idx);
            self.ul_remove(id);
            self.garbage_collect_id(id);
        }
        self.link_mode = LinkMode::Normally;
    }

    /// `do_buffered_link_changes`.
    pub fn do_buffered_link_changes(&mut self) {
        if self.promoted_ids.is_empty() && self.ids_with_unknown_level.is_empty() && self.disconnected_ids.is_empty() {
            return;
        }
        self.do_promotion();
        self.do_demotion();
    }
}
