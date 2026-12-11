//! Right-hand-side values and functions (Lean `Soar/Rhs.lean`): Soar 9.6.6's function library,
//! evaluation of right-hand-side values with the bindings, and the functions that read the
//! agent's state or draw random numbers.

use crate::rand::Mt;
use crate::sym::{fixed_str_bits, BigU, Sym};
use crate::syntax::{Action, RVal};

/// C's `int64_t` wrap.
#[inline]
pub fn wrap64(i: i128) -> i128 {
    i as i64 as i128
}
/// C's `int` wrap.
#[inline]
pub fn wrap32(i: i128) -> i128 {
    i as i32 as i128
}

fn real(x: f64) -> Option<Sym> {
    Some(Sym::of_float(x))
}

/// `Float.toUInt64` (saturating; NaN and negatives give 0) as an integer.
fn to_u64i(x: f64) -> i128 {
    x as u64 as i128
}

type Acc = (i128, f64, bool);

/// `arithStep`.
fn arith_step(op: fn(i128, i128) -> i128, fop: fn(f64, f64) -> f64, (i, f, found): Acc, s: &Sym) -> Acc {
    match s {
        Sym::Int(a) => {
            if found {
                (i, fop(f, a.get() as f64), true)
            } else {
                (wrap64(op(i, a.get())), f, false)
            }
        }
        Sym::Float(b) => {
            let x = f64::from_bits(*b);
            if found {
                (i, fop(f, x), true)
            } else {
                (i, fop(i as f64, x), true)
            }
        }
        _ => (i, f, found),
    }
}

/// `applyFn`.
pub fn apply_fn(f: &str, args: &[Sym]) -> Option<Sym> {
    let all_num = args.iter().all(|a| a.num().is_some());
    match (f, args) {
        ("+", _) => {
            if !all_num {
                return None;
            }
            let (i, x, found) = args.iter().fold((0, 0.0, false), |acc, a| arith_step(|a, b| a + b, |a, b| a + b, acc, a));
            if found { real(x) } else { Some(Sym::int(i)) }
        }
        ("*", _) => {
            if !all_num {
                return None;
            }
            let (i, x, found) = args.iter().fold((1, 0.0, false), |acc, a| arith_step(|a, b| a * b, |a, b| a * b, acc, a));
            if found { real(x) } else { Some(Sym::int(i)) }
        }
        ("-", [a]) => match a {
            Sym::Int(i) => Some(Sym::int(-i.get())),
            x => x.num().and_then(|v| real(-v)),
        },
        ("-", [a, rest @ ..]) => {
            if !all_num {
                return None;
            }
            let init: Acc = match a {
                Sym::Int(i) => (i.get(), 0.0, false),
                x => (0, x.num().unwrap_or(0.0), true),
            };
            let (i, x, found) = rest.iter().fold(init, |acc, a| arith_step(|a, b| a - b, |a, b| a - b, acc, a));
            if found { real(x) } else { Some(Sym::int(i)) }
        }
        ("/", [a]) => a.num().and_then(|v| if v == 0.0 { None } else { real(1.0 / v) }),
        ("/", [_, ..]) => {
            if !all_num {
                return None;
            }
            let nums: Vec<f64> = args.iter().filter_map(|a| a.num()).collect();
            let (x, rest) = nums.split_first()?;
            if rest.iter().any(|v| *v == 0.0) {
                None
            } else {
                real(rest.iter().fold(*x, |a, b| a / b))
            }
        }
        ("div", [Sym::Int(a), Sym::Int(b)]) => if *b == 0 { None } else { Some(Sym::int(a.get() / b.get())) },
        ("mod", [Sym::Int(a), Sym::Int(b)]) => if *b == 0 { None } else { Some(Sym::int(a.get() % b.get())) },
        ("abs", [Sym::Int(a)]) => Some(Sym::int(a.get().unsigned_abs() as i128)),
        ("abs", [x]) => x.num().and_then(|v| real(v.abs())),
        ("sqrt", [x]) => x.num().and_then(|v| real(v.sqrt())),
        ("sin", [x]) => x.num().and_then(|v| real(v.sin())),
        ("cos", [x]) => x.num().and_then(|v| real(v.cos())),
        ("atan2", [x, y]) => match (x.num(), y.num()) {
            (Some(a), Some(b)) => real(a.atan2(b)),
            _ => None,
        },
        ("int", [Sym::Int(a)]) => Some(Sym::Int(*a)),
        ("int", [x]) => x.num().map(|v| Sym::Int(if v < 0.0 { crate::sym::I128::from(-to_u64i(-v)) } else { crate::sym::I128::from(to_u64i(v)) })),
        ("float", [x]) => x.num().and_then(real),
        ("compute-range", [a, b, c, d]) => match (a.num(), b.num(), c.num(), d.num()) {
            (Some(x1), Some(y1), Some(x2), Some(y2)) => {
                Some(Sym::int(to_u64i(((x1 - x2) * (x1 - x2) + (y1 - y2) * (y1 - y2)).sqrt())))
            }
            _ => None,
        },
        ("crlf", []) => Some(Sym::str("\n")),
        ("concat", _) => Some(Sym::Str(
            args.iter()
                .map(|a| match a {
                    Sym::Str(s) => s.to_string(),
                    x => x.to_soar(),
                })
                .collect::<String>()
                .into(),
        )),
        _ => None,
    }
}

/// C's `trunc`.
pub fn ftrunc(x: f64) -> f64 {
    if x < 0.0 { x.ceil() } else { x.floor() }
}

/// `fToInt`: `static_cast<int64_t>` as the specification computes it.
pub fn f_to_int(x: f64) -> i128 {
    let t = ftrunc(x);
    if t < 0.0 { -to_u64i(-t) } else { to_u64i(t) }
}

