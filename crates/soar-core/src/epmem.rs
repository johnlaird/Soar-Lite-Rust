//! Episodic memory: the episode store and cue-based retrieval (Lean `Soar/EpMem.lean`, which
//! models Soar 9.6.6's SQLite schema, `episodic_memory.cpp`). Identifiers are *nodes*, elements
//! *edges* (identifier-valued) or *constant edges*, each with the intervals of episodes in which
//! it was present. How working memory is encoded and commands answered is in `kernel::epmem`.

use crate::sym::Sym as SSym;
use crate::kernel::fx::{FxMap, FxSet};

/// Soar's `LLONG_MAX` stand-in: the last episode of an edge still present.
pub const EP_INF: i64 = 4611686018427387904;
/// `EPMEM_HASH_ACCEPTABLE`: the attribute acceptable-preference elements are stored under.
pub const HASH_ACC: u32 = 1;
/// A hash that no stored symbol has.
pub const HASH_NONE: u32 = u32::MAX;

/// The value end of a stored edge: a node or a constant (its hash).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum EVal {
    Node(u64),
    Const(u32),
}

impl EVal {
    fn node_or0(&self) -> u64 {
        match self {
            EVal::Node(n) => *n,
            EVal::Const(_) => 0,
        }
    }
}

/// A stored edge with the episodes in which it was present.
#[derive(Clone, Debug)]
pub struct EEdge {
    pub parent: u64,
    pub attr: u32,
    pub child: EVal,
    /// Closed intervals, newest first, with the LTI of each.
    pub closed: Vec<(u64, u64)>,
    pub closed_lti: Vec<u64>,
    pub now: Option<u64>,
    /// The last episode it was present in (`EP_INF` while present); identifier edges only.
    pub last_ep: i64,
    /// The last thing done to it was to close an interval (`epmem_*_maxes`).
    pub maxed: bool,
    pub lti: u64,
}

