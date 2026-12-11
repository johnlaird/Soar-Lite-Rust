//! Symbols and working-memory elements (Lean `Soar/Syntax.lean`: `Sym`, `WME`, printing).

use crate::lean;

/// An immutable shared string: the text of symbolic constants and variable names in the
/// production syntax. A clone shares the text; the parser shares one copy of each name
/// (`intern`) while a file loads, so the rules of a large program share their names.
#[derive(Clone, Eq, Hash, PartialOrd, Ord, Default)]
pub struct IStr(std::sync::Arc<str>);

/// Two texts' equality, with short texts compared in line (names are mostly a few bytes, and
/// a shared copy compares by address).
#[inline]
pub fn str_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    if a.as_ptr() == b.as_ptr() {
        return true;
    }
    if a.len() <= 16 {
        let mut i = a.len();
        while i > 0 {
            i -= 1;
            if a[i] != b[i] {
                return false;
            }
        }
        return true;
    }
    a == b
}

impl PartialEq for IStr {
    #[inline]
    fn eq(&self, o: &IStr) -> bool {
        str_eq(&self.0, &o.0)
    }
}

impl IStr {
    pub fn as_str(&self) -> &str {
        &self.0
    }
    /// The parser's shared copy of a text (a fresh one when no load is running).
    pub fn intern(s: &str) -> IStr {
        INTERN.with(|t| match t.borrow_mut().as_mut() {
            Some(m) => {
                if let Some(x) = m.get(s) {
                    return x.clone();
                }
                let x = IStr::from(s);
                m.insert(x.clone());
                x
            }
            None => IStr::from(s),
        })
    }
}

thread_local! {
    static INTERN: std::cell::RefCell<Option<crate::kernel::fx::FxSet<IStr>>> = const { std::cell::RefCell::new(None) };
}

/// Run `f` with `IStr::intern` sharing texts (the table is dropped afterwards; the texts stay
/// shared by the values made).
pub fn with_interning<T>(f: impl FnOnce() -> T) -> T {
    let was = INTERN.with(|t| t.borrow().is_some());
    if !was {
        INTERN.with(|t| *t.borrow_mut() = Some(Default::default()));
    }
    let r = f();
    if !was {
        INTERN.with(|t| *t.borrow_mut() = None);
    }
    r
}

impl std::ops::Deref for IStr {
    type Target = str;
    fn deref(&self) -> &str {
        &self.0
    }
}
impl std::borrow::Borrow<str> for IStr {
    fn borrow(&self) -> &str {
        &self.0
    }
}
impl AsRef<str> for IStr {
    fn as_ref(&self) -> &str {
        &self.0
    }
}
impl std::fmt::Debug for IStr {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Debug::fmt(&*self.0, f)
    }
}
impl std::fmt::Display for IStr {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(&*self.0, f)
    }
}
impl From<&str> for IStr {
    fn from(s: &str) -> IStr {
        IStr(std::sync::Arc::from(s))
    }
}
impl From<String> for IStr {
    fn from(s: String) -> IStr {
        IStr(std::sync::Arc::from(s))
    }
}
impl From<&String> for IStr {
    fn from(s: &String) -> IStr {
        IStr(std::sync::Arc::from(s.as_str()))
    }
}
impl From<IStr> for String {
    fn from(s: IStr) -> String {
        s.0.to_string()
    }
}
impl PartialEq<str> for IStr {
    fn eq(&self, o: &str) -> bool {
        &*self.0 == o
    }
}
impl PartialEq<&str> for IStr {
    fn eq(&self, o: &&str) -> bool {
        &*self.0 == *o
    }
}
impl PartialEq<String> for IStr {
    fn eq(&self, o: &String) -> bool {
        &*self.0 == o.as_str()
    }
}
impl PartialEq<IStr> for str {
    fn eq(&self, o: &IStr) -> bool {
        self == &*o.0
    }
}
impl PartialEq<IStr> for &str {
    fn eq(&self, o: &IStr) -> bool {
        *self == &*o.0
    }
}
impl PartialEq<IStr> for String {
    fn eq(&self, o: &IStr) -> bool {
        self.as_str() == &*o.0
    }
}

/// A symbol: an identifier, a symbolic constant, an integer, or a float kept as its IEEE bits.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Sym {
    Id(u64),
    Str(IStr),
    /// The specification's integers are unbounded; 128 bits hold every value its operations
    /// make from 64-bit Soar integers.
    Int(I128),
    Float(u64),
}