/// `Sym.asInt?`.
pub fn as_int(s: &Sym) -> Option<i128> {
    match s {
        Sym::Int(i) => Some(i.get()),
        Sym::Float(b) => Some(f_to_int(f64::from_bits(*b))),
        _ => None,
    }
}

/// `Sym.plain`: how Soar prints a symbol (no bars; six digits for a real).
pub fn plain(s: &Sym) -> String {
    match s {
        Sym::Str(t) => t.clone().to_string(),
        Sym::Int(i) => i.to_string(),
        Sym::Float(b) => fixed_str_bits(*b, 6),
        Sym::Id(n) => format!("#ID{}", n),
    }
}

pub const PI_SOAR: f64 = 3.141592653589;

pub fn norm_heading_i(n: i128) -> i128 {
    let r = n.rem_euclid(360);
    if r > 180 { r - 360 } else { r }
}

pub fn norm_heading_f(n: f64) -> f64 {
    let mut n = n;
    for _ in 0..100000 {
        if n <= -180.0 { n += 360.0 } else { break }
    }
    for _ in 0..100000 {
        if n > 180.0 { n -= 360.0 } else { break }
    }
    n
}

pub fn round_off_i(n: i128, m: i128) -> Option<i128> {
    if m == 0 {
        return None;
    }
    Some(if n < 0 { m * ((n - m / 2) / m) } else { m * ((n + m / 2) / m) })
}

pub fn round_off_f(n: f64, m: f64) -> f64 {
    let n10 = ftrunc(n * 10.0);
    let m10 = ftrunc(m * 10.0);
    let half = ftrunc(m10 / 2.0);
    let u = if n10 < 0.0 { m10 * ftrunc((n10 - half) / m10) } else { m10 * ftrunc((n10 + half) / m10) };
    u / 10.0
}

pub fn heading_to_point(cx: i128, cy: i128, x: i128, y: i128) -> i128 {
    let dx = (x - cx) as f64;
    let dy = (y - cy) as f64;
    let mag = (dx * dx + dy * dy).sqrt();
    let (nx, ny) = if mag < 0.01 { (1.0, 0.0) } else { (dx / mag, dy / mag) };
    let mut h = ny.atan2(nx) - PI_SOAR / 2.0;
    if h < 0.0 {
        h += 2.0 * PI_SOAR;
    }
    h = 2.0 * PI_SOAR - h;
    if h > PI_SOAR {
        h -= 2.0 * PI_SOAR;
    }
    let n = f_to_int((h * 180.0) / PI_SOAR);
    let mut b = n % 360;
    if b > 180 {
        b -= 360;
    }
    if b <= -180 { b + 360 } else { b }
}

pub fn extrapolate(c: i128, heading: i128, speed: i128, elapsed: i128, use_sin: bool) -> i128 {
    let rad = heading as f64 * PI_SOAR / 180.0;
    let dist = (speed * elapsed) as f64;
    let v = dist * if use_sin { rad.sin() } else { rad.cos() };
    c + wrap32(f_to_int(v.round()))
}

pub fn haversine(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let k = PI_SOAR / 180.0;
    let (a1, o1, a2, o2) = (lat1 * k, lon1 * k, lat2 * k, lon2 * k);
    let d_lat = a2 - a1;
    let d_lon = o2 - o1;
    let a = (d_lat / 2.0).sin() * (d_lat / 2.0).sin() + a1.cos() * a2.cos() * (d_lon / 2.0).sin() * (d_lon / 2.0).sin();
    6371.0 * (2.0 * a.sqrt().atan2((1.0 - a).sqrt()))
}

pub fn dice_binom(n: usize, m: usize) -> u64 {
    let mut b = vec![0u64; n + 1];
    b[0] = 1;
    for i in 1..n + 1 {
        b[i] = 1;
        let mut j = i - 1;
        while j > 0 {
            b[j] = b[j].wrapping_add(b[j - 1]);
            j -= 1;
        }
    }
    b.get(m).copied().unwrap_or(0)
}

pub fn dice_exact(dice: i128, sides: i128, count: i128) -> f64 {
    if dice < 0 || count < 0 || sides < 1 {
        return 0.0;
    }
    if dice == 0 {
        return if count == 0 { 1.0 } else { 0.0 };
    }
    if count > dice {
        return 0.0;
    }
    let p1kd = (sides as f64).powf(count as f64);
    let p2nkn = ((sides - 1) as f64).powf((dice - count) as f64);
    let p2nkd = (sides as f64).powf((dice - count) as f64);
    let r = dice_binom(dice as usize, count as usize) as f64;
    let r = r * (1.0 / p1kd);
    r * (p2nkn / p2nkd)
}

pub fn dice_at_least(dice: i128, sides: i128, count: i128) -> f64 {
    if dice < 0 || count < 0 || sides < 1 {
        return 0.0;
    }
    let n = (dice - count + 1).max(0);
    (0..n).map(|i| dice_exact(dice, sides, count + i)).fold(0.0, |a, b| a + b)
}

fn dice_zero(x: f64) -> f64 {
    if x.abs() <= 0.00001 { 0.0 } else { x }
}

