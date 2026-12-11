//! Lean core-library string and character functions the specification relies on, with Lean
//! 4.35.0's exact meaning (ASCII classes; whitespace is space, tab, CR and LF only).

#[inline]
pub fn is_ws(c: char) -> bool {
    c == ' ' || c == '\t' || c == '\r' || c == '\n'
}

/// The first of `words(l)` (with `cut_hash`, of `words(before_hash(l))`), "" for none,
/// found without splitting the line.
pub fn line_head(l: &str, cut_hash: bool) -> &str {
    let b = l.as_bytes();
    let n = b.len();
    let ws = |c: u8| c == b' ' || c == b'\t' || c == b'\r' || c == b'\n';
    let stop = |c: u8| cut_hash && c == b'#';
    let mut i = 0;
    while i < n && ws(b[i]) && !stop(b[i]) {
        i += 1;
    }
    let s = i;
    while i < n && b[i] != b' ' && !stop(b[i]) {
        i += 1;
    }
    // (the trimmed text ends with this word when only white space follows it)
    let mut j = i;
    while j < n && ws(b[j]) {
        j += 1;
    }
    let mut e = i;
    if j == n || stop(b[j]) {
        while e > s && ws(b[e - 1]) {
            e -= 1;
        }
    }
    &l[s..e]
}

#[inline]
pub fn is_alpha(c: char) -> bool {
    c.is_ascii_alphabetic()
}
#[inline]
pub fn is_digit(c: char) -> bool {
    c.is_ascii_digit()
}
#[inline]
pub fn is_alnum(c: char) -> bool {
    c.is_ascii_alphanumeric()
}

/// `String.trimAscii`.
pub fn trim(s: &str) -> &str {
    s.trim_matches(is_ws)
}

/// `(s.trimAscii.splitOn " ").filter (· != "")`: words separated by single spaces only.
pub fn words(s: &str) -> Vec<&str> {
    trim(s).split(' ').filter(|w| !w.is_empty()).collect()
}

/// `(l.splitOn "#").head!`.
pub fn before_hash(l: &str) -> &str {
    l.split('#').next().unwrap_or("")
}

/// `String.isNat` (digits with `_` separators between digits).
pub fn is_nat(s: &str) -> bool {
    let mut last_digit = false;
    for c in s.chars() {
        if c == '_' {
            if !last_digit {
                return false;
            }
            last_digit = false;
        } else if is_digit(c) {
            last_digit = true;
        } else {
            return false;
        }
    }
    last_digit
}

/// `String.toNat?`, saturating at `u64::MAX` (the specification's `Nat` is unbounded).
pub fn to_nat(s: &str) -> Option<u64> {
    if !is_nat(s) {
        return None;
    }
    let mut n: u64 = 0;
    for c in s.chars() {
        if c != '_' {
            n = n.saturating_mul(10).saturating_add(c as u64 - '0' as u64);
        }
    }
    Some(n)
}

/// `String.toNat!` (a panic in Lean returns the default, 0).
pub fn to_nat_bang(s: &str) -> u64 {
    to_nat(s).unwrap_or(0)
}

/// `String.toNat!` reduced modulo 2^32 (`n.toNat!.toUInt32`).
pub fn to_nat_bang_u32(s: &str) -> u32 {
    if !is_nat(s) {
        return 0;
    }
    let mut n: u32 = 0;
    for c in s.chars() {
        if c != '_' {
            n = n.wrapping_mul(10).wrapping_add(c as u32 - '0' as u32);
        }
    }
    n
}

/// `String.toInt?` (an optional leading `-`).
pub fn to_int(s: &str) -> Option<i64> {
    match s.strip_prefix('-') {
        Some(r) => to_nat(r).map(|n| -(n.min(i64::MAX as u64) as i64)),
        None => to_nat(s).map(|n| n.min(i64::MAX as u64) as i64),
    }
}

/// `List.eraseDups`: the first occurrence of each element, in order.
pub fn erase_dups<T: PartialEq + Clone>(l: &[T]) -> Vec<T> {
    let mut out: Vec<T> = Vec::new();
    for x in l {
        if !out.contains(x) {
            out.push(x.clone());
        }
    }
    out
}

/// `String.toNat!` as a 128-bit integer, saturating (the specification's `Nat` is unbounded).
pub fn to_nat_bang_i128(s: &str) -> i128 {
    if !is_nat(s) {
        return 0;
    }
    let mut n: i128 = 0;
    for c in s.chars() {
        if c != '_' {
            n = n.saturating_mul(10).saturating_add(c as i128 - '0' as i128);
        }
    }
    n
}

