//! The order of Soar's Rete (Lean `Soar/Rete.lean`): Soar 9.6's network, memories and
//! unlinking, modelled function by function to give, for each current match of each rule, the
//! step at which the network last reached its production node, and for each removed match the
//! step of its removal. Which matches exist is the matcher's business (`matching`); this
//! network only orders them.

use crate::matching::{holds_l, NegTree};
use crate::sym::{Sym, Wme};
use crate::syntax::*;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum LRef {
    Loc(u64, u8),
    Sym(Sym),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum LTest {
    Eq(u8, LRef),
    Rel(u8, RelOp, LRef),
    Disj(u8, Vec<Sym>),
    Goal,
    Lti(u8, bool),
    LtiRel(u8, bool, LRef),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct AMKey {
    pub attr: Option<Sym>,
    pub val: Option<Sym>,
    pub acc: bool,
}

pub type TS = BTreeSet<u64>;

fn desc(t: &TS) -> Vec<u64> {
    t.iter().rev().copied().collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Kind {
    #[default]
    Dummy,
    Mem,
    Pos,
    Mp,
    Neg,
    Cn,
    Cnp,
    P,
    /// `DUMMY_MATCHES_BNODE`: collects what a node passes down (`production matches`).
    Dm,
}

#[derive(Clone, Debug, Default)]
pub struct Node {
    pub kind: Kind,
    pub parent: usize,
    pub children: Vec<usize>,
    pub linked: Vec<usize>,
    pub am: usize,
    pub tests: Vec<LTest>,
    pub hash: Option<(u64, u8)>,
    pub nearest: Option<usize>,
    pub r_unl: bool,
    pub l_unl: bool,
    pub tokens: TS,
    pub partner: usize,
    pub prod: usize,
}

#[derive(Clone, Debug)]
pub struct AM {
    pub key: AMKey,
    pub seqs: TS,
    pub beta: Vec<usize>,
}

#[derive(Clone, Debug, Default)]
pub struct Tok {
    pub node: usize,
    pub parent: Option<u64>,
    pub w: Option<u64>,
    pub children: TS,
    pub negrm: Vec<u64>,
    pub left: Option<u64>,
    pub r#ref: Option<Sym>,
    pub key: Option<(String, Vec<u64>)>,
}

#[derive(Clone, Debug)]
pub struct PInfo {
    pub name: String,
    pub depths: Vec<Option<usize>>,
}

#[derive(Clone, Debug)]
pub enum RC {
    Pos(Pat),
    Neg(Pat),
    Ncc(Vec<RC>),
}

pub type MatchKey = (String, Vec<u64>);

#[derive(Clone, Debug)]
pub struct Net {
    pub inited: bool,
    pub nodes: Vec<Node>,
    pub ams: Vec<AM>,
    pub am_ix: HashMap<AMKey, usize>,
    pub toks: HashMap<u64, Tok>,
    pub t_next: u64,
    pub wm: HashMap<u64, Wme>,
    pub w_tok: HashMap<u64, TS>,
    pub ref_ix: HashMap<(usize, Sym), TS>,
    pub rm_tt: HashMap<u64, u64>,
    pub rm_seq: HashMap<(usize, u64), u64>,
    pub rm_id: HashMap<(usize, u64), TS>,
    pub rm_next: u64,
    pub w_am: HashMap<u64, Vec<usize>>,
    pub all_w: BTreeMap<u64, u64>,
    pub all_ix: HashMap<u64, u64>,
    pub all_n: u64,
    pub prods: Vec<PInfo>,
    pub names: HashSet<String>,
    pub live: HashMap<MatchKey, u64>,
    pub gone: HashMap<MatchKey, u64>,
    pub gone_cap: u64,
    pub step: u64,
    pub cached: u64,
    pub goals: Vec<u64>,
    pub ltis: Vec<(u64, u64)>,
    pub letters: HashMap<u64, u64>,
    pub misses: u64,
    pub miss_ex: Vec<String>,
    /// What a `Dm` node received, most recent first (`dummy_matches_node_tokens`).
    pub dm: Vec<(u64, Option<u64>)>,
}

impl Default for Net {
    fn default() -> Self {
        let mut toks = HashMap::new();
        toks.insert(0, Tok { node: 0, parent: None, w: None, ..Default::default() });
        let mut t0 = TS::new();
        t0.insert(0);
        Net {
            inited: false,
            nodes: vec![Node { kind: Kind::Dummy, tokens: t0, ..Default::default() }],
            ams: vec![],
            am_ix: HashMap::new(),
            toks,
            t_next: 1,
            wm: HashMap::new(),
            w_tok: HashMap::new(),
            ref_ix: HashMap::new(),
            rm_tt: HashMap::new(),
            rm_seq: HashMap::new(),
            rm_id: HashMap::new(),
            rm_next: 1,
            w_am: HashMap::new(),
            all_w: BTreeMap::new(),
            all_ix: HashMap::new(),
            all_n: 0,
            prods: vec![],
            names: HashSet::new(),
            live: HashMap::new(),
            gone: HashMap::new(),
            gone_cap: 4096,
            step: 0,
            cached: 0,
            goals: vec![],
            ltis: vec![],
            letters: HashMap::new(),
            misses: 0,
            miss_ex: vec![],
            dm: vec![],
        }
    }
}

fn ts_ins<K: std::hash::Hash + Eq>(m: &mut HashMap<K, TS>, k: K, x: u64) {
    m.entry(k).or_default().insert(x);
}
fn ts_del<K: std::hash::Hash + Eq>(m: &mut HashMap<K, TS>, k: &K, x: u64) {
    if let Some(t) = m.get_mut(k) {
        t.remove(&x);
        if t.is_empty() {
            m.remove(k);
        }
    }
}

fn erase_first<T: PartialEq>(v: &mut Vec<T>, x: &T) {
    if let Some(i) = v.iter().position(|y| y == x) {
        v.remove(i);
    }
}

pub fn field_sym(w: &Wme, f: u8) -> Sym {
    match f {
        0 => Sym::Id(w.id),
        1 => w.attr.clone(),
        _ => w.val.clone(),
    }
}

/// The alpha-memory keys an element can be in, in the order of Soar's tables.
pub fn keys_for(w: &Wme) -> [AMKey; 4] {
    [
        AMKey { attr: None, val: None, acc: w.acc },
        AMKey { attr: Some(w.attr.clone()), val: None, acc: w.acc },
        AMKey { attr: None, val: Some(w.val.clone()), acc: w.acc },
        AMKey { attr: Some(w.attr.clone()), val: Some(w.val.clone()), acc: w.acc },
    ]
}

pub fn am_matches(k: &AMKey, w: &Wme) -> bool {
    w.acc == k.acc && k.attr.as_ref().is_none_or(|a| *a == w.attr) && k.val.as_ref().is_none_or(|v| *v == w.val)
}

/// The Rete form of a pattern at depth `d` (`compile`).
#[allow(clippy::type_complexity)]
pub fn compile(vars: &[(String, u64, u8)], d: u64, p: &Pat) -> (AMKey, Vec<LTest>, Option<(u64, u8)>, Vec<(String, u64, u8)>) {
    let fields: [(u8, &Test); 3] = [(0, &p.id), (1, &p.attr), (2, &p.val)];
    let mut vs: Vec<(String, u64, u8)> = vars.to_vec();
    for (f, t) in fields.iter() {
        for st in t.iter() {
            if let STest::Var(v) = st {
                if !vs.iter().any(|x| x.0 == *v) {
                    vs.push((v.clone().to_string(), d, *f));
                }
            }
        }
    }
    let loc = |v: &str| -> LRef {
        match vs.iter().find(|x| x.0 == v) {
            Some((_, dv, fv)) => LRef::Loc(d - dv, *fv),
            None => LRef::Loc(0, 0),
        }
    };
    let mut attr_k: Option<Sym> = None;
    let mut val_k: Option<Sym> = None;
    let mut tests: Vec<LTest> = if p.goal { vec![LTest::Goal] } else { vec![] };
    let mut hash: Option<(u64, u8)> = None;
    for (f, t) in fields.iter() {
        let f = *f;
        for st in t.iter() {
            match st {
                STest::Var(v) => {
                    if let Some((_, dv, fv)) = vs.iter().find(|x| x.0 == *v) {
                        if *dv == d && *fv == f {
                        } else if f == 0 && hash.is_none() && *dv < d {
                            hash = Some((d - dv, *fv));
                        } else {
                            tests.push(LTest::Eq(f, LRef::Loc(d - dv, *fv)));
                        }
                    }
                }
                STest::Const(c) => {
                    if f == 1 && attr_k.is_none() {
                        attr_k = Some(c.clone());
                    } else if f == 2 && val_k.is_none() {
                        val_k = Some(c.clone());
                    } else {
                        tests.push(LTest::Eq(f, LRef::Sym(c.clone())));
                    }
                }
                STest::Rel(op, Term::Var(y)) => tests.push(LTest::Rel(f, *op, loc(y))),
                STest::Rel(op, Term::Sym(c)) => tests.push(LTest::Rel(f, *op, LRef::Sym(c.clone()))),
                STest::Disj(cs) => tests.push(LTest::Disj(f, cs.clone())),
                STest::Lti(pos) => tests.push(LTest::Lti(f, *pos)),
                STest::LtiRel(pos, Term::Var(y)) => tests.push(LTest::LtiRel(f, *pos, loc(y))),
                STest::LtiRel(pos, Term::Sym(c)) => tests.push(LTest::LtiRel(f, *pos, LRef::Sym(c.clone()))),
            }
        }
    }
    (AMKey { attr: attr_k, val: val_k, acc: p.acc }, tests, hash, vs)
}

/// `treeRC`.
pub fn tree_rc(t: &NegTree) -> RC {
    let mut v: Vec<RC> = t.0.iter().map(|p| RC::Pos(p.clone())).collect();
    for n in &t.1 {
        if n.0.len() == 1 && n.1.is_empty() {
            v.push(RC::Neg(n.0[0].clone()));
        } else {
            v.push(tree_rc(n));
        }
    }
    RC::Ncc(v)
}

/// `toRC`.
pub fn to_rc(c: &Cond) -> RC {
    match c {
        Cond::Pos(p) => RC::Pos(p.clone()),
        Cond::Neg(ps) if ps.len() == 1 => RC::Neg(ps[0].clone()),
        Cond::Neg(ps) => RC::Ncc(ps.iter().map(|p| RC::Pos(p.clone())).collect()),
        Cond::Ncc(ps, ns) => {
            let mut v: Vec<RC> = ps.iter().map(|p| RC::Pos(p.clone())).collect();
            for n in ns {
                if n.len() == 1 {
                    v.push(RC::Neg(n[0].clone()));
                } else {
                    v.push(RC::Ncc(n.iter().map(|p| RC::Pos(p.clone())).collect()));
                }
            }
            RC::Ncc(v)
        }
        Cond::Nccg(ns) => tree_rc(&crate::matching::neg_tree(ns)),
    }
}

impl Net {
    fn tok(&self, t: u64) -> Tok {
        self.toks.get(&t).cloned().unwrap_or_default()
    }
    fn tok_ref(&self, t: u64) -> Option<&Tok> {
        self.toks.get(&t)
    }
    fn w(&self, tt: u64) -> Wme {
        self.wm.get(&tt).cloned().unwrap_or(Wme { id: 0, attr: Sym::Id(0), val: Sym::Id(0), acc: false, dup: 0 })
    }

    fn am_add(&mut self, a: usize, tt: u64, w: &Wme) {
        let q = self.rm_next;
        self.rm_next += 1;
        self.rm_tt.insert(q, tt);
        self.rm_seq.insert((a, tt), q);
        ts_ins(&mut self.rm_id, (a, w.id), q);
        self.w_am.entry(tt).or_default().insert(0, a);
        self.ams[a].seqs.insert(q);
    }

    fn am_del(&mut self, a: usize, tt: u64, w: &Wme) {
        if let Some(q) = self.rm_seq.remove(&(a, tt)) {
            self.rm_tt.remove(&q);
            ts_del(&mut self.rm_id, &(a, w.id), q);
            self.ams[a].seqs.remove(&q);
        }
    }

    fn am_elems(&self, a: usize, r: &Option<Sym>) -> Vec<u64> {
        let qs: Vec<u64> = match r {
            None => desc(&self.ams[a].seqs),
            Some(Sym::Id(i)) => self.rm_id.get(&(a, *i)).map(desc).unwrap_or_default(),
            Some(_) => vec![],
        };
        qs.iter().filter_map(|q| self.rm_tt.get(q).copied()).collect()
    }

    fn am_empty(&self, a: usize) -> bool {
        self.ams[a].seqs.is_empty()
    }

    fn node_toks(&self, node: usize, r: &Option<Sym>) -> Vec<u64> {
        match r {
            None => desc(&self.nodes[node].tokens),
            Some(r) => self.ref_ix.get(&(node, r.clone())).map(desc).unwrap_or_default(),
        }
    }

    fn move_toks(&mut self, ts: &TS, src: usize, dst: usize) {
        for t in desc(ts) {
            let r = self.tok_ref(t).and_then(|x| x.r#ref.clone());
            if let Some(x) = self.toks.get_mut(&t) {
                x.node = dst;
            }
            if let Some(r) = r {
                ts_del(&mut self.ref_ix, &(src, r.clone()), t);
                ts_ins(&mut self.ref_ix, (dst, r), t);
            }
        }
    }

    fn tok_wme(&self, t: u64, up: u64) -> Option<Wme> {
        let mut t = t;
        let mut up = up;
        loop {
            let x = self.tok_ref(t);
            if up <= 1 {
                return x.and_then(|x| x.w).map(|tt| self.w(tt));
            }
            match x.and_then(|x| x.parent) {
                Some(p) => {
                    t = p;
                    up -= 1;
                }
                None => return None,
            }
        }
    }

    fn ref_sym(&self, t: u64, w: &Wme, r: &LRef) -> Option<Sym> {
        match r {
            LRef::Sym(s) => Some(s.clone()),
            LRef::Loc(0, f) => Some(field_sym(w, *f)),
            LRef::Loc(up, f) => self.tok_wme(t, *up).map(|x| field_sym(&x, *f)),
        }
    }

    fn lti_of_sym(&self, s: &Sym) -> Option<u64> {
        match s {
            Sym::Id(n) => self.ltis.iter().find(|x| x.0 == *n).map(|x| x.1),
            _ => None,
        }
    }

    fn test_ok(&self, t: u64, w: &Wme, x: &LTest) -> bool {
        match x {
            LTest::Eq(f, r) => self.ref_sym(t, w, r) == Some(field_sym(w, *f)),
            LTest::Rel(f, op, r) => match self.ref_sym(t, w, r) {
                Some(x) => holds_l(&|n| self.letters.get(&n).copied().unwrap_or(0), *op, &field_sym(w, *f), &x),
                None => false,
            },
            LTest::Disj(f, cs) => cs.contains(&field_sym(w, *f)),
            LTest::Goal => self.goals.contains(&w.id),
            LTest::Lti(f, pos) => self.lti_of_sym(&field_sym(w, *f)).is_some() == *pos,
            LTest::LtiRel(f, pos, r) => {
                let a = self.lti_of_sym(&field_sym(w, *f));
                match r {
                    LRef::Sym(Sym::Int(c)) => {
                        let cn = if c.get() < 0 { 0 } else { c.get() as u64 };
                        (a.is_some() && a == Some(cn)) == *pos
                    }
                    LRef::Sym(_) => !*pos,
                    r => match self.ref_sym(t, w, r) {
                        Some(x) => {
                            let b = self.lti_of_sym(&x);
                            (a.is_some() && a == b) == *pos
                        }
                        None => false,
                    },
                }
            }
        }
    }

    fn tests_ok(&self, t: u64, w: &Wme, ts: &[LTest]) -> bool {
        ts.iter().all(|x| self.test_ok(t, w, x))
    }

    fn hash_ref(&self, h: Option<(u64, u8)>, tok: u64, w: Option<u64>) -> Option<Sym> {
        match h {
            None => None,
            Some((up, f)) => {
                if up == 1 {
                    w.map(|tt| field_sym(&self.w(tt), f))
                } else {
                    self.tok_wme(tok, up - 1).map(|x| field_sym(&x, f))
                }
            }
        }
    }

    fn new_tok(&mut self, node: usize, parent: u64, w: Option<u64>, r: Option<Sym>) -> u64 {
        let t = self.t_next;
        self.t_next += 1;
        self.toks.insert(t, Tok { node, parent: Some(parent), w, r#ref: r.clone(), ..Default::default() });
        self.nodes[node].tokens.insert(t);
        if let Some(x) = self.toks.get_mut(&parent) {
            x.children.insert(t);
        }
        if let Some(tt) = w {
            ts_ins(&mut self.w_tok, tt, t);
        }
        if let Some(r) = r {
            ts_ins(&mut self.ref_ix, (node, r), t);
        }
        t
    }

    fn relink_right(&mut self, node: usize) {
        let mut a = self.nodes[node].nearest;
        while let Some(i) = a {
            if self.nodes[i].r_unl {
                a = self.nodes[i].nearest;
            } else {
                break;
            }
        }
        let am = self.nodes[node].am;
        let b = &mut self.ams[am].beta;
        erase_first(b, &node);
        match a.and_then(|i| b.iter().position(|x| *x == i)) {
            Some(k) => b.insert(k, node),
            None => b.push(node),
        }
        self.nodes[node].r_unl = false;
    }

    fn unlink_right(&mut self, node: usize) {
        let am = self.nodes[node].am;
        erase_first(&mut self.ams[am].beta, &node);
        self.nodes[node].r_unl = true;
    }

    fn relink_left(&mut self, node: usize) {
        let p = self.nodes[node].parent;
        let l = &mut self.nodes[p].linked;
        erase_first(l, &node);
        l.insert(0, node);
        self.nodes[node].l_unl = false;
    }

    fn unlink_left(&mut self, node: usize) {
        let p = self.nodes[node].parent;
        erase_first(&mut self.nodes[p].linked, &node);
        self.nodes[node].l_unl = true;
    }

    fn match_key(&self, pn: usize, tok: u64, w: Option<u64>) -> MatchKey {
        let info = &self.prods[self.nodes[pn].prod];
        let d = info.depths.len();
        let mut above: Vec<Option<u64>> = vec![];
        let mut t = Some(tok);
        let mut k = d.saturating_sub(1);
        while k > 0 {
            match t {
                None => break,
                Some(t2) => {
                    let y = self.tok_ref(t2);
                    above.insert(0, y.and_then(|y| y.w));
                    t = y.and_then(|y| y.parent);
                    k -= 1;
                }
            }
        }
        above.push(w);
        let mut pairs: Vec<(usize, u64)> = info
            .depths
            .iter()
            .zip(above.iter())
            .filter_map(|(i, w)| match (i, w) {
                (Some(i), Some(tt)) => Some((*i, *tt)),
                _ => None,
            })
            .collect();
        pairs.sort_by_key(|x| x.0);
        (info.name.clone(), pairs.into_iter().map(|x| x.1).collect())
    }

    fn join_left(&mut self, node: usize, am: usize, tests: &[LTest], t: u64, r: &Option<Sym>) {
        for rm in self.am_elems(am, r) {
            let w = self.w(rm);
            if self.tests_ok(t, &w, tests) {
                for c in self.nodes[node].children.clone() {
                    self.left_add(c, t, Some(rm));
                }
            }
        }
    }

    fn join_right(&mut self, node: usize, tests: &[LTest], toks: Vec<u64>, wt: u64, w: &Wme) {
        for t in toks {
            if self.tests_ok(t, w, tests) {
                for c in self.nodes[node].children.clone() {
                    self.left_add(c, t, Some(wt));
                }
            }
        }
    }

    fn left_add(&mut self, child: usize, tok: u64, w: Option<u64>) {
        match self.nodes[child].kind {
            Kind::Mem => self.mem_left(child, tok, w),
            Kind::Mp => self.mp_left(child, tok, w),
            Kind::Neg => self.neg_left(child, tok, w),
            Kind::Cn => self.cn_left(child, tok, w),
            Kind::Cnp => self.cnp_left(child, tok, w),
            Kind::P => self.p_left(child, tok, w),
            Kind::Dm => self.dm.insert(0, (tok, w)),
            _ => {}
        }
    }

    fn mem_left(&mut self, node: usize, tok: u64, w: Option<u64>) {
        let r = self.hash_ref(self.nodes[node].hash, tok, w);
        let t = self.new_tok(node, tok, w, r.clone());
        for c in self.nodes[node].linked.clone() {
            self.pos_left(c, t, &r);
        }
    }

    fn pos_left(&mut self, node: usize, t: u64, r: &Option<Sym>) {
        let (r_unl, am) = (self.nodes[node].r_unl, self.nodes[node].am);
        if r_unl {
            self.relink_right(node);
            if self.am_empty(am) {
                self.unlink_left(node);
                return;
            }
        }
        let tests = self.nodes[node].tests.clone();
        self.join_left(node, am, &tests, t, r);
    }

    fn mp_left(&mut self, node: usize, tok: u64, w: Option<u64>) {
        let x = self.nodes[node].clone_head();
        let r = self.hash_ref(x.hash, tok, w);
        let t = self.new_tok(node, tok, w, r.clone());
        if x.l_unl {
            return;
        }
        if x.r_unl {
            self.relink_right(node);
            if self.am_empty(x.am) {
                self.nodes[node].l_unl = true;
                return;
            }
        }
        self.join_left(node, x.am, &x.tests, t, &r);
    }

    fn neg_left(&mut self, node: usize, tok: u64, w: Option<u64>) {
        let x = self.nodes[node].clone_head();
        if x.r_unl {
            self.relink_right(node);
        }
        let r = self.hash_ref(x.hash, tok, w);
        let t = self.new_tok(node, tok, w, r.clone());
        for rm in self.am_elems(x.am, &r) {
            let wm = self.w(rm);
            if self.tests_ok(t, &wm, &x.tests) {
                self.add_negrm(node, t, rm);
            }
        }
        if self.tok(t).negrm.is_empty() {
            for c in self.nodes[node].children.clone() {
                self.left_add(c, t, None);
            }
        }
    }

    fn add_negrm(&mut self, node: usize, left: u64, rm: u64) {
        let nt = self.t_next;
        self.t_next += 1;
        self.toks.insert(nt, Tok { node, parent: None, w: Some(rm), left: Some(left), ..Default::default() });
        ts_ins(&mut self.w_tok, rm, nt);
        if let Some(y) = self.toks.get_mut(&left) {
            y.negrm.insert(0, nt);
        }
    }

    fn cn_left(&mut self, node: usize, tok: u64, w: Option<u64>) {
        for t in self.node_toks(node, &None) {
            let y = self.tok(t);
            if y.parent == Some(tok) && y.w == w {
                return;
            }
        }
        let t = self.new_tok(node, tok, w, None);
        for c in self.nodes[node].children.clone() {
            self.left_add(c, t, None);
        }
    }

    fn real_parent(&self, i: usize) -> usize {
        let x = &self.nodes[i];
        if x.kind == Kind::Pos { self.nodes[x.parent].parent } else { x.parent }
    }

    fn cnp_left(&mut self, node: usize, tok: u64, w: Option<u64>) {
        let partner = self.nodes[node].partner;
        let pp = self.nodes[partner].parent;
        let negrm_tok = self.new_tok(node, tok, w, None);
        let mut temp = self.nodes[node].parent;
        let mut tk = tok;
        let mut ww = w;
        let mut fuel = 1000;
        while temp != pp && fuel > 0 {
            fuel -= 1;
            temp = self.real_parent(temp);
            let y = self.tok(tk);
            ww = y.w;
            tk = y.parent.unwrap_or(0);
        }
        let mut left: Option<u64> = None;
        for t in self.node_toks(partner, &None) {
            let y = self.tok(t);
            if y.parent == Some(tk) && y.w == ww {
                left = Some(t);
                break;
            }
        }
        let l = match left {
            Some(l) => l,
            None => self.new_tok(partner, tk, ww, None),
        };
        if let Some(y) = self.toks.get_mut(&negrm_tok) {
            y.left = Some(l);
        }
        if let Some(y) = self.toks.get_mut(&l) {
            y.negrm.insert(0, negrm_tok);
        }
        let mut fuel2 = 100000;
        while fuel2 > 0 {
            fuel2 -= 1;
            match self.tok_ref(l).and_then(|y| y.children.iter().next_back().copied()) {
                Some(c) => self.remove_tree(c),
                None => break,
            }
        }
    }

    fn p_left(&mut self, node: usize, tok: u64, w: Option<u64>) {
        let t0 = self.new_tok(node, tok, w, None);
        let k = self.match_key(node, tok, w);
        if let Some(y) = self.toks.get_mut(&t0) {
            y.key = Some(k.clone());
        }
        self.step += 1;
        self.live.insert(k, self.step);
    }

    fn pos_right(&mut self, node: usize, wt: u64) {
        let x = self.nodes[node].clone_head();
        if x.l_unl {
            self.relink_left(node);
            if self.nodes[x.parent].tokens.is_empty() {
                self.unlink_right(node);
                return;
            }
        }
        let w = self.w(wt);
        let hashed = self.nodes[x.parent].hash.is_some();
        let toks = self.node_toks(x.parent, &if hashed { Some(Sym::Id(w.id)) } else { None });
        self.join_right(node, &x.tests, toks, wt, &w);
    }

    fn mp_right(&mut self, node: usize, wt: u64) {
        let (l_unl, empty) = (self.nodes[node].l_unl, self.nodes[node].tokens.is_empty());
        if l_unl {
            self.nodes[node].l_unl = false;
            if empty {
                self.unlink_right(node);
                return;
            }
        }
        let w = self.w(wt);
        let x = self.nodes[node].clone_head();
        let toks = self.node_toks(node, &if x.hash.is_some() { Some(Sym::Id(w.id)) } else { None });
        self.join_right(node, &x.tests, toks, wt, &w);
    }

    fn neg_right(&mut self, node: usize, wt: u64) {
        let x = self.nodes[node].clone_head();
        let w = self.w(wt);
        for t in self.node_toks(node, &if x.hash.is_some() { Some(Sym::Id(w.id)) } else { None }) {
            if self.tests_ok(t, &w, &x.tests) {
                self.add_negrm(node, t, wt);
                let mut fuel = 100000;
                while fuel > 0 {
                    fuel -= 1;
                    match self.tok_ref(t).and_then(|y| y.children.iter().next_back().copied()) {
                        Some(c) => self.remove_tree(c),
                        None => break,
                    }
                }
            }
        }
    }

    fn right_add(&mut self, node: usize, wt: u64) {
        match self.nodes[node].kind {
            Kind::Pos => self.pos_right(node, wt),
            Kind::Mp => self.mp_right(node, wt),
            Kind::Neg => self.neg_right(node, wt),
            _ => {}
        }
    }

    /// `remove_token_and_subtree`: the leftmost leaf first.
    fn remove_tree(&mut self, root: u64) {
        let mut tok = root;
        let mut fuel = 1000000;
        while fuel > 0 {
            fuel -= 1;
            let mut fuel2 = 100000;
            while fuel2 > 0 {
                fuel2 -= 1;
                match self.tok_ref(tok).and_then(|y| y.children.iter().next_back().copied()) {
                    Some(c) => tok = c,
                    None => break,
                }
            }
            let x = self.tok(tok);
            let par = x.parent.unwrap_or(0);
            let next = self.tok_ref(par).and_then(|y| y.children.range(..tok).next_back().copied()).unwrap_or(par);
            self.nodes[x.node].tokens.remove(&tok);
            if let Some(y) = self.toks.get_mut(&par) {
                y.children.remove(&tok);
            }
            if let Some(tt) = x.w {
                ts_del(&mut self.w_tok, &tt, tok);
            }
            if let Some(r) = &x.r#ref {
                ts_del(&mut self.ref_ix, &(x.node, r.clone()), tok);
            }
            match self.nodes[x.node].kind {
                Kind::Mp => {
                    if !self.nodes[x.node].l_unl && self.nodes[x.node].tokens.is_empty() {
                        self.unlink_right(x.node);
                    }
                }
                Kind::P => {
                    let k = self.match_key(x.node, par, x.w);
                    self.live.remove(&k);
                    self.step += 1;
                    self.gone.insert(k, self.step);
                }
                Kind::Neg => {
                    if self.nodes[x.node].tokens.is_empty() {
                        self.unlink_right(x.node);
                    }
                    for t in &x.negrm {
                        let y = self.tok(*t);
                        if let Some(tt) = y.w {
                            ts_del(&mut self.w_tok, &tt, *t);
                        }
                        self.toks.remove(t);
                    }
                }
                Kind::Mem => {
                    if self.nodes[x.node].tokens.is_empty() {
                        for c in self.nodes[x.node].linked.clone() {
                            self.unlink_right(c);
                        }
                    }
                }
                Kind::Cn => {
                    for t in &x.negrm {
                        let y = self.tok(*t);
                        if let Some(tt) = y.w {
                            ts_del(&mut self.w_tok, &tt, *t);
                        }
                        self.nodes[y.node].tokens.remove(t);
                        if let Some(pp) = y.parent {
                            if let Some(z) = self.toks.get_mut(&pp) {
                                z.children.remove(t);
                            }
                        }
                        self.toks.remove(t);
                    }
                }
                Kind::Cnp => {
                    if let Some(l) = x.left {
                        if let Some(y) = self.toks.get_mut(&l) {
                            erase_first(&mut y.negrm, &tok);
                        }
                        let ly = self.tok(l);
                        if ly.negrm.is_empty() {
                            for c in self.nodes[ly.node].children.clone() {
                                self.left_add(c, l, None);
                            }
                        }
                    }
                }
                _ => {}
            }
            self.toks.remove(&tok);
            if tok == root {
                break;
            }
            tok = next;
        }
    }

    /// `add_wme_to_rete`.
    pub fn add_wme(&mut self, tt: u64, w: Wme) {
        self.wm.insert(tt, w.clone());
        self.all_w.insert(self.all_n, tt);
        self.all_ix.insert(tt, self.all_n);
        self.all_n += 1;
        self.w_am.insert(tt, vec![]);
        for k in keys_for(&w).iter() {
            let a = match self.am_ix.get(k) {
                None => continue,
                Some(a) => *a,
            };
            self.am_add(a, tt, &w);
            let mut cur = self.ams[a].beta.first().copied();
            let mut fuel = 100000;
            while fuel > 0 {
                fuel -= 1;
                match cur {
                    None => break,
                    Some(nd) => {
                        let b = &self.ams[a].beta;
                        let nxt = b.iter().position(|x| *x == nd).and_then(|k| b.get(k + 1).copied());
                        self.right_add(nd, tt);
                        cur = nxt;
                    }
                }
            }
        }
    }

    /// `remove_wme_from_rete`.
    pub fn remove_wme(&mut self, tt: u64) {
        if let Some(k) = self.all_ix.remove(&tt) {
            self.all_w.remove(&k);
        }
        let w = self.w(tt);
        for a in self.w_am.get(&tt).cloned().unwrap_or_default() {
            self.am_del(a, tt, &w);
            if self.ams[a].seqs.is_empty() {
                for nd in self.ams[a].beta.clone() {
                    match self.nodes[nd].kind {
                        Kind::Pos => self.unlink_left(nd),
                        Kind::Mp => self.nodes[nd].l_unl = true,
                        _ => {}
                    }
                }
            }
        }
        self.w_am.remove(&tt);
        let mut fuel = 1000000;
        while fuel > 0 {
            fuel -= 1;
            let t = match self.w_tok.get(&tt).and_then(|s| s.iter().next_back().copied()) {
                None => break,
                Some(t) => t,
            };
            let x = self.tok(t);
            if x.parent.is_none() {
                ts_del(&mut self.w_tok, &tt, t);
                self.toks.remove(&t);
                if let Some(l) = x.left {
                    if let Some(y) = self.toks.get_mut(&l) {
                        erase_first(&mut y.negrm, &t);
                    }
                    if self.tok(l).negrm.is_empty() {
                        for c in self.nodes[x.node].children.clone() {
                            self.left_add(c, l, None);
                        }
                    }
                }
            } else {
                self.remove_tree(t);
            }
        }
        self.wm.remove(&tt);
        self.w_tok.remove(&tt);
    }

    /// `find_or_make_alpha_mem`.
    pub fn am_for(&mut self, k: &AMKey) -> usize {
        if let Some(a) = self.am_ix.get(k) {
            return *a;
        }
        let a = self.ams.len();
        self.ams.push(AM { key: k.clone(), seqs: TS::new(), beta: vec![] });
        self.am_ix.insert(k.clone(), a);
        let general = if k.val.is_some() { self.am_ix.get(&AMKey { val: None, ..k.clone() }).copied() } else { None };
        let src: Vec<u64> = match general {
            Some(g) => self.am_elems(g, &None),
            None => self.all_w.values().rev().copied().collect(),
        };
        for tt in src {
            let w = self.w(tt);
            if am_matches(k, &w) {
                self.am_add(a, tt, &w);
            }
        }
        a
    }

    /// `update_node_with_matches_from_above`.
    fn update_from_above(&mut self, child: usize) {
        let parent = self.nodes[child].parent;
        let par = self.nodes[parent].clone_head();
        match par.kind {
            Kind::Dummy => self.left_add(child, 0, None),
            Kind::Pos | Kind::Mp => {
                if par.r_unl {
                    return;
                }
                let saved = self.nodes[parent].children.clone();
                self.nodes[parent].children = vec![child];
                for rm in self.am_elems(par.am, &None) {
                    self.right_add(parent, rm);
                }
                self.nodes[parent].children = saved;
            }
            _ => {
                for t in desc(&self.nodes[parent].tokens) {
                    if self.tok(t).negrm.is_empty() {
                        self.left_add(child, t, None);
                    }
                }
            }
        }
    }

    fn add_node(&mut self, x: Node) -> usize {
        let i = self.nodes.len();
        let p = x.parent;
        self.nodes.push(x);
        self.nodes[p].children.insert(0, i);
        i
    }

    fn nearest_same_am(&self, node: usize, am: usize) -> Option<usize> {
        let mut node = node;
        loop {
            let x = &self.nodes[node];
            if x.kind == Kind::Dummy {
                return None;
            }
            let up = if x.kind == Kind::Cn { self.nodes[x.partner].parent } else { self.real_parent(node) };
            let y = &self.nodes[up];
            if matches!(y.kind, Kind::Pos | Kind::Mp | Kind::Neg) && y.am == am {
                return Some(up);
            }
            if y.kind == Kind::Dummy {
                return None;
            }
            node = up;
        }
    }

    fn new_pos(&mut self, mem: usize, am: usize, ts: Vec<LTest>) -> usize {
        let i = self.add_node(Node { kind: Kind::Pos, parent: mem, am, tests: ts, ..Default::default() });
        self.relink_left(i);
        let na = self.nearest_same_am(i, am);
        self.nodes[i].nearest = na;
        self.relink_right(i);
        if self.nodes[mem].tokens.is_empty() {
            self.unlink_right(i);
        }
        if self.am_empty(am) && !self.nodes[i].r_unl {
            self.unlink_left(i);
        }
        i
    }

    fn new_mp(&mut self, parent: usize, hash: Option<(u64, u8)>, am: usize, ts: Vec<LTest>) -> usize {
        let mem = self.add_node(Node { kind: Kind::Mem, parent, hash, ..Default::default() });
        self.update_from_above(mem);
        let pos = self.new_pos(mem, am, ts);
        let pn_l_unl = self.nodes[pos].l_unl;
        let mn_tokens = self.nodes[mem].tokens.clone();
        {
            let y = &mut self.nodes[pos];
            y.kind = Kind::Mp;
            y.parent = parent;
            y.hash = hash;
            y.tokens = mn_tokens.clone();
            y.l_unl = pn_l_unl;
        }
        self.move_toks(&mn_tokens, mem, pos);
        {
            let p = &mut self.nodes[parent].children;
            erase_first(p, &mem);
            p.insert(0, pos);
        }
        let m = &mut self.nodes[mem];
        m.kind = Kind::Dummy;
        m.children = vec![];
        m.tokens = TS::new();
        m.linked = vec![];
        pos
    }

    fn split_mp(&mut self, mp: usize) -> usize {
        let x = self.nodes[mp].clone_head();
        let xt = self.nodes[mp].tokens.clone();
        erase_first(&mut self.nodes[x.parent].children, &mp);
        let mem = self.add_node(Node { kind: Kind::Mem, parent: x.parent, hash: x.hash, tokens: xt.clone(), children: vec![mp], ..Default::default() });
        self.move_toks(&xt, mp, mem);
        {
            let y = &mut self.nodes[mp];
            y.kind = Kind::Pos;
            y.parent = mem;
            y.tokens = TS::new();
            y.l_unl = false;
        }
        self.relink_left(mp);
        if x.l_unl {
            self.unlink_left(mp);
        }
        mem
    }

    fn pos_cond(&mut self, parent: usize, am: usize, ts: Vec<LTest>, hash: Option<(u64, u8)>) -> usize {
        let hashed = hash.is_some();
        let fits = |y: &Node, k: Kind| y.kind == k && y.hash.is_some() == hashed && (!hashed || y.hash == hash);
        let mem_n = self.nodes[parent].children.iter().copied().find(|c| fits(&self.nodes[*c], Kind::Mem));
        match mem_n {
            Some(m) => {
                for c in self.nodes[m].children.clone() {
                    let y = &self.nodes[c];
                    if y.kind == Kind::Pos && y.am == am && y.tests == ts {
                        return c;
                    }
                }
                self.new_pos(m, am, ts)
            }
            None => {
                let mp_n = self.nodes[parent].children.iter().copied().find(|c| fits(&self.nodes[*c], Kind::Mp));
                match mp_n {
                    Some(mp) => {
                        let y = &self.nodes[mp];
                        if y.am == am && y.tests == ts {
                            return mp;
                        }
                        let m = self.split_mp(mp);
                        self.new_pos(m, am, ts)
                    }
                    None => self.new_mp(parent, hash, am, ts),
                }
            }
        }
    }

    fn neg_cond(&mut self, parent: usize, am: usize, ts: Vec<LTest>, hash: Option<(u64, u8)>) -> usize {
        for c in self.nodes[parent].children.clone() {
            let y = &self.nodes[c];
            if y.kind == Kind::Neg && y.am == am && y.hash == hash && y.tests == ts {
                return c;
            }
        }
        let i = self.add_node(Node { kind: Kind::Neg, parent, am, tests: ts, hash, ..Default::default() });
        let na = self.nearest_same_am(i, am);
        self.nodes[i].nearest = na;
        self.relink_right(i);
        self.update_from_above(i);
        if self.nodes[i].tokens.is_empty() {
            self.unlink_right(i);
        }
        i
    }

    fn new_cn(&mut self, parent: usize, bottom: usize) -> usize {
        let mut sub_top = bottom;
        let mut fuel = 10000;
        while fuel > 0 {
            fuel -= 1;
            let x = &self.nodes[sub_top];
            if x.parent == parent {
                break;
            }
            sub_top = x.parent;
        }
        let cn = self.nodes.len();
        let cnp = cn + 1;
        self.nodes.push(Node { kind: Kind::Cn, parent, partner: cnp, ..Default::default() });
        self.nodes.push(Node { kind: Kind::Cnp, parent: bottom, partner: cn, ..Default::default() });
        {
            let ch = &mut self.nodes[parent].children;
            erase_first(ch, &sub_top);
            ch.insert(0, cn);
            ch.insert(0, sub_top);
        }
        self.nodes[bottom].children.insert(0, cnp);
        self.update_from_above(cnp);
        self.update_from_above(cn);
        cn
    }

    fn build(&mut self, vars: Vec<(String, u64, u8)>, d: u64, parent: usize, cs: &[RC]) -> (usize, Vec<(String, u64, u8)>) {
        let (c, rest) = match cs.split_first() {
            None => return (parent, vars),
            Some(x) => x,
        };
        match c {
            RC::Pos(p) => {
                let (k, ts, h, vs) = compile(&vars, d, p);
                let am = self.am_for(&k);
                let nd = self.pos_cond(parent, am, ts, h);
                self.build(vs, d + 1, nd, rest)
            }
            RC::Neg(p) => {
                let (k, ts, h, _) = compile(&vars, d, p);
                let am = self.am_for(&k);
                let nd = self.neg_cond(parent, am, ts, h);
                self.build(vars, d + 1, nd, rest)
            }
            RC::Ncc(sub) => {
                let (bottom, _) = self.build(vars.clone(), d, parent, sub);
                let mut found = None;
                for ch in self.nodes[parent].children.clone() {
                    let y = &self.nodes[ch];
                    if y.kind == Kind::Cn && self.nodes[y.partner].parent == bottom {
                        found = Some(ch);
                        break;
                    }
                }
                let nd = match found {
                    Some(f) => f,
                    None => self.new_cn(parent, bottom),
                };
                self.build(vars, d + 1, nd, rest)
            }
        }
    }

    /// The production node of a rule.
    pub fn p_node_of(&self, name: &str) -> Option<usize> {
        (0..self.nodes.len()).find(|&i| self.nodes[i].kind == Kind::P && self.prods[self.nodes[i].prod].name == name)
    }

    /// `real_parent_node`.
    pub fn real_parent_of(&self, i: usize) -> usize {
        self.real_parent(i)
    }

    /// `get_all_left_tokens_emerging_from_node`: (token, element) pairs, most recent first.
    pub fn emerging(&self, node: usize) -> Vec<(u64, Option<u64>)> {
        let mut n = self.clone();
        n.dm.clear();
        let d = n.nodes.len();
        n.nodes.push(Node { kind: Kind::Dm, parent: node, ..Default::default() });
        n.update_from_above(d);
        n.dm
    }

    /// The elements of a token, from the top of the network down (`print_whole_token`).
    pub fn tok_wmes(&self, t: u64) -> Vec<u64> {
        let mut out = vec![];
        let mut t = Some(t);
        while let Some(x) = t {
            if x == 0 {
                break;
            }
            let y = self.tok_ref(x);
            if let Some(w) = y.and_then(|y| y.w) {
                out.push(w);
            }
            t = y.and_then(|y| y.parent);
        }
        out.reverse();
        out
    }

    /// An alpha memory's elements, newest first (`right_mems`).
    pub fn am_wmes(&self, am: usize) -> Vec<u64> {
        self.am_elems(am, &None)
    }

    /// `count_rete_tokens_for_production`: the tokens in the memories above a production node
    /// (not in positive join nodes, which keep none).
    pub fn count_tokens(&self, pn: usize) -> u64 {
        let mut node = self.nodes[pn].parent;
        let mut count = 0;
        while node != 0 {
            let x = &self.nodes[node];
            if x.kind != Kind::Pos {
                count += x.tokens.len() as u64;
            }
            node = if x.kind == Kind::Cn { self.nodes[x.partner].parent } else { x.parent };
        }
        count
    }

    pub fn elem(&self, tt: u64) -> Option<&Wme> {
        self.wm.get(&tt)
    }

    /// `add_production_to_rete`: the conditions in Soar's order, each positive one with its
    /// index among the rule's positive conditions.
    pub fn add_prod(&mut self, name: &str, conds: &[(Option<usize>, Cond)]) {
        if self.names.contains(name) {
            return;
        }
        let rcs: Vec<RC> = conds.iter().map(|c| to_rc(&c.1)).collect();
        let (bottom, _) = self.build(vec![], 1, 0, &rcs);
        let pi = self.prods.len();
        self.prods.push(PInfo { name: name.to_string(), depths: conds.iter().map(|c| c.0).collect() });
        self.names.insert(name.to_string());
        let p = self.add_node(Node { kind: Kind::P, parent: bottom, prod: pi, ..Default::default() });
        self.update_from_above(p);
    }
}

impl Node {
    /// The fields read at the start of a node routine (everything but the token set).
    fn clone_head(&self) -> Node {
        Node {
            kind: self.kind,
            parent: self.parent,
            children: vec![],
            linked: vec![],
            am: self.am,
            tests: self.tests.clone(),
            hash: self.hash,
            nearest: self.nearest,
            r_unl: self.r_unl,
            l_unl: self.l_unl,
            tokens: TS::new(),
            partner: self.partner,
            prod: self.prod,
        }
    }
}
