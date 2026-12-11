//! The spatial visual system (Soar-Rust `svs` feature; Soar 9.6.6 `SVS/src`): a scene graph
//! per state, linked into working memory (`^svs.spatial-scene`), commands under
//! `^svs.command` that change the scene or extract spatial relations through trees of
//! filters, and SGEL input from the environment (`Agent::SendSVSInput`) or the command line.
//!
//! A port of the specification's model (`Soar/SVS/*.lean`), which reproduces SVS's
//! bookkeeping and its defects (marked SOAR 9.6.6 DEFECT there). SVS's objects compared by
//! pointer are numbered in the order they are made (`key`, `uid`). Its elements are module
//! elements (`add_module_wme`), read back from the kernel's slots in Soar's order.

pub mod geom;
pub mod scene;
pub mod tables;
mod cli;

use super::core::Kernel;
use super::list::NIL;
use super::sym::Sym;
use crate::sym::Sym as SSym;
use geom::*;
use scene::*;
use std::collections::{HashMap, HashSet};

// ------------------------------------------------------------------ values and lists

/// A value a filter outputs (`filter_val_c<T>`).
#[derive(Clone, Debug)]
pub enum FV {
    Node(u64),
    B(bool),
    D(f64),
    I(i64),
    S(String),
    V3(V3),
    BB(BBox),
}

impl Default for FV {
    fn default() -> Self {
        FV::Node(0)
    }
}

impl FV {
    fn same(&self, o: &FV) -> bool {
        match (self, o) {
            (FV::Node(x), FV::Node(y)) => x == y,
            (FV::B(x), FV::B(y)) => x == y,
            (FV::D(x), FV::D(y)) => x == y,
            (FV::I(x), FV::I(y)) => x == y,
            (FV::S(x), FV::S(y)) => x == y,
            (FV::V3(x), FV::V3(y)) => x == y,
            (FV::BB(x), FV::BB(y)) => x == y,
            _ => false,
        }
    }
}

/// `change_tracking_list`, of keys. Items before `ab` are old; from `ab` on, added since.
#[derive(Clone, Debug, Default)]
pub struct CT {
    cur: Vec<u64>,
    rem: Vec<u64>,
    chg: Vec<u64>,
    ab: usize,
}

impl CT {
    fn add(&mut self, k: u64) {
        self.cur.push(k);
    }
    fn remove(&mut self, k: u64) {
        match self.cur.iter().position(|&x| x == k) {
            Some(i) => {
                self.cur.remove(i);
                self.rem.push(k);
                if let Some(j) = self.chg.iter().position(|&x| x == k) {
                    self.chg.remove(j);
                }
                if i < self.ab {
                    self.ab -= 1;
                }
            }
            None => {
                if let Some(j) = self.chg.iter().position(|&x| x == k) {
                    self.chg.remove(j);
                }
            }
        }
    }
    /// Only an old item not already changed is reported (and announced: `true`).
    fn change(&mut self, k: u64) -> bool {
        match self.cur.iter().position(|&x| x == k) {
            Some(i) if i < self.ab && !self.chg.contains(&k) => {
                self.chg.push(k);
                true
            }
            _ => false,
        }
    }
    fn clear_changes(&mut self) {
        self.ab = self.cur.len();
        self.chg.clear();
        self.rem.clear();
    }
    fn reset(&mut self) {
        self.chg.clear();
        self.rem.clear();
        self.ab = 0;
    }
    fn clear(&mut self) {
        *self = CT::default();
    }
    fn is_new(&self) -> Vec<u64> {
        self.cur[self.ab.min(self.cur.len())..].to_vec()
    }
}

// ------------------------------------------------------------------ filters

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Node,
    AllNodes,
    RemoveNode,
    NodePos,
    NodeRot,
    NodeScl,
    NodeBBox,
    Combine,
    Distance,
    DistanceSel,
    Closest,
    Farthest,
    Volume,
    VolumeSel,
    Largest,
    Smallest,
    Larger,
    Smaller,
    LargerSel,
    SmallerSel,
    AxisDist,
    AxisDistSel,
    Intersect,
    IntersectSel,
    Contain,
    ContainSel,
    TagSelect,
    MonitorPos,
    MonitorVol,
    AxisRelSel,
    CalcPlace,
    Occlusion,
    Overlap,
    OverlapSel,
    ConstS(String),
    ConstI(i64),
    ConstD(f64),
}