pub fn dice_prob(dice: i128, sides: i128, count: i128, pred: &str) -> Option<f64> {
    let ex = dice_exact(dice, sides, count);
    let al = dice_at_least(dice, sides, count);
    Some(match pred {
        "eq" => if count < 0 || count > dice { 0.0 } else { dice_zero(ex) },
        "ne" => if count < 0 || count > dice { 1.0 } else { dice_zero(1.0 - ex) },
        "lt" => if count <= 0 { 0.0 } else if count > dice { 1.0 } else { dice_zero(1.0 - al) },
        "gt" => if count < 0 { 1.0 } else if count >= dice { 0.0 } else { dice_zero(al - ex) },
        "le" => if count < 0 { 0.0 } else if count >= dice { 1.0 } else { dice_zero((1.0 - al) + ex) },
        "ge" => if count <= 0 { 1.0 } else if count > dice { 0.0 } else { dice_zero(al) },
        _ => return None,
    })
}

fn c_space(c: char) -> bool {
    c == ' ' || c == '\t' || c == '\n' || c == '\r' || c == '\x0b' || c == '\x0c'
}

/// C's `strtoll(s, NULL, 10)` (none when out of 64-bit range).
pub fn strtoll(t: &str) -> Option<i128> {
    let cs: Vec<char> = t.chars().skip_while(|c| c_space(*c)).collect();
    let (neg, cs) = match cs.first() {
        Some('-') => (true, &cs[1..]),
        Some('+') => (false, &cs[1..]),
        _ => (false, &cs[..]),
    };
    let mut v: i128 = 0;
    let mut big = false;
    for c in cs.iter().take_while(|c| c.is_ascii_digit()) {
        v = v * 10 + (*c as i128 - '0' as i128);
        if v > (1i128 << 64) {
            big = true;
            v = 1i128 << 64;
        }
    }
    let i = if neg { -v } else { v };
    if big || i > i64::MAX as i128 || i < i64::MIN as i128 { None } else { Some(i) }
}

/// Correctly rounded m × 10^e (Lean `Float.ofScientific`).
fn of_scientific(digits: &str, e: i64) -> f64 {
    format!("{}e{}", digits, e).parse::<f64>().unwrap_or(f64::INFINITY)
}

fn strtod_dec(cs: &[char], neg: bool) -> Option<f64> {
    let sgn = |x: f64| if neg { -x } else { x };
    let ni = cs.iter().take_while(|c| c.is_ascii_digit()).count();
    let ip = &cs[..ni];
    let r1 = &cs[ni..];
    let (fp, r2): (&[char], &[char]) = match r1.first() {
        Some('.') => {
            let r = &r1[1..];
            let nf = r.iter().take_while(|c| c.is_ascii_digit()).count();
            (&r[..nf], &r[nf..])
        }
        _ => (&[], r1),
    };
    if ip.is_empty() && fp.is_empty() {
        return Some(sgn(0.0));
    }
    let ex: i128 = match r2.first() {
        Some(&c) if c == 'e' || c == 'E' => {
            let r = &r2[1..];
            let (en, r) = match r.first() {
                Some('-') => (true, &r[1..]),
                Some('+') => (false, &r[1..]),
                _ => (false, r),
            };
            let ed: Vec<char> = r.iter().take_while(|c| c.is_ascii_digit()).cloned().collect();
            if ed.is_empty() {
                0
            } else {
                let mut v: i128 = 0;
                for c in ed {
                    v = v.saturating_mul(10).saturating_add(c as i128 - '0' as i128);
                }
                if en { -v } else { v }
            }
        }
        _ => 0,
    };
    let all: String = ip.iter().chain(fp.iter()).collect();
    let m_digits = all.trim_start_matches('0');
    let m_zero = m_digits.is_empty();
    let e: i128 = ex - fp.len() as i128;
    let mag: i128 = e + if m_zero { 1 } else { m_digits.len() as i128 };
    if !m_zero && (mag > 330 || mag < -360) {
        return None;
    }
    let x = if m_zero { 0.0 } else { of_scientific(m_digits, e as i64) };
    if !m_zero && (x.is_infinite() || x.abs() < 2.2250738585072014e-308) {
        return None;
    }
    Some(sgn(x))
}

/// musl `scalbn` (C `scalbn`, Lean `Float.scaleB`).
pub fn scalbn(x: f64, n: i128) -> f64 {
    let mut n: i64 = n.clamp(-100000, 100000) as i64;
    let mut y = x;
    let p1023 = f64::from_bits(0x7fe0000000000000);
    let pm1022 = f64::from_bits(0x0010000000000000);
    let p53 = f64::from_bits(0x4340000000000000);
    if n > 1023 {
        y *= p1023;
        n -= 1023;
        if n > 1023 {
            y *= p1023;
            n -= 1023;
            if n > 1023 {
                n = 1023;
            }
        }
    } else if n < -1022 {
        y *= pm1022 * p53;
        n += 1022 - 53;
        if n < -1022 {
            y *= pm1022 * p53;
            n += 1022 - 53;
            if n < -1022 {
                n = -1022;
            }
        }
    }
    y * f64::from_bits(((0x3ff + n) as u64) << 52)
}