impl EEdge {
    fn new(parent: u64, attr: u32, child: EVal, lti: u64) -> EEdge {
        EEdge { parent, attr, child, closed: vec![], closed_lti: vec![], now: None, last_ep: EP_INF, maxed: false, lti }
    }
    pub fn at(&self, t: u64) -> bool {
        self.now.map(|s| s <= t).unwrap_or(false) || self.closed.iter().any(|&(a, b)| a <= t && t <= b)
    }
    pub fn lti_at(&self, t: u64) -> u64 {
        if let Some(s) = self.now {
            if s <= t {
                return self.lti;
            }
        }
        for (k, &(a, b)) in self.closed.iter().enumerate() {
            if a <= t && t <= b {
                return self.closed_lti.get(k).copied().unwrap_or(0);
            }
        }
        0
    }
    fn open_at(&mut self, t: u64) {
        if self.now.is_none() {
            self.now = Some(t);
        }
    }
    fn close_at(&mut self, t: u64) {
        if let Some(s) = self.now.take() {
            self.closed.insert(0, (s, t - 1));
        }
        self.maxed = true;
    }
    fn open_lti(&mut self, t: u64, l: u64) {
        if self.now.is_none() {
            self.now = Some(t);
            self.lti = l;
        }
    }
    fn close_lti(&mut self, t: u64, l: u64) {
        if let Some(s) = self.now.take() {
            self.closed.insert(0, (s, t - 1));
            self.closed_lti.insert(0, l);
        }
        self.maxed = true;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trigger {
    Dc,
    Output,
    None,
}

/// The episodic store.
#[derive(Clone, Debug)]
pub struct EpDB {
    hash: FxMap<SSym, u32>,
    rhash: Vec<SSym>,
    pub wcs: Vec<EEdge>,
    wc_idx: FxMap<(u64, u32, u32), usize>,
    pub wis: Vec<EEdge>,
    wi_pa: FxMap<(u64, u32), Vec<usize>>,
    /// The number the next episode will get (episodes are 1 .. time-1).
    pub time: u64,
    pub next_node: u64,
}

impl Default for EpDB {
    fn default() -> Self {
        let mut db = EpDB {
            hash: FxMap::default(),
            rhash: vec![SSym::Str(crate::sym::IStr::from(String::new())), SSym::Str("operator*".into())],
            wcs: vec![],
            wc_idx: FxMap::default(),
            wis: vec![],
            wi_pa: FxMap::default(),
            time: 1,
            next_node: 1,
        };
        db.rhash.reserve(64);
        // (the store starts with `operator*` as string 1: a cue's `^operator*` finds it)
        db.hash.insert(SSym::Str("operator*".into()), HASH_ACC);
        db
    }
}

impl EpDB {
    /// `epmem_temporal_hash` with add_on_fail.
    pub fn hash_add(&mut self, s: &SSym) -> u32 {
        if let Some(&h) = self.hash.get(s) {
            return h;
        }
        let h = self.rhash.len() as u32;
        self.rhash.push(s.clone());
        self.hash.insert(s.clone(), h);
        h
    }
    /// `epmem_temporal_hash` without adding.
    pub fn hash_get(&self, s: &SSym) -> u32 {
        self.hash.get(s).copied().unwrap_or(HASH_NONE)
    }
    pub fn rhash(&self, h: u32) -> &SSym {
        &self.rhash[h as usize]
    }

    pub fn valid_ep(&self, t: i64) -> bool {
        t >= 1 && t < self.time as i64
    }

    /// The constant edge (parent, attr, value), made if new. Returns (index, was new).
    pub fn wc_find_or_add(&mut self, p: u64, a: u32, v: u32) -> (usize, bool) {
        if let Some(&k) = self.wc_idx.get(&(p, a, v)) {
            return (k, false);
        }
        let k = self.wcs.len();
        self.wcs.push(EEdge::new(p, a, EVal::Const(v), 0));
        self.wc_idx.insert((p, a, v), k);
        (k, true)
    }
    pub fn wc_find(&self, p: u64, a: u32, v: u32) -> Option<usize> {
        self.wc_idx.get(&(p, a, v)).copied()
    }
    /// A new identifier edge.
    pub fn wi_add(&mut self, p: u64, a: u32, child: u64, lti: u64) -> usize {
        let k = self.wis.len();
        self.wis.push(EEdge::new(p, a, EVal::Node(child), lti));
        self.wi_pa.entry((p, a)).or_default().push(k);
        k
    }

    /// Open and close intervals at episode `t` (`epmem_new_episode`'s last part).
    pub fn open_close(&mut self, t: u64, nodes_q: &[usize], edges_q: &[(usize, u64)], node_rem: &[(usize, bool)], edge_rem: &[(usize, bool)]) {
        for &i in nodes_q {
            self.wcs[i].open_at(t);
        }
        for &(i, l) in edges_q {
            let e = &mut self.wis[i];
            e.open_lti(t, l);
            e.last_ep = EP_INF;
        }
        for &(i, b) in node_rem {
            if b {
                self.wcs[i].close_at(t);
            }
        }
        for &(i, b) in edge_rem {
            if b {
                let e = &mut self.wis[i];
                let l = e.lti;
                e.close_lti(t, l);
                e.last_ep = t as i64 - 1;
            }
        }
    }

    /// The edges of episode `t` for reconstruction: identifier edges in order of parent and
    /// child node (then edge number), then constant edges in edge order.
    pub fn episode_edges(&self, t: u64) -> (Vec<(u64, u32, u64, u64)>, Vec<(u64, u32, u32)>) {
        let mut ies: Vec<(u64, u64, usize)> = self
            .wis
            .iter()
            .enumerate()
            .filter(|(_, e)| e.at(t))
            .map(|(k, e)| (e.parent, e.child.node_or0(), k))
            .collect();
        ies.sort();
        let ids = ies.iter().map(|&(p, c, k)| (p, self.wis[k].attr, c, self.wis[k].lti_at(t))).collect();
        let cs = self
            .wcs
            .iter()
            .filter(|e| e.at(t))
            .map(|e| (e.parent, e.attr, match e.child {
                EVal::Const(h) => h,
                EVal::Node(_) => HASH_NONE,
            }))
            .collect();
        (ids, cs)
    }

    /// All episode numbers' edges, as (parent, attr, child) for `epmem --print`.
    pub fn wi_rows(&self, p: u64, a: u32, after: i64) -> Vec<(usize, EVal, i64)> {
        let mut rs: Vec<(usize, EVal, i64)> = self
            .wi_pa
            .get(&(p, a))
            .map(|v| v.iter().filter(|&&k| after < self.wis[k].last_ep).map(|&k| (k + 1, self.wis[k].child, self.wis[k].last_ep)).collect())
            .unwrap_or_default();
        rs.sort_by(|x, y| y.2.cmp(&x.2).then(x.0.cmp(&y.0)));
        rs
    }
}

// ------------------------------------------------------------------ cue-based retrieval

/// A partial-edge / unique-edge key: (parent node, attribute, child).
pub type Triple = (Option<u64>, Option<u32>, Option<EVal>);

/// A literal of the cue's DNF graph (`epmem_literal`). Symbols are the caller's (cue
/// identifiers and constants, compared only for equality).
#[derive(Clone, Debug, Default)]
pub struct Lit {
    pub id_sym: Option<u32>,
    pub val_sym: u32,
    pub val_is_id: bool,
    pub is_leaf: bool,
    pub attr: Option<u32>,
    pub child: Option<EVal>,
    pub is_neg: bool,
    pub weight: f64,
    pub parents: Vec<usize>,
    pub children: Vec<usize>,
    pub mts: Vec<(Option<u64>, EVal)>,
    pub values: FxMap<EVal, u64>,
}

#[derive(Clone, Debug, Default)]
struct Pedge {
    triple: Triple,
    is_id: bool,
    lits: Vec<usize>,
    rows: Vec<(usize, EVal, i64)>,
    pos: usize,
}

impl Pedge {
    fn time(&self) -> i64 {
        self.rows.get(self.pos).map(|r| r.2).unwrap_or(0)
    }
}

#[derive(Clone, Debug, Default)]
struct Uedge {
    triple: Triple,
    is_id: bool,
    count: i64,
    pedges: Vec<usize>,
    activated: bool,
}

#[derive(Clone, Debug, Default)]
struct Iv {
    u: usize,
    is_end: bool,
    times: Vec<i64>,
    pos: usize,
}

impl Iv {
    fn time(&self) -> i64 {
        self.times.get(self.pos).copied().unwrap_or(0)
    }
}

/// A binary max-heap of indices on a total order (the key ends in the index).
#[derive(Clone, Debug, Default)]
struct PQ {
    a: Vec<usize>,
}

type Key = (i64, u8, usize);

impl PQ {
    fn push(&mut self, key: &dyn Fn(usize) -> Key, x: usize) {
        self.a.push(x);
        let mut i = self.a.len() - 1;
        while i > 0 {
            let p = (i - 1) / 2;
            if key(self.a[i]) > key(self.a[p]) {
                self.a.swap(i, p);
                i = p;
            } else {
                break;
            }
        }
    }
    fn peek(&self) -> Option<usize> {
        self.a.first().copied()
    }
    fn pop(&mut self, key: &dyn Fn(usize) -> Key) -> Option<usize> {
        if self.a.is_empty() {
            return None;
        }
        let top = self.a[0];
        let last = self.a.pop().unwrap();
        if self.a.is_empty() {
            return Some(top);
        }
        self.a[0] = last;
        let n = self.a.len();
        let mut i = 0;
        loop {
            let l = 2 * i + 1;
            let r = l + 1;
            let mut m = i;
            if l < n && key(self.a[l]) > key(self.a[m]) {
                m = l;
            }
            if r < n && key(self.a[r]) > key(self.a[m]) {
                m = r;
            }
            if m == i {
                break;
            }
            self.a.swap(i, m);
            i = m;
        }
        Some(top)
    }
}

fn mkey(x: &(Option<u64>, EVal)) -> (u64, u64) {
    (x.0.map(|p| p + 1).unwrap_or(0), match x.1 {
        EVal::Node(n) => n,
        EVal::Const(_) => 0,
    })
}

fn insert_sorted(x: (Option<u64>, EVal), l: &mut Vec<(Option<u64>, EVal)>) {
    if l.contains(&x) {
        return;
    }
    let kx = mkey(&x);
    let pos = l.iter().position(|y| !(mkey(y) < kx)).unwrap_or(l.len());
    l.insert(pos, x);
}

/// The walk's state (`epmem_process_query`'s locals).
struct Walk {
    lits: Vec<Lit>,
    pedges: Vec<Pedge>,
    pcache: FxMap<(bool, Triple), usize>,
    ppq: PQ,
    uedges: Vec<Uedge>,
    ucache: FxMap<(bool, Triple), usize>,
    /// Unique edges by (is_id, parent, attr), for wildcard children.
    uby_pa: FxMap<(bool, u64, Option<u32>), Vec<usize>>,
    ivs: Vec<Iv>,
    ipq: PQ,
    sym_inc: FxMap<u32, u64>,
    sym_node: FxMap<(u32, EVal), u64>,
    score: f64,
    card: i64,
}

impl Walk {
    fn pkey(&self) -> impl Fn(usize) -> Key + '_ {
        move |i| (self.pedges[i].time(), 0, i)
    }
    fn ikey(&self) -> impl Fn(usize) -> Key + '_ {
        move |i| {
            let v = &self.ivs[i];
            (v.time(), if v.is_end { 0 } else { 1 }, i)
        }
    }
    fn ppush(&mut self, i: usize) {
        let mut q = std::mem::take(&mut self.ppq);
        q.push(&self.pkey(), i);
        self.ppq = q;
    }
    fn ppop(&mut self) -> Option<usize> {
        let mut q = std::mem::take(&mut self.ppq);
        let r = q.pop(&self.pkey());
        self.ppq = q;
        r
    }
    fn ipush(&mut self, i: usize) {
        let mut q = std::mem::take(&mut self.ipq);
        q.push(&self.ikey(), i);
        self.ipq = q;
    }
    fn ipop(&mut self) -> Option<usize> {
        let mut q = std::mem::take(&mut self.ipq);
        let r = q.pop(&self.ikey());
        self.ipq = q;
        r
    }
    fn top_p(&self) -> Option<i64> {
        self.ppq.peek().map(|i| self.pedges[i].time())
    }
    fn top_i(&self) -> Option<i64> {
        self.ipq.peek().map(|i| self.ivs[i].time())
    }

