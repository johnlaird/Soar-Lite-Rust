//! Working-memory elements (Soar's `wme`, working_memory.cpp) in an arena. Each element keeps
//! the heads of the Rete lists Soar hangs off a `wme`: its right memories and its tokens.

use super::list::{Head, Link, NIL};
use super::sym::Sym;

#[derive(Clone, Debug)]
pub struct Wme {
    pub id: Sym,
    pub attr: Sym,
    pub val: Sym,
    pub acc: bool,
    pub tt: u64,
    /// `w->right_mems` (head insertion).
    pub right_mems: Head,
    /// `w->tokens` (head insertion), tokens and negative-join results that use this element.
    pub tokens: Head,
    /// `rete_next` / `rete_prev` on `all_wmes_in_rete`.
    pub rete: Link,
    pub in_rete: bool,
    /// `next`/`prev`: the slot, acceptable-preference, input or impasse list it is on.
    pub slink: Link,
    /// The preference supporting it (`preference`), or NIL.
    pub pref: u32,
    pub refs: u64,
    pub removed: bool,
    pub gds: u32,
    pub glink: Link,
    /// The identifier whose list (`input_wmes`, `impasse_wmes`) holds it, for removal.
    pub tc: u64,
    /// `is_module_wme`: an architectural module link (protected from rule changes).
    pub module: bool,
    /// Singleton status (0 unchecked, 1 yes, 2 no) and the local singleton identities of a
    /// substate's superstate element (chunking).
    pub single: u8,
    pub ss_ident: [u32; 2],
}

impl Wme {
    pub fn new(id: Sym, attr: Sym, val: Sym, acc: bool, tt: u64) -> Wme {
        Wme {
            id,
            attr,
            val,
            acc,
            tt,
            right_mems: Head::default(),
            tokens: Head::default(),
            rete: Link::default(),
            in_rete: false,
            slink: Link::default(),
            pref: NIL,
            refs: 0,
            removed: false,
            gds: NIL,
            glink: Link::default(),
            tc: 0,
            module: false,
            single: 0,
            ss_ident: [NIL; 2],
        }
    }
    #[inline]
    pub fn field(&self, f: u8) -> Sym {
        // (branch-free: field 2 and above is the value)
        [self.id, self.attr, self.val][(f as usize).min(2)]
    }
}

pub const NO_WME: u32 = NIL;