/// An `i128` stored with 8-byte alignment, so that a `Sym` takes 24 bytes instead of 32 (and
/// every syntax tree holding symbols shrinks with it). Hashes, compares and prints as the i128.
#[derive(Clone, Copy, Default)]
#[repr(C, packed(8))]
pub struct I128(i128);

impl I128 {
    #[inline(always)]
    pub const fn get(self) -> i128 {
        self.0
    }
}
impl From<i128> for I128 {
    #[inline(always)]
    fn from(v: i128) -> I128 {
        I128(v)
    }
}
impl From<I128> for i128 {
    #[inline(always)]
    fn from(v: I128) -> i128 {
        v.get()
    }
}
impl PartialEq for I128 {
    fn eq(&self, o: &I128) -> bool {
        self.get() == o.get()
    }
}
impl Eq for I128 {}
impl PartialEq<i128> for I128 {
    fn eq(&self, o: &i128) -> bool {
        self.get() == *o
    }
}
impl PartialOrd for I128 {
    fn partial_cmp(&self, o: &I128) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for I128 {
    fn cmp(&self, o: &I128) -> std::cmp::Ordering {
        self.get().cmp(&o.get())
    }
}
impl std::hash::Hash for I128 {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        self.get().hash(h)
    }
}
impl std::fmt::Debug for I128 {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Debug::fmt(&self.get(), f)
    }
}
impl std::fmt::Display for I128 {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(&self.get(), f)
    }
}

impl Sym {
    pub fn str(s: &str) -> Sym {
        Sym::Str(IStr::from(s))
    }
    #[inline(always)]
    pub fn int(i: i128) -> Sym {
        Sym::Int(I128(i))
    }
    /// The integer of an `Int`.
    #[inline(always)]
    pub fn as_int(&self) -> Option<i128> {
        match self {
            Sym::Int(i) => Some(i.get()),
            _ => None,
        }
    }
    /// `Sym.ofFloat`: `-0.0` becomes `0.0` (Soar 9.6.6 `make_float_constant`); a NaN is
    /// `Float.toBits`'s single NaN.
    pub fn of_float(f: f64) -> Sym {
        if f == 0.0 {
            Sym::Float(0.0f64.to_bits())
        } else {
            Sym::Float(lean::float_to_bits(f))
        }
    }
    /// `Sym.num?`.
    pub fn num(&self) -> Option<f64> {
        match self {
            Sym::Int(i) => Some(i.get() as f64),
            Sym::Float(b) => Some(f64::from_bits(*b)),
            _ => None,
        }
    }
    pub fn is_id(&self) -> bool {
        matches!(self, Sym::Id(_))
    }
    /// `Sym.toSoar`.
    pub fn to_soar(&self) -> String {
        match self {
            Sym::Id(n) => ID_NAMES.with(|m| m.borrow().get(n).cloned()).unwrap_or_else(|| format!("#ID{}", n)),
            Sym::Str(s) => {
                if needs_quote(s) {
                    let mut o = String::from("|");
                    for c in s.chars() {
                        if c == '|' || c == '\\' {
                            o.push('\\');
                        }
                        o.push(c);
                    }
                    o.push('|');
                    o
                } else {
                    s.clone().to_string()
                }
            }
            Sym::Int(i) => i.to_string(),
            Sym::Float(b) => fixed_str_bits(*b, 6),
        }
    }
}

/// A working-memory element; `acc` marks an acceptable preference for an operator, `dup`
/// which of several elements with this triple.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Wme {
    pub id: u64,
    pub attr: Sym,
    pub val: Sym,
    pub acc: bool,
    pub dup: u64,
}

/// Characters other than letters and digits that Soar reads as part of a symbol.
pub const EXTRA_CONSTITUENTS: &str = "$%&*+-/:<=>?_@";