    /// Unique edges with a given parent and attribute (any child), in triple order.
    fn uedges_at(&self, is_id: bool, p: u64, a: Option<u32>) -> Vec<usize> {
        let mut us: Vec<usize> = self.uby_pa.get(&(is_id, p, a)).cloned().unwrap_or_default();
        us.sort_by_key(|&u| {
            let t = self.uedges[u].triple;
            mkey(&(t.0, t.2.unwrap_or(EVal::Node(0))))
        });
        us
    }

    fn add_uedge(&mut self, u: Uedge) -> usize {
        let ui = self.uedges.len();
        let (p, a, c) = u.triple;
        self.ucache.insert((u.is_id, u.triple), ui);
        if let (Some(p), Some(_)) = (p, c) {
            self.uby_pa.entry((u.is_id, p, a)).or_default().push(ui);
        }
        self.uedges.push(u);
        ui
    }

    /// `epmem_satisfy_literal`.
    fn satisfy(&mut self, li: usize, parent: Option<u64>, child: EVal) -> bool {
        let ok = match self.lits[li].id_sym {
            None => true,
            Some(sym) => match parent {
                Some(p) => self.sym_node.get(&(sym, EVal::Node(p))).copied() == Some(self.sym_inc.get(&sym).copied().unwrap_or(0)),
                None => false,
            },
        };
        if !ok {
            return false;
        }
        insert_sorted((parent, child), &mut self.lits[li].mts);
        if let Some(k) = self.lits[li].values.get_mut(&child) {
            *k += 1;
            return false;
        }
        self.lits[li].values.insert(child, 1);
        let l = &self.lits[li];
        if l.is_leaf {
            if l.mts.len() == 1 {
                self.score += l.weight;
                self.card += if l.is_neg { -1 } else { 1 };
                return true;
            }
            return false;
        }
        let key = (l.val_sym, child);
        *self.sym_node.entry(key).or_insert(0) += 1;
        let mut changed = false;
        if let EVal::Node(cn) = child {
            let children = self.lits[li].children.clone();
            for ch in children {
                let (cv_is_id, cattr, cchild) = (self.lits[ch].val_is_id, self.lits[ch].attr, self.lits[ch].child);
                let cands: Vec<usize> = match cchild {
                    None => self.uedges_at(cv_is_id, cn, cattr),
                    Some(cv) => self.ucache.get(&(cv_is_id, (Some(cn), cattr, Some(cv)))).map(|&i| vec![i]).unwrap_or_default(),
                };
                for u in cands {
                    let (act, cnt, t) = (self.uedges[u].activated, self.uedges[u].count, self.uedges[u].triple);
                    if act && cnt == 1 {
                        let b = self.satisfy(ch, t.0, t.2.unwrap_or(EVal::Node(0)));
                        changed |= b;
                    }
                }
            }
        }
        changed
    }