/// `Float.toBits`: Lean's runtime gives every NaN as the quiet NaN `0x7ff8000000000000`,
/// whatever its sign and payload (checked against Lean 4.35.0 on x86-64, 2026-12-09).
pub fn float_to_bits(f: f64) -> u64 {
    if f.is_nan() { 0x7ff8000000000000 } else { f.to_bits() }
}

/// Lean's `Array.qsort` (Lean 4.35.0 `Init/Data/Array/QSort/Basic.lean`), which is not stable:
/// equal elements end in the order this exact algorithm leaves them.
pub fn qsort<T>(v: &mut [T], lt: &dyn Fn(&T, &T) -> bool) {
    if v.is_empty() {
        return;
    }
    let hi = v.len() - 1;
    qsort_sort(v, lt, 0, hi);
}

fn qsort_sort<T>(v: &mut [T], lt: &dyn Fn(&T, &T) -> bool, lo: usize, hi: usize) {
    // the Lean recursion `sort (sort as lo mid) (mid+1) hi`, with the second call as a loop
    let mut lo = lo;
    while lo < hi {
        let mid = qpartition(v, lt, lo, hi);
        if mid >= hi {
            return;
        }
        qsort_sort(v, lt, lo, mid);
        lo = mid + 1;
    }
}

fn qpartition<T>(v: &mut [T], lt: &dyn Fn(&T, &T) -> bool, lo: usize, hi: usize) -> usize {
    let mid = (lo + hi) / 2;
    if lt(&v[mid], &v[lo]) {
        v.swap(lo, mid);
    }
    if lt(&v[hi], &v[lo]) {
        v.swap(lo, hi);
    }
    if lt(&v[mid], &v[hi]) {
        v.swap(mid, hi);
    }
    let mut i = lo;
    for k in lo..hi {
        if lt(&v[k], &v[hi]) {
            v.swap(i, k);
            i += 1;
        }
    }
    v.swap(i, hi);
    i
}

/// Lean's `List.mergeSort` with its `le` argument: stable when `le` is a total preorder; with a
/// strict order, equal elements come out as this exact merge leaves them.
pub fn merge_sort<T: Clone>(v: Vec<T>, le: &dyn Fn(&T, &T) -> bool) -> Vec<T> {
    if v.len() < 2 {
        return v;
    }
    let n = v.len();
    let mut a = v;
    let b = a.split_off(n.div_ceil(2));
    let a = merge_sort(a, le);
    let b = merge_sort(b, le);
    let mut out = Vec::with_capacity(n);
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        if le(&a[i], &b[j]) {
            out.push(a[i].clone());
            i += 1;
        } else {
            out.push(b[j].clone());
            j += 1;
        }
    }
    out.extend_from_slice(&a[i..]);
    out.extend_from_slice(&b[j..]);
    out
}

/// `alGet`: the value of the first entry with key `k`.
pub fn al_get<K: PartialEq, V: Clone>(l: &[(K, V)], k: &K) -> Option<V> {
    l.iter().find(|e| e.0 == *k).map(|e| e.1.clone())
}

/// `alPut`: set key `k` to `v`, moving it to the end.
pub fn al_put<K: PartialEq + Clone, V>(l: &mut Vec<(K, V)>, k: K, v: V) {
    l.retain(|e| e.0 != k);
    l.push((k, v));
}

/// `dedupFirst`: keep the first occurrence of each element.
pub fn dedup_first<T: PartialEq + Clone>(l: &[T]) -> Vec<T> {
    let mut out: Vec<T> = Vec::new();
    for x in l {
        if !out.contains(x) {
            out.push(x.clone());
        }
    }
    out
}

#[cfg(test)]
mod line_head_tests {
    use super::*;
    #[test]
    fn line_head_matches_words() {
        let parts = ["", " ", "\t", "\r", "#", "a", "smem", "#x", "  ", "b c", "\n"];
        let mut n = 0;
        for a in parts { for b in parts { for c in parts { for d in parts {
            let l = format!("{}{}{}{}", a, b, c, d);
            let r1 = words(before_hash(&l)).first().copied().unwrap_or("");
            assert_eq!(line_head(&l, true), r1, "{:?}", l);
            let r2 = words(&l).first().copied().unwrap_or("");
            assert_eq!(line_head(&l, false), r2, "{:?}", l);
            n += 1;
        }}}}
        assert!(n > 0);
    }
}
