//! Freeing identifiers and constants nothing refers to any more. Soar frees a symbol when its
//! reference count drops to zero; here a mark-and-sweep at the start of an input phase finds
//! the symbols no live structure mentions (working-memory elements, kept or not,
//! preferences, slots, instantiations, tokens, the Rete's alpha memories and tests, rules'
//! actions, the goal stack and the kernel's own pointers) and frees their records. Freed
//! handles are handed out again to new symbols (the kernel's predefined constants, below
//! `SymTab::base`, are never freed).

use super::core::*;
use super::list::NIL;
use super::rete::{KRef, KTest, Kind};
use super::sym::Sym;
use crate::sym::Sym as SSym;

impl Kernel {
    /// Run the collection when enough identifiers were made since the last one.
    pub fn maybe_gc_ids(&mut self) {
        let made = self.ids.items.len() as u64 - self.ids.free_len() as u64;
        let nsyms = (self.syms.syms.len() - self.syms.free_ids.len()) as u64;
        if made < self.idgc_next && nsyms < self.symgc_next {
            return;
        }
        if !self.promoted_ids.is_empty() || !self.ids_with_unknown_level.is_empty() || !self.disconnected_ids.is_empty() || !self.wmes_to_add.is_empty() || !self.wmes_to_remove.is_empty() {
            return;
        }
        let live = self.gc_ids();
        self.idgc_next = if self.idgc_stress { 0 } else { (live as u64 * 2).max(2048) };
        let nsyms = (self.syms.syms.len() - self.syms.free_ids.len()) as u64;
        self.symgc_next = if self.idgc_stress { 0 } else { (nsyms * 2).max(8192) };
    }