    /// `epmem_unsatisfy_literal`.
    fn unsatisfy(&mut self, li: usize, parent: Option<u64>, child: EVal) -> bool {
        {
            let l = &self.lits[li];
            if l.mts.is_empty() || !l.mts.contains(&(parent, child)) {
                return false;
            }
        }
        self.lits[li].mts.retain(|x| *x != (parent, child));
        let k = self.lits[li].values.get(&child).copied().unwrap_or(1);
        if k > 1 {
            self.lits[li].values.insert(child, k - 1);
            return false;
        }
        self.lits[li].values.remove(&child);
        let l = &self.lits[li];
        if l.is_leaf {
            if l.mts.is_empty() {
                self.score -= l.weight;
                self.card -= if l.is_neg { -1 } else { 1 };
                return true;
            }
            return false;
        }
        let key = (l.val_sym, child);
        let c = self.sym_node.get(&key).copied().unwrap_or(1);
        if c <= 1 {
            self.sym_node.remove(&key);
        } else {
            self.sym_node.insert(key, c - 1);
        }
        let mut changed = false;
        let children = self.lits[li].children.clone();
        if self.lits[li].mts.is_empty() {
            for ch in children {
                let ms = self.lits[ch].mts.clone();
                for (p, c) in ms {
                    changed |= self.unsatisfy(ch, p, c);
                }
            }
        } else if let EVal::Node(cn) = child {
            for ch in children {
                // (only the first match whose parent is this node, as Soar does)
                if let Some(&(p, c)) = self.lits[ch].mts.iter().find(|m| m.0 == Some(cn)) {
                    changed |= self.unsatisfy(ch, p, c);
                }
            }
        }
        changed
    }