/// C's `strtod(s, NULL)` (Lean `strtod`).
pub fn strtod(t: &str) -> Option<f64> {
    let cs: Vec<char> = t.chars().skip_while(|c| c_space(*c)).collect();
    let (neg, cs) = match cs.first() {
        Some('-') => (true, &cs[1..]),
        Some('+') => (false, &cs[1..]),
        _ => (false, &cs[..]),
    };
    let sgn = |x: f64| if neg { -x } else { x };
    let low: String = cs.iter().take(8).map(|c| c.to_ascii_lowercase()).collect();
    if low.starts_with("inf") {
        return Some(sgn(f64::INFINITY));
    }
    if low.starts_with("nan") {
        return Some(sgn(f64::from_bits(0xfff8000000000000)));
    }
    let hexv = |c: char| c.to_digit(16).filter(|_| c.is_ascii_hexdigit());
    if cs.len() >= 2 && cs[0] == '0' && (cs[1] == 'x' || cs[1] == 'X') {
        let rest = &cs[2..];
        let ok = rest.first().map(|c| hexv(*c).is_some()) == Some(true)
            || (rest.first() == Some(&'.') && rest.get(1).map(|c| hexv(*c).is_some()) == Some(true));
        if ok {
            let ni = rest.iter().take_while(|c| hexv(**c).is_some()).count();
            let ip = &rest[..ni];
            let r1 = &rest[ni..];
            let (fp, r2): (&[char], &[char]) = match r1.first() {
                Some('.') => {
                    let r = &r1[1..];
                    let nf = r.iter().take_while(|c| hexv(**c).is_some()).count();
                    (&r[..nf], &r[nf..])
                }
                _ => (&[], r1),
            };
            let ex: i128 = match r2.first() {
                Some(&c) if c == 'p' || c == 'P' => {
                    let r = &r2[1..];
                    let (en, r) = match r.first() {
                        Some('-') => (true, &r[1..]),
                        Some('+') => (false, &r[1..]),
                        _ => (false, r),
                    };
                    let ed: Vec<char> = r.iter().take_while(|c| c.is_ascii_digit()).cloned().collect();
                    if ed.is_empty() {
                        0
                    } else {
                        let mut v: i128 = 0;
                        for c in ed {
                            v = v.saturating_mul(10).saturating_add(c as i128 - '0' as i128);
                        }
                        if en { -v } else { v }
                    }
                }
                _ => 0,
            };
            let mut m = BigU::from_u64(0);
            for c in ip.iter().chain(fp.iter()) {
                m.mul_small(16);
                m.add_small(hexv(*c).unwrap());
            }
            let mzero = m.0.iter().all(|x| *x == 0);
            let x = if mzero {
                0.0
            } else {
                let mf: f64 = m.to_dec().parse().unwrap_or(f64::INFINITY);
                scalbn(mf, ex - 4 * fp.len() as i128)
            };
            if !mzero && (x.is_infinite() || x.abs() < 2.2250738585072014e-308) {
                return None;
            }
            return Some(sgn(x));
        }
    }
    strtod_dec(cs, neg)
}

/// `minMax`.
pub fn min_max(is_min: bool, args: &[Sym]) -> Option<Sym> {
    if !args.iter().all(|a| a.num().is_some()) {
        return None;
    }
    if args.iter().all(|a| matches!(a, Sym::Int(_))) {
        let is: Vec<i128> = args.iter().filter_map(|a| a.as_int()).collect();
        match is.split_first() {
            None => Some(Sym::int(0)),
            Some((i, r)) => Some(Sym::int(r.iter().fold(*i, |m, x| if if is_min { *x < m } else { *x > m } { *x } else { m }))),
        }
    } else {
        let fs: Vec<f64> = args.iter().filter_map(|a| a.num()).collect();
        match fs.split_first() {
            None => Some(Sym::int(0)),
            Some((x, r)) => Some(Sym::of_float(r.iter().fold(*x, |m, y| if if is_min { *y < m } else { *y > m } { *y } else { m }))),
        }
    }
}

/// `applyFn2`.
pub fn apply_fn2(f: &str, args: &[Sym]) -> Option<Sym> {
    let all_num = args.iter().all(|a| a.num().is_some());
    match (f, args) {
        ("int", [Sym::Str(t)]) => strtoll(t).map(Sym::int),
        ("float", [Sym::Str(t)]) => strtod(t).map(Sym::of_float),
        ("min", _) => min_max(true, args),
        ("max", _) => min_max(false, args),
        ("ifeq", [a, b, c, d]) => Some(if a == b { c.clone() } else { d.clone() }),
        ("ifeq", [a, b, c]) => if a == b { Some(c.clone()) } else { None },
        ("strlen", [Sym::Id(_)]) => None,
        ("strlen", [a]) => Some(Sym::int(plain(a).len() as i128)),
        ("string", [Sym::Float(x)]) => Some(Sym::Str(crate::sym::IStr::from(fixed_str_bits(*x, 17)))),
        ("string", [Sym::Id(_)]) => None,
        ("string", [a]) => Some(Sym::Str(crate::sym::IStr::from(plain(a)))),
        ("trim", [Sym::Str(t)]) => {
            let ws = |c: char| c == ' ' || c == '\t' || c == '\n';
            Some(Sym::Str(crate::sym::IStr::from(t.trim_matches(ws).to_string())))
        }
        ("capitalize-symbol", [Sym::Str(t)]) => {
            let mut cs = t.chars();
            Some(Sym::Str(match cs.next() {
                Some(c) => crate::sym::IStr::from(c.to_ascii_uppercase().to_string() + cs.as_str()),
                None => crate::sym::IStr::default(),
            }))
        }
        ("round-off", [n, m]) => {
            let nv = n.num().unwrap_or(0.0);
            match m {
                Sym::Float(mb) => real(round_off_f(nv, f64::from_bits(*mb))),
                Sym::Int(mi) => round_off_i(f_to_int(nv), mi.get()).map(Sym::int),
                _ => None,
            }
        }
        ("round-off-heading", [n, m]) => {
            let nv = n.num().unwrap_or(0.0);
            match m {
                Sym::Float(mb) => real(norm_heading_f(round_off_f(nv, f64::from_bits(*mb)))),
                Sym::Int(mi) => round_off_i(f_to_int(nv), mi.get()).map(|x| Sym::int(norm_heading_i(x))),
                _ => None,
            }
        }
        ("compute-heading", [a, b, c, d]) => {
            if !all_num {
                return None;
            }
            match (as_int(a), as_int(b), as_int(c), as_int(d)) {
                (Some(x1), Some(y1), Some(x2), Some(y2)) => Some(Sym::int(heading_to_point(x1, y1, x2, y2))),
                _ => None,
            }
        }
        ("extrapolate-x-position", [Sym::Int(x), Sym::Int(h), Sym::Int(v), Sym::Int(t)]) => {
            Some(Sym::int(extrapolate(x.get(), h.get(), v.get(), t.get(), true)))
        }
        ("extrapolate-y-position", [Sym::Int(y), Sym::Int(h), Sym::Int(v), Sym::Int(t)]) => {
            Some(Sym::int(-extrapolate(-y.get(), h.get(), v.get(), t.get(), false)))
        }
        ("haversine", [a, b, c, d]) => match (a.num(), b.num(), c.num(), d.num()) {
            (Some(w), Some(x), Some(y), Some(z)) => real(haversine(w, x, y, z)),
            _ => None,
        },
        ("compute-dice-probability", [a, b, c, Sym::Str(pr)]) => match (as_int(a), as_int(b), as_int(c)) {
            (Some(d), Some(sd), Some(ct)) => dice_prob(d, sd, ct, pr).and_then(real),
            _ => None,
        },
        _ => None,
    }
}