/// `needsQuote`: Soar 9.6.5's `make_string_rereadable`.
pub fn needs_quote(t: &str) -> bool {
    let cs: Vec<char> = t.chars().collect();
    let constituent = |c: char| lean::is_alnum(c) || EXTRA_CONSTITUENTS.contains(c);
    let all_c = cs.iter().all(|&c| constituent(c));
    let all_alnum = cs.iter().all(|&c| lean::is_alnum(c));
    let rereadable = all_c && (all_alnum || cs.len() > 3 || t == "*");
    let body: &[char] = match cs.first() {
        Some(&c) if c == '+' || c == '-' => &cs[1..],
        Some(_) => &cs[..],
        None => &[],
    };
    let nd = body.iter().take_while(|c| lean::is_digit(**c)).count();
    let rest = &body[nd..];
    let num_start = match cs.first() {
        Some(&c) => c == '+' || c == '-' || c == '.' || lean::is_digit(c),
        None => false,
    };
    let possible_int = num_start && rest.is_empty() && nd > 0;
    let possible_float = num_start
        && match rest.first() {
            Some('.') => {
                let mut r = &rest[1..];
                let k = r.iter().take_while(|c| lean::is_digit(**c)).count();
                r = &r[k..];
                if let Some(&e) = r.first() {
                    if e == 'e' || e == 'E' {
                        let mut r2 = &r[1..];
                        if let Some(&s) = r2.first() {
                            if s == '+' || s == '-' {
                                r2 = &r2[1..];
                            }
                        }
                        let k = r2.iter().take_while(|c| lean::is_digit(**c)).count();
                        r = &r2[k..];
                    }
                }
                r.is_empty()
            }
            _ => false,
        };
    let possible_var = all_c && cs.first() == Some(&'<') && cs.last() == Some(&'>');
    let possible_id = all_c
        && match cs.split_first() {
            Some((c, r)) => lean::is_alpha(*c) && !r.is_empty() && r.iter().all(|c| lean::is_digit(*c)),
            None => false,
        };
    t.is_empty() || !all_c || possible_var || possible_int || possible_float || possible_id || !rereadable
}

/// `fixedStrBits`: a double printed as C++'s `std::fixed` with `p` digits (exact, ties to even).
pub fn fixed_str_bits(bits: u64, p: usize) -> String {
    let x = f64::from_bits(bits);
    if ((bits >> 52) & 0x7ff) == 0x7ff && (bits & 0xfffffffffffff) != 0 {
        return if bits >> 63 == 1 { "-nan".into() } else { "nan".into() };
    }
    if x.is_infinite() {
        return if x < 0.0 { "-inf".into() } else { "inf".into() };
    }
    let neg = bits >> 63 == 1;
    let e = ((bits >> 52) & 0x7ff) as i64;
    let f = bits & 0xfffffffffffff;
    let (m, ex): (u64, i64) = if e == 0 { (f, -1074) } else { (f + (1u64 << 52), e - 1075) };
    // q = round_half_even(m * 10^p * 2^ex), in big integers
    let scaled = BigU::from_u64(m).mul_pow10(p);
    let q = if ex >= 0 {
        scaled.shl(ex as usize)
    } else {
        scaled.shr_round_even((-ex) as usize)
    };
    let mut digits = q.to_dec();
    if digits.len() <= p {
        digits = "0".repeat(p + 1 - digits.len()) + &digits;
    }
    let ip = &digits[..digits.len() - p];
    let fp = &digits[digits.len() - p..];
    let mut out = String::new();
    if neg {
        out.push('-');
    }
    out.push_str(ip);
    if p != 0 {
        out.push('.');
        out.push_str(fp);
    }
    out
}

/// A minimal unsigned big integer (little-endian base 2^32 limbs) for exact decimal printing.
#[derive(Clone, Debug)]
pub(crate) struct BigU(pub(crate) Vec<u32>);