    /// `epmem_register_pedges`.
    fn register(&mut self, db: &EpDB, after: i64, parent: u64, li: usize) -> bool {
        let (vid, attr, child, is_leaf) = (self.lits[li].val_is_id, self.lits[li].attr, self.lits[li].child, self.lits[li].is_leaf);
        let t: Triple = (Some(parent), attr, child);
        match self.pcache.get(&(vid, t)).copied() {
            None => {
                let rows = pedge_rows(db, vid, t, after);
                if rows.is_empty() {
                    return false;
                }
                let i = self.pedges.len();
                self.pedges.push(Pedge { triple: t, is_id: vid, lits: vec![li], rows, pos: 0 });
                self.pcache.insert((vid, t), i);
                self.ppush(i);
                true
            }
            Some(pi) => {
                if self.pedges[pi].lits.contains(&li) {
                    return true;
                }
                let ls = &mut self.pedges[pi].lits;
                ls.push(li);
                ls.sort();
                if !is_leaf && child.is_none() {
                    let mut any = false;
                    for u in self.uedges_at(vid, parent, attr) {
                        if let Some(EVal::Node(cn)) = self.uedges[u].triple.2 {
                            if self.uedges[u].is_id {
                                let children = self.lits[li].children.clone();
                                for ch in children {
                                    any |= self.register(db, after, cn, ch);
                                }
                            }
                        }
                    }
                    any
                } else {
                    true
                }
            }
        }
    }
}

/// The rows of a partial edge: identifier edges by decreasing last episode (only those last
/// present after `after`), or the one constant edge.
fn pedge_rows(db: &EpDB, is_id: bool, t: Triple, after: i64) -> Vec<(usize, EVal, i64)> {
    match t {
        (Some(p), Some(a), c) => {
            if is_id {
                db.wi_rows(p, a, after)
            } else {
                match c {
                    Some(EVal::Const(v)) => match db.wc_find(p, a, v) {
                        Some(k) => vec![(k + 1, EVal::Const(v), EP_INF)],
                        None => vec![],
                    },
                    _ => vec![],
                }
            }
        }
        _ => vec![],
    }
}

/// The endpoints of an edge's intervals that started by episode `cur`.
fn iv_times(db: &EpDB, is_id: bool, k: usize, cur: i64) -> (Vec<i64>, Vec<i64>) {
    let e = if is_id { &db.wis[k - 1] } else { &db.wcs[k - 1] };
    let mut st: Vec<i64> = vec![];
    let mut en: Vec<i64> = vec![];
    for &(s, f) in &e.closed {
        if (s as i64) <= cur {
            st.push(s as i64 - 1);
            en.push(f as i64);
        }
    }
    if let Some(s) = e.now {
        if (s as i64) <= cur {
            st.push(s as i64 - 1);
            en.push(cur);
        }
    }
    st.sort_by(|a, b| b.cmp(a));
    en.sort_by(|a, b| b.cmp(a));
    (st, en)
}

struct QState {
    w: Walk,
    cur: i64,
    after: i64,
    prohib: Vec<i64>,
    best: i64,
    best_score: f64,
    best_gm: bool,
    best_card: i64,
    best_bind: Vec<(usize, (Option<u64>, EVal))>,
    changed: bool,
}

type Bound = FxMap<(bool, EVal), u32>;