/// What the functions that read the agent's state see (Lean `RhsCtx`).
pub trait RhsCtx {
    /// An identifier's slots, most recent first, each with its values, most recent first.
    fn slots(&self, _n: u64) -> Vec<(Sym, Vec<Sym>)> {
        vec![]
    }
    fn dc(&self) -> u64 {
        0
    }
    fn known(&self, _t: &str) -> bool {
        false
    }
    fn lti(&self, _n: u64) -> Option<u64> {
        None
    }
}

/// The empty context.
pub struct NoCtx;
impl RhsCtx for NoCtx {}

/// What the functions change (Lean `RState`).
#[derive(Clone, Debug)]
pub struct RState {
    pub rng: Mt,
    pub mcs: u64,
    pub made: Vec<String>,
    /// Messages Soar's right-hand-side functions print, as values to print in turn; a
    /// leading `\u{1}` stands for Soar's `%e` (a newline unless at the start of a line).
    pub msgs: Vec<Vec<Sym>>,
}

impl RState {
    pub fn new(rng: Mt) -> RState {
        RState { rng, mcs: 1, made: vec![], msgs: vec![] }
    }
}

/// `RState.canon`: a real result as the symbol table gives it back (zero is 0.0; NaN is the
/// x86-64 default NaN).
pub fn canon(v: Option<Sym>) -> Option<Sym> {
    match v {
        Some(Sym::Float(b)) => {
            let x = f64::from_bits(b);
            if x.is_nan() {
                Some(Sym::Float(0xfff8000000000000))
            } else {
                Some(Sym::of_float(x))
            }
        }
        v => v,
    }
}

fn values_of(ctx: &dyn RhsCtx, v: &Sym, attr: &Sym) -> Vec<Sym> {
    match v {
        Sym::Id(n) => ctx.slots(*n).into_iter().find(|(a, _)| a == attr).map(|(_, vs)| vs).unwrap_or_default(),
        _ => vec![],
    }
}

/// `RhsCtx.setValues`.
fn set_values(ctx: &dyn RhsCtx, args: &[Sym]) -> Option<Vec<Sym>> {
    match args {
        [Sym::Id(n), a, rest @ ..] => {
            let l1 = values_of(ctx, &Sym::Id(*n), a);
            Some(match rest {
                [] => l1,
                [b, rest2 @ ..] => {
                    let l2: Vec<Sym> = l1.iter().flat_map(|v| values_of(ctx, v, b)).collect();
                    match rest2 {
                        [] => l2,
                        [c, ..] => l2.iter().flat_map(|v| values_of(ctx, v, c)).collect(),
                    }
                }
            })
        }
        [Sym::Id(_)] => Some(vec![]),
        _ => None,
    }
}

/// `sumProduct`.
fn sum_product(op: fn(i128, i128) -> i128, fop: fn(f64, f64) -> f64, unit: i128, vs: &[Sym]) -> Option<Sym> {
    let mut acc: (i128, f64, bool) = (unit, 0.0, false);
    for v in vs {
        let (i, f, fl) = acc;
        acc = match v {
            Sym::Int(x) => {
                if fl {
                    (i, fop(f, x.get() as f64), true)
                } else {
                    (wrap64(op(i, x.get())), f, false)
                }
            }
            Sym::Float(b) => (i, fop(if fl { f } else { i as f64 }, f64::from_bits(*b)), true),
            _ => return None,
        };
    }
    let (i, f, fl) = acc;
    Some(if fl { Sym::of_float(f) } else { Sym::int(i) })
}

