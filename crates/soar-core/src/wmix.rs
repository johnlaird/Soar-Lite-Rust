//! An index of working memory (Lean `Soar/WmIx.lean`).

use crate::sym::{Sym, Wme};
use std::collections::HashMap;
use std::hash::Hash;

/// `wmeLinks`: the value identifier, then the attribute identifier.
pub fn wme_links(w: &Wme) -> Vec<u64> {
    let mut v = Vec::new();
    if let Sym::Id(n) = w.val {
        v.push(n);
    }
    if let Sym::Id(n) = w.attr {
        v.push(n);
    }
    v
}

pub fn cnt_inc<K: Hash + Eq>(m: &mut HashMap<K, u64>, k: K) {
    *m.entry(k).or_insert(0) += 1;
}

pub fn cnt_dec<K: Hash + Eq>(m: &mut HashMap<K, u64>, k: &K) {
    let c = m.get(k).copied().unwrap_or(0);
    if c <= 1 {
        m.remove(k);
    } else {
        *m.get_mut(k).unwrap() = c - 1;
    }
}

pub type Links = HashMap<u64, HashMap<u64, u64>>;

pub fn lnk_inc(m: &mut Links, i: u64, j: u64) {
    cnt_inc(m.entry(i).or_default(), j);
}

pub fn lnk_dec(m: &mut Links, i: u64, j: u64) {
    let mut inner = m.remove(&i).unwrap_or_default();
    cnt_dec(&mut inner, &j);
    if !inner.is_empty() {
        m.insert(i, inner);
    }
}

#[derive(Clone, Debug)]
pub struct WIx {
    pub cnt: HashMap<Wme, u64>,
    pub nid: HashMap<u64, u64>,
    pub lk: Links,
    pub nd: bool,
}

impl Default for WIx {
    fn default() -> Self {
        WIx { cnt: HashMap::new(), nid: HashMap::new(), lk: HashMap::new(), nd: true }
    }
}

impl WIx {
    pub fn add(&mut self, w: &Wme) {
        let fresh = self.cnt.get(w).copied().unwrap_or(0) == 0;
        cnt_inc(&mut self.cnt, w.clone());
        cnt_inc(&mut self.nid, w.id);
        for j in wme_links(w) {
            lnk_inc(&mut self.lk, w.id, j);
        }
        self.nd = self.nd && fresh;
    }
    pub fn rem(&mut self, w: &Wme) {
        cnt_dec(&mut self.cnt, w);
        cnt_dec(&mut self.nid, &w.id);
        for j in wme_links(w) {
            lnk_dec(&mut self.lk, w.id, j);
        }
    }
    pub fn build(l: &[Wme]) -> WIx {
        let mut x = WIx::default();
        for w in l {
            x.add(w);
        }
        x
    }
    /// `WIx.succ` (order unspecified, as in the specification's hash map).
    pub fn succ(&self, i: u64) -> Vec<u64> {
        self.lk.get(&i).map(|m| m.keys().copied().collect()).unwrap_or_default()
    }
}
