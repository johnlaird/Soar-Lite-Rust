//! Lean core-library string and character functions the specification relies on, with Lean
//! 4.35.0's exact meaning (ASCII classes; whitespace is space, tab, CR and LF only).

#[inline]
pub fn is_ws(c: char) -> bool {
    c == ' ' || c == '\t' || c == '\r' || c == '\n'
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