/// `applyCtxFn`: `None` when `f` is not one of these functions or its arguments do not fit.
pub fn apply_ctx_fn(ctx: &dyn RhsCtx, f: &str, args: &[Sym], st: &mut RState) -> Option<Option<Sym>> {
    let nan = Sym::str("NaN");
    let set_err = Sym::str("ERROR: First parameter needs to be an identifier.");
    let nums = |vs: &[Sym]| -> Vec<f64> { vs.iter().filter_map(|v| v.num()).collect() };
    let fmin = |x: f64, r: &[f64]| r.iter().fold(x, |m, y| if *y < m { *y } else { m });
    let fmax = |x: f64, r: &[f64]| r.iter().fold(x, |m, y| if *y > m { *y } else { m });
    let set_fn = |g: &dyn Fn(&[f64]) -> Sym| -> Option<Option<Sym>> {
        Some(Some(match set_values(ctx, args) {
            Some(vs) => {
                let xs = nums(&vs);
                if xs.is_empty() { nan.clone() } else { g(&xs) }
            }
            None => set_err.clone(),
        }))
    };
    match (f, args) {
        ("dc", []) => Some(Some(Sym::int(ctx.dc() as i128))),
        ("@", [x]) => {
            let r = match x {
                Sym::Id(n) => ctx.lti(*n).map(|l| Sym::int(l as i128)),
                _ => None,
            };
            if r.is_none() {
                st.msgs.push(msg(true, "Error: ", Some(x), " is not linked to a semantic identifier.\n"));
            }
            Some(r)
        }
        ("size", [Sym::Id(n)]) => Some(Some(Sym::int(ctx.slots(*n).iter().map(|(_, vs)| vs.len() as i128).sum()))),
        ("size", [_]) => Some(None),
        ("sum", [Sym::Id(n)]) => {
            let vs: Vec<Sym> = ctx.slots(*n).into_iter().flat_map(|(_, v)| v).collect();
            Some(sum_product(|a, b| a + b, |a, b| a + b, 0, &vs))
        }
        ("product", [Sym::Id(n)]) => {
            let vs: Vec<Sym> = ctx.slots(*n).into_iter().flat_map(|(_, v)| v).collect();
            Some(sum_product(|a, b| a * b, |a, b| a * b, 1, &vs))
        }
        ("set-count", _) => Some(Some(match set_values(ctx, args) {
            Some(vs) => Sym::int(vs.len() as i128),
            None => set_err,
        })),
        ("set-sum", _) => set_fn(&|xs| Sym::of_float(xs.iter().fold(0.0, |a, b| a + b))),
        ("set-multiply", _) => set_fn(&|xs| Sym::of_float(xs.iter().fold(1.0, |a, b| a * b))),
        ("set-min", _) => set_fn(&|xs| Sym::of_float(fmin(xs[0], &xs[1..]))),
        ("set-max", _) => set_fn(&|xs| Sym::of_float(fmax(xs[0], &xs[1..]))),
        ("set-range", _) => set_fn(&|xs| Sym::of_float(fmax(xs[0], &xs[1..]) - fmin(xs[0], &xs[1..]))),
        ("set-mean", _) => set_fn(&|xs| Sym::of_float(xs.iter().fold(0.0, |a, b| a + b) / xs.len() as f64)),
        ("set-stdev", _) => set_fn(&|xs| {
            let mean = xs.iter().fold(0.0, |a, b| a + b) / xs.len() as f64;
            let ss = xs.iter().fold(0.0, |a, x| a + (x - mean) * (x - mean));
            Sym::of_float((ss / xs.len() as f64).sqrt())
        }),
        ("select-point-closest-to-vector", [Sym::Int(x), Sym::Int(y), Sym::Int(h), Sym::Id(pts)]) => {
            let ps: Vec<Sym> = ctx.slots(*pts).into_iter().flat_map(|(_, v)| v).collect();
            let point_of = |p: &Sym| -> Option<(i128, i128, String)> {
                let px = values_of(ctx, p, &Sym::str("x")).first().and_then(as_int)?;
                let py = values_of(ctx, p, &Sym::str("y")).first().and_then(as_int)?;
                let pid = values_of(ctx, p, &Sym::str("id")).first().cloned()?;
                if !p.is_id() {
                    return None;
                }
                Some((px, -py, plain(&pid)))
            };
            let pts2: Option<Vec<_>> = ps.iter().map(point_of).collect();
            let Some(pts2) = pts2 else { return Some(None) };
            let (sx, sy) = (x.get(), -y.get());
            let angle = |p: &(i128, i128, String)| {
                let d = ((p.1 - sy) as f64).atan2((p.0 - sx) as f64) * 180.0 / PI_SOAR;
                let d = 90.0 - d;
                if d < 0.0 { d + 360.0 } else { d }
            };
            let adiff = |a: f64| {
                let d = (h.get() as f64 - a).abs();
                if d > 180.0 { 360.0 - d } else { d }
            };
            let dist = |p: &(i128, i128, String)| {
                let dx = wrap64(p.0 - sx) as f64;
                let dy = wrap64(p.1 - sy) as f64;
                (dx * dx + dy * dy).sqrt()
            };
            let mut md = f64::INFINITY;
            let mut best: (i128, i128, String) = (1000, 1000, "no_valid_point".into());
            for p in &pts2 {
                let ad = adiff(angle(p));
                if ad < md {
                    md = ad;
                    best = p.clone();
                }
                if ad == md && dist(p) < dist(&best) {
                    md = ad;
                    best = p.clone();
                }
            }
            Some(Some(Sym::Str(crate::sym::IStr::from(best.2))))
        }
        ("make-constant-symbol", _) => {
            let pre: String = if args.is_empty() { "constant".into() } else { args.iter().map(plain).collect() };
            let exists = |t: &str, st: &RState| ctx.known(t) || st.made.iter().any(|m| m == t);
            if args.is_empty() && !exists(&pre, st) {
                st.made.insert(0, pre.clone());
                return Some(Some(Sym::Str(crate::sym::IStr::from(pre))));
            }
            let mut k = st.mcs;
            for _ in 0..100000 {
                if exists(&format!("{}{}", pre, k), st) {
                    k += 1;
                } else {
                    break;
                }
            }
            let t = format!("{}{}", pre, k);
            st.mcs = k + 1;
            st.made.insert(0, t.clone());
            Some(Some(Sym::Str(crate::sym::IStr::from(t))))
        }
        ("timestamp", []) => Some(Some(Sym::str("1970-01-01 00:00:00.000"))),
        ("accept", []) => Some(None),
        _ => None,
    }
}

