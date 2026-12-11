//! SVS geometry (Soar 9.6.6 `SVS/src/mat.h`, `mat.cpp`): 3-vectors, affine transforms and
//! bounding boxes in double precision, with Eigen 3.4's order of floating-point operations
//! (as compiled for Soar 9.6.6 with `g++ -O3`, x86-64; see the specification's
//! `Soar/SVS/Geom.lean`):
//! a dot product and each row of `M * v` is `(x0 + x1) + x2`; in the product of two affine
//! transforms rows 0 and 1 of the linear part are summed `(x0 + x1) + x2` and row 2
//! `x0 + (x1 + x2)`.

#[derive(Clone, Copy, Debug, Default)]
pub struct V3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl PartialEq for V3 {
    fn eq(&self, b: &V3) -> bool {
        self.x == b.x && self.y == b.y && self.z == b.z
    }
}

impl V3 {
    pub const ZERO: V3 = V3 { x: 0.0, y: 0.0, z: 0.0 };
    pub const ONE: V3 = V3 { x: 1.0, y: 1.0, z: 1.0 };
    pub fn new(x: f64, y: f64, z: f64) -> V3 {
        V3 { x, y, z }
    }
    pub fn get(&self, i: usize) -> f64 {
        match i {
            0 => self.x,
            1 => self.y,
            _ => self.z,
        }
    }
    pub fn set(mut self, i: usize, a: f64) -> V3 {
        match i {
            0 => self.x = a,
            1 => self.y = a,
            _ => self.z = a,
        }
        self
    }
    pub fn add(self, b: V3) -> V3 {
        V3::new(self.x + b.x, self.y + b.y, self.z + b.z)
    }
    pub fn sub(self, b: V3) -> V3 {
        V3::new(self.x - b.x, self.y - b.y, self.z - b.z)
    }
    pub fn smul(k: f64, a: V3) -> V3 {
        V3::new(k * a.x, k * a.y, k * a.z)
    }
    pub fn sdiv(self, k: f64) -> V3 {
        V3::new(self.x / k, self.y / k, self.z / k)
    }
    pub fn dot(self, b: V3) -> f64 {
        (self.x * b.x + self.y * b.y) + self.z * b.z
    }
    pub fn sq_norm(self) -> f64 {
        (self.x * self.x + self.y * self.y) + self.z * self.z
    }
    pub fn norm(self) -> f64 {
        self.sq_norm().sqrt()
    }
    /// Eigen's `normalized`: unchanged if the squared norm is not positive.
    pub fn normalized(self) -> V3 {
        let n = self.sq_norm();
        if n > 0.0 {
            self.sdiv(n.sqrt())
        } else {
            self
        }
    }
}

/// A 3x3 matrix, by rows.
#[derive(Clone, Copy, Debug, Default)]
pub struct M3 {
    pub r: [V3; 3],
}

impl M3 {
    pub const IDENT: M3 = M3 { r: [V3 { x: 1.0, y: 0.0, z: 0.0 }, V3 { x: 0.0, y: 1.0, z: 0.0 }, V3 { x: 0.0, y: 0.0, z: 1.0 }] };
    pub fn col(&self, j: usize) -> V3 {
        V3::new(self.r[0].get(j), self.r[1].get(j), self.r[2].get(j))
    }
    fn row_p(a: V3, m: &M3) -> V3 {
        let f = |j: usize| {
            let c = m.col(j);
            (a.x * c.x + a.y * c.y) + a.z * c.z
        };
        V3::new(f(0), f(1), f(2))
    }
    fn row_s(a: V3, m: &M3) -> V3 {
        let f = |j: usize| {
            let c = m.col(j);
            a.x * c.x + (a.y * c.y + a.z * c.z)
        };
        V3::new(f(0), f(1), f(2))
    }
    /// The product of two linear parts inside a transform product.
    pub fn mul_t(&self, b: &M3) -> M3 {
        M3 { r: [Self::row_p(self.r[0], b), Self::row_p(self.r[1], b), Self::row_s(self.r[2], b)] }
    }
    /// `Transform::rotate` (packet order).
    pub fn mul_r(&self, b: &M3) -> M3 {
        M3 { r: [Self::row_p(self.r[0], b), Self::row_p(self.r[1], b), Self::row_p(self.r[2], b)] }
    }
    pub fn apply(&self, v: V3) -> V3 {
        V3::new(self.r[0].dot(v), self.r[1].dot(v), self.r[2].dot(v))
    }
    pub fn apply_t(&self, v: V3) -> V3 {
        let r2 = self.r[2];
        V3::new(self.r[0].dot(v), self.r[1].dot(v), r2.x * v.x + (r2.y * v.y + r2.z * v.z))
    }
    pub fn scale_cols(&self, s: V3) -> M3 {
        let f = |r: V3| V3::new(r.x * s.x, r.y * s.y, r.z * s.z);
        M3 { r: [f(self.r[0]), f(self.r[1]), f(self.r[2])] }
    }
}

