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
}

impl Wme {
    pub fn new(id: Sym, attr: Sym, val: Sym, acc: bool, tt: u64) -> Wme {
        Wme { id, attr, val, acc, tt, right_mems: Head::default(), tokens: Head::default(), rete: Link::default(), in_rete: false }
    }
    #[inline]
    pub fn field(&self, f: u8) -> Sym {
        match f {
            0 => self.id,
            1 => self.attr,
            _ => self.val,
        }
    }
}

pub const NO_WME: u32 = NIL;