    /// Free the unreferenced identifiers; returns how many stay.
    pub fn gc_ids(&mut self) -> usize {
        let n = self.syms.syms.len();
        let mut mark = vec![false; n];
        let mut stack: Vec<Sym> = Vec::new();
        {
            let mut root = |s: Sym| {
                if s != NIL && (s as usize) < n && !mark[s as usize] {
                    mark[s as usize] = true;
                    stack.push(s);
                }
            };
            let m = self.wmes.live_mask();
            for (i, w) in self.wmes.items.iter().enumerate() {
                if m[i] {
                    root(w.id);
                    root(w.attr);
                    root(w.val);
                }
            }
            let m = self.prefs.live_mask();
            for (i, p) in self.prefs.items.iter().enumerate() {
                if m[i] {
                    root(p.id);
                    root(p.attr);
                    root(p.value);
                    root(p.referent);
                }
            }
            let m = self.slots.live_mask();
            for (i, x) in self.slots.items.iter().enumerate() {
                if m[i] {
                    root(x.id);
                    root(x.attr);
                    root(x.impasse_id);
                }
            }
            let m = self.insts.live_mask();
            for (i, x) in self.insts.items.iter().enumerate() {
                if m[i] {
                    root(x.match_goal);
                    for c in &x.conds {
                        root(c.id);
                        root(c.attr);
                        root(c.val);
                    }
                }
            }
            let m = self.mscs.live_mask();
            for (i, x) in self.mscs.items.iter().enumerate() {
                if m[i] {
                    root(x.goal);
                }
            }
            let m = self.gdss.live_mask();
            for (i, x) in self.gdss.items.iter().enumerate() {
                if m[i] {
                    root(x.goal);
                }
            }
            let m = self.toks.live_mask();
            for (i, x) in self.toks.items.iter().enumerate() {
                if m[i] {
                    root(x.r);
                }
            }
            for a in &self.ams {
                root(a.id);
                root(a.attr);
                root(a.val);
            }
            for (&s, _) in &self.id_ams {
                root(s);
            }
            for nd in &self.nodes {
                if nd.kind == Kind::Dead {
                    continue;
                }
                for t in &nd.tests {
                    match t {
                        KTest::Eq(_, KRef::Sym(c)) | KTest::Rel(_, _, KRef::Sym(c)) | KTest::LtiRel(_, _, KRef::Sym(c)) => root(*c),
                        KTest::Disj(_, cs) => cs.iter().for_each(|c| root(*c)),
                        _ => {}
                    }
                }
            }
            fn rv(v: &RhsV, root: &mut dyn FnMut(Sym)) {
                match v {
                    RhsV::Sym(s) => root(*s),
                    RhsV::Call(_, a) => a.iter().for_each(|x| rv(x, root)),
                    _ => {}
                }
            }
            for p in &self.prods {
                root(p.sname);
                for a in &p.actions {
                    match a {
                        RAction::Make { id, attr, value, referent, .. } => {
                            rv(id, &mut root);
                            rv(attr, &mut root);
                            rv(value, &mut root);
                            if let Some(r) = referent {
                                rv(r, &mut root);
                            }
                        }
                        RAction::Call(v) => rv(v, &mut root),
                    }
                }
            }
            for s in [
                self.highest_goal_whose_context_changed,
                self.top_goal,
                self.bottom_goal,
                self.top_state,
                self.io_header,
                self.io_header_input,
                self.io_header_output,
                self.active_goal,
                self.previous_active_goal,
                self.highest_active_goal,
                self.prev_top_state,
            ] {
                root(s);
            }
            self.promoted_ids.iter().for_each(|&s| root(s));
            self.parent_list.iter().for_each(|&s| root(s));
            for &(a, b, c, _) in &self.dc_wmes {
                root(a);
                root(b);
                root(c);
            }
            self.dc_gnums.keys().for_each(|&s| root(s));
            self.sti_to_lti.keys().for_each(|&s| root(s));
            self.lti_to_sti.values().for_each(|&s| root(s));
            // (the trace not printed yet names identifiers by number)
            let mut gs: Vec<u64> = Vec::new();
            fn tp(p: &crate::agent::trace::TP, gs: &mut Vec<u64>) {
                use crate::agent::trace::TP;
                match p {
                    TP::S(SSym::Id(g)) | TP::XS(_, SSym::Id(g)) => gs.push(*g),
                    TP::XT(_, v) => v.iter().for_each(|q| tp(q, gs)),
                    _ => {}
                }
            }
            for e in &self.events {
                use crate::agent::Ev;
                match e {
                    Ev::Op { op: SSym::Id(g), .. } => gs.push(*g),
                    Ev::State { id, .. } => gs.push(*id),
                    Ev::Write(v) => v.iter().for_each(|y| {
                        if let SSym::Id(g) = y {
                            gs.push(*g)
                        }
                    }),
                    Ev::Tr(v) | Ev::Xml(v) => v.iter().for_each(|q| tp(q, &mut gs)),
                    _ => {}
                }
            }
            for g in gs {
                root(self.syms.find(&SSym::Id(g)));
            }
            if let Some((a, b)) = self.dbg_am_key {
                root(a);
                root(b);
            }
        }
        // (an identifier's record points at goals and its smem links)
        while let Some(s) = stack.pop() {
            let d = self.syms.get(s);
            if !d.is_id || d.idx == NIL {
                continue;
            }
            let x = self.ids.get(d.idx);
            for t in [x.higher_goal, x.lower_goal, x.smem[0], x.smem[1], x.smem[2]] {
                if t != NIL && !mark[t as usize] {
                    mark[t as usize] = true;
                    stack.push(t);
                }
            }
        }
        // sweep (identifiers, and constants made after the kernel's predefined ones)
        let base = self.syms.base;
        let mut freed: Vec<Sym> = Vec::new();
        let mut freed_c: Vec<Sym> = Vec::new();
        let mut live = 0;
        for i in 0..n {
            let d = &self.syms.syms[i];
            if !d.is_id {
                if i >= base && d.idx == NIL && !mark[i] {
                    freed_c.push(i as Sym);
                }
                continue;
            }
            if d.idx == NIL {
                continue;
            }
            if mark[i] {
                live += 1;
                continue;
            }
            freed.push(i as Sym);
        }
        if freed.is_empty() && freed_c.is_empty() {
            return live;
        }
        let gone = |s: &Sym| (*s as usize) < n && !mark[*s as usize] && self_is_live_at(&self.syms, *s, base);
        let rbk_gone: Vec<(u32, Sym)> = self.rbk.keys().filter(|k| gone(&k.1)).copied().collect();
        let tbk_gone: Vec<(u32, Sym)> = self.tbk.keys().filter(|k| gone(&k.1)).copied().collect();
        for k in rbk_gone {
            debug_assert!(self.rbk[&k].is_empty());
            if self.rbk[&k].is_empty() {
                self.rbk.remove(&k);
            }
        }
        for k in tbk_gone {
            if self.tbk[&k].is_empty() {
                self.tbk.remove(&k);
            }
        }
        for s in freed {
            let idx = self.syms.get(s).idx;
            let (l, num, g) = {
                let x = self.ids.get(idx);
                (x.letter, x.num, x.gnum)
            };
            if self.name_ix.get(&(l, num)) == Some(&s) {
                self.name_ix.remove(&(l, num));
            }
            self.syms.forget(&SSym::Id(g), s);
            *self.ids.get_mut(idx) = IdData::new(b'I', 0, 0, 0);
            self.ids.free(idx);
            self.syms.get_mut(s).idx = NIL;
            self.ids_freed += 1;
        }
        for s in freed_c {
            let v = std::mem::replace(&mut self.syms.get_mut(s).s, SSym::Int(0));
            self.syms.forget(&v, s);
            self.syms.get_mut(s).idx = DEAD;
        }
        live
    }
}

/// A freed constant's `idx` (live constants have NIL).
pub const DEAD: u32 = NIL - 1;

fn self_is_live_at(t: &super::sym::SymTab, s: Sym, base: usize) -> bool {
    let d = t.get(s);
    if d.is_id {
        d.idx != NIL
    } else {
        s as usize >= base && d.idx == NIL
    }
}