/// Eigen's `AngleAxisd(angle, axis).toRotationMatrix()` for a unit axis.
pub fn angle_axis(ang: f64, ax: V3) -> M3 {
    let s = ang.sin();
    let c = ang.cos();
    let sa = V3::smul(s, ax);
    let ca = V3::smul(1.0 - c, ax);
    let t01 = ca.x * ax.y;
    let t02 = ca.x * ax.z;
    let t12 = ca.y * ax.z;
    M3 {
        r: [
            V3::new(ca.x * ax.x + c, t01 - sa.z, t02 + sa.y),
            V3::new(t01 + sa.z, ca.y * ax.y + c, t12 - sa.x),
            V3::new(t02 - sa.y, t12 + sa.x, ca.z * ax.z + c),
        ],
    }
}

/// An affine transform (`transform3`).
#[derive(Clone, Copy, Debug, Default)]
pub struct Xf {
    pub lin: M3,
    pub tr: V3,
}

impl Xf {
    /// `transform3(p, r, s)`.
    pub fn of_prs(p: V3, r: V3, s: V3) -> Xf {
        let rz = angle_axis(r.z, V3::new(0.0, 0.0, 1.0));
        let ry = angle_axis(r.y, V3::new(0.0, 1.0, 0.0));
        let rx = angle_axis(r.x, V3::new(1.0, 0.0, 0.0));
        let l = rz.mul_r(&ry).mul_r(&rx).scale_cols(s);
        Xf { lin: l, tr: V3::ZERO.add(p) }
    }
    pub fn mul(&self, b: &Xf) -> Xf {
        Xf { lin: self.lin.mul_t(&b.lin), tr: self.lin.apply_t(b.tr).add(self.tr) }
    }
    pub fn apply(&self, v: V3) -> V3 {
        self.tr.add(self.lin.apply(v))
    }
}

/// An axis-aligned bounding box.
#[derive(Clone, Copy, Debug, Default)]
pub struct BBox {
    pub lo: V3,
    pub hi: V3,
}

impl PartialEq for BBox {
    fn eq(&self, b: &BBox) -> bool {
        self.lo == b.lo && self.hi == b.hi
    }
}

impl BBox {
    pub fn of_point(v: V3) -> BBox {
        BBox { lo: v, hi: v }
    }
    pub fn incl(mut self, v: V3) -> BBox {
        for d in 0..3 {
            if v.get(d) < self.lo.get(d) {
                self.lo = self.lo.set(d, v.get(d));
            }
            if v.get(d) > self.hi.get(d) {
                self.hi = self.hi.set(d, v.get(d));
            }
        }
        self
    }
    pub fn of_points(ps: &[V3]) -> BBox {
        match ps.split_first() {
            None => BBox::default(),
            Some((p, rest)) => rest.iter().fold(BBox::of_point(*p), |b, &v| b.incl(v)),
        }
    }
    pub fn incl_box(self, b: BBox) -> BBox {
        self.incl(b.lo).incl(b.hi)
    }
    pub fn intersects(&self, b: &BBox) -> bool {
        (0..3).all(|d| !(self.hi.get(d) < b.lo.get(d) || self.lo.get(d) > b.hi.get(d)))
    }
    pub fn contains(&self, b: &BBox) -> bool {
        (0..3).all(|d| !(self.hi.get(d) < b.hi.get(d) || self.lo.get(d) > b.lo.get(d)))
    }
    pub fn volume(&self) -> f64 {
        (self.hi.x - self.lo.x) * (self.hi.y - self.lo.y) * (self.hi.z - self.lo.z)
    }
    pub fn centroid(&self) -> V3 {
        self.hi.add(self.lo).sdiv(2.0)
    }
}

