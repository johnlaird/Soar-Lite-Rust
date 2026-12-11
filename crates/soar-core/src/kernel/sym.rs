//! Interned symbols (Soar's symbol_manager): every constant and identifier the kernel handles
//! is a `u32` index into one table, so equality is an integer compare and hashing is cheap.
//! The table keeps the spec's `Sym` for each entry (printing, numeric and relational tests) and
//! the identifier facts the Rete tests (`isa_goal`, the long-term identifier it stands for, its
//! letter rank for ordering tests).

use super::fx::{self, FxMap};
use super::list::NIL;
use crate::sym::Sym as SSym;

pub type Sym = u32;

#[derive(Clone, Debug)]
pub struct SymData {
    pub s: SSym,
    pub is_id: bool,
    /// `id->isa_goal`.
    pub goal: bool,
    /// The long-term identifier (`id->LTI_ID`), 0 for none.
    pub lti: u64,
    /// The rank used by the ordering tests on identifiers (letters, then numbers).
    pub letter: u64,
    /// The identifier's record in the kernel's identifier arena (NIL for constants).
    pub idx: u32,
    /// `decider_flag`, `decider_wme`, `tc_num`.
    pub flag: u8,
    pub dwme: u32,
    pub tc: u64,
}

#[derive(Clone, Debug, Default)]
pub struct SymTab {
    pub syms: Vec<SymData>,
    ix: FxMap<SSym, Sym>,
    /// Handles of freed symbols, handed out again to new ones.
    pub free_ids: Vec<Sym>,
    /// Symbols below this handle are never freed (the kernel's predefined ones).
    pub base: usize,
}

impl SymTab {
    pub fn new() -> Self {
        SymTab { syms: vec![], ix: fx::map(), free_ids: vec![], base: 0 }
    }
    /// The handle of a symbol, made on first use.
    pub fn intern(&mut self, s: &SSym) -> Sym {
        if let Some(i) = self.ix.get(s) {
            return *i;
        }
        let d = SymData { s: s.clone(), is_id: s.is_id(), goal: false, lti: 0, letter: 0, idx: NIL, flag: 0, dwme: NIL, tc: 0 };
        if let Some(i) = self.free_ids.pop() {
            self.syms[i as usize] = d;
            self.ix.insert(s.clone(), i);
            return i;
        }
        let i = self.syms.len() as Sym;
        self.syms.push(d);
        self.ix.insert(s.clone(), i);
        i
    }
    /// Forget every identifier (`reset_hash_table(MP_identifier)`): their numbers may be
    /// used again by new identifiers. The old entries stay, unreachable by value.
    pub fn forget_ids(&mut self) {
        self.ix.retain(|k, _| !k.is_id());
    }
    /// Drop a freed symbol's lookup entry; its handle goes back to the free list.
    pub fn forget(&mut self, s: &SSym, i: Sym) {
        if self.ix.get(s) == Some(&i) {
            self.ix.remove(s);
        }
        self.free_ids.push(i);
    }
    /// The handle of a symbol if it exists.
    pub fn find(&self, s: &SSym) -> Sym {
        self.ix.get(s).copied().unwrap_or(NIL)
    }
    #[inline]
    pub fn get(&self, i: Sym) -> &SymData {
        &self.syms[i as usize]
    }
    #[inline]
    pub fn get_mut(&mut self, i: Sym) -> &mut SymData {
        &mut self.syms[i as usize]
    }
    #[inline]
    pub fn sym(&self, i: Sym) -> &SSym {
        &self.syms[i as usize].s
    }
}
