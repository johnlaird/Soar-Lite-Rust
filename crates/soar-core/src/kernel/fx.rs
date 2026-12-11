//! A small fast hasher for integer keys (the FxHash mixing step), since the kernel's tables
//! are keyed by `u32`/`u64` handles and SipHash dominated the spec port's profile.

use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasherDefault, Hasher};

#[derive(Default, Clone, Copy)]
pub struct FxHasher {
    h: u64,
}

const K: u64 = 0x517c_c1b7_2722_0a95;

impl FxHasher {
    #[inline]
    fn add(&mut self, x: u64) {
        self.h = (self.h.rotate_left(5) ^ x).wrapping_mul(K);
    }
}

impl Hasher for FxHasher {
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        for c in bytes.chunks(8) {
            let mut b = [0u8; 8];
            b[..c.len()].copy_from_slice(c);
            self.add(u64::from_le_bytes(b));
        }
    }
    #[inline]
    fn write_u8(&mut self, i: u8) {
        self.add(i as u64)
    }
    #[inline]
    fn write_u32(&mut self, i: u32) {
        self.add(i as u64)
    }
    #[inline]
    fn write_u64(&mut self, i: u64) {
        self.add(i)
    }
    #[inline]
    fn write_usize(&mut self, i: usize) {
        self.add(i as u64)
    }
    #[inline]
    fn finish(&self) -> u64 {
        self.h
    }
}

pub type FxBuild = BuildHasherDefault<FxHasher>;
pub type FxMap<K, V> = HashMap<K, V, FxBuild>;
pub type FxSet<K> = HashSet<K, FxBuild>;

pub fn map<K, V>() -> FxMap<K, V> {
    HashMap::with_hasher(FxBuild::default())
}
pub fn set<K>() -> FxSet<K> {
    HashSet::with_hasher(FxBuild::default())
}

/// A fast 128-bit content key (two folded-multiply lanes with different seeds and constants),
/// for keys that stand in for whole rule texts or bodies. Not for adversarial input.
#[derive(Clone, Copy)]
pub struct Key128 {
    a: u64,
    b: u64,
    n: u64,
}

impl Default for Key128 {
    fn default() -> Self {
        Key128 { a: 0x243f_6a88_85a3_08d3, b: 0x1319_8a2e_0370_7344, n: 0 }
    }
}

#[inline]
fn fold(a: u64, b: u64) -> u64 {
    let r = (a as u128).wrapping_mul(b as u128);
    (r as u64) ^ ((r >> 64) as u64)
}

impl Key128 {
    #[inline]
    fn add(&mut self, x: u64) {
        self.n = self.n.wrapping_add(1);
        self.a = fold(self.a ^ x, 0x9e37_79b9_7f4a_7c15);
        self.b = fold(self.b ^ x.rotate_left(29) ^ self.n, 0xc2b2_ae3d_27d4_eb4f);
    }
    pub fn finish128(&self) -> u128 {
        let a = fold(self.a ^ self.n, 0xff51_afd7_ed55_8ccd);
        let b = fold(self.b ^ a, 0xc4ce_b9fe_1a85_ec53);
        ((a as u128) << 64) | b as u128
    }
}

impl Hasher for Key128 {
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        let mut it = bytes.chunks_exact(8);
        for c in &mut it {
            self.add(u64::from_le_bytes(c.try_into().unwrap()));
        }
        let r = it.remainder();
        if !r.is_empty() {
            let mut b = [0u8; 8];
            b[..r.len()].copy_from_slice(r);
            self.add(u64::from_le_bytes(b) ^ ((r.len() as u64) << 59));
        }
    }
    #[inline]
    fn write_u8(&mut self, i: u8) {
        self.add(i as u64)
    }
    #[inline]
    fn write_u32(&mut self, i: u32) {
        self.add(i as u64)
    }
    #[inline]
    fn write_u64(&mut self, i: u64) {
        self.add(i)
    }
    #[inline]
    fn write_usize(&mut self, i: usize) {
        self.add(i as u64)
    }
    fn finish(&self) -> u64 {
        self.finish128() as u64
    }
}