/// `epmem_graph_match`.
fn gmatch(w: &Walk, order: &[usize], b: &mut Vec<(usize, (Option<u64>, EVal))>, bound: &mut Bound) -> bool {
    let Some((&li, rest)) = order.split_first() else {
        return true;
    };
    if b.iter().any(|x| x.0 == li) {
        return false;
    }
    let l = &w.lits[li];
    let mut failed_p: Vec<Option<u64>> = vec![];
    for &(p, c) in &l.mts {
        if failed_p.contains(&p) {
            continue;
        }
        let ok_p = l.parents.iter().all(|pl| match b.iter().find(|x| x.0 == *pl) {
            Some((_, (_, c2))) => match p {
                Some(n) => *c2 == EVal::Node(n),
                None => false,
            },
            None => true,
        });
        if !ok_p {
            failed_p.push(p);
            continue;
        }
        let ok_b = match bound.get(&(l.val_is_id, c)) {
            Some(&s) => s == l.val_sym,
            None => true,
        };
        if !ok_b {
            continue;
        }
        let ok_c = (l.child.is_none() || l.child == Some(c))
            && l.children.iter().all(|cl| match b.iter().find(|x| x.0 == *cl) {
                Some((_, (p2, _))) => match c {
                    EVal::Node(n) => *p2 == Some(n),
                    EVal::Const(_) => false,
                },
                None => true,
            });
        if !ok_c {
            continue;
        }
        let prev = bound.get(&(l.val_is_id, c)).copied();
        bound.insert((l.val_is_id, c), l.val_sym);
        b.insert(0, (li, (p, c)));
        if gmatch(w, rest, b, bound) {
            return true;
        }
        b.remove(0);
        match prev {
            Some(s) => {
                bound.insert((l.val_is_id, c), s);
            }
            None => {
                bound.remove(&(l.val_is_id, c));
            }
        }
    }
    false
}

/// What a cue-based retrieval found.
#[derive(Clone, Debug, Default)]
pub struct QueryResult {
    pub best: u64,
    pub score: f64,
    pub card: i64,
    pub gm: bool,
    /// The graph match's bindings: literal and the (parent, child) it bound.
    pub binds: Vec<(usize, (Option<u64>, EVal))>,
}

/// The cue for a retrieval: its literals (literal 0 the root), positive leaves, the
/// graph-match order.
pub struct Cue {
    pub lits: Vec<Lit>,
    pub sym_inc: FxMap<u32, u64>,
    pub perfect_card: i64,
    pub order: Vec<usize>,
}

/// `epmem_process_query`'s interval walk.
pub fn run_query(db: &EpDB, cue: Cue, prohib: &[i64], before: i64, after: i64, graph_match: bool, mcv: bool, mut trace: Option<&mut Vec<String>>) -> QueryResult {
    let before2: i64 = if before == 0 { db.time as i64 - 1 } else { before - 1 };
    let root_t: Triple = (None, None, Some(EVal::Node(0)));
    let mut w = Walk {
        lits: cue.lits,
        pedges: vec![Pedge { triple: root_t, is_id: true, lits: vec![0], rows: vec![(0, EVal::Node(0), EP_INF), (0, EVal::Node(0), 0)], pos: 0 }],
        pcache: FxMap::default(),
        ppq: PQ { a: vec![0] },
        uedges: vec![],
        ucache: FxMap::default(),
        uby_pa: FxMap::default(),
        ivs: vec![Iv { u: 0, is_end: true, times: vec![before2, before2], pos: 0 }],
        ipq: PQ { a: vec![0] },
        sym_inc: cue.sym_inc,
        sym_node: FxMap::default(),
        score: 0.0,
        card: 0,
    };
    w.pcache.insert((true, root_t), 0);
    w.add_uedge(Uedge { triple: root_t, is_id: true, ..Default::default() });
    let mut pr = prohib.to_vec();
    pr.sort();
    let mut q = QState { w, cur: before2, after, prohib: pr, best: 0, best_score: 0.0, best_gm: false, best_card: 0, best_bind: vec![], changed: false };
    let order = cue.order;
    let perfect_card = cue.perfect_card;
    // outer
    loop {
        if q.w.ppq.a.is_empty() || !(q.cur > q.after) {
            break;
        }
        q.changed = false;
        let next_edge = q.w.top_p().unwrap_or(0);
        // pedge loop
        loop {
            let Some(top) = q.w.ppq.peek() else { break };
            let t = q.w.pedges[top].time();
            if t == next_edge || t >= q.cur {
                q.w.ppop();
                process_pedge(db, q.after, &mut q, top);
            } else {
                break;
            }
        }
        let next_edge = q.w.top_p().unwrap_or(q.after);
        // interval loop
        loop {
            let Some(top) = q.w.top_i() else { break };
            if !(top > next_edge && q.cur > q.after) {
                break;
            }
            // inner
            loop {
                let Some(vi) = q.w.ipq.peek() else { break };
                if q.w.ivs[vi].time() >= q.cur {
                    q.w.ipop();
                    process_iv(&mut q, vi);
                } else {
                    break;
                }
            }
            let next_iv = q.w.top_i().unwrap_or(q.after);
            let next_ep = next_edge.max(next_iv);
            while let Some(&x) = q.prohib.last() {
                if x > q.cur {
                    q.prohib.pop();
                } else {
                    break;
                }
            }
            while let Some(&x) = q.prohib.last() {
                if q.cur > next_ep && q.cur == x {
                    q.cur -= 1;
                    q.prohib.pop();
                } else {
                    break;
                }
            }
            if let Some(t) = trace.as_deref_mut() {
                t.push(format!("Considering episode (time, cardinality, score) ({}, {}, {:.6})\n", q.cur as u64, q.w.card as u64, q.w.score));
            }
            if consider(graph_match, &order, perfect_card, &mut q, next_ep, mcv) {
                if let Some(t) = trace.as_deref_mut() {
                    t.push(format!("NEW KING (perfect, graph-match): ({}, {})\n", q.w.card == perfect_card, q.best_gm));
                }
            }
            if q.cur == 0 {
                break;
            }
            q.cur = next_ep;
        }
        if q.cur == 0 {
            break;
        }
    }
    QueryResult { best: q.best.max(0) as u64, score: q.best_score, card: q.best_card, gm: q.best_gm, binds: q.best_bind }
}