// ---- numbers as text ----

extern "C" {
    fn snprintf(buf: *mut std::os::raw::c_char, n: usize, fmt: *const std::os::raw::c_char, ...) -> std::os::raw::c_int;
}

/// `x` as C's `%g` prints it (C++'s default stream format, SVS's `tostring`).
pub fn g_str(x: f64) -> String {
    let mut buf = [0u8; 64];
    let n = unsafe { snprintf(buf.as_mut_ptr() as *mut _, buf.len(), b"%g\0".as_ptr() as *const _, x) };
    String::from_utf8_lossy(&buf[..(n.max(0) as usize).min(63)]).into_owned()
}

fn is_ws(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c)
}

/// The length of the longest prefix that `strtod` reads as a decimal number, 0 if none.
fn strtod_len(cs: &[u8]) -> usize {
    let ws = cs.iter().take_while(|&&c| is_ws(c)).count();
    let mut r = &cs[ws..];
    let sg = if matches!(r.first(), Some(b'+') | Some(b'-')) { 1 } else { 0 };
    r = &r[sg..];
    let low: Vec<u8> = r.iter().take(8).map(|c| c.to_ascii_lowercase()).collect();
    if low.starts_with(b"infinity") {
        return ws + sg + 8;
    }
    if low.starts_with(b"inf") || low.starts_with(b"nan") {
        return ws + sg + 3;
    }
    let ip = r.iter().take_while(|c| c.is_ascii_digit()).count();
    let r1 = &r[ip..];
    let (fpn, r2) = if r1.first() == Some(&b'.') {
        let f = r1[1..].iter().take_while(|c| c.is_ascii_digit()).count();
        (f + 1, &r1[1 + f..])
    } else {
        (0, r1)
    };
    if ip == 0 && fpn <= 1 {
        return 0;
    }
    let en = match r2.first() {
        Some(b'e') | Some(b'E') => {
            let q = &r2[1..];
            let s = if matches!(q.first(), Some(b'+') | Some(b'-')) { 1 } else { 0 };
            let d = q[s..].iter().take_while(|c| c.is_ascii_digit()).count();
            if d == 0 {
                0
            } else {
                1 + s + d
            }
        }
        _ => 0,
    };
    ws + sg + ip + fpn + en
}

/// SVS's `parse_double`: the whole (non-empty) string must be a number.
pub fn parse_double(s: &str) -> Option<f64> {
    if s.is_empty() {
        return None;
    }
    let b = s.as_bytes();
    if strtod_len(b) != b.len() {
        return None;
    }
    let t = s.trim_start_matches(|c: char| c.is_ascii() && is_ws(c as u8));
    let t2 = t.strip_prefix('+').unwrap_or(t);
    let low = t2.to_ascii_lowercase();
    let neg = low.starts_with('-');
    let body = low.trim_start_matches('-');
    if body.starts_with("inf") {
        return Some(if neg { f64::NEG_INFINITY } else { f64::INFINITY });
    }
    if body.starts_with("nan") {
        return Some(if neg { -f64::NAN } else { f64::NAN });
    }
    Some(t2.parse::<f64>().unwrap_or(0.0))
}

/// SVS's `parse_int` (`strtol`, base 10, whole string).
pub fn parse_int(s: &str) -> Option<i64> {
    if s.is_empty() {
        return None;
    }
    let t = s.trim_start_matches(|c: char| c.is_ascii() && is_ws(c as u8));
    let (neg, r) = if let Some(r) = t.strip_prefix('-') {
        (true, r)
    } else if let Some(r) = t.strip_prefix('+') {
        (false, r)
    } else {
        (false, t)
    };
    if r.is_empty() || !r.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let v: i64 = r.bytes().fold(0i64, |a, c| a.wrapping_mul(10).wrapping_add((c - b'0') as i64));
    Some(if neg { -v } else { v })
}

/// SVS's `split(s, "", fields)`: fields separated by white space.
pub fn split_ws(s: &str) -> Vec<String> {
    s.split(|c: char| c.is_ascii() && is_ws(c as u8)).filter(|x| !x.is_empty()).map(|x| x.to_string()).collect()
}
