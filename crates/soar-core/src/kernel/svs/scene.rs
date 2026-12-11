//! The SVS scene graph (Soar 9.6.6 `scene.cpp`, `sgnode.cpp`), spatial relations
//! (`sgnode_algs.cpp`), libccd's GJK distance (`ccd/ccd.c`) and the remaining algorithms
//! (`calculate_placement`, occlusion, overlap, `adjust_sgnode_size`). Nodes are numbered
//! (`uid`) where SVS compares them by pointer. Each change returns the events it announces
//! (`sgnode::send_update`), in order.

use super::geom::*;
use std::collections::HashMap;

#[derive(Clone, Debug)]
pub enum Shape {
    Group,
    Convex(Vec<V3>),
    Ball(f64),
}

#[derive(Clone, Debug)]
pub struct Node {
    pub name: String,
    pub parent: Option<u64>,
    pub kids: Vec<u64>,
    pub shape: Shape,
    pub pos: V3,
    pub rot: V3,
    pub scl: V3,
    /// Tags sorted by name (`std::map`).
    pub tags: Vec<(String, String)>,
}

impl Node {
    pub fn new(name: &str, shape: Shape) -> Node {
        Node { name: name.to_string(), parent: None, kids: vec![], shape, pos: V3::ZERO, rot: V3::ZERO, scl: V3::ONE, tags: vec![] }
    }
    pub fn is_group(&self) -> bool {
        matches!(self.shape, Shape::Group)
    }
    pub fn tag(&self, k: &str) -> Option<&str> {
        self.tags.iter().find(|t| t.0 == k).map(|t| t.1.as_str())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Ev {
    ChildAdded(u64, u64),
    Deleted(u64),
    Trans(u64),
    Shape(u64),
    TagChanged(u64, String),
    TagDeleted(u64, String),
}

#[derive(Clone, Debug, Default)]
pub struct Scene {
    pub nodes: HashMap<u64, Node>,
    /// `scene::nodes`: the listed nodes, root first.
    pub order: Vec<u64>,
    pub root: u64,
    /// `scene::draw`: changes go to the viewer (the top state's own scene starts drawn).
    pub draw: bool,
    /// The names of nodes deleted since the last change was announced (for the viewer).
    pub gone: Vec<(u64, String)>,
}

pub fn tag_set(l: &mut Vec<(String, String)>, k: &str, v: &str) {
    l.retain(|t| t.0 != k);
    let i = l.iter().position(|t| t.0.as_str() >= k).unwrap_or(l.len());
    l.insert(i, (k.to_string(), v.to_string()));
}

/// The number given to temporary nodes (not in the scene's tree).
pub const TMP_BASE: u64 = 1 << 40;

impl Scene {
    pub fn node(&self, u: u64) -> &Node {
        &self.nodes[&u]
    }
    pub fn get(&self, u: u64) -> Option<&Node> {
        self.nodes.get(&u)
    }
    pub fn upd(&mut self, u: u64) -> Option<&mut Node> {
        self.nodes.get_mut(&u)
    }
    /// `scene::get_node`: the first listed node with that name.
    pub fn find(&self, name: &str) -> Option<u64> {
        self.order.iter().copied().find(|u| self.nodes.get(u).map(|n| n.name == name).unwrap_or(false))
    }
    pub fn find_group(&self, name: &str) -> Option<u64> {
        self.find(name).filter(|&u| self.node(u).is_group())
    }
    pub fn fresh(uid: u64) -> Scene {
        let mut nodes = HashMap::new();
        nodes.insert(uid, Node::new("world", Shape::Group));
        Scene { nodes, order: vec![uid], root: uid, draw: false, gone: vec![] }
    }
    /// Ancestors from the root down to `u`'s parent.
    fn ancestors(&self, u: u64) -> Vec<u64> {
        let mut v = vec![];
        let mut p = self.node(u).parent;
        while let Some(x) = p {
            v.push(x);
            p = self.node(x).parent;
        }
        v.reverse();
        v
    }
    pub fn shape_dirty(&self, u: u64, out: &mut Vec<Ev>) {
        for a in self.ancestors(u) {
            out.push(Ev::Shape(a));
        }
        out.push(Ev::Shape(u));
    }
    pub fn trans_dirty(&self, u: u64, out: &mut Vec<Ev>) {
        let n = self.node(u);
        if let Some(p) = n.parent {
            self.shape_dirty(p, out);
        }
        for &k in &n.kids {
            self.trans_dirty(k, out);
        }
        out.push(Ev::Trans(u));
    }
    /// `sgnode::set_trans(type, v)`: only a change is announced.
    pub fn set_trans(&mut self, u: u64, ty: char, v: V3) -> Vec<Ev> {
        let n = self.node(u);
        let old = match ty {
            'p' => n.pos,
            'r' => n.rot,
            _ => n.scl,
        };
        if old == v {
            return vec![];
        }
        let n = self.upd(u).unwrap();
        match ty {
            'p' => n.pos = v,
            'r' => n.rot = v,
            _ => n.scl = v,
        }
        let mut evs = vec![];
        self.trans_dirty(u, &mut evs);
        evs
    }
    /// `group_node::attach_child`.
    pub fn attach(&mut self, p: u64, c: u64) -> Vec<Ev> {
        self.upd(p).unwrap().kids.push(c);
        self.upd(c).unwrap().parent = Some(p);
        let mut evs = vec![];
        self.trans_dirty(c, &mut evs);
        self.shape_dirty(p, &mut evs);
        evs.push(Ev::ChildAdded(p, c));
        if self.order.contains(&p) {
            self.order.push(c);
        }
        evs
    }
    fn drop_sub(&mut self, u: u64, evs: &mut Vec<Ev>) {
        let kids = self.node(u).kids.clone();
        for c in kids {
            self.drop_sub(c, evs);
        }
        if let Some(n) = self.nodes.remove(&u) {
            self.gone.push((u, n.name));
        }
        self.order.retain(|&x| x != u);
        evs.push(Ev::Deleted(u));
    }
    /// The name of a node deleted by the change being announced.
    pub fn deleted_name(&self, u: u64) -> Option<String> {
        self.gone.iter().find(|x| x.0 == u).map(|x| x.1.clone())
    }
    /// Deleting a node (its destructor).
    pub fn delete(&mut self, u: u64) -> Vec<Ev> {
        let mut evs = vec![];
        let n = self.node(u).clone();
        for &c in &n.kids {
            self.drop_sub(c, &mut evs);
        }
        if let Some(p) = n.parent {
            self.upd(p).unwrap().kids.retain(|&x| x != u);
            self.shape_dirty(p, &mut evs);
        }
        if let Some(n) = self.nodes.remove(&u) {
            self.gone.push((u, n.name));
        }
        self.order.retain(|&x| x != u);
        evs.push(Ev::Deleted(u));
        evs
    }
    pub fn set_tag(&mut self, u: u64, k: &str, v: &str) -> Vec<Ev> {
        tag_set(&mut self.upd(u).unwrap().tags, k, v);
        vec![Ev::TagChanged(u, k.to_string())]
    }
    pub fn del_tag(&mut self, u: u64, k: &str) -> Vec<Ev> {
        let n = self.upd(u).unwrap();
        if n.tags.iter().any(|t| t.0 == k) {
            n.tags.retain(|t| t.0 != k);
            vec![Ev::TagDeleted(u, k.to_string())]
        } else {
            vec![]
        }
    }
    pub fn insert_new(&mut self, uid: u64, n: Node) {
        self.nodes.insert(uid, n);
    }
    /// A copy of the whole scene for a substate (`scene::clone`): every node listed, preorder.
    pub fn clone_scene(&self, next: &mut u64) -> Scene {
        let mut c = Scene::default();
        fn go(sc: &Scene, u: u64, par: Option<u64>, c: &mut Scene, k: &mut u64) -> u64 {
            let me = *k;
            *k += 1;
            let n = sc.node(u);
            let mut m = n.clone();
            m.parent = par;
            m.kids = vec![];
            c.nodes.insert(me, m);
            c.order.push(me);
            let mut ks = vec![];
            for &ch in &n.kids {
                ks.push(go(sc, ch, Some(me), c, k));
            }
            c.nodes.get_mut(&me).unwrap().kids = ks;
            me
        }
        let r = go(self, self.root, None, &mut c, next);
        c.root = r;
        c
    }

    // ---- transforms and bounds ----

    pub fn local_xf(&self, u: u64) -> Xf {
        let n = self.node(u);
        Xf::of_prs(n.pos, n.rot, n.scl)
    }
    pub fn world(&self, u: u64) -> Xf {
        match self.node(u).parent {
            Some(p) => self.world(p).mul(&self.local_xf(u)),
            None => self.local_xf(u),
        }
    }
    pub fn world_verts(&self, u: u64) -> Vec<V3> {
        match &self.node(u).shape {
            Shape::Convex(vs) => {
                let w = self.world(u);
                vs.iter().map(|&v| w.apply(v)).collect()
            }
            _ => vec![],
        }
    }
    pub fn bounds(&self, u: u64) -> BBox {
        let n = self.node(u);
        match &n.shape {
            Shape::Convex(_) => BBox::of_points(&self.world_verts(u)),
            Shape::Ball(r) => {
                let r = *r;
                let w = self.world(u);
                let cs = [(-r, -r, -r), (-r, -r, r), (-r, r, -r), (-r, r, r), (r, -r, -r), (r, -r, r), (r, r, -r), (r, r, r)];
                let ps: Vec<V3> = cs.iter().map(|&(a, b, c)| w.apply(V3::new(a, b, c))).collect();
                BBox::of_points(&ps)
            }
            Shape::Group => match n.kids.split_first() {
                None => BBox::of_point(self.world(u).apply(V3::ZERO)),
                Some((c, cs)) => cs.iter().fold(self.bounds(*c), |b, &k| b.incl_box(self.bounds(k))),
            },
        }
    }
    pub fn centroid(&self, u: u64) -> V3 {
        self.bounds(u).centroid()
    }
    /// `max_project_on_axis` (SOAR 9.6.6 DEFECT reproduced for balls: the length of the world
    /// transform applied to `(r, 0, 0)`, translation included).
    pub fn max_proj(&self, u: u64, ax: V3) -> f64 {
        let n = self.node(u);
        let c = self.centroid(u).dot(ax);
        match &n.shape {
            Shape::Ball(r) => c + self.world(u).apply(V3::new(*r, 0.0, 0.0)).norm(),
            Shape::Convex(_) => self.world_verts(u).iter().fold(c, |m, v| {
                let p = v.dot(ax);
                if p > m {
                    p
                } else {
                    m
                }
            }),
            Shape::Group => n.kids.iter().fold(c, |m, &k| {
                let p = self.max_proj(k, ax);
                if p > m {
                    p
                } else {
                    m
                }
            }),
        }
    }
    pub fn min_proj(&self, u: u64, ax: V3) -> f64 {
        let n = self.node(u);
        let c = self.centroid(u).dot(ax);
        match &n.shape {
            Shape::Ball(r) => c - self.world(u).apply(V3::new(*r, 0.0, 0.0)).norm(),
            Shape::Convex(_) => self.world_verts(u).iter().fold(c, |m, v| {
                let p = v.dot(ax);
                if p < m {
                    p
                } else {
                    m
                }
            }),
            Shape::Group => n.kids.iter().fold(c, |m, &k| {
                let p = self.min_proj(k, ax);
                if p < m {
                    p
                } else {
                    m
                }
            }),
        }
    }
    /// `has_descendent`: `d` is below `u`.
    pub fn has_desc(&self, u: u64, d: u64) -> bool {
        let mut p = self.node(d).parent;
        while let Some(x) = p {
            if x == u {
                return true;
            }
            p = self.node(x).parent;
        }
        false
    }
    /// The geometry nodes at or below `u` (`walk_geoms`).
    pub fn geoms(&self, u: u64) -> Vec<u64> {
        let n = self.node(u);
        match n.shape {
            Shape::Group => n.kids.iter().flat_map(|&k| self.geoms(k)).collect(),
            _ => vec![u],
        }
    }

    // ---- spatial relations ----

    pub fn centroid_dist(&self, a: u64, b: u64) -> f64 {
        self.node(b).pos.sub(self.node(a).pos).norm()
    }
    pub fn axis_dist_dim(&self, a: u64, b: u64, d: i64) -> f64 {
        if !(0..=2).contains(&d) {
            return 0.0;
        }
        let i = d as usize;
        let (ba, bb) = (self.bounds(a), self.bounds(b));
        let (mina, maxa, minb, maxb) = (ba.lo.get(i), ba.hi.get(i), bb.lo.get(i), bb.hi.get(i));
        if minb > maxa {
            minb - maxa
        } else if maxb < mina {
            maxb - mina
        } else {
            0.0
        }
    }
    pub fn axis_dist_vec(&self, a: u64, b: u64, ax: V3) -> f64 {
        let len = ax.norm();
        if len == 0.0 {
            return len;
        }
        let u = ax.sdiv(len);
        let (mina, maxa, minb, maxb) = (self.min_proj(a, u), self.max_proj(a, u), self.min_proj(b, u), self.max_proj(b, u));
        if minb > maxa {
            minb - maxa
        } else if maxb < mina {
            maxb - mina
        } else {
            0.0
        }
    }
    pub fn bbox_volume(&self, a: u64) -> f64 {
        self.bounds(a).volume()
    }
    pub fn scale_volume(&self, a: u64) -> f64 {
        let s = self.node(a).scl;
        s.x * s.y * s.z
    }
    pub fn bbox_intersects(&self, a: u64, b: u64) -> bool {
        self.bounds(a).intersects(&self.bounds(b))
    }
    pub fn bbox_contains(&self, a: u64, b: u64) -> bool {
        self.bounds(a).contains(&self.bounds(b))
    }
}

// ---- GJK (libccd) ----

mod ccd {
    use super::V3;
    pub const EPS: f64 = f64::EPSILON;
    pub const REAL_MAX: f64 = f64::MAX;
    pub fn is_zero(x: f64) -> bool {
        x.abs() < EPS
    }
    pub fn eq(a: f64, b: f64) -> bool {
        let ab = (a - b).abs();
        if ab.abs() < EPS {
            return true;
        }
        let (a, b) = (a.abs(), b.abs());
        if b > a {
            ab < EPS * b
        } else {
            ab < EPS * a
        }
    }
    pub fn sign(x: f64) -> i32 {
        if is_zero(x) {
            0
        } else if x < 0.0 {
            -1
        } else {
            1
        }
    }
    pub fn dot(a: V3, b: V3) -> f64 {
        (a.x * b.x + a.y * b.y) + a.z * b.z
    }
    pub fn len2(a: V3) -> f64 {
        dot(a, a)
    }
    pub fn sub(a: V3, b: V3) -> V3 {
        V3::new(a.x - b.x, a.y - b.y, a.z - b.z)
    }
    pub fn add(a: V3, b: V3) -> V3 {
        V3::new(a.x + b.x, a.y + b.y, a.z + b.z)
    }
    pub fn scale(a: V3, k: f64) -> V3 {
        V3::new(a.x * k, a.y * k, a.z * k)
    }
    pub fn dist2(a: V3, b: V3) -> f64 {
        len2(sub(a, b))
    }
    pub fn cross(a: V3, b: V3) -> V3 {
        V3::new(a.y * b.z - a.z * b.y, a.z * b.x - a.x * b.z, a.x * b.y - a.y * b.x)
    }
    pub fn normalize(d: V3) -> V3 {
        scale(d, 1.0 / len2(d).sqrt())
    }
    pub fn veq(a: V3, b: V3) -> bool {
        eq(a.x, b.x) && eq(a.y, b.y) && eq(a.z, b.z)
    }
    pub fn triple_cross(a: V3, b: V3, c: V3) -> V3 {
        cross(cross(a, b), c)
    }
    pub fn point_seg_dist2(p: V3, x0: V3, b: V3) -> (f64, V3) {
        let d = sub(b, x0);
        let a = sub(x0, p);
        let t = (-1.0 * dot(a, d)) / len2(d);
        if t < 0.0 || is_zero(t) {
            (dist2(x0, p), x0)
        } else if t > 1.0 || eq(t, 1.0) {
            (dist2(b, p), b)
        } else {
            let w = add(scale(d, t), x0);
            (dist2(w, p), w)
        }
    }
    pub fn point_seg_dist2_n(p: V3, x0: V3, b: V3) -> f64 {
        let d = sub(b, x0);
        let a = sub(x0, p);
        let t = (-1.0 * dot(a, d)) / len2(d);
        if t < 0.0 || is_zero(t) {
            dist2(x0, p)
        } else if t > 1.0 || eq(t, 1.0) {
            dist2(b, p)
        } else {
            len2(add(scale(d, t), a))
        }
    }
    pub fn point_tri_dist2(p: V3, x0: V3, b: V3, c: V3, wit: bool) -> (f64, V3) {
        let d1 = sub(b, x0);
        let d2 = sub(c, x0);
        let a = sub(x0, p);
        let u = dot(a, a);
        let v = dot(d1, d1);
        let w = dot(d2, d2);
        let pp = dot(a, d1);
        let q = dot(a, d2);
        let r = dot(d1, d2);
        let s = (q * r - w * pp) / (w * v - r * r);
        let t = (-s * r - q) / w;
        if (is_zero(s) || s > 0.0) && (eq(s, 1.0) || s < 1.0) && (is_zero(t) || t > 0.0) && (eq(t, 1.0) || t < 1.0) && (eq(t + s, 1.0) || t + s < 1.0) {
            if wit {
                let wv = add(add(x0, scale(d1, s)), scale(d2, t));
                (dist2(wv, p), wv)
            } else {
                let mut dist = s * s * v;
                dist += t * t * w;
                dist += 2.0 * s * t * r;
                dist += 2.0 * s * pp;
                dist += 2.0 * t * q;
                (dist + u, V3::ZERO)
            }
        } else {
            let (mut d, mut wv) = if wit { point_seg_dist2(p, x0, b) } else { (point_seg_dist2_n(p, x0, b), V3::ZERO) };
            let (d2_, w2) = point_seg_dist2(p, x0, c);
            if d2_ < d {
                d = d2_;
                wv = w2;
            }
            let (d3, w3) = point_seg_dist2(p, b, c);
            if d3 < d {
                (d3, w3)
            } else {
                (d, wv)
            }
        }
    }
}

/// A shape for GJK: a node of the scene, or a point.
#[derive(Clone, Copy)]
pub enum Obj {
    Node(u64),
    Pt(V3),
}

impl Scene {
    /// `geometry_node::gjk_support`.
    fn support(&self, o: Obj, dir: V3) -> V3 {
        match o {
            Obj::Pt(p) => p,
            Obj::Node(u) => {
                let t = self.world(u);
                let tdir = V3::new(t.lin.col(0).dot(dir), t.lin.col(1).dot(dir), t.lin.col(2).dot(dir));
                let loc = match &self.node(u).shape {
                    Shape::Convex(vs) => {
                        let mut best: Option<f64> = None;
                        let mut bv = V3::ZERO;
                        for &v in vs {
                            let dp = tdir.dot(v);
                            match best {
                                None => {
                                    best = Some(dp);
                                    bv = v;
                                }
                                Some(b) => {
                                    if dp > b {
                                        best = Some(dp);
                                        bv = v;
                                    }
                                }
                            }
                        }
                        bv
                    }
                    Shape::Ball(r) => V3::smul(*r, tdir.normalized()),
                    Shape::Group => V3::ZERO,
                };
                t.apply(loc)
            }
        }
    }
    fn ccd_support(&self, a: Obj, b: Obj, dir: V3) -> V3 {
        ccd::sub(self.support(a, dir), self.support(b, ccd::scale(dir, -1.0)))
    }
}

use ccd::*;

fn do_simplex2(sx: Vec<V3>) -> (i32, Vec<V3>, V3) {
    let a = sx[1];
    let b = sx[0];
    let ab = sub(b, a);
    let ao = scale(a, -1.0);
    let d = dot(ab, ao);
    let tmp = cross(ab, ao);
    if is_zero(len2(tmp)) && d > 0.0 {
        (1, sx, V3::ZERO)
    } else if is_zero(d) || d < 0.0 {
        (0, vec![a], ao)
    } else {
        (0, sx, triple_cross(ab, ao, ab))
    }
}

fn do_simplex3(sx: Vec<V3>) -> (i32, Vec<V3>, V3) {
    let a = sx[2];
    let b = sx[1];
    let c = sx[0];
    let (dist, _) = point_tri_dist2(V3::ZERO, a, b, c, false);
    if is_zero(dist) {
        return (1, sx, V3::ZERO);
    }
    if veq(a, b) || veq(a, c) {
        return (-1, sx, V3::ZERO);
    }
    let ao = scale(a, -1.0);
    let ab = sub(b, a);
    let ac = sub(c, a);
    let abc = cross(ab, ac);
    let case45 = || {
        let d = dot(ab, ao);
        if is_zero(d) || d > 0.0 {
            (0, vec![b, a], triple_cross(ab, ao, ab))
        } else {
            (0, vec![a], ao)
        }
    };
    let tmp = cross(abc, ac);
    let d = dot(tmp, ao);
    if is_zero(d) || d > 0.0 {
        let d = dot(ac, ao);
        if is_zero(d) || d > 0.0 {
            (0, vec![c, a], triple_cross(ac, ao, ac))
        } else {
            case45()
        }
    } else {
        let tmp = cross(ab, abc);
        let d = dot(tmp, ao);
        if is_zero(d) || d > 0.0 {
            case45()
        } else {
            let d = dot(abc, ao);
            if is_zero(d) || d > 0.0 {
                (0, sx, abc)
            } else {
                (0, vec![b, c, a], scale(abc, -1.0))
            }
        }
    }
}

fn do_simplex4(sx: Vec<V3>) -> (i32, Vec<V3>, V3) {
    let a = sx[3];
    let b = sx[2];
    let c = sx[1];
    let d = sx[0];
    let o = V3::ZERO;
    if is_zero(point_tri_dist2(a, b, c, d, false).0) {
        return (-1, sx, o);
    }
    if is_zero(point_tri_dist2(o, a, b, c, false).0)
        || is_zero(point_tri_dist2(o, a, c, d, false).0)
        || is_zero(point_tri_dist2(o, a, b, d, false).0)
        || is_zero(point_tri_dist2(o, b, c, d, false).0)
    {
        return (1, sx, o);
    }
    let ao = scale(a, -1.0);
    let ab = sub(b, a);
    let ac = sub(c, a);
    let ad = sub(d, a);
    let abc = cross(ab, ac);
    let acd = cross(ac, ad);
    let adb = cross(ad, ab);
    let b_on_acd = sign(dot(acd, ab));
    let c_on_adb = sign(dot(adb, ac));
    let d_on_abc = sign(dot(abc, ad));
    let ab_o = sign(dot(acd, ao)) == b_on_acd;
    let ac_o = sign(dot(adb, ao)) == c_on_adb;
    let ad_o = sign(dot(abc, ao)) == d_on_abc;
    if ab_o && ac_o && ad_o {
        (1, sx, o)
    } else if !ab_o {
        do_simplex3(vec![d, c, a])
    } else if !ac_o {
        do_simplex3(vec![b, d, a])
    } else {
        do_simplex3(vec![c, b, a])
    }
}

fn do_simplex(sx: Vec<V3>) -> (i32, Vec<V3>, V3) {
    match sx.len() {
        2 => do_simplex2(sx),
        3 => do_simplex3(sx),
        _ => do_simplex4(sx),
    }
}

impl Scene {
    /// `__ccdGJK`: `Some(simplex)` if no intersection was found, `None` if the shapes intersect.
    fn gjk(&self, a: Obj, b: Obj, max_it: usize) -> Option<Vec<V3>> {
        let first = self.ccd_support(a, b, V3::new(1.0, 0.0, 0.0));
        let mut sx = vec![first];
        let mut dir = scale(first, -1.0);
        for _ in 0..max_it {
            let last = self.ccd_support(a, b, dir);
            if dot(last, dir) < 0.0 {
                return Some(sx);
            }
            sx.push(last);
            let (res, sx2, dir2) = do_simplex(sx);
            sx = sx2;
            dir = dir2;
            if res == 1 {
                return None;
            }
            if res == -1 {
                return Some(sx);
            }
            if is_zero(len2(dir)) {
                return Some(sx);
            }
        }
        Some(sx)
    }

    /// `ccdGJKDist`: the distance, or -1 if the shapes intersect or touch.
    pub fn gjk_dist(&self, a: Obj, b: Obj) -> f64 {
        let (max_it, tol) = (100usize, 1.0e-15);
        let Some(mut sx) = self.gjk(a, b, max_it) else { return -1.0 };
        let mut last_dist = REAL_MAX;
        let mut dir = V3::ZERO;
        for _ in 0..max_it {
            let dist;
            if sx.len() == 1 {
                dir = sx[0];
                dist = len2(sx[0]).sqrt();
            } else if sx.len() == 2 {
                let (d, w) = point_seg_dist2(V3::ZERO, sx[0], sx[1]);
                dist = d.sqrt();
                dir = w;
            } else if sx.len() == 3 {
                let (d, w) = point_tri_dist2(V3::ZERO, sx[0], sx[1], sx[2], true);
                dist = d.sqrt();
                dir = w;
            } else {
                // simplexReduceToTriangle
                let mut dd = last_dist;
                let mut best: Option<usize> = None;
                let mut bw = dir;
                for i in 0..3 {
                    let (nd, w) = point_tri_dist2(
                        V3::ZERO,
                        if i == 0 { sx[3] } else { sx[0] },
                        if i == 1 { sx[3] } else { sx[1] },
                        if i == 2 { sx[3] } else { sx[2] },
                        true,
                    );
                    let nd = nd.sqrt();
                    if nd < dd {
                        dd = nd;
                        best = Some(i);
                        bw = w;
                    }
                }
                if let Some(i) = best {
                    sx[i] = sx[3];
                }
                sx.truncate(3);
                dist = dd;
                dir = bw;
            }
            if is_zero(dist) {
                return -1.0;
            }
            if (last_dist - dist) < tol {
                return dist;
            }
            dir = normalize(scale(dir, -1.0));
            let last = self.ccd_support(a, b, dir);
            last_dist = dist;
            let d2 = len2(last).sqrt();
            if (last_dist - d2).abs() < tol {
                return last_dist;
            }
            sx.push(last);
        }
        -1.0
    }

    /// `convex_distance`.
    pub fn convex_distance(&self, a: u64, b: u64) -> f64 {
        if a == b || self.has_desc(a, b) || self.has_desc(b, a) {
            return 0.0;
        }
        let clamp = |d: f64| if d > 0.0 { d } else { 0.0 };
        let g1 = self.geoms(a);
        let g2 = self.geoms(b);
        let ds: Vec<f64> = if g1.is_empty() && g2.is_empty() {
            vec![self.centroid(a).sub(self.centroid(b)).norm()]
        } else if g1.is_empty() {
            let c = self.centroid(a);
            g2.iter().map(|&g| clamp(self.gjk_dist(Obj::Pt(c), Obj::Node(g)))).collect()
        } else if g2.is_empty() {
            let c = self.centroid(b);
            g1.iter().map(|&g| clamp(self.gjk_dist(Obj::Pt(c), Obj::Node(g)))).collect()
        } else {
            let mut v = vec![];
            for &x in &g1 {
                for &y in &g2 {
                    v.push(clamp(self.gjk_dist(Obj::Node(x), Obj::Node(y))));
                }
            }
            v
        };
        match ds.split_first() {
            Some((d, rest)) => rest.iter().fold(*d, |m, &x| if x < m { x } else { m }),
            None => 0.0,
        }
    }
    pub fn convex_intersects(&self, a: u64, b: u64) -> bool {
        self.bounds(a).intersects(&self.bounds(b)) && self.convex_distance(a, b) < 1.0e-15
    }
}

// ---- glibc rand() ----

/// glibc's `random()` state (`TYPE_3`), from its default seed (`srand(1)`).
#[derive(Clone, Debug)]
pub struct CRand {
    tab: Vec<u32>,
}

impl Default for CRand {
    fn default() -> Self {
        let mut r: Vec<u32> = vec![1];
        for i in 1..31 {
            let prev = r[i - 1] as i64;
            let hi = prev / 127773;
            let lo = prev % 127773;
            let mut w = 16807 * lo - 2836 * hi;
            if w < 0 {
                w += 2147483647;
            }
            r.push(w as u32);
        }
        for i in 31..34 {
            r.push(r[i - 31]);
        }
        for i in 34..344 {
            let v = r[i - 31].wrapping_add(r[i - 3]);
            r.push(v);
        }
        CRand { tab: r[344 - 34..344].to_vec() }
    }
}

impl CRand {
    pub fn next(&mut self) -> u32 {
        let v = self.tab[3].wrapping_add(self.tab[31]);
        self.tab.remove(0);
        self.tab.push(v);
        v >> 1
    }
}

const RAND_MAX: f64 = 2147483647.0;

impl BBox {
    pub fn random_point(&self, g: &mut CRand) -> V3 {
        let mut v = V3::ZERO;
        for i in 0..3 {
            let r = g.next();
            v = v.set(i, self.lo.get(i) + (r as f64 / RAND_MAX) * (self.hi.get(i) - self.lo.get(i)));
        }
        v
    }
}

// ---- quaternions ----

struct Quat {
    x: f64,
    y: f64,
    z: f64,
    w: f64,
}

impl Quat {
    fn of_aa(ang: f64, ax: V3) -> Quat {
        let ha = 0.5 * ang;
        let s = ha.sin();
        Quat { x: s * ax.x, y: s * ax.y, z: s * ax.z, w: ha.cos() }
    }
    fn mul(&self, b: &Quat) -> Quat {
        let a = self;
        Quat {
            x: (a.w * b.x + a.y * b.z) - (a.z * b.y - a.x * b.w),
            y: (a.w * b.y + a.y * b.w) + (a.z * b.x - a.x * b.z),
            z: (a.w * b.z - a.y * b.x) + (a.z * b.w + a.x * b.y),
            w: (a.w * b.w - a.y * b.y) - (a.z * b.z + a.x * b.x),
        }
    }
    fn to_m3(&self) -> M3 {
        let q = self;
        let tx = 2.0 * q.x;
        let ty = 2.0 * q.y;
        let tz = 2.0 * q.z;
        let twx = tx * q.w;
        let twy = ty * q.w;
        let twz = tz * q.w;
        let txx = tx * q.x;
        let txy = ty * q.x;
        let txz = tz * q.x;
        let tyy = ty * q.y;
        let tyz = tz * q.y;
        let tzz = tz * q.z;
        M3 {
            r: [
                V3::new(1.0 - (tyy + tzz), txy - twz, txz + twy),
                V3::new(txy + twz, 1.0 - (txx + tzz), tyz - twx),
                V3::new(txz - twy, tyz + twx, 1.0 - (txx + tyy)),
            ],
        }
    }
}

/// `transform3('r', v)`.
fn rot_xf(r: V3) -> Xf {
    let q = Quat::of_aa(r.z, V3::new(0.0, 0.0, 1.0)).mul(&Quat::of_aa(r.y, V3::new(0.0, 1.0, 0.0))).mul(&Quat::of_aa(r.x, V3::new(1.0, 0.0, 0.0)));
    Xf { lin: q.to_m3(), tr: V3::ZERO }
}

impl Scene {
    /// `calculate_placement`.
    pub fn placement(&self, a: u64, b: u64, rf: Option<u64>, sep: V3) -> V3 {
        let pa = self.centroid(a);
        let pb = self.centroid(b);
        let mut axes = [V3::new(1.0, 0.0, 0.0), V3::new(0.0, 1.0, 0.0), V3::new(0.0, 0.0, 1.0)];
        if let Some(r) = rf {
            let rot = rot_xf(self.node(r).rot);
            for ax in axes.iter_mut() {
                *ax = rot.apply(*ax);
            }
        }
        let (mut mina, mut minb, mut maxa, mut maxb) = (V3::ZERO, V3::ZERO, V3::ZERO, V3::ZERO);
        for d in 0..3 {
            let ax = axes[d];
            mina = mina.set(d, self.min_proj(a, ax) - ax.dot(pa));
            minb = minb.set(d, self.min_proj(b, ax) - ax.dot(pb));
            maxa = maxa.set(d, self.max_proj(a, ax) - ax.dot(pa));
            maxb = maxb.set(d, self.max_proj(b, ax) - ax.dot(pb));
        }
        let mut pos = pb;
        for d in 0..3 {
            let ax = axes[d];
            let sd = sep.get(d);
            if sd > 0.0 {
                let k = maxb.get(d) + sd - mina.get(d);
                pos = pos.add(V3::new(ax.x * k, ax.y * k, ax.z * k));
            } else if sd < 0.0 {
                let k = -minb.get(d) - sd + maxa.get(d);
                pos = pos.sub(V3::new(ax.x * k, ax.y * k, ax.z * k));
            }
        }
        pos
    }

    fn dist_to(&self, a: u64, n: Node) -> f64 {
        let mut sc = self.clone();
        sc.insert_new(TMP_BASE, n);
        sc.convex_distance(a, TMP_BASE)
    }

    /// `calc_view_lines`.
    pub fn view_lines(&self, target: u64, eye: u64) -> Vec<(V3, V3)> {
        let eye_pos = self.centroid(eye);
        let mut out = vec![];
        for g in self.geoms(target) {
            if let Shape::Convex(_) = self.node(g).shape {
                for v in self.world_verts(g) {
                    let d = V3::new((v.x - eye_pos.x) / 2.0, (v.y - eye_pos.y) / 2.0, (v.z - eye_pos.z) / 2.0);
                    out.push((eye_pos.add(d), d));
                }
            }
        }
        out
    }

    /// `convex_occlusion`.
    pub fn occlusion(&self, lines: &[(V3, V3)], occluders: &[u64]) -> f64 {
        if lines.is_empty() || occluders.is_empty() {
            return 0.0;
        }
        let mut occl = vec![false; lines.len()];
        let mut num = 0usize;
        for &n in occluders {
            for j in 0..lines.len() {
                if occl[j] {
                    continue;
                }
                let (c, d) = lines[j];
                let mut ln = Node::new("_temp_line_", Shape::Convex(vec![d, V3::new(-d.x, -d.y, -d.z)]));
                ln.pos = c;
                if self.dist_to(n, ln) <= 0.0 {
                    occl[j] = true;
                    num += 1;
                }
            }
        }
        num as f64 / lines.len() as f64
    }

    /// `convex_overlap`.
    pub fn overlap(&self, n1: u64, n2: u64, ns: usize, g: &mut CRand) -> f64 {
        if n1 == n2 || self.has_desc(n1, n2) || self.has_desc(n2, n1) {
            return 0.0;
        }
        let g1 = self.geoms(n1);
        let g2 = self.geoms(n2);
        if g2.is_empty() {
            return 0.0;
        }
        if g1.is_empty() {
            let pt = self.centroid(n1);
            for &x in &g2 {
                if self.gjk_dist(Obj::Pt(pt), Obj::Node(x)) <= 0.0 {
                    return 1.0;
                }
            }
            return 0.0;
        }
        if self.convex_distance(n1, n2) > 0.0 {
            return 0.0;
        }
        let bounds = self.bounds(n1);
        let (mut n_s, mut n_i, mut it) = (0usize, 0usize, 0usize);
        while n_s < ns && it < 100000 {
            it += 1;
            let p = bounds.random_point(g);
            if !g1.iter().any(|&x| self.gjk_dist(Obj::Pt(p), Obj::Node(x)) <= 0.0) {
                continue;
            }
            n_s += 1;
            if !g2.iter().any(|&x| self.gjk_dist(Obj::Pt(p), Obj::Node(x)) <= 0.0) {
                continue;
            }
            n_i += 1;
        }
        if n_s == 0 {
            0.0
        } else {
            n_i as f64 / n_s as f64
        }
    }

    fn clone_loose(&mut self, src: &Scene, u: u64, par: Option<u64>, next: &mut u64) -> u64 {
        let n = src.node(u).clone();
        let me = *next;
        *next += 1;
        let mut m = n.clone();
        m.parent = par;
        m.kids = vec![];
        self.insert_new(me, m);
        let mut ks = vec![];
        for &c in &n.kids {
            ks.push(self.clone_loose(src, c, Some(me), next));
        }
        self.upd(me).unwrap().kids = ks;
        me
    }

    fn intersects_any(&self, n: u64, ts: &[u64]) -> bool {
        ts.iter().any(|&t| self.convex_intersects(n, t))
    }

    fn adjust_on_dims(&self, n: u64, ts: &[u64], d1: usize, d2: usize, d3: usize) -> V3 {
        let scale = self.node(n).scl;
        let mut t = scale;
        let (mut lo, mut hi) = (0.001, 1.0);
        let mut sc = self.clone();
        for _ in 0..8 {
            let s = (hi + lo) / 2.0;
            t = t.set(d1, scale.get(d1) * s).set(d2, scale.get(d2) * s).set(d3, scale.get(d3) * s);
            sc.upd(n).unwrap().scl = t;
            if sc.intersects_any(n, ts) {
                hi = s;
            } else {
                lo = s;
            }
        }
        t.set(d1, scale.get(d1) * lo * 0.98).set(d2, scale.get(d2) * lo * 0.98).set(d3, scale.get(d3) * lo * 0.98)
    }

    /// `adjust_sgnode_size(n, scn)`.
    pub fn adjust_size(&self, n: u64) -> Option<V3> {
        let targets: Vec<u64> = self.order.iter().copied().filter(|&u| u != n && self.node(u).tags.iter().any(|(k, v)| k == "object-source" && v == "belief")).collect();
        let inter: Vec<u64> = targets.into_iter().filter(|&t| t != n && self.convex_intersects(n, t)).collect();
        if inter.is_empty() {
            return None;
        }
        {
            let mut s2 = self.clone();
            s2.insert_new(TMP_BASE, Node::new("temp-centroid", Shape::Convex(vec![self.centroid(n)])));
            if s2.intersects_any(TMP_BASE, &inter) {
                return None;
            }
        }
        let mut sc1 = self.clone();
        let mut next = TMP_BASE + 1;
        let cp = sc1.clone_loose(self, n, None, &mut next);
        let scale = self.node(n).scl;
        let mut free: i64 = -1;
        for d in 0..3 {
            let mut s = sc1.clone();
            s.upd(cp).unwrap().scl = scale.set(d, scale.get(d) * 0.001);
            if !s.intersects_any(cp, &inter) {
                if free == -1 {
                    free = d as i64;
                } else {
                    free = -1;
                    break;
                }
            }
        }
        sc1.upd(cp).unwrap().scl = scale;
        if free != -1 {
            let d = free as usize;
            return Some(sc1.adjust_on_dims(cp, &inter, d, d, d));
        }
        for d in 0..3 {
            let (d1, d2) = ((d + 1) % 3, (d + 2) % 3);
            let mut s = sc1.clone();
            s.upd(cp).unwrap().scl = scale.set(d1, scale.get(d1) * 0.001).set(d2, scale.get(d2) * 0.001);
            if !s.intersects_any(cp, &inter) {
                if free == -1 {
                    free = d as i64;
                } else {
                    free = -1;
                    break;
                }
            }
        }
        if free != -1 {
            let d = free as usize;
            return Some(sc1.adjust_on_dims(cp, &inter, (d + 1) % 3, (d + 2) % 3, (d + 2) % 3));
        }
        Some(sc1.adjust_on_dims(cp, &inter, 0, 1, 2))
    }
}