impl Kind {
    fn of_name(s: &str) -> Option<Kind> {
        use Kind::*;
        Some(match s {
            "node" => Node,
            "all_nodes" => AllNodes,
            "remove_node" => RemoveNode,
            "node_position" => NodePos,
            "node_rotation" => NodeRot,
            "node_scale" => NodeScl,
            "node_bbox" => NodeBBox,
            "combine_nodes" => Combine,
            "distance" => Distance,
            "distance_select" => DistanceSel,
            "closest" => Closest,
            "farthest" => Farthest,
            "volume" => Volume,
            "volume_select" => VolumeSel,
            "largest" => Largest,
            "smallest" => Smallest,
            "larger" => Larger,
            "smaller" => Smaller,
            "larger_select" => LargerSel,
            "smaller_select" => SmallerSel,
            "axis_distance" => AxisDist,
            "axis_distance_select" => AxisDistSel,
            "intersect" => Intersect,
            "intersect_select" => IntersectSel,
            "contain" => Contain,
            "contain_select" => ContainSel,
            "tag_select" => TagSelect,
            "monitor_position" => MonitorPos,
            "monitor_volume" => MonitorVol,
            "axis_relation_select" => AxisRelSel,
            "calculate_placement" => CalcPlace,
            "occlusion" => Occlusion,
            "overlap" => Overlap,
            "overlap_select" => OverlapSel,
            _ => return None,
        })
    }
    fn cls(&self) -> Cls {
        use Kind::*;
        match self {
            Node | RemoveNode | TagSelect | DistanceSel | VolumeSel | AxisDistSel | LargerSel | SmallerSel | IntersectSel | ContainSel | AxisRelSel | OverlapSel => Cls::Sel,
            Occlusion => Cls::Occ,
            Closest | Farthest | Largest | Smallest => Cls::Rank,
            ConstS(_) | ConstI(_) | ConstD(_) => Cls::Const,
            AllNodes => Cls::All,
            _ => Cls::Map,
        }
    }
    fn node_typed(&self) -> bool {
        use Kind::*;
        matches!(self, Node | RemoveNode | TagSelect | DistanceSel | VolumeSel | AxisDistSel | LargerSel | SmallerSel | IntersectSel | ContainSel | Combine | AxisRelSel | OverlapSel)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Cls {
    Map,
    Sel,
    Rank,
    Const,
    All,
    Occ,
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
enum InKind {
    #[default]
    Null,
    Concat,
    Product,
}

#[derive(Clone, Debug)]
pub struct Flt {
    kind: Kind,
    root: Option<Sym>,
    in_kind: InKind,
    ins: Vec<(String, usize)>,
    inp: CT,
    v2p: HashMap<u64, Vec<u64>>,
    out: CT,
    status: String,
    status_w: Option<u32>,
    in2out: HashMap<u64, u64>,
    out2in: HashMap<u64, u64>,
    node_outs: HashMap<u64, Vec<u64>>,
    active: HashSet<u64>,
    rmin: f64,
    rmax: f64,
    incl_min: bool,
    incl_max: bool,
    elems: Vec<(u64, f64)>,
    best: Option<u64>,
    added: bool,
    first: bool,
    all_outs: Vec<(u64, u64)>,
    mon_v: HashMap<u64, f64>,
    mon_p: HashMap<u64, V3>,
    vlines: Vec<(V3, V3)>,
    occ: Vec<(u64, u64)>,
}

impl Flt {
    fn new(kind: Kind) -> Flt {
        Flt {
            kind,
            root: None,
            in_kind: InKind::Null,
            ins: vec![],
            inp: CT::default(),
            v2p: HashMap::new(),
            out: CT::default(),
            status: String::new(),
            status_w: None,
            in2out: HashMap::new(),
            out2in: HashMap::new(),
            node_outs: HashMap::new(),
            active: HashSet::new(),
            rmin: -1000000000.0,
            rmax: 1000000000.0,
            incl_min: true,
            incl_max: true,
            elems: vec![],
            best: None,
            added: false,
            first: true,
            all_outs: vec![],
            mon_v: HashMap::new(),
            mon_p: HashMap::new(),
            vlines: vec![],
            occ: vec![],
        }
    }
    fn falls_in_range(&self, v: f64) -> bool {
        !((self.incl_min && v < self.rmin) || (!self.incl_min && v <= self.rmin) || (self.incl_max && v > self.rmax) || (!self.incl_max && v >= self.rmax))
    }
}

/// A tree of filters (one `extract` command's), with its values and parameter sets.
#[derive(Clone, Debug, Default)]
pub struct Tree {
    fl: Vec<Flt>,
    vals: HashMap<u64, (FV, bool)>,
    pars: HashMap<u64, Vec<(String, u64)>>,
    root_chg: Vec<u64>,
}

// ------------------------------------------------------------------ SVS's own state

/// The parts of SVS shared by all states.
#[derive(Clone, Debug)]
pub struct Glob {
    /// `svs::filter_dirty_bit` (a static member, initially true).
    pub dirty: bool,
    pub uid: u64,
    pub key: u64,
    pub rng: CRand,
    /// The elements SVS made that are in working memory: handle and timetag.
    pub own: HashMap<u32, u64>,
    /// The viewer connection (`svs connect_viewer`).
    pub viewer: cli::ViewerRef,
}

impl Default for Glob {
    fn default() -> Self {
        Glob { dirty: true, uid: 1, key: 1, rng: CRand::default(), own: HashMap::new(), viewer: None }
    }
}

/// A node's part of the working-memory mirror (`sgwme`).
#[derive(Clone, Debug)]
pub struct Mir {
    id: Sym,
    id_w: u32,
    tags: Vec<(String, u32)>,
    kids: Vec<(u64, u32)>,
    parent: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum CK {
    AddNode,
    CopyNode,
    DelNode,
    SetTrans,
    SetTag,
    DelTag,
    CopyTrans,
    Extract(bool),
}

impl CK {
    fn of_name(s: &str) -> Option<CK> {
        Some(match s {
            "add_node" => CK::AddNode,
            "copy_node" => CK::CopyNode,
            "delete_node" => CK::DelNode,
            "set_transform" => CK::SetTrans,
            "set_tag" => CK::SetTag,
            "delete_tag" => CK::DelTag,
            "copy_transform" => CK::CopyTrans,
            "extract" => CK::Extract(false),
            "extract_once" => CK::Extract(true),
            _ => return None,
        })
    }
}

#[derive(Clone, Debug)]
struct Rec {
    params: Option<u64>,
    rec_w: u32,
    rec_id: Sym,
    val_w: u32,
    par_id: Sym,
}

#[derive(Clone, Debug)]
struct Cmd {
    ck: CK,
    root: Sym,
    name: String,
    first: bool,
    status: String,
    status_w: Option<u32>,
    ch_first: bool,
    sub_size: usize,
    res_root: Option<Sym>,
    tree: Option<Tree>,
    top: usize,
    recs: Vec<(u64, Rec)>,
}

#[derive(Clone, Debug)]
pub struct SState {
    pub goal: Sym,
    pub svs_link: Sym,
    pub cmd_link: Sym,
    pub scene_link: Sym,
    pub scene: Scene,
    mir: HashMap<u64, Mir>,
    cmds: Vec<Cmd>,
}

#[derive(Clone, Debug)]
pub struct Svs {
    pub on: bool,
    pub in_sub: bool,
    pub states: Vec<SState>,
    pub g: Glob,
    /// The top state's scene, kept when the top state goes (`scn_cache`).
    pub cache: Option<Scene>,
    /// SGEL lines from the environment since the last input phase (`env_inputs`).
    pub env: Vec<String>,
}

impl Default for Svs {
    fn default() -> Self {
        Svs { on: false, in_sub: true, states: vec![], g: Glob::default(), cache: None, env: vec![] }
    }
}

// ------------------------------------------------------------------ working memory access

#[derive(Clone)]
enum Val {
    S(String),
    I(i64),
    F(f64),
    Id(Sym),
}

struct Kid {
    w: u32,
    attr: Option<String>,
    val: Sym,
}

/// SVS's view of the kernel during one of its callbacks.
struct Cx<'a> {
    k: &'a mut Kernel,
    g: &'a mut Glob,
}

impl Cx<'_> {
    fn alive(&self, w: u32) -> bool {
        match self.g.own.get(&w) {
            Some(&tt) => {
                let x = self.k.wmes.get(w);
                x.tt == tt && !x.removed
            }
            None => false,
        }
    }
    fn mk_w(&mut self, id: Sym, attr: &str, v: Val) -> u32 {
        let a = self.k.syms.intern(&SSym::Str(crate::sym::IStr::from(attr.to_string())));
        let vs = match v {
            Val::S(s) => self.k.syms.intern(&SSym::Str(crate::sym::IStr::from(s))),
            Val::I(i) => self.k.syms.intern(&SSym::int(i as i128)),
            Val::F(f) => self.k.syms.intern(&SSym::Float(f.to_bits())),
            Val::Id(s) => s,
        };
        let w = self.k.add_module_wme(id, a, vs);
        let tt = self.k.wmes.get(w).tt;
        self.g.own.insert(w, tt);
        w
    }
    /// `soar_interface::make_id_wme`: a new identifier, lettered by the attribute's first letter.
    fn mk_id_w(&mut self, id: Sym, attr: &str, letter: Option<u8>) -> (u32, Sym) {
        let c = letter.unwrap_or_else(|| attr.bytes().next().unwrap_or(b'a'));
        let lvl = self.k.level(id);
        let n = self.k.make_id(c, lvl);
        let w = self.mk_w(id, attr, Val::Id(n));
        (w, n)
    }
    fn rm_w(&mut self, w: u32) {
        if self.alive(w) {
            self.g.own.remove(&w);
            self.k.remove_module_wme(w);
        }
    }
    fn new_key(&mut self) -> u64 {
        let k = self.g.key;
        self.g.key += 1;
        k
    }
    fn new_uid(&mut self) -> u64 {
        let k = self.g.uid;
        self.g.uid += 1;
        k
    }
    /// `get_child_wmes`: an identifier's elements, slot by slot, in Soar's order.
    fn kids(&self, n: Sym) -> Vec<Kid> {
        let mut out = vec![];
        if n == NIL || !self.k.is_id(n) {
            return out;
        }
        for s in self.k.id_slots(n) {
            for w in self.k.wl_vec(&self.k.slots.get(s).wmes) {
                let x = self.k.wmes.get(w);
                let attr = match self.k.syms.sym(x.attr) {
                    SSym::Str(a) => Some(a.to_string()),
                    _ => None,
                };
                out.push(Kid { w, attr, val: x.val });
            }
        }
        out
    }
    fn find_child(&self, n: Sym, a: &str) -> Option<Kid> {
        self.kids(n).into_iter().find(|k| k.attr.as_deref() == Some(a))
    }
    fn sym_str(&self, s: Sym) -> Option<String> {
        match self.k.syms.sym(s) {
            SSym::Str(x) => Some(x.clone().to_string()),
            _ => None,
        }
    }
    fn sym_num(&self, s: Sym) -> Option<f64> {
        match self.k.syms.sym(s) {
            SSym::Int(i) => Some(i.get() as f64),
            SSym::Float(b) => Some(f64::from_bits(*b)),
            _ => None,
        }
    }
    fn sym_id(&self, s: Sym) -> Option<Sym> {
        if self.k.is_id(s) {
            Some(s)
        } else {
            None
        }
    }
    fn const_str(&self, n: Sym, a: &str) -> Option<String> {
        self.find_child(n, a).and_then(|k| self.sym_str(k.val))
    }
    fn get_vec3(&self, n: Sym, a: &str) -> Option<V3> {
        let w = self.find_child(n, a)?;
        let r = self.sym_id(w.val)?;
        let dim = |d: &str| self.find_child(r, d).and_then(|x| self.sym_num(x.val));
        Some(V3::new(dim("x")?, dim("y")?, dim("z")?))
    }
    fn id_name(&self, s: Sym) -> String {
        self.k.sym_str(s)
    }
}

// ------------------------------------------------------------------ filters: updating

fn get_val(t: &Tree, k: u64) -> FV {
    t.vals.get(&k).map(|x| x.0.clone()).unwrap_or_default()
}

fn set_val(t: &mut Tree, k: u64, v: FV) {
    t.vals.insert(k, (v, true));
}

/// `filter::set_status`.
fn f_status(t: &mut Tree, cx: &mut Cx, i: usize, msg: &str) {
    if t.fl[i].status == msg {
        return;
    }
    t.fl[i].status = msg.to_string();
    if let Some(r) = t.fl[i].root {
        if let Some(w) = t.fl[i].status_w {
            cx.rm_w(w);
        }
        let w = cx.mk_w(r, "status", Val::S(msg.to_string()));
        t.fl[i].status_w = Some(w);
    }
}

fn remove_output_n(t: &mut Tree, i: usize, p: u64) {
    if let Some(&k) = t.fl[i].in2out.get(&p) {
        let v = get_val(t, k);
        let f = &mut t.fl[i];
        if let FV::Node(u) = v {
            if let Some(l) = f.node_outs.get_mut(&u) {
                if l.contains(&k) {
                    if l.len() == 1 {
                        f.node_outs.remove(&u);
                    } else if let Some(j) = l.iter().position(|&x| x == k) {
                        l.remove(j);
                    }
                }
            }
        }
        f.in2out.remove(&p);
        f.out2in.remove(&k);
        f.out.remove(k);
    }
}

/// `typed_filter::set_output`.
fn set_output(t: &mut Tree, cx: &mut Cx, i: usize, p: u64, v: FV) {
    if t.fl[i].kind.node_typed() {
        let u = if let FV::Node(u) = v { u } else { 0 };
        let k = match t.fl[i].in2out.get(&p).copied() {
            Some(k) => {
                let old = get_val(t, k);
                if v.same(&old) {
                    return;
                }
                // SOAR 9.6.6 DEFECT: the old output is removed and the same value object, still
                // holding the old node, is added again for the new node
                remove_output_n(t, i, p);
                k
            }
            None => {
                let k = cx.new_key();
                set_val(t, k, v);
                k
            }
        };
        let f = &mut t.fl[i];
        let l = f.node_outs.entry(u).or_default();
        l.retain(|&x| x != k);
        l.push(k);
        f.in2out.insert(p, k);
        f.out2in.insert(k, p);
        f.out.add(k);
    } else {
        match t.fl[i].in2out.get(&p).copied() {
            Some(k) => {
                let old = get_val(t, k);
                if v.same(&old) {
                    return;
                }
                set_val(t, k, v);
                t.fl[i].out.change(k);
            }
            None => {
                let k = cx.new_key();
                set_val(t, k, v);
                let f = &mut t.fl[i];
                f.in2out.insert(p, k);
                f.out2in.insert(k, p);
                f.out.add(k);
            }
        }
    }
}

/// `typed_filter::remove_output`.
fn remove_output(t: &mut Tree, i: usize, p: u64) {
    if t.fl[i].kind.node_typed() {
        remove_output_n(t, i, p);
        return;
    }
    if let Some(&k) = t.fl[i].in2out.get(&p) {
        let f = &mut t.fl[i];
        f.in2out.remove(&p);
        f.out2in.remove(&k);
        f.out.remove(k);
    }
}

/// `clear_output` (SOAR 9.6.6 DEFECTS reproduced: `all_nodes` keeps its map of nodes; rank and
/// select filters keep their sets).
fn clear_output(t: &mut Tree, i: usize) {
    let f = &mut t.fl[i];
    f.out.clear();
    if f.kind.cls() != Cls::All {
        f.in2out.clear();
        f.out2in.clear();
        f.node_outs.clear();
    }
}

fn par(t: &Tree, p: u64, name: &str) -> Option<FV> {
    let l = t.pars.get(&p)?;
    let (_, k) = l.iter().find(|x| x.0 == name)?;
    t.vals.get(k).map(|x| x.0.clone())
}

fn p_node(t: &mut Tree, cx: &mut Cx, f: Option<usize>, p: u64, name: &str) -> Option<u64> {
    match par(t, p, name) {
        Some(FV::Node(u)) => Some(u),
        Some(_) => {
            if let Some(i) = f {
                f_status(t, cx, i, &format!("parameter \"{}\" has wrong type", name));
            }
            None
        }
        None => None,
    }
}

fn p_str(t: &mut Tree, cx: &mut Cx, f: Option<usize>, p: u64, name: &str) -> Option<String> {
    match par(t, p, name) {
        Some(FV::S(s)) => Some(s),
        Some(_) => {
            if let Some(i) = f {
                f_status(t, cx, i, &format!("parameter \"{}\" has wrong type", name));
            }
            None
        }
        None => None,
    }
}

fn p_dbl(t: &mut Tree, cx: &mut Cx, f: Option<usize>, p: u64, name: &str) -> Option<f64> {
    match par(t, p, name) {
        Some(FV::D(x)) => Some(x),
        Some(FV::I(n)) => Some(n as f64),
        Some(_) => {
            if let Some(i) = f {
                f_status(t, cx, i, &format!("parameter \"{}\" has wrong type", name));
            }
            None
        }
        None => None,
    }
}

fn compare_distance(t: &mut Tree, cx: &mut Cx, sc: &Scene, a: u64, b: u64, p: u64) -> f64 {
    if a == b {
        return 0.0;
    }
    let ty = p_str(t, cx, None, p, "distance_type").unwrap_or_else(|| "centroid".into());
    if ty == "hull" {
        sc.convex_distance(a, b)
    } else {
        sc.centroid_dist(a, b)
    }
}

fn compare_axis_distance(t: &mut Tree, cx: &mut Cx, sc: &Scene, a: u64, b: u64, p: u64) -> f64 {
    let Some(nm) = p_str(t, cx, None, p, "axis") else { return 0.0 };
    let c = nm.chars().next().unwrap_or('\0').to_ascii_lowercase();
    let dim: usize = if ('x'..='z').contains(&c) {
        c as usize - 'x' as usize
    } else if ('0'..='2').contains(&c) {
        c as usize - '0' as usize
    } else {
        0
    };
    match p_node(t, cx, None, p, "reference") {
        Some(r) => {
            let ax = V3::ZERO.set(dim, 1.0);
            let w = sc.world(r);
            sc.axis_dist_vec(a, b, w.apply(ax).sub(w.apply(V3::ZERO)))
        }
        None => sc.axis_dist_dim(a, b, dim as i64),
    }
}

fn eval_volume(t: &mut Tree, cx: &mut Cx, sc: &Scene, a: u64, p: u64) -> f64 {
    let ty = p_str(t, cx, None, p, "volume_type").unwrap_or_else(|| "bbox".into());
    if ty == "scale" {
        sc.scale_volume(a)
    } else {
        sc.bbox_volume(a)
    }
}

fn node_test(t: &mut Tree, cx: &mut Cx, k: &Kind, sc: &Scene, a: u64, b: u64, p: u64) -> bool {
    match k {
        Kind::Larger | Kind::LargerSel | Kind::Smaller | Kind::SmallerSel => {
            if a == b {
                return false;
            }
            let ty = p_str(t, cx, None, p, "volume_type").unwrap_or_else(|| "bbox".into());
            let (va, vb) = if ty == "scale" { (sc.scale_volume(a), sc.scale_volume(b)) } else { (sc.bbox_volume(a), sc.bbox_volume(b)) };
            if matches!(k, Kind::Larger | Kind::LargerSel) {
                va > vb
            } else {
                va < vb
            }
        }
        Kind::Intersect | Kind::IntersectSel => {
            if a == b {
                return true;
            }
            let ty = p_str(t, cx, None, p, "intersect_type").unwrap_or_else(|| "bbox".into());
            if ty == "hull" {
                sc.convex_intersects(a, b)
            } else {
                sc.bbox_intersects(a, b)
            }
        }
        _ => {
            if a == b {
                return true;
            }
            sc.bbox_contains(a, b)
        }
    }
}

/// `set_range_from_params` (the range persists from one parameter set to the next).
fn set_range(t: &mut Tree, cx: &mut Cx, i: usize, p: u64) {
    if let Some(x) = p_dbl(t, cx, Some(i), p, "min") {
        t.fl[i].rmin = x;
    }
    if let Some(x) = p_dbl(t, cx, Some(i), p, "max") {
        t.fl[i].rmax = x;
    }
    if let Some(s) = p_str(t, cx, Some(i), p, "include_min") {
        t.fl[i].incl_min = s != "false";
    }
    if let Some(s) = p_str(t, cx, Some(i), p, "include_max") {
        t.fl[i].incl_max = s != "false";
    }
}

fn nodes_ab(t: &mut Tree, cx: &mut Cx, i: usize, p: u64, msg: &str) -> Option<(u64, u64)> {
    match p_node(t, cx, Some(i), p, "a") {
        Some(a) => match p_node(t, cx, Some(i), p, "b") {
            Some(b) => Some((a, b)),
            None => {
                f_status(t, cx, i, msg);
                None
            }
        },
        None => {
            f_status(t, cx, i, msg);
            None
        }
    }
}

fn need_a(t: &mut Tree, cx: &mut Cx, i: usize, p: u64, msg: &str) -> Option<u64> {
    let a = p_node(t, cx, Some(i), p, "a");
    if a.is_none() {
        f_status(t, cx, i, msg);
    }
    a
}

const NEED_AB: &str = "Need nodes a and b as input";

/// A map filter's `compute`.
fn compute_map(t: &mut Tree, cx: &mut Cx, sc: &Scene, i: usize, p: u64) -> Option<FV> {
    let kind = t.fl[i].kind.clone();
    match kind {
        Kind::NodePos | Kind::NodeRot | Kind::NodeScl => {
            let a = p_node(t, cx, Some(i), p, "a")?;
            let n = sc.node(a);
            Some(FV::V3(match kind {
                Kind::NodePos => n.pos,
                Kind::NodeRot => n.rot,
                _ => n.scl,
            }))
        }
        Kind::NodeBBox => {
            let a = p_node(t, cx, Some(i), p, "a")?;
            Some(FV::BB(sc.bounds(a)))
        }
        Kind::Combine => {
            let l = t.pars.get(&p)?;
            let (_, k) = l.first()?;
            match t.vals.get(k).map(|x| &x.0) {
                Some(FV::Node(u)) => Some(FV::Node(*u)),
                _ => None,
            }
        }
        Kind::Distance | Kind::AxisDist => {
            let (a, b) = nodes_ab(t, cx, i, p, NEED_AB)?;
            let r = if kind == Kind::Distance { compare_distance(t, cx, sc, a, b, p) } else { compare_axis_distance(t, cx, sc, a, b, p) };
            Some(FV::D(r))
        }
        Kind::Volume => {
            let a = need_a(t, cx, i, p, "Need node a input")?;
            Some(FV::D(eval_volume(t, cx, sc, a, p)))
        }
        Kind::Larger | Kind::Smaller | Kind::Intersect | Kind::Contain => {
            let (a, b) = nodes_ab(t, cx, i, p, NEED_AB)?;
            Some(FV::B(node_test(t, cx, &kind, sc, a, b, p)))
        }
        Kind::MonitorVol => {
            let a = need_a(t, cx, i, p, "expecting parameter a")?;
            let s = sc.node(a).scl;
            let cur = s.x * s.y * s.z;
            match t.fl[i].mon_v.get(&a) {
                None => {
                    t.fl[i].mon_v.insert(a, cur);
                    Some(FV::D(1.0))
                }
                Some(&v) => Some(FV::D((cur + 0.000000001) / (v + 0.000000001))),
            }
        }
        Kind::MonitorPos => {
            let a = need_a(t, cx, i, p, "expecting parameter a")?;
            let pos = sc.node(a).pos;
            match t.fl[i].mon_p.get(&a) {
                None => {
                    t.fl[i].mon_p.insert(a, pos);
                    Some(FV::D(0.0))
                }
                Some(&v) => {
                    let d = pos.sub(v);
                    Some(FV::D((d.x * d.x + d.y * d.y + d.z * d.z).sqrt()))
                }
            }
        }
        Kind::CalcPlace => {
            let a = match p_node(t, cx, Some(i), p, "a") {
                Some(a) => a,
                None => {
                    f_status(t, cx, i, "expecting sgnode parameter 'a'");
                    return None;
                }
            };
            let b = match p_node(t, cx, Some(i), p, "b") {
                Some(b) => b,
                None => {
                    f_status(t, cx, i, "expecting sgnode parameter 'b'");
                    return None;
                }
            };
            let rf = p_node(t, cx, Some(i), p, "reference");
            let xs = p_dbl(t, cx, Some(i), p, "x_axis_separation").unwrap_or(0.0);
            let ys = p_dbl(t, cx, Some(i), p, "y_axis_separation").unwrap_or(0.0);
            let zs = p_dbl(t, cx, Some(i), p, "z_axis_separation").unwrap_or(0.0);
            Some(FV::V3(sc.placement(a, b, rf, V3::new(xs, ys, zs))))
        }
        Kind::Overlap => {
            let (a, b) = nodes_ab(t, cx, i, p, NEED_AB)?;
            if a == b {
                return Some(FV::D(1.0));
            }
            Some(FV::D(sc.overlap(a, b, 200, &mut cx.g.rng)))
        }
        _ => None,
    }
}

/// A select filter's `compute`: the output and whether it is selected.
fn compute_sel(t: &mut Tree, cx: &mut Cx, sc: &Scene, i: usize, p: u64) -> Option<(Option<u64>, bool)> {
    let kind = t.fl[i].kind.clone();
    match kind {
        Kind::Node => {
            let Some(id) = p_str(t, cx, Some(i), p, "id") else {
                f_status(t, cx, i, "expecting parameter id");
                return None;
            };
            let o = sc.find(&id);
            Some((o, o.is_some()))
        }
        Kind::RemoveNode => {
            let a = need_a(t, cx, i, p, "expecting parameter a")?;
            let Some(id) = p_str(t, cx, Some(i), p, "id") else {
                f_status(t, cx, i, "expecting parameter id");
                return None;
            };
            let Some(b) = sc.find(&id) else {
                f_status(t, cx, i, "The given node doesn't exist");
                return None;
            };
            Some((Some(a), a != b))
        }
        Kind::TagSelect => {
            let a = need_a(t, cx, i, p, "Needs node a as input")?;
            let Some(tn) = p_str(t, cx, Some(i), p, "tag_name") else {
                f_status(t, cx, i, "Needs tag_name as input");
                return None;
            };
            let Some(tv) = p_str(t, cx, Some(i), p, "tag_value") else {
                f_status(t, cx, i, "Needs tag_value as input");
                return None;
            };
            let sel = sc.node(a).tag(&tn).map(|v| v == tv).unwrap_or(false);
            Some((Some(a), sel))
        }
        Kind::DistanceSel | Kind::AxisDistSel => {
            let (a, b) = nodes_ab(t, cx, i, p, NEED_AB)?;
            set_range(t, cx, i, p);
            let r = if kind == Kind::DistanceSel { compare_distance(t, cx, sc, a, b, p) } else { compare_axis_distance(t, cx, sc, a, b, p) };
            Some((Some(b), t.fl[i].falls_in_range(r)))
        }
        Kind::VolumeSel => {
            let a = need_a(t, cx, i, p, "Need node a input")?;
            set_range(t, cx, i, p);
            let r = eval_volume(t, cx, sc, a, p);
            Some((Some(a), t.fl[i].falls_in_range(r)))
        }
        Kind::LargerSel | Kind::SmallerSel | Kind::IntersectSel | Kind::ContainSel => {
            let (a, b) = nodes_ab(t, cx, i, p, NEED_AB)?;
            Some((Some(b), node_test(t, cx, &kind, sc, a, b, p)))
        }
        Kind::OverlapSel => {
            let (a, b) = nodes_ab(t, cx, i, p, NEED_AB)?;
            set_range(t, cx, i, p);
            let r = if a == b { 1.0 } else { sc.overlap(a, b, 200, &mut cx.g.rng) };
            Some((Some(b), t.fl[i].falls_in_range(r)))
        }
        Kind::AxisRelSel => {
            let a = need_a(t, cx, i, p, "Need node a as input")?;
            let Some(b) = p_node(t, cx, Some(i), p, "b") else {
                f_status(t, cx, i, "Need node b as input");
                return None;
            };
            let Some(an) = p_str(t, cx, Some(i), p, "axis") else {
                f_status(t, cx, i, "Need axis x, y, or z specified");
                return None;
            };
            let axis = an.chars().next().unwrap_or('\0').to_ascii_lowercase() as i64 - 'x' as i64;
            let greater = p_str(t, cx, Some(i), p, "greater").unwrap_or_else(|| "false".into()) == "true";
            let aligned = p_str(t, cx, Some(i), p, "aligned").unwrap_or_else(|| "false".into()) == "true";
            let less = p_str(t, cx, Some(i), p, "less").unwrap_or_else(|| "false".into()) == "true";
            let bot = p_dbl(t, cx, Some(i), p, "bottom").unwrap_or(0.0);
            let top = p_dbl(t, cx, Some(i), p, "top").unwrap_or(0.0);
            let base = p_str(t, cx, Some(i), p, "base").unwrap_or_else(|| "b".into());
            let test = |x: u64, y: u64| {
                let dist = sc.axis_dist_dim(x, y, axis);
                (aligned && dist == 0.0)
                    || (less && -top < dist && dist < -bot)
                    || (less && aligned && -top < dist && dist <= 0.0)
                    || (greater && bot < dist && dist < top)
                    || (greater && aligned && 0.0 <= dist && dist < top)
            };
            let sel = if base == "a" || base == "A" { test(a, b) } else { test(b, a) };
            Some((Some(b), sel))
        }
        _ => None,
    }
}

fn compute_rank(t: &mut Tree, cx: &mut Cx, sc: &Scene, i: usize, p: u64) -> Option<f64> {
    let kind = t.fl[i].kind.clone();
    match kind {
        Kind::Closest | Kind::Farthest => {
            let (a, b) = nodes_ab(t, cx, i, p, NEED_AB)?;
            Some(compare_distance(t, cx, sc, a, b, p))
        }
        _ => {
            let a = need_a(t, cx, i, p, "Need node a as input")?;
            Some(eval_volume(t, cx, sc, a, p))
        }
    }
}

fn insert_elem<T: Copy>(l: &mut Vec<(u64, T)>, p: u64, r: T) {
    l.retain(|e| e.0 != p);
    let i = l.iter().position(|e| e.0 >= p).unwrap_or(l.len());
    l.insert(i, (p, r));
}

/// `update_outputs` of each kind of filter.
fn upd_out(t: &mut Tree, cx: &mut Cx, sc: &Scene, i: usize) -> bool {
    match t.fl[i].kind.cls() {
        Cls::Map => {
            let mut ps = t.fl[i].inp.is_new();
            ps.extend(t.fl[i].inp.chg.clone());
            for p in ps {
                let Some(v) = compute_map(t, cx, sc, i, p) else { return false };
                set_output(t, cx, i, p, v);
            }
            for p in t.fl[i].inp.rem.clone() {
                remove_output(t, i, p);
            }
            true
        }
        Cls::Sel => {
            for p in t.fl[i].inp.is_new() {
                let Some((o, sel)) = compute_sel(t, cx, sc, i, p) else { return false };
                if sel {
                    t.fl[i].active.insert(p);
                    set_output(t, cx, i, p, FV::Node(o.unwrap_or(0)));
                }
            }
            for p in t.fl[i].inp.chg.clone() {
                let Some((o, sel)) = compute_sel(t, cx, sc, i, p) else { return false };
                if t.fl[i].active.contains(&p) {
                    if sel {
                        set_output(t, cx, i, p, FV::Node(o.unwrap_or(0)));
                    } else {
                        t.fl[i].active.remove(&p);
                        remove_output(t, i, p);
                    }
                } else if sel {
                    t.fl[i].active.insert(p);
                    set_output(t, cx, i, p, FV::Node(o.unwrap_or(0)));
                }
            }
            for p in t.fl[i].inp.rem.clone() {
                t.fl[i].active.remove(&p);
                remove_output(t, i, p);
            }
            true
        }
        Cls::Rank => {
            let mut changed = false;
            let mut ps = t.fl[i].inp.is_new();
            ps.extend(t.fl[i].inp.chg.clone());
            for p in ps {
                let Some(r) = compute_rank(t, cx, sc, i, p) else { return false };
                insert_elem(&mut t.fl[i].elems, p, r);
                changed = true;
            }
            for p in t.fl[i].inp.rem.clone() {
                t.fl[i].elems.retain(|e| e.0 != p);
                changed = true;
            }
            let high = matches!(t.fl[i].kind, Kind::Farthest | Kind::Largest);
            match t.fl[i].elems.split_first() {
                Some((e, es)) => {
                    if changed {
                        let (cb, bv) = es.iter().fold(*e, |acc, &(p, r)| {
                            if high && r > acc.1 {
                                (p, r)
                            } else if !high && r < acc.1 {
                                (p, r)
                            } else {
                                acc
                            }
                        });
                        match t.fl[i].best {
                            None => {
                                t.fl[i].best = Some(cb);
                                set_output(t, cx, i, cb, FV::D(bv));
                            }
                            Some(b) => {
                                if cb != b {
                                    remove_output(t, i, b);
                                    t.fl[i].best = Some(cb);
                                    set_output(t, cx, i, cb, FV::D(bv));
                                } else {
                                    set_output(t, cx, i, b, FV::D(bv));
                                }
                            }
                        }
                    }
                }
                None => {
                    if changed {
                        if let Some(b) = t.fl[i].best {
                            remove_output(t, i, b);
                            t.fl[i].best = None;
                        }
                    }
                }
            }
            true
        }
        Cls::Occ => {
            let mut changed = false;
            for p in t.fl[i].inp.is_new() {
                let Some(a) = p_node(t, cx, Some(i), p, "a") else {
                    f_status(t, cx, i, "expecting parameter a");
                    return false;
                };
                let eye = match p_node(t, cx, Some(i), p, "eye") {
                    Some(e) => Some(e),
                    None => sc.find("eye"),
                };
                let Some(eye) = eye else {
                    f_status(t, cx, i, "expecting parameter eye");
                    return false;
                };
                let vl = sc.view_lines(a, eye);
                t.fl[i].vlines.extend(vl);
                let Some(b) = p_node(t, cx, Some(i), p, "b") else {
                    f_status(t, cx, i, "expecting parameter b");
                    return false;
                };
                insert_elem(&mut t.fl[i].occ, p, b);
                changed = true;
            }
            for p in t.fl[i].inp.chg.clone() {
                let Some(b) = p_node(t, cx, Some(i), p, "b") else {
                    f_status(t, cx, i, "Error getting parameter b");
                    return false;
                };
                insert_elem(&mut t.fl[i].occ, p, b);
                changed = true;
            }
            for p in t.fl[i].inp.rem.clone() {
                t.fl[i].occ.retain(|e| e.0 != p);
                changed = true;
            }
            if changed {
                let occs: Vec<u64> = t.fl[i].occ.iter().map(|e| e.1).collect();
                let v = sc.occlusion(&t.fl[i].vlines, &occs);
                set_output(t, cx, i, 0, FV::D(v));
            }
            true
        }
        Cls::Const => {
            if !t.fl[i].added {
                let v = match &t.fl[i].kind {
                    Kind::ConstS(s) => FV::S(s.clone()),
                    Kind::ConstI(n) => FV::I(*n),
                    Kind::ConstD(x) => FV::D(*x),
                    _ => FV::S(String::new()),
                };
                set_output(t, cx, i, 0, v);
                t.fl[i].added = true;
            }
            true
        }
        Cls::All => {
            if t.fl[i].first {
                for &u in sc.order.iter().skip(1) {
                    let k = cx.new_key();
                    set_val(t, k, FV::Node(u));
                    t.fl[i].all_outs.push((u, k));
                    t.fl[i].out.add(k);
                }
                t.fl[i].first = false;
            }
            true
        }
    }
}

fn inp_change(t: &mut Tree, top: usize, i: usize, p: u64) {
    let ann = t.fl[i].inp.change(p);
    if ann && i == top {
        t.root_chg.push(p);
    }
}

/// `concat_filter_input::combine` and `product_filter_input::combine`.
fn combine(t: &mut Tree, cx: &mut Cx, top: usize, i: usize) {
    let ins = t.fl[i].ins.clone();
    match t.fl[i].in_kind {
        InKind::Null => {}
        InKind::Concat => {
            for (nm, c) in &ins {
                let o = t.fl[*c].out.clone();
                for v in o.is_new() {
                    let p = cx.new_key();
                    t.pars.insert(p, vec![(nm.clone(), v)]);
                    t.fl[i].v2p.insert(v, vec![p]);
                    t.fl[i].inp.add(p);
                }
                for &v in &o.rem {
                    if let Some(&p) = t.fl[i].v2p.get(&v).and_then(|l| l.first()) {
                        t.fl[i].v2p.remove(&v);
                        t.fl[i].inp.remove(p);
                    }
                }
                for &v in &o.chg {
                    if let Some(&p) = t.fl[i].v2p.get(&v).and_then(|l| l.first()) {
                        inp_change(t, top, i, p);
                    }
                }
            }
        }
        InKind::Product => {
            for (_, c) in &ins {
                let o = t.fl[*c].out.clone();
                for &r in &o.rem {
                    if let Some(l) = t.fl[i].v2p.get(&r).cloned() {
                        for p in l {
                            t.fl[i].inp.remove(p);
                            let ps = t.pars.get(&p).cloned().unwrap_or_default();
                            for (_, v) in ps {
                                let e = t.fl[i].v2p.entry(v).or_default();
                                if let Some(j) = e.iter().position(|&x| x == p) {
                                    e.remove(j);
                                }
                            }
                        }
                        t.fl[i].v2p.remove(&r);
                    }
                }
            }
            for (_, c) in &ins {
                let o = t.fl[*c].out.clone();
                for &v in &o.chg {
                    if let Some(l) = t.fl[i].v2p.get(&v).cloned() {
                        for p in l {
                            inp_change(t, top, i, p);
                        }
                    }
                }
            }
            gen_new(t, cx, i);
        }
    }
}

/// `gen_new_combinations` (SOAR 9.6.6 DEFECT reproduced: it returns after the first list that
/// has new values).
fn gen_new(t: &mut Tree, cx: &mut Cx, i: usize) {
    let outs: Vec<(String, CT)> = t.fl[i].ins.iter().map(|(nm, c)| (nm.clone(), t.fl[*c].out.clone())).collect();
    let n = outs.len();
    for idx in 0..n {
        let ranges: Vec<(usize, usize)> = outs
            .iter()
            .enumerate()
            .map(|(j, (_, o))| {
                if j < idx {
                    (0, o.ab)
                } else if j == idx {
                    (o.ab, o.cur.len())
                } else {
                    (0, o.cur.len())
                }
            })
            .collect();
        if ranges.iter().any(|&(b, e)| b >= e) {
            continue;
        }
        // every combination, the first list varying fastest
        fn enum_c(rs: &[(usize, usize)]) -> Vec<Vec<usize>> {
            match rs.split_first() {
                None => vec![vec![]],
                Some((&(b, e), rest)) => {
                    let tails = enum_c(rest);
                    let mut out = vec![];
                    for tl in tails {
                        for k in b..e {
                            let mut v = vec![k];
                            v.extend(tl.iter().copied());
                            out.push(v);
                        }
                    }
                    out
                }
            }
        }
        for cmb in enum_c(&ranges) {
            let p = cx.new_key();
            let ps: Vec<(String, u64)> = outs.iter().zip(cmb.iter()).map(|((nm, o), &j)| (nm.clone(), o.cur[j])).collect();
            for (_, v) in &ps {
                t.fl[i].v2p.entry(*v).or_default().push(p);
            }
            t.pars.insert(p, ps);
            t.fl[i].inp.add(p);
        }
        return;
    }
}

/// `filter::update`, with `filter_input::update`.
fn f_update(t: &mut Tree, cx: &mut Cx, sc: &Scene, top: usize, i: usize) -> bool {
    let ins = t.fl[i].ins.clone();
    let mut ok = true;
    for (_, c) in &ins {
        if ok && !f_update(t, cx, sc, top, *c) {
            t.fl[i].inp.clear();
            for (_, c2) in &ins {
                t.fl[*c2].out.reset();
            }
            ok = false;
        }
    }
    if !ok {
        f_status(t, cx, i, "Errors in input");
        clear_output(t, i);
        return false;
    }
    combine(t, cx, top, i);
    for (_, c) in &ins {
        t.fl[*c].out.clear_changes();
    }
    if !upd_out(t, cx, sc, i) {
        t.fl[i].inp.reset();
        clear_output(t, i);
        return false;
    }
    f_status(t, cx, i, "success");
    t.fl[i].inp.clear_changes();
    true
}

/// A scene event reaching the filters that listen to the node.
fn tree_on_ev(t: &mut Tree, e: &Ev) {
    for f in t.fl.iter_mut() {
        if f.kind.cls() == Cls::All {
            if f.first {
                continue;
            }
            let has = |f: &Flt, u: u64| f.all_outs.iter().find(|x| x.0 == u).map(|x| x.1);
            match e {
                Ev::ChildAdded(..) => {}
                Ev::Deleted(u) => {
                    if let Some(k) = has(f, *u) {
                        f.out.remove(k);
                        f.all_outs.retain(|x| x.0 != *u);
                    }
                }
                Ev::Trans(u) | Ev::Shape(u) | Ev::TagChanged(u, _) | Ev::TagDeleted(u, _) => {
                    if let Some(k) = has(f, *u) {
                        f.out.change(k);
                    }
                }
            }
            continue;
        }
        if !f.kind.node_typed() {
            continue;
        }
        match e {
            Ev::Deleted(u) => {
                if let Some(ks) = f.node_outs.get(u).cloned() {
                    let mut ks = ks;
                    ks.sort();
                    for k in ks {
                        if let Some(&p) = f.out2in.get(&k) {
                            f.in2out.remove(&p);
                        }
                        f.out2in.remove(&k);
                        f.out.remove(k);
                    }
                    f.node_outs.remove(u);
                }
            }
            Ev::Trans(u) | Ev::Shape(u) => {
                if let Some(ks) = f.node_outs.get(u).cloned() {
                    let mut ks = ks;
                    ks.sort();
                    for k in ks {
                        f.out.change(k);
                    }
                }
            }
            _ => {}
        }
    }
}

/// Scene events reaching a tree: `all_nodes` takes a node attached below a node it lists.
fn tree_on_evs(t: &mut Tree, cx: &mut Cx, world: u64, evs: &[Ev]) {
    for e in evs {
        tree_on_ev(t, e);
        if let Ev::ChildAdded(p, c) = e {
            for i in 0..t.fl.len() {
                let f = &t.fl[i];
                if f.kind.cls() == Cls::All && !f.first && (*p == world || f.all_outs.iter().any(|x| x.0 == *p)) {
                    let k = cx.new_key();
                    t.vals.insert(k, (FV::Node(*c), true));
                    t.fl[i].all_outs.push((*c, k));
                    t.fl[i].out.add(k);
                }
            }
        }
    }
}

/// `parse_filter_spec`: the tree of filters a command's structure describes.
fn parse_spec(t: &mut Tree, cx: &mut Cx, v: Sym) -> Option<usize> {
    let push = |t: &mut Tree, f: Flt| {
        t.fl.push(f);
        t.fl.len() - 1
    };
    match cx.k.syms.sym(v).clone() {
        SSym::Str(s) => Some(push(t, Flt::new(Kind::ConstS(s.to_string())))),
        SSym::Int(n) => Some(push(t, Flt::new(Kind::ConstI(n.get() as i64)))),
        SSym::Float(b) => Some(push(t, Flt::new(Kind::ConstD(f64::from_bits(b))))),
        SSym::Id(_) => {
            let kids = cx.kids(v);
            let mut ftype = String::new();
            let mut itype = String::new();
            let mut params: Vec<Kid> = vec![];
            for w in kids {
                let Some(pn) = w.attr.clone() else { continue };
                if pn == "type" {
                    ftype = cx.sym_str(w.val)?;
                } else if pn == "input-type" {
                    itype = cx.sym_str(w.val)?;
                } else if pn != "status" && pn != "result" {
                    params.push(w);
                }
            }
            let ik = if itype == "concat" || ftype == "combine_nodes" {
                InKind::Concat
            } else if params.is_empty() {
                InKind::Null
            } else {
                InKind::Product
            };
            let mut ins = vec![];
            for w in params {
                let pn = w.attr.clone().unwrap();
                let c = parse_spec(t, cx, w.val)?;
                ins.push((pn, c));
            }
            if ftype.is_empty() || ftype == "combine" {
                return None;
            }
            let k = Kind::of_name(&ftype)?;
            let sw = cx.find_child(v, "status").map(|x| x.w);
            let mut f = Flt::new(k);
            f.root = Some(v);
            f.in_kind = ik;
            f.ins = ins;
            f.status_w = sw;
            Some(push(t, f))
        }
    }
}

// ------------------------------------------------------------------ the scene-graph mirror

fn mir_new(cx: &mut Cx, sc: &Scene, mir: &mut HashMap<u64, Mir>, u: u64, wid: Sym, parent: Option<u64>) {
    let n = sc.node(u).clone();
    let id_w = cx.mk_w(wid, "id", Val::S(n.name.clone()));
    mir.insert(u, Mir { id: wid, id_w, tags: vec![], kids: vec![], parent });
    if n.is_group() {
        for &c in &n.kids {
            mir_add_child(cx, sc, mir, u, c);
        }
    }
    for (k, v) in &n.tags {
        mir_set_tag(cx, mir, u, k, v);
    }
}

fn mir_add_child(cx: &mut Cx, sc: &Scene, mir: &mut HashMap<u64, Mir>, p: u64, c: u64) {
    let Some(m) = mir.get(&p) else { return };
    let mid = m.id;
    let (w, cid) = cx.mk_id_w(mid, "child", None);
    mir.get_mut(&p).unwrap().kids.push((c, w));
    mir_new(cx, sc, mir, c, cid, Some(p));
}

fn mir_set_tag(cx: &mut Cx, mir: &mut HashMap<u64, Mir>, u: u64, k: &str, v: &str) {
    let Some(m) = mir.get(&u) else { return };
    let mid = m.id;
    if let Some((_, w)) = m.tags.iter().find(|t| t.0 == k).cloned() {
        cx.rm_w(w);
    }
    let w = cx.mk_w(mid, k, Val::S(v.to_string()));
    let m = mir.get_mut(&u).unwrap();
    m.tags.retain(|t| t.0 != k);
    let i = m.tags.iter().position(|t| t.0.as_str() >= k).unwrap_or(m.tags.len());
    m.tags.insert(i, (k.to_string(), w));
}

/// `sgwme::~sgwme`.
fn mir_delete(cx: &mut Cx, mir: &mut HashMap<u64, Mir>, u: u64, detach: bool) {
    let Some(m) = mir.get(&u).cloned() else { return };
    cx.rm_w(m.id_w);
    for (_, w) in &m.tags {
        cx.rm_w(*w);
    }
    for (c, w) in &m.kids {
        mir_delete(cx, mir, *c, false);
        cx.rm_w(*w);
    }
    if detach {
        if let Some(p) = m.parent {
            if let Some(pm) = mir.get_mut(&p) {
                if let Some(&(_, w)) = pm.kids.iter().find(|x| x.0 == u) {
                    pm.kids.retain(|x| x.0 != u);
                    cx.rm_w(w);
                }
            }
        }
    }
    mir.remove(&u);
}

fn mir_ev(cx: &mut Cx, sc: &Scene, mir: &mut HashMap<u64, Mir>, e: &Ev) {
    match e {
        Ev::ChildAdded(p, c) => {
            if mir.contains_key(p) {
                mir_add_child(cx, sc, mir, *p, *c);
            }
        }
        Ev::Deleted(u) => {
            if mir.contains_key(u) {
                mir_delete(cx, mir, *u, true);
            }
        }
        Ev::TagChanged(u, k) => {
            if !mir.contains_key(u) {
                return;
            }
            if let Some(v) = sc.get(*u).and_then(|n| n.tag(k)).map(|s| s.to_string()) {
                mir_set_tag(cx, mir, *u, k, &v);
            }
        }
        Ev::TagDeleted(u, k) => {
            let Some(m) = mir.get_mut(u) else { return };
            if let Some(&(_, w)) = m.tags.iter().find(|t| &t.0 == k) {
                m.tags.retain(|t| &t.0 != k);
                cx.rm_w(w);
            }
        }
        _ => {}
    }
}

impl SState {
    /// A change to the state's scene (already made): its events reach the mirror and the
    /// filters of the state's commands.
    fn apply(&mut self, cx: &mut Cx, evs: Vec<Ev>) {
        if cx.g.viewer.is_some() {
            let name = cx.id_name(self.goal);
            cli::draw_evs(&cx.g.viewer, &name, &self.scene, &evs);
        }
        self.scene.gone.clear();
        for e in &evs {
            mir_ev(cx, &self.scene, &mut self.mir, e);
        }
        let root = self.scene.root;
        for c in self.cmds.iter_mut() {
            if let Some(t) = c.tree.as_mut() {
                tree_on_evs(t, cx, root, &evs);
            }
        }
    }

    // ---- SGEL (`scene::parse_sgel`) ----

    /// One SGEL line on the state's scene; `false` if it has an error.
    fn sgel_line(&mut self, cx: &mut Cx, line: &str) -> bool {
        let fs = split_ws(line);
        let Some((c, rest)) = fs.split_first() else { return true };
        let f = rest;
        match c.chars().next().unwrap_or(' ') {
            'a' => {
                let Some(id) = f.first() else { return false };
                if self.scene.find(id).is_some() {
                    return false;
                }
                let Some(par) = f.get(1).and_then(|p| self.scene.find_group(p)) else { return false };
                let Some(mods) = parse_mods(f, 2) else { return false };
                let is_c = mods.iter().any(|m| m.0 == 'v');
                let is_b = mods.iter().any(|m| m.0 == 'b');
                if is_c && is_b {
                    return false;
                }
                let verts = mods.iter().rev().find(|m| m.0 == 'v').map(|m| m.1.clone()).unwrap_or_default();
                let rad = mods.iter().rev().find(|m| m.0 == 'b').map(|m| m.1.first().copied().unwrap_or(V3::ZERO).x).unwrap_or(0.0);
                let shape = if is_c {
                    Shape::Convex(verts)
                } else if is_b {
                    Shape::Ball(rad)
                } else {
                    Shape::Group
                };
                let mut n = Node::new(id, shape);
                for (m, vs) in &mods {
                    let v = vs.first().copied().unwrap_or(V3::ZERO);
                    match m {
                        'p' => n.pos = v,
                        'r' => n.rot = v,
                        's' => n.scl = v,
                        _ => {}
                    }
                }
                let u = cx.new_uid();
                self.scene.insert_new(u, n);
                let evs = self.scene.attach(par, u);
                self.apply(cx, evs);
                true
            }
            'c' => {
                let Some(id) = f.first() else { return false };
                let Some(u) = self.scene.find(id) else { return false };
                let Some(mods) = parse_mods(f, 1) else { return false };
                for (m, vs) in mods {
                    let v = vs.first().copied().unwrap_or(V3::ZERO);
                    match m {
                        'p' | 'r' | 's' => {
                            let evs = self.scene.set_trans(u, m, v);
                            self.apply(cx, evs);
                        }
                        'v' => {
                            if let Shape::Convex(_) = self.scene.node(u).shape {
                                self.scene.upd(u).unwrap().shape = Shape::Convex(vs);
                                let mut evs = vec![];
                                self.scene.shape_dirty(u, &mut evs);
                                self.apply(cx, evs);
                            } else {
                                return false;
                            }
                        }
                        'b' => {
                            if let Shape::Ball(_) = self.scene.node(u).shape {
                                self.scene.upd(u).unwrap().shape = Shape::Ball(v.x);
                                let mut evs = vec![];
                                self.scene.shape_dirty(u, &mut evs);
                                self.apply(cx, evs);
                            } else {
                                return false;
                            }
                        }
                        _ => {}
                    }
                }
                true
            }
            'd' => {
                let Some(id) = f.first() else { return false };
                let Some(u) = self.scene.find(id) else { return false };
                let evs = self.scene.delete(u);
                self.apply(cx, evs);
                true
            }
            't' => {
                let Some(sub) = f.first() else { return false };
                let Some(id) = f.get(1) else { return false };
                let Some(u) = self.scene.find(id) else { return false };
                let Some(tn) = f.get(2) else { return false };
                match sub.chars().next().unwrap_or(' ') {
                    'a' | 'c' => {
                        let Some(tv) = f.get(3) else { return false };
                        let evs = self.scene.set_tag(u, tn, tv);
                        self.apply(cx, evs);
                        true
                    }
                    'd' => {
                        let evs = self.scene.del_tag(u, tn);
                        self.apply(cx, evs);
                        true
                    }
                    _ => false,
                }
            }
            _ => false,
        }
    }

    fn sgel(&mut self, cx: &mut Cx, text: &str) {
        for l in text.split('\n') {
            if !self.sgel_line(cx, l) {
                eprintln!("error in SGEL line '{}'", l);
                return;
            }
        }
    }
}

fn parse_vec3(f: &[String], start: usize) -> (Option<V3>, usize) {
    let mut s = start;
    let mut v = V3::ZERO;
    for i in 0..3 {
        match f.get(s).and_then(|x| parse_double(x)) {
            Some(x) => {
                v = v.set(i, x);
                s += 1;
            }
            None => return (None, s),
        }
    }
    (Some(v), s)
}

/// `parse_mods`.
fn parse_mods(f: &[String], start: usize) -> Option<Vec<(char, Vec<V3>)>> {
    let mut s = start;
    let mut out = vec![];
    while s < f.len() {
        let m = f[s].chars().next().unwrap_or(' ');
        if m == 'p' || m == 'r' || m == 's' {
            match parse_vec3(f, s + 1) {
                (Some(v), s2) => {
                    out.push((m, vec![v]));
                    s = s2;
                }
                (None, _) => return None,
            }
        } else if m == 'v' {
            s += 1;
            let mut vs = vec![];
            while s < f.len() {
                match parse_vec3(f, s) {
                    (Some(v), s2) => {
                        vs.push(v);
                        s = s2;
                    }
                    (None, s2) => {
                        if s2 == s {
                            break;
                        }
                        return None;
                    }
                }
            }
            out.push(('v', vs));
        } else if m == 'b' {
            match f.get(s + 1).and_then(|x| parse_double(x)) {
                Some(r) => {
                    out.push(('b', vec![V3::new(r, 0.0, 0.0)]));
                    s += 2;
                }
                None => return None,
            }
        } else {
            return Some(out);
        }
    }
    Some(out)
}

// ------------------------------------------------------------------ commands

impl Cmd {
    fn set_status(&mut self, cx: &mut Cx, s: &str) {
        if self.status == s {
            return;
        }
        if let Some(w) = self.status_w {
            cx.rm_w(w);
        }
        let w = cx.mk_w(self.root, "status", Val::S(s.to_string()));
        self.status = s.to_string();
        self.status_w = Some(w);
    }

    /// `command::changed` (SOAR 9.6.6 DEFECT reproduced: only the count of elements is
    /// compared).
    fn changed(&mut self, cx: &mut Cx) -> bool {
        let mut seen: HashSet<Sym> = HashSet::new();
        let mut stack = vec![self.root];
        let mut size = 0usize;
        let mut fuel = 100000;
        while let Some(n) = stack.pop() {
            if fuel == 0 {
                break;
            }
            fuel -= 1;
            for w in cx.kids(n) {
                if w.attr.as_deref() == Some("result") || w.attr.as_deref() == Some("status") {
                    continue;
                }
                size += 1;
                if cx.k.is_id(w.val) && !seen.contains(&w.val) {
                    seen.insert(w.val);
                    stack.push(w.val);
                }
            }
        }
        if self.ch_first || size != self.sub_size {
            self.ch_first = false;
            self.sub_size = size;
            return true;
        }
        false
    }

    fn clear_results(&mut self, cx: &mut Cx) {
        for (_, r) in &self.recs {
            cx.rm_w(r.rec_w);
        }
        self.recs.clear();
    }
}

const UNIT_BOX: [(f64, f64, f64); 8] = [(-0.5, -0.5, -0.5), (-0.5, -0.5, 0.5), (-0.5, 0.5, -0.5), (-0.5, 0.5, 0.5), (0.5, -0.5, -0.5), (0.5, -0.5, 0.5), (0.5, 0.5, -0.5), (0.5, 0.5, 0.5)];

fn read_tags(cx: &Cx, root: Sym) -> Vec<(String, String)> {
    let mut tags = vec![];
    if let Some(w) = cx.find_child(root, "tags") {
        if let Some(t) = cx.sym_id(w.val) {
            for x in cx.kids(t) {
                if let (Some(a), Some(v)) = (x.attr.clone(), cx.sym_str(x.val)) {
                    tag_set(&mut tags, &a, &v);
                }
            }
        }
    }
    tags
}

/// A command that changes the scene, on its first update.
fn run_write(st: &mut SState, cx: &mut Cx, c: &mut Cmd) {
    if !c.first {
        return;
    }
    c.first = false;
    let r = c.root;
    let yes = |o: &Option<String>| o.as_deref() == Some("yes") || o.as_deref() == Some("true");
    match c.ck {
        CK::AddNode => {
            let par = match cx.const_str(r, "parent") {
                None => Some(st.scene.root),
                Some(pid) => st.scene.find_group(&pid),
            };
            let Some(par) = par else { return c.set_status(cx, "no parent group node found") };
            let Some(id) = cx.const_str(r, "id") else { return c.set_status(cx, "no id specified") };
            if st.scene.find(&id).is_some() {
                return c.set_status(cx, "id already exists");
            }
            let p = cx.get_vec3(r, "position");
            let ro = cx.get_vec3(r, "rotation");
            let s = cx.get_vec3(r, "scale");
            let geom = cx.const_str(r, "geometry").unwrap_or_else(|| "group".into());
            let tags = read_tags(cx, r);
            let shape = match geom.as_str() {
                "box" => Shape::Convex(UNIT_BOX.iter().map(|&(a, b, c)| V3::new(a, b, c)).collect()),
                "point" => Shape::Convex(vec![V3::ZERO]),
                "sphere" => Shape::Ball(1.0),
                _ => Shape::Group,
            };
            let mut n = Node::new(&id, shape);
            n.pos = p.unwrap_or(V3::ZERO);
            n.rot = ro.unwrap_or(V3::ZERO);
            n.scl = s.unwrap_or(V3::ONE);
            let u = cx.new_uid();
            let par_name = st.scene.node(par).name.clone();
            let Some(par2) = st.scene.find_group(&par_name) else { return c.set_status(cx, "error adding node to scene") };
            st.scene.insert_new(u, n);
            let evs = st.scene.attach(par2, u);
            st.apply(cx, evs);
            for (k, v) in &tags {
                let evs = st.scene.set_tag(u, k, v);
                st.apply(cx, evs);
            }
            c.set_status(cx, "success");
        }
        CK::CopyNode => {
            let par = match cx.const_str(r, "parent") {
                None => Some(st.scene.root),
                Some(pid) => st.scene.find_group(&pid),
            };
            let Some(par) = par else { return c.set_status(cx, "no group node parent") };
            let Some(sid) = cx.const_str(r, "source") else { return c.set_status(cx, "must specify a source") };
            let Some(src) = st.scene.find(&sid) else { return c.set_status(cx, "Could not find the given source node") };
            let Some(id) = cx.const_str(r, "id") else { return c.set_status(cx, "^id must be specified") };
            if st.scene.find(&id).is_some() {
                return c.set_status(cx, "Node already exists");
            }
            let sn = st.scene.node(src).clone();
            let p = cx.get_vec3(r, "position").unwrap_or(sn.pos);
            let ro = cx.get_vec3(r, "rotation").unwrap_or(sn.rot);
            let s = cx.get_vec3(r, "scale").unwrap_or(sn.scl);
            let copy_tags = cx.const_str(r, "copy_tags").as_deref() == Some("true");
            let tags = read_tags(cx, r);
            let adjust = cx.const_str(r, "adjust").as_deref() == Some("true");
            let shape = match &sn.shape {
                Shape::Ball(rad) => Shape::Ball(*rad),
                Shape::Convex(vs) => Shape::Convex(vs.clone()),
                Shape::Group => Shape::Group,
            };
            let u = cx.new_uid();
            st.scene.insert_new(u, Node::new(&id, shape));
            let evs = st.scene.attach(par, u);
            st.apply(cx, evs);
            for (ty, v) in [('p', p), ('r', ro), ('s', s)] {
                let evs = st.scene.set_trans(u, ty, v);
                st.apply(cx, evs);
            }
            if copy_tags {
                for (k, v) in &sn.tags {
                    let evs = st.scene.set_tag(u, k, v);
                    st.apply(cx, evs);
                }
            }
            for (k, v) in &tags {
                let evs = st.scene.set_tag(u, k, v);
                st.apply(cx, evs);
            }
            if adjust {
                if let Some(v) = st.scene.adjust_size(u) {
                    let evs = st.scene.set_trans(u, 's', v);
                    st.apply(cx, evs);
                }
            }
            c.set_status(cx, "success");
        }
        CK::DelNode => {
            let Some(w) = cx.find_child(r, "id") else { return c.set_status(cx, "^id must be specified") };
            let Some(id) = cx.sym_str(w.val) else { return c.set_status(cx, "^id must be a string") };
            match st.scene.find(&id) {
                Some(u) => {
                    let evs = st.scene.delete(u);
                    st.apply(cx, evs);
                    c.set_status(cx, "success");
                }
                None => c.set_status(cx, "Could not find the given node"),
            }
        }
        CK::SetTrans => {
            let Some(w) = cx.find_child(r, "id") else { return c.set_status(cx, "no object id specified") };
            let Some(id) = cx.sym_str(w.val) else { return c.set_status(cx, "object id must be a std::string") };
            let props = [('p', cx.get_vec3(r, "position")), ('r', cx.get_vec3(r, "rotation")), ('s', cx.get_vec3(r, "scale"))];
            let Some(u) = st.scene.find(&id) else { return c.set_status(cx, &format!("Couldn't find node {}", id)) };
            for (k, v) in props {
                if let Some(v) = v {
                    let evs = st.scene.set_trans(u, k, v);
                    st.apply(cx, evs);
                }
            }
            c.set_status(cx, "success");
        }
        CK::SetTag | CK::DelTag => {
            let Some(w) = cx.find_child(r, "id") else { return c.set_status(cx, "no object id specified") };
            let Some(id) = cx.sym_str(w.val) else { return c.set_status(cx, "object id must be a std::string") };
            let Some(tw) = cx.find_child(r, "tag_name") else { return c.set_status(cx, "no tag_name specified") };
            let Some(tn) = cx.sym_str(tw.val) else { return c.set_status(cx, "tag_name must be a std::string") };
            if c.ck == CK::SetTag {
                let Some(vw) = cx.find_child(r, "tag_value") else { return c.set_status(cx, "no value specified") };
                let Some(tv) = cx.sym_str(vw.val) else { return c.set_status(cx, "tag_value must be a std::string") };
                let Some(u) = st.scene.find(&id) else { return c.set_status(cx, &format!("Couldn't find node {}", id)) };
                let evs = st.scene.set_tag(u, &tn, &tv);
                st.apply(cx, evs);
            } else {
                let Some(u) = st.scene.find(&id) else { return c.set_status(cx, &format!("Couldn't find node {}", id)) };
                let evs = st.scene.del_tag(u, &tn);
                st.apply(cx, evs);
            }
            c.set_status(cx, "success");
        }
        CK::CopyTrans => {
            let Some(sid) = cx.const_str(r, "source") else { return c.set_status(cx, "must specify a source") };
            let Some(src) = st.scene.find(&sid) else { return c.set_status(cx, "Could not find the given source node") };
            let Some(did) = cx.const_str(r, "destination") else { return c.set_status(cx, "must specify a destination") };
            let Some(dst) = st.scene.find(&did) else { return c.set_status(cx, "Could not find the given destination node") };
            let cp = yes(&cx.const_str(r, "position"));
            let cr = yes(&cx.const_str(r, "rotation"));
            let cs = yes(&cx.const_str(r, "scale"));
            let sn = st.scene.node(src).clone();
            if cp {
                let evs = st.scene.set_trans(dst, 'p', sn.pos);
                st.apply(cx, evs);
            }
            if cr {
                let evs = st.scene.set_trans(dst, 'r', sn.rot);
                st.apply(cx, evs);
            }
            if cs {
                let evs = st.scene.set_trans(dst, 's', sn.scl);
                st.apply(cx, evs);
            }
            if yes(&cx.const_str(r, "adjust")) {
                if let Some(v) = st.scene.adjust_size(dst) {
                    let evs = st.scene.set_trans(dst, 's', v);
                    st.apply(cx, evs);
                }
            }
            c.set_status(cx, "success");
        }
        CK::Extract(_) => {}
    }
}

// ---- extract ----

/// `make_filter_val_wme`.
fn fv_wme(cx: &mut Cx, sc: &Scene, id: Sym, attr: &str, v: &FV) -> u32 {
    let num = |x: f64| match parse_double(&g_str(x)) {
        Some(y) => Val::F(y),
        None => Val::S(g_str(x)),
    };
    match v {
        FV::I(n) => cx.mk_w(id, attr, Val::I(*n)),
        FV::D(x) => cx.mk_w(id, attr, Val::F(*x)),
        FV::B(b) => cx.mk_w(id, attr, Val::S(if *b { "true" } else { "false" }.into())),
        FV::S(s) => cx.mk_w(id, attr, Val::S(s.clone())),
        FV::Node(u) => {
            let name = sc.get(*u).map(|n| n.name.clone()).unwrap_or_default();
            cx.mk_w(id, attr, Val::S(name))
        }
        FV::V3(x) => {
            let (w, sub) = cx.mk_id_w(id, attr, None);
            cx.mk_w(sub, "x", num(x.x));
            cx.mk_w(sub, "y", num(x.y));
            cx.mk_w(sub, "z", num(x.z));
            w
        }
        FV::BB(b) => {
            let (w, sub) = cx.mk_id_w(id, attr, None);
            for (k, x) in [("max-x", b.hi.x), ("max-y", b.hi.y), ("max-z", b.hi.z), ("min-x", b.lo.x), ("min-y", b.lo.y), ("min-z", b.lo.z)] {
                cx.mk_w(sub, k, num(x));
            }
            w
        }
    }
}

/// `sym_reps_filter_val` (SOAR 9.6.6 DEFECT reproduced: a boolean is compared with `t`/`f`).
fn sym_reps(cx: &Cx, sc: &Scene, s: Sym, v: &FV) -> bool {
    match v {
        FV::I(n) => cx.sym_num(s).map(|x| x == *n as f64).unwrap_or(false),
        FV::D(d) => cx.sym_num(s).map(|x| x == *d).unwrap_or(false),
        FV::B(b) => match cx.sym_str(s) {
            Some(t) => (*b && t == "t") || (!*b && t == "f"),
            None => false,
        },
        FV::S(st) => cx.sym_str(s).unwrap_or_default() == *st,
        FV::Node(u) => cx.sym_str(s).unwrap_or_default() == sc.get(*u).map(|n| n.name.clone()).unwrap_or_default(),
        _ => false,
    }
}

/// `update_param_struct`.
fn upd_params(cx: &mut Cx, sc: &Scene, t: &Tree, p: u64, pid: Sym) {
    for (nm, k) in t.pars.get(&p).cloned().unwrap_or_default() {
        let v = get_val(t, k);
        let pw = cx.find_child(pid, &nm);
        let same = match &pw {
            Some(w) => sym_reps(cx, sc, w.val, &v),
            None => false,
        };
        if !same {
            if let Some(w) = pw {
                cx.rm_w(w.w);
            }
            fv_wme(cx, sc, pid, &nm, &v);
        }
    }
}

/// `handle_output`.
fn handle_output(cx: &mut Cx, sc: &Scene, c: &mut Cmd, t: &mut Tree, k: u64) {
    let Some(res_root) = c.res_root else { return };
    let (v, dirty) = t.vals.get(&k).cloned().unwrap_or((FV::default(), false));
    match c.recs.iter().position(|x| x.0 == k) {
        Some(j) => {
            if dirty {
                let r = c.recs[j].1.clone();
                cx.rm_w(r.val_w);
                let vw = fv_wme(cx, sc, r.rec_id, "value", &v);
                c.recs[j].1.val_w = vw;
            }
            t.vals.insert(k, (v, false));
        }
        None => {
            let (rw, rid) = cx.mk_id_w(res_root, "record", None);
            let vw = fv_wme(cx, sc, rid, "value", &v);
            let (_, pid) = cx.mk_id_w(rid, "params", None);
            let f = &t.fl[c.top];
            let ps = match f.kind.cls() {
                Cls::All => None,
                _ => match f.out2in.get(&k) {
                    Some(0) | None => None,
                    Some(&p) => Some(p),
                },
            };
            if let Some(p) = ps {
                upd_params(cx, sc, t, p, pid);
            }
            c.recs.push((k, Rec { params: ps, rec_w: rw, rec_id: rid, val_w: vw, par_id: pid }));
            t.vals.insert(k, (v, false));
        }
    }
}

/// `extract_command::update_sub`.
fn run_extract(st: &SState, cx: &mut Cx, c: &mut Cmd, once: bool, dirty_bit: bool) {
    if !once && !c.first && !dirty_bit {
        return;
    }
    if c.res_root.is_none() {
        let (_, r) = cx.mk_id_w(c.root, "result", None);
        c.res_root = Some(r);
    }
    if c.changed(cx) {
        c.clear_results(cx);
        let mut t = Tree::default();
        match parse_spec(&mut t, cx, c.root) {
            None => {
                c.tree = None;
                return c.set_status(cx, "incorrect filter syntax");
            }
            Some(top) => {
                c.tree = Some(t);
                c.top = top;
                c.first = true;
            }
        }
    }
    let Some(mut t) = c.tree.take() else { return };
    if !once || c.first {
        t.root_chg.clear();
        let top = c.top;
        let ok = f_update(&mut t, cx, &st.scene, top, top);
        if !ok {
            c.clear_results(cx);
            c.tree = Some(t);
            return;
        }
        for p in t.root_chg.clone() {
            if let Some((_, r)) = c.recs.iter().find(|(_, r)| r.params == Some(p)) {
                let pid = r.par_id;
                upd_params(cx, &st.scene, &t, p, pid);
            }
        }
        let out = t.fl[top].out.clone();
        for k in out.is_new() {
            handle_output(cx, &st.scene, c, &mut t, k);
        }
        for &k in &out.rem {
            if let Some(j) = c.recs.iter().position(|x| x.0 == k) {
                let w = c.recs[j].1.rec_w;
                cx.rm_w(w);
                c.recs.remove(j);
            }
        }
        for &k in &out.chg {
            handle_output(cx, &st.scene, c, &mut t, k);
        }
        t.fl[top].out.clear_changes();
        c.first = false;
    }
    c.tree = Some(t);
}

// ------------------------------------------------------------------ states and callbacks

impl SState {
    /// `svs_state::init`.
    fn init(cx: &mut Cx, goal: Sym, sc: Scene) -> SState {
        let (_, v) = cx.mk_id_w(goal, "svs", Some(b'V'));
        let (_, c) = cx.mk_id_w(v, "command", None);
        let (_, i) = cx.mk_id_w(v, "spatial-scene", None);
        let mut mir = HashMap::new();
        mir_new(cx, &sc, &mut mir, sc.root, i, None);
        SState { goal, svs_link: v, cmd_link: c, scene_link: i, scene: sc, mir, cmds: vec![] }
    }

    /// `svs_state::process_cmds` (the output phase).
    fn process_cmds(&mut self, cx: &mut Cx) {
        let mut live: Vec<(String, Kid)> = vec![];
        for w in cx.kids(self.cmd_link) {
            if cx.k.is_id(w.val) {
                let nm = cx.id_name(w.val);
                if !live.iter().any(|x| x.0 == nm) {
                    live.push((nm, w));
                }
            }
        }
        live.sort_by(|a, b| a.0.cmp(&b.0));
        let curr = std::mem::take(&mut self.cmds);
        let mut cmds: Vec<Cmd> = curr.iter().filter(|c| live.iter().any(|x| x.0 == c.name)).cloned().collect();
        for (nm, w) in &live {
            if curr.iter().any(|c| &c.name == nm) {
                continue;
            }
            if let Some(ck) = w.attr.as_deref().and_then(CK::of_name) {
                cmds.push(Cmd {
                    ck,
                    root: w.val,
                    name: nm.clone(),
                    first: true,
                    status: String::new(),
                    status_w: None,
                    ch_first: true,
                    sub_size: 0,
                    res_root: None,
                    tree: None,
                    top: 0,
                    recs: vec![],
                });
                cx.g.dirty = true;
            }
        }
        cmds.sort_by(|a, b| a.name.cmp(&b.name));
        self.cmds = cmds;
    }
}

impl Kernel {
    fn svs_with<R>(&mut self, f: impl FnOnce(&mut Svs, &mut Cx) -> R) -> Option<R> {
        let mut sv = self.svs.take()?;
        let mut g = std::mem::take(&mut sv.g);
        // (elements removed with the structures that held them are gone for SVS too)
        let own = std::mem::take(&mut g.own);
        g.own = own.into_iter().filter(|(w, tt)| (*w as usize) < self.wmes.items.len() && self.wmes.get(*w).tt == *tt && !self.wmes.get(*w).removed).collect();
        let r = {
            let mut cx = Cx { k: self, g: &mut g };
            f(&mut sv, &mut cx)
        };
        sv.g = g;
        self.svs = Some(sv);
        Some(r)
    }

    pub fn svs_on(&self) -> bool {
        cfg!(feature = "svs") && self.svs.as_ref().map(|s| s.on).unwrap_or(false)
    }

    /// `svs::state_creation_callback`.
    pub fn svs_state_created(&mut self, goal: Sym) {
        if !self.svs_on() {
            return;
        }
        let top = self.idd(goal).higher_goal == NIL;
        self.svs_with(|sv, cx| {
            if !(top || sv.in_sub) {
                return;
            }
            let st = match sv.states.last() {
                None => {
                    let sc = match sv.cache.take() {
                        Some(sc) => sc,
                        None => {
                            let mut sc = Scene::fresh(cx.new_uid());
                            sc.draw = true;
                            sc
                        }
                    };
                    SState::init(cx, goal, sc)
                }
                Some(par) => {
                    let sc = par.scene.clone_scene(&mut cx.g.uid);
                    SState::init(cx, goal, sc)
                }
            };
            cli::refresh_draw(&cx.g.viewer, &cx.id_name(goal), &st.scene);
            sv.states.push(st);
        });
    }

    /// `svs::state_deletion_callback`.
    pub fn svs_state_removed(&mut self, top: bool) {
        if !self.svs_on() {
            return;
        }
        let names: Vec<String> = self.svs.as_ref().unwrap().states.iter().map(|st| self.sym_str(st.goal)).collect();
        let sv = self.svs.as_mut().unwrap();
        if !(top || sv.in_sub) {
            return;
        }
        if let Some(st) = sv.states.pop() {
            if sv.states.is_empty() {
                sv.cache = Some(st.scene);
            } else if sv.g.viewer.is_some() {
                let vr = sv.g.viewer.clone();
                cli::delete_scene(&vr, names.last().map(|s| s.as_str()).unwrap_or(""));
            }
        }
    }

    /// `svs::output_callback`.
    pub fn svs_output(&mut self) {
        if !self.svs_on() {
            return;
        }
        self.svs_with(|sv, cx| {
            for st in sv.states.iter_mut() {
                st.process_cmds(cx);
            }
        });
    }

    /// `svs::input_callback`.
    pub fn svs_input(&mut self) {
        if !self.svs_on() {
            return;
        }
        self.svs_with(|sv, cx| {
            let env = std::mem::take(&mut sv.env);
            if let Some(top) = sv.states.first_mut() {
                for l in &env {
                    let l = l.trim_matches(|c| c == ' ' || c == '\t');
                    if !top.sgel_line(cx, l) {
                        eprintln!("error in SGEL line '{}'", l);
                    }
                }
            }
            if !env.is_empty() {
                cx.g.dirty = true;
            }
            for st in sv.states.iter_mut() {
                for j in 0..st.cmds.len() {
                    if !matches!(st.cmds[j].ck, CK::Extract(_)) {
                        let mut c = st.cmds[j].clone();
                        run_write(st, cx, &mut c);
                        st.cmds[j] = c;
                    }
                }
            }
            let dirty = cx.g.dirty;
            for st in sv.states.iter_mut() {
                for j in 0..st.cmds.len() {
                    if let CK::Extract(once) = st.cmds[j].ck {
                        let mut c = std::mem::replace(&mut st.cmds[j], Cmd {
                            ck: CK::AddNode,
                            root: NIL,
                            name: String::new(),
                            first: false,
                            status: String::new(),
                            status_w: None,
                            ch_first: false,
                            sub_size: 0,
                            res_root: None,
                            tree: None,
                            top: 0,
                            recs: vec![],
                        });
                        run_extract(st, cx, &mut c, once, dirty);
                        st.cmds[j] = c;
                    }
                }
            }
            cx.g.dirty = false;
        });
    }

    /// `svs --enable`: SVS starts, and links the top state (and every state, if it is enabled
    /// in substates).
    pub fn svs_enable(&mut self) {
        let sv = self.svs.get_or_insert_with(Default::default);
        sv.on = true;
        let in_sub = sv.in_sub;
        let mut g = self.top_goal;
        while g != NIL {
            self.svs_state_created(g);
            if !in_sub {
                break;
            }
            g = self.idd(g).lower_goal;
        }
    }

    /// `svs --enable-in-substates` while SVS is on: every substate is linked.
    pub fn svs_enable_in_substates(&mut self) {
        let sv = self.svs.get_or_insert_with(Default::default);
        sv.in_sub = true;
        if !sv.on || self.top_goal == NIL {
            return;
        }
        let mut g = self.idd(self.top_goal).lower_goal;
        while g != NIL {
            self.svs_state_created(g);
            g = self.idd(g).lower_goal;
        }
    }

    /// `svs S1.scene.sgel …`: SGEL on a state's scene, at once.
    pub fn svs_cli_sgel(&mut self, state: &str, text: &str) -> bool {
        let found = self.svs_with(|sv, cx| {
            for st in sv.states.iter_mut() {
                if cx.id_name(st.goal).eq_ignore_ascii_case(state) {
                    st.sgel(cx, text);
                    return true;
                }
            }
            false
        });
        found.unwrap_or(false)
    }

    /// `Agent::SendSVSInput`: lines for the next input phase (dropped when SVS is off).
    pub fn svs_add_input(&mut self, text: &str) {
        if let Some(sv) = self.svs.as_mut() {
            if sv.on {
                sv.env.extend(text.split('\n').map(|s| s.to_string()));
            }
        }
    }

    /// The names of the states SVS has, from the top.
    pub fn svs_state_names(&self) -> Vec<String> {
        self.svs.as_ref().map(|sv| sv.states.iter().map(|s| self.sym_str(s.goal)).collect()).unwrap_or_default()
    }
}