impl BigU {
    pub(crate) fn from_u64(x: u64) -> BigU {
        let mut v = vec![x as u32, (x >> 32) as u32];
        while v.len() > 1 && *v.last().unwrap() == 0 {
            v.pop();
        }
        BigU(v)
    }
    fn is_zero(&self) -> bool {
        self.0.iter().all(|&x| x == 0)
    }
    pub(crate) fn mul_small(&mut self, k: u32) {
        let mut carry: u64 = 0;
        for limb in self.0.iter_mut() {
            let t = *limb as u64 * k as u64 + carry;
            *limb = t as u32;
            carry = t >> 32;
        }
        if carry > 0 {
            self.0.push(carry as u32);
        }
    }
    fn mul_pow10(mut self, p: usize) -> BigU {
        for _ in 0..p {
            self.mul_small(10);
        }
        self
    }
    fn shl(mut self, n: usize) -> BigU {
        let limbs = n / 32;
        let bits = n % 32;
        if bits > 0 {
            let mut carry = 0u32;
            for limb in self.0.iter_mut() {
                let nv = (*limb << bits) | carry;
                carry = *limb >> (32 - bits);
                *limb = nv;
            }
            if carry > 0 {
                self.0.push(carry);
            }
        }
        let mut v = vec![0u32; limbs];
        v.extend(self.0);
        BigU(v)
    }
    fn bit(&self, i: usize) -> bool {
        let l = i / 32;
        l < self.0.len() && (self.0[l] >> (i % 32)) & 1 == 1
    }
    fn any_below(&self, i: usize) -> bool {
        // any bit strictly below position i set
        let l = i / 32;
        for k in 0..l.min(self.0.len()) {
            if self.0[k] != 0 {
                return true;
            }
        }
        if l < self.0.len() && i % 32 > 0 {
            let mask = (1u32 << (i % 32)) - 1;
            if self.0[l] & mask != 0 {
                return true;
            }
        }
        false
    }
    fn shr_floor(&self, n: usize) -> BigU {
        let limbs = n / 32;
        let bits = n % 32;
        if limbs >= self.0.len() {
            return BigU(vec![0]);
        }
        let src = &self.0[limbs..];
        let mut v = vec![0u32; src.len()];
        for i in 0..src.len() {
            let lo = src[i] >> bits;
            let hi = if bits > 0 && i + 1 < src.len() { src[i + 1] << (32 - bits) } else { 0 };
            v[i] = lo | hi;
        }
        while v.len() > 1 && *v.last().unwrap() == 0 {
            v.pop();
        }
        BigU(v)
    }
    fn add_one(&mut self) {
        for limb in self.0.iter_mut() {
            let (r, o) = limb.overflowing_add(1);
            *limb = r;
            if !o {
                return;
            }
        }
        self.0.push(1);
    }
    /// Divide by 2^n, rounding half to even.
    fn shr_round_even(&self, n: usize) -> BigU {
        let mut q = self.shr_floor(n);
        if n == 0 {
            return q;
        }
        let half = self.bit(n - 1);
        let below = self.any_below(n - 1);
        let odd = q.bit(0);
        if half && (below || odd) {
            q.add_one();
        }
        q
    }
    pub(crate) fn add_small(&mut self, k: u32) {
        let mut carry = k as u64;
        for limb in self.0.iter_mut() {
            if carry == 0 {
                return;
            }
            let t = *limb as u64 + carry;
            *limb = t as u32;
            carry = t >> 32;
        }
        if carry > 0 {
            self.0.push(carry as u32);
        }
    }
    pub(crate) fn to_dec(&self) -> String {
        if self.is_zero() {
            return "0".into();
        }
        let mut v = self.0.clone();
        let mut out: Vec<u8> = Vec::new();
        while !(v.len() == 1 && v[0] == 0) && !v.is_empty() {
            let mut rem: u64 = 0;
            for limb in v.iter_mut().rev() {
                let cur = (rem << 32) | *limb as u64;
                *limb = (cur / 1_000_000_000) as u32;
                rem = cur % 1_000_000_000;
            }
            while v.len() > 1 && *v.last().unwrap() == 0 {
                v.pop();
            }
            let done = v.len() == 1 && v[0] == 0;
            let s = format!("{:09}", rem);
            for b in s.bytes().rev() {
                out.push(b);
            }
            if done {
                break;
            }
        }
        while out.len() > 1 && *out.last().unwrap() == b'0' {
            out.pop();
        }
        out.reverse();
        String::from_utf8(out).unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fixed() {
        assert_eq!(fixed_str_bits(0.1f64.to_bits(), 6), "0.100000");
        assert_eq!(fixed_str_bits((-2.5f64).to_bits(), 0), "-2");
        assert_eq!(fixed_str_bits(0.5f64.to_bits(), 0), "0");
        assert_eq!(fixed_str_bits(1.5f64.to_bits(), 0), "2");
        assert_eq!(fixed_str_bits(1e300f64.to_bits(), 2).len(), 301 + 3);
        assert_eq!(fixed_str_bits(0.1f64.to_bits(), 17), "0.10000000000000001");
        assert_eq!(fixed_str_bits(5e-324f64.to_bits(), 6), "0.000000");
    }
    #[test]
    fn quote() {
        assert!(!needs_quote("abc"));
        assert!(needs_quote("a b"));
        assert!(needs_quote("s1"));
        assert!(needs_quote("12"));
        assert!(needs_quote("1.5"));
        assert!(needs_quote("<x>"));
        assert!(!needs_quote("*"));
        assert!(needs_quote("a*"));
        assert!(!needs_quote("a*bc"));
    }
}

thread_local! {
    /// Identifier names for printing a justification (its conditions hold identifiers).
    pub static ID_NAMES: std::cell::RefCell<std::collections::HashMap<u64, String>> = std::cell::RefCell::new(std::collections::HashMap::new());
}