/// `applyRandFn`.
pub fn apply_rand_fn(f: &str, args: &[Sym], r: &mut Mt) -> Option<Option<Sym>> {
    match (f, args) {
        ("rand-int", []) => Some(Some(Sym::int(r.rand_int() as i128))),
        ("rand-int", [a, ..]) => {
            let n: Option<i128> = match a {
                Sym::Int(i) => Some(i.get()),
                Sym::Float(_) => a.num().map(|v| if v < 0.0 { -to_u64i(-v) } else { to_u64i(v) }),
                _ => None,
            };
            match n {
                None => Some(None),
                Some(n) if n > 0 => Some(Some(Sym::int(r.rand_int_n(n as u32) as i128))),
                Some(_) => Some(Some(Sym::int(r.rand_int() as i128))),
            }
        }
        ("rand-float", []) => Some(Some(Sym::of_float(r.rand()))),
        ("rand-float", [a, ..]) => match a.num() {
            Some(v) => {
                let x = r.rand();
                Some(Some(Sym::of_float(if v > 0.0 { x * v } else { x })))
            }
            None => Some(None),
        },
        _ => None,
    }
}

/// Variable bindings (Lean `Binding`): the first binding of a name counts.
pub type Binding = Vec<(String, Sym)>;

pub fn binding_get<'a>(b: &'a [(String, Sym)], v: &str) -> Option<&'a Sym> {
    b.iter().find(|(n, _)| n == v).map(|(_, s)| s)
}

/// `RVal.eval`: without the agent's state.
pub fn eval(b: &[(String, Sym)], fresh: &[(String, u64)], r: &RVal) -> Option<Sym> {
    match r {
        RVal::Var(v) => match binding_get(b, v) {
            Some(x) => Some(x.clone()),
            None => fresh.iter().find(|(n, _)| n == v).map(|(_, k)| Sym::Id(*k)),
        },
        RVal::Sym(x) => Some(x.clone()),
        RVal::Call(f, args) => {
            let mut vs = Vec::with_capacity(args.len());
            for a in args {
                vs.push(eval(b, fresh, a)?);
            }
            apply_fn(f, &vs).or_else(|| apply_fn2(f, &vs))
        }
    }
}

/// `RVal.evalR`: with the agent's state; arguments left to right, all evaluated.
pub fn eval_r(ctx: &dyn RhsCtx, b: &[(String, Sym)], fresh: &[(String, u64)], r: &RVal, st: &mut RState) -> Option<Sym> {
    match r {
        RVal::Call(f, args) => {
            let mut vs: Option<Vec<Sym>> = Some(Vec::with_capacity(args.len()));
            for a in args {
                let v = eval_r(ctx, b, fresh, a, st);
                vs = match (vs, v) {
                    (Some(mut l), Some(x)) => {
                        l.push(x);
                        Some(l)
                    }
                    _ => None,
                };
            }
            let vs = vs?;
            if let Some(m) = soar_fn_msg(ctx, f, &vs) {
                st.msgs.push(m);
            }
            let v = match apply_rand_fn(f, &vs, &mut st.rng) {
                Some(v) => v,
                None => match apply_ctx_fn(ctx, f, &vs, st) {
                    Some(v) => v,
                    None => apply_fn(f, &vs).or_else(|| apply_fn2(f, &vs)),
                },
            };
            canon(v)
        }
        x => eval(b, fresh, x),
    }
}

/// `RVal.vars`.
pub fn rval_vars(r: &RVal) -> Vec<String> {
    match r {
        RVal::Var(v) => vec![v.clone()],
        RVal::Sym(_) => vec![],
        RVal::Call(_, args) => args.iter().flat_map(rval_vars).collect(),
    }
}

/// `actionVars`.
pub fn action_vars(a: &Action) -> Vec<String> {
    match a {
        Action::Make(i, a, v) | Action::Remove(i, a, v) => {
            let mut o = vec![i.clone()];
            o.extend(rval_vars(a));
            o.extend(rval_vars(v));
            o
        }
        Action::Pref(s, o, _, o2, _) => {
            let mut out = vec![s.clone()];
            out.extend(rval_vars(o));
            if let Some(o2) = o2 {
                out.extend(rval_vars(o2));
            }
            out
        }
        Action::Halt | Action::Cmd(_) => vec![],
        Action::Write(vs) => vs.iter().flat_map(rval_vars).collect(),
    }
}

// ---------------------------------------------------------------- Soar's messages

/// A symbol in a message, as `%y` prints it (rereadable; identifiers are named by the
/// command line).
fn msg_sym(y: &Sym) -> Sym {
    match y {
        Sym::Id(_) => y.clone(),
        x => Sym::Str(crate::sym::IStr::from(x.to_soar())),
    }
}

/// A message: `\u{5}` marks Soar's plain `printa`, `\u{1}` its `%e` (a newline unless at the
/// start of a line).
fn msg(e: bool, pre: &str, y: Option<&Sym>, post: &str) -> Vec<Sym> {
    let mut v = vec![Sym::Str(crate::sym::IStr::from(format!("{}{}", if e { '\u{1}' } else { '\u{5}' }, pre)))];
    if let Some(y) = y {
        v.push(msg_sym(y));
        v.push(Sym::Str(crate::sym::IStr::from(post.to_string())));
    }
    v
}