fn process_pedge(db: &EpDB, after: i64, q: &mut QState, pi: usize) {
    let w = &mut q.w;
    let Some(&(eid, child, _)) = w.pedges[pi].rows.get(w.pedges[pi].pos) else {
        return;
    };
    let (pt, is_id) = (w.pedges[pi].triple, w.pedges[pi].is_id);
    let t: Triple = (pt.0, pt.1, Some(child));
    if is_id {
        if let EVal::Node(cn) = child {
            let lits = w.pedges[pi].lits.clone();
            for li in lits {
                let children = w.lits[li].children.clone();
                for ch in children {
                    w.register(db, after, cn, ch);
                }
            }
        }
    }
    let mut ch = false;
    match w.ucache.get(&(is_id, t)).copied() {
        None => {
            let (st, en) = iv_times(db, is_id, eid, q.cur);
            if !(st.is_empty() && en.is_empty()) {
                let ui = w.add_uedge(Uedge { triple: t, is_id, pedges: vec![pi], ..Default::default() });
                if !st.is_empty() {
                    w.ivs.push(Iv { u: ui, is_end: false, times: st, pos: 0 });
                    let i = w.ivs.len() - 1;
                    w.ipush(i);
                }
                if !en.is_empty() {
                    w.ivs.push(Iv { u: ui, is_end: true, times: en, pos: 0 });
                    let i = w.ivs.len() - 1;
                    w.ipush(i);
                }
            }
        }
        Some(ui) => {
            if !w.uedges[ui].pedges.contains(&pi) {
                w.uedges[ui].pedges.push(pi);
                w.uedges[ui].pedges.sort();
            }
            if w.uedges[ui].activated && w.uedges[ui].count == 1 {
                let lits = w.pedges[pi].lits.clone();
                for li in lits {
                    ch |= w.satisfy(li, t.0, child);
                }
            }
        }
    }
    w.pedges[pi].pos += 1;
    if w.pedges[pi].pos < w.pedges[pi].rows.len() {
        w.ppush(pi);
    }
    q.changed |= ch;
}

fn process_iv(q: &mut QState, vi: usize) {
    let w = &mut q.w;
    let u = w.ivs[vi].u;
    let is_end = w.ivs[vi].is_end;
    let child = w.uedges[u].triple.2.unwrap_or(EVal::Node(0));
    let parent = w.uedges[u].triple.0;
    if is_end {
        w.uedges[u].activated = true;
        w.uedges[u].count += 1;
    } else {
        w.uedges[u].activated = false;
        w.uedges[u].count -= 1;
    }
    let lits: Vec<usize> = w.uedges[u].pedges.iter().flat_map(|&pi| w.pedges[pi].lits.clone()).collect();
    let mut ch = false;
    if is_end {
        if w.uedges[u].count == 1 {
            for li in lits {
                ch |= w.satisfy(li, parent, child);
            }
        }
    } else {
        for li in lits {
            ch |= w.unsatisfy(li, parent, child);
        }
    }
    w.ivs[vi].pos += 1;
    if w.ivs[vi].pos < w.ivs[vi].times.len() {
        w.ipush(vi);
    }
    q.changed |= ch;
}

/// Score the episode beginning the current stretch (Soar's "new king" test).
fn consider(gm: bool, order: &[usize], perfect_card: i64, q: &mut QState, next_ep: i64, mcv: bool) -> bool {
    if !(q.cur > next_ep && q.changed && (q.best == 0 || q.w.score > q.best_score || (gm && q.w.score == q.best_score && !q.best_gm))) {
        return false;
    }
    let mut king = false;
    if q.best == 0 || q.w.score > q.best_score {
        q.best = q.cur;
        q.best_score = q.w.score;
        q.best_card = q.w.card;
        king = true;
    }
    if q.w.card == perfect_card {
        let mut ord = order.to_vec();
        if mcv {
            ord.sort_by_key(|&a| q.w.lits[a].mts.len());
        }
        let found = if gm {
            let mut b = vec![];
            let mut bound = Bound::default();
            if gmatch(&q.w, &ord, &mut b, &mut bound) {
                Some(b)
            } else {
                None
            }
        } else {
            Some(vec![])
        };
        match found {
            Some(b) => {
                q.best = q.cur;
                q.best_gm = true;
                q.cur = 0;
                q.best_bind = b;
                king = true;
            }
            None => q.best_bind.clear(),
        }
    }
    king
}