/// The message Soar 9.6.6's right-hand-side function `f` prints for these arguments
/// (rhs_functions_math.cpp, rhs_functions.cpp), if any. soar-lean leaves these out; Rust prints
/// them (John, 2026-12-10). Functions with a fixed number of arguments are checked by the
/// parser, so only their argument types are tested here.
pub fn soar_fn_msg(ctx: &dyn RhsCtx, f: &str, args: &[Sym]) -> Option<Vec<Sym>> {
    let is_num = |y: &Sym| matches!(y, Sym::Int(_) | Sym::Float(_));
    let non_num = || args.iter().find(|y| !is_num(y));
    let zero = |y: &Sym| match y {
        Sym::Int(i) => *i == 0,
        Sym::Float(b) => f64::from_bits(*b) == 0.0,
        _ => false,
    };
    let plain = |s: &str| Some(msg(false, s, None, ""));
    let with = |pre: &str, y: &Sym, post: &str| Some(msg(false, pre, Some(y), post));
    match f {
        "+" | "*" | "min" | "max" => non_num().and_then(|y| with("Error: non-number (", y, &format!(") passed to {} function\n", f))),
        "-" | "/" => {
            if args.is_empty() {
                return plain(&format!("Error: '{}' function called with no arguments\n", f));
            }
            if let Some(y) = non_num() {
                return with("Error: non-number (", y, &format!(") passed to {} function\n", f));
            }
            let z = if args.len() == 1 { zero(&args[0]) } else { args[1..].iter().any(zero) };
            if f == "/" && z {
                return plain("Error: attempt to divide ('/') by zero.\n");
            }
            None
        }
        "div" | "mod" => {
            if let Some(y) = args.iter().find(|y| !matches!(y, Sym::Int(_))) {
                return with("Error: non-integer (", y, &format!(") passed to {} function\n", f));
            }
            if args.get(1).is_some_and(zero) {
                return plain(&format!("Error: attempt to divide ('{}') by zero.\n", f));
            }
            None
        }
        "size" | "sum" | "product" => match args.first() {
            Some(Sym::Id(n)) => {
                if f == "size" {
                    return None;
                }
                for (_, vs) in ctx.slots(*n) {
                    if let Some(y) = vs.iter().find(|y| !is_num(y)) {
                        return with("Error: non-number (", y, &format!(") passed to {} function\n", f));
                    }
                }
                None
            }
            Some(y) => with("Error: non-symbol (", y, &format!(") passed to {} function\n", f)),
            None => None,
        },
        "sin" | "cos" | "sqrt" | "abs" => match args.first() {
            Some(y) if !is_num(y) => with(&format!("Error: '{}' function called with non-numeric argument ", f), y, "\n"),
            _ => None,
        },
        "atan2" => non_num().and_then(|y| with("Error: non-number (", y, ") passed to atan2\n")),
        "int" | "float" => match args.first() {
            Some(y @ Sym::Id(_)) => with("Error: identifier (", y, &format!(") passed to '{}' RHS function.\n", f)),
            Some(y @ Sym::Str(t)) => {
                let bad = if f == "int" {
                    strtoll(t).is_none()
                } else {
                    strtod(t).is_none_or(|x| x.is_infinite() && !t.to_ascii_lowercase().contains("inf"))
                };
                if bad {
                    let w = if f == "int" { "integer" } else { "float" };
                    with(&format!("Error: bad {} (", w), y, &format!(") given to '{}' RHS function\n", f))
                } else {
                    None
                }
            }
            _ => None,
        },
        "compute-heading" | "compute-range" => non_num().and_then(|y| with("Error: non-number (", y, &format!(") passed to - {}\n", f))),
        "extrapolate-x-position" | "extrapolate-y-position" => args
            .iter()
            .find(|y| !matches!(y, Sym::Int(_)))
            .and_then(|y| with("Error: non int(", y, &format!(") passed to {} function.\n", f))),
        "haversine" => non_num().and_then(|y| with("Error: non int/float (", y, ") passed to haversine function.\n")),
        "rand-int" | "rand-float" => match args.first() {
            Some(y) if !is_num(y) => with("Error: non-number (", y, &format!(") passed to - {}\n", f)),
            _ => None,
        },
        "compute-dice-probability" => {
            for (y, w) in args.iter().zip(["dice", "sides", "count"]) {
                if !is_num(y) {
                    return with("Error: non-number (", y, &format!(") passed as '{}' to - compute-dice-probability\n", w));
                }
            }
            match args.get(3) {
                Some(Sym::Str(t)) if ["eq", "ne", "lt", "gt", "le", "ge"].contains(&t.as_str()) => None,
                Some(y @ Sym::Str(_)) => with("Error: invalid string (", y, ") passed as 'pred' to - compute-dice-probability\n"),
                Some(y) => with("Error: non-string (", y, ") passed as 'pred' to - compute-dice-probability\n"),
                None => None,
            }
        }
        "select-point-closest-to-vector" => {
            if let Some(y) = args.iter().take(3).find(|y| !matches!(y, Sym::Int(_))) {
                return with("Error: non int (", y, ") passed to select-point-closest-to-vector function.\n");
            }
            match args.get(3) {
                // (the 9.6.6 release prints none of the source's per-point messages in our
                // probes; left out)
                Some(Sym::Id(_)) => None,
                Some(y) => with("Error: non-symbol (", y, ") passed to select-point-closest-to-vector function for points\n"),
                None => None,
            }
        }
        "capitalize-symbol" => match args.first() {
            Some(y) if !matches!(y, Sym::Str(_)) => Some(msg(true, "Error: non-symbol (", Some(y), ") passed to capitalize-symbol function.\n")),
            _ => None,
        },
        "trim" => match args.first() {
            Some(y) if !matches!(y, Sym::Str(_)) => Some(msg(true, "Error: non-symbol (", Some(y), ") passed to 'trim' function.\n")),
            _ => None,
        },
        _ => None,
    }
}