/// Unused-literal helper for callers building cues.
pub fn sorted_insert(v: &mut Vec<usize>, x: usize) {
    if !v.contains(&x) {
        v.push(x);
        v.sort();
    }
}

#[allow(dead_code)]
fn _unused(_: FxSet<u32>) {}

// ---------------------------------------------------------------------- the file database

use crate::store::Ser;

fn put_edge(e: &EEdge, a: &mut Vec<String>) {
    e.parent.put(a);
    (e.attr as u64).put(a);
    match e.child {
        EVal::Node(n) => {
            a.push("n".into());
            n.put(a)
        }
        EVal::Const(c) => {
            a.push("c".into());
            (c as u64).put(a)
        }
    }
    e.closed.put(a);
    e.closed_lti.put(a);
    match e.now {
        Some(t) => {
            a.push("s".into());
            t.put(a)
        }
        None => a.push("-".into()),
    }
    (e.last_ep as i128).put(a);
    e.maxed.put(a);
    e.lti.put(a);
}

fn get_edge(ts: &[String], i: &mut usize) -> Option<EEdge> {
    let parent = u64::get(ts, i)?;
    let attr = u64::get(ts, i)? as u32;
    let k = ts.get(*i)?.clone();
    *i += 1;
    let child = match k.as_str() {
        "n" => EVal::Node(u64::get(ts, i)?),
        "c" => EVal::Const(u64::get(ts, i)? as u32),
        _ => return None,
    };
    let closed = Vec::<(u64, u64)>::get(ts, i)?;
    let closed_lti = Vec::<u64>::get(ts, i)?;
    let k = ts.get(*i)?.clone();
    *i += 1;
    let now = match k.as_str() {
        "s" => Some(u64::get(ts, i)?),
        "-" => None,
        _ => return None,
    };
    let last_ep = i128::get(ts, i)? as i64;
    let maxed = bool::get(ts, i)?;
    let lti = u64::get(ts, i)?;
    Some(EEdge { parent, attr, child, closed, closed_lti, now, last_ep, maxed, lti })
}

impl EpDB {
    /// The store as kept in a file (`epmem --set database file`): Soar-Rust's own token format
    /// (Soar keeps an SQLite database there).
    pub fn to_text(&self) -> String {
        let mut a: Vec<String> = vec!["soar-rust-epmem".into(), "1".into()];
        (self.rhash.len() as u64).put(&mut a);
        for s in &self.rhash[1..] {
            s.put(&mut a);
        }
        (self.wcs.len() as u64).put(&mut a);
        for e in &self.wcs {
            put_edge(e, &mut a);
        }
        (self.wis.len() as u64).put(&mut a);
        for e in &self.wis {
            put_edge(e, &mut a);
        }
        self.time.put(&mut a);
        self.next_node.put(&mut a);
        crate::store::render(&a)
    }

    /// Read back what `to_text` wrote.
    pub fn from_text(t: &str) -> Option<EpDB> {
        let ts = crate::store::tokens(t);
        if ts.len() < 2 || ts[0] != "soar-rust-epmem" || ts[1] != "1" {
            return None;
        }
        let mut i = 2;
        let mut db = EpDB::default();
        let n = u64::get(&ts, &mut i)? as usize;
        db.rhash.truncate(1);
        db.hash.clear();
        for k in 1..n {
            let s = SSym::get(&ts, &mut i)?;
            db.hash.insert(s.clone(), k as u32);
            db.rhash.push(s);
        }
        let n = u64::get(&ts, &mut i)? as usize;
        for k in 0..n {
            let e = get_edge(&ts, &mut i)?;
            if let EVal::Const(v) = e.child {
                db.wc_idx.insert((e.parent, e.attr, v), k);
            }
            db.wcs.push(e);
        }
        let n = u64::get(&ts, &mut i)? as usize;
        for k in 0..n {
            let e = get_edge(&ts, &mut i)?;
            db.wi_pa.entry((e.parent, e.attr)).or_default().push(k);
            db.wis.push(e);
        }
        db.time = u64::get(&ts, &mut i)?;
        db.next_node = u64::get(&ts, &mut i)?;
        Some(db)
    }
}
