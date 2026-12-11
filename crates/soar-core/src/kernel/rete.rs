//! Soar's Rete (rete.cpp, SoarGroup/Soar 2b8dae987) over arenas: alpha memories in the order
//! of Soar's alpha hash tables, beta nodes (memory, positive join, memory-positive, negative,
//! conjunctive-negation and its partner, production), tokens, and left/right unlinking.
//!
//! Every list Soar keeps is kept here with the same insertion point (head or tail), because
//! list order decides the order of matches, firings and retractions. Soar's fixed-size hash
//! tables for right memories and tokens are keyed by (alpha memory, identifier) and (node,
//! referent) and filter their buckets by that key, so a per-key list with head insertion visits
//! the same elements in the same order.
//!
//! The semantics follow `crate::rete` (the port of Rete.lean, which models Soar's network) node
//! routine by node routine; that model is the oracle this network is checked against.

use super::list::{self as dl, Head, Link, NIL};

/// Soar's `LOG2_LEFT_HT_SIZE` / `LOG2_RIGHT_HT_SIZE`.
pub const HT_LOG2: u32 = 14;
pub const HT_SIZE: usize = 1 << HT_LOG2;

/// The bucket of key (`a`, `s`) in a token or right-memory table.
#[inline(always)]
pub fn hb(a: u32, s: Sym) -> usize {
    ((a ^ s.wrapping_mul(0x9E37_79B9)).wrapping_mul(0x85EB_CA6B) >> (32 - HT_LOG2)) as usize
}
use crate::links;
use super::core::Kernel;
use super::sym::Sym;
use super::wmem::Wme;
use crate::matching::{holds_l, NegTree};
use crate::sym::Sym as SSym;
use crate::syntax::*;

links!(RmAm, Rm, amlink);
links!(RmBucket, Rm, blink);
links!(RmWme, Rm, wlink);
links!(TokSib, Tok, sib);
links!(TokNode, Tok, nlink);
links!(TokRef, Tok, rlink);
links!(TokWme, Tok, wlink);
links!(TokNeg, Tok, nrlink);
links!(NodeAm, Node, amlink);
links!(NodeLinked, Node, llink);
links!(WmeRete, Wme, rete);

/// Where a test finds its other value: a field of the element `up` levels above (0 = the
/// element being tested), or a constant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KRef {
    Loc(u32, u8),
    Sym(Sym),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KTest {
    Eq(u8, KRef),
    Rel(u8, RelOp, KRef),
    Disj(u8, Vec<Sym>),
    Goal,
    Lti(u8, bool),
    LtiRel(u8, bool, KRef),
    /// `@ c` / `!@ c` with an integer constant (the long-term identifier number).
    LtiNum(u8, bool, u64),
    /// `@ c` / `!@ c` with a non-integer constant: never the same long-term identifier.
    LtiNone(bool),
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
    /// A node taken out of the network (`excise`).
    Dead,
    /// `DUMMY_MATCHES_BNODE`: collects the tokens a node passes down.
    Dm,
}

#[derive(Clone, Debug)]
pub struct Node {
    pub kind: Kind,
    pub parent: u32,
    /// `first_child` / `next_sibling`, head first.
    pub children: Vec<u32>,
    /// A memory node's `first_linked_child` list (left unlinking).
    pub linked: Head,
    pub llink: Link,
    pub in_linked: bool,
    pub am: u32,
    pub amlink: Link,
    pub in_am: bool,
    pub tests: Vec<KTest>,
    /// The referent hashed on: (levels up, field).
    pub hash: Option<(u32, u8)>,
    pub nearest: u32,
    pub r_unl: bool,
    pub l_unl: bool,
    pub tokens: Head,
    pub partner: u32,
    pub prod: u32,
}

impl Node {
    pub fn new(kind: Kind, parent: u32) -> Node {
        Node {
            kind,
            parent,
            children: vec![],
            linked: Head::default(),
            llink: Link::default(),
            in_linked: false,
            am: NIL,
            amlink: Link::default(),
            in_am: false,
            tests: vec![],
            hash: None,
            nearest: NIL,
            r_unl: false,
            l_unl: false,
            tokens: Head::default(),
            partner: NIL,
            prod: NIL,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Am {
    /// The constant identifier tested (justifications), or NIL.
    pub id: Sym,
    pub attr: Sym,
    pub val: Sym,
    pub acc: bool,
    pub right_mems: Head,
    pub beta: Head,
    /// `reference_count`: the nodes that use it.
    pub refs: u32,
}

/// A right memory: one element in one alpha memory.
#[derive(Clone, Debug, Default)]
pub struct Rm {
    pub w: u32,
    pub am: u32,
    /// The element's identifier (the bucket key with `am`).
    pub id: Sym,
    pub amlink: Link,
    pub blink: Link,
    pub wlink: Link,
}

#[derive(Clone, Debug)]
pub struct Tok {
    pub node: u32,
    pub parent: u32,
    pub w: u32,
    pub r: Sym,
    pub children: Head,
    pub sib: Link,
    pub nlink: Link,
    pub rlink: Link,
    pub wlink: Link,
    pub negrm: Head,
    pub nrlink: Link,
    pub left: u32,
}

impl Tok {
    pub fn new(node: u32, parent: u32, w: u32, r: Sym) -> Tok {
        Tok {
            node,
            parent,
            w,
            r,
            children: Head::default(),
            sib: Link::default(),
            nlink: Link::default(),
            rlink: Link::default(),
            wlink: Link::default(),
            negrm: Head::default(),
            nrlink: Link::default(),
            left: NIL,
        }
    }
}

/// A rule's condition positions, compact (`PInfo::depths`).
pub fn depths_of(v: Vec<Option<usize>>) -> Box<[u32]> {
    v.into_iter().map(|x| x.map(|i| i as u32).unwrap_or(u32::MAX)).collect()
}

#[derive(Clone, Debug)]
pub struct PInfo {
    pub name: String,
    /// Each condition's position (u32::MAX for none): read by the matcher checks only.
    pub depths: Box<[u32]>,
    pub node: u32,
    /// The kernel's production (`Kernel::prods`), NIL in the matcher checks.
    pub prod: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum RC {
    Pos(Pat),
    Neg(Pat),
    Ncc(Vec<RC>),
}

/// A match for the checks: production and the timetags of its positive conditions in the
/// order the rule lists them.
pub type MatchKey = (u32, Vec<u64>);

/// `compile` (crate::rete) with interned symbols.
type Vars<'a> = Vec<(&'a str, u32, u8)>;

impl Kernel {
    // ---- tokens ----

    fn new_tok(&mut self, node: u32, parent: u32, w: u32, r: Sym) -> u32 {
        let t = self.toks.alloc(Tok::new(node, parent, w, r));
        let items = &mut self.toks.items;
        dl::push_front::<Tok, TokNode>(items, &mut self.nodes[node as usize].tokens, t);
        if parent != NIL {
            let mut h = items[parent as usize].children;
            dl::push_front::<Tok, TokSib>(items, &mut h, t);
            items[parent as usize].children = h;
        }
        if w != NIL {
            dl::push_front::<Tok, TokWme>(items, &mut self.wmes.items[w as usize].tokens, t);
        }
        if r != NIL {
            dl::push_front::<Tok, TokRef>(items, &mut self.tbk[hb(node, r)], t);
        }
        t
    }

    /// The first token of a node's tokens with referent `r` (all tokens when `r` is NIL).
    #[inline]
    fn first_tok(&self, node: u32, hashed: bool, r: Sym) -> u32 {
        if hashed {
            self.tok_in_bucket(self.tbk[hb(node, r)].first, node, r)
        } else {
            self.nodes[node as usize].tokens.first
        }
    }
    #[inline]
    fn next_tok(&self, t: u32, hashed: bool) -> u32 {
        let x = self.toks.get(t);
        if hashed {
            self.tok_in_bucket(x.rlink.next, x.node, x.r)
        } else {
            x.nlink.next
        }
    }
    /// The first token from `t` on in its bucket that belongs to (`node`, `r`).
    #[inline]
    fn tok_in_bucket(&self, mut t: u32, node: u32, r: Sym) -> u32 {
        while t != NIL {
            let x = dl::at(&self.toks.items, t);
            if x.node == node && x.r == r {
                return t;
            }
            t = x.rlink.next;
        }
        NIL
    }
    /// The first right-memory entry from `rm` on in its bucket that belongs to (`am`, `id`).
    #[inline]
    fn rm_in_bucket(&self, mut rm: u32, am: u32, id: Sym) -> u32 {
        while rm != NIL {
            let x = dl::at(&self.rms.items, rm);
            if x.am == am && x.id == id {
                return rm;
            }
            rm = x.blink.next;
        }
        NIL
    }

    #[inline]
    fn tok_wme(&self, t: u32, up: u32) -> u32 {
        let mut t = t;
        let mut up = up;
        loop {
            if t == NIL {
                return NIL;
            }
            let x = self.toks.get(t);
            if up <= 1 {
                return x.w;
            }
            t = x.parent;
            up -= 1;
        }
    }

    // ---- tests ----

    #[inline]
    fn ref_sym(&self, t: u32, w: &Wme, r: KRef) -> Sym {
        match r {
            KRef::Sym(s) => s,
            KRef::Loc(0, f) => w.field(f),
            KRef::Loc(up, f) => {
                let x = self.tok_wme(t, up);
                if x == NIL {
                    NIL
                } else {
                    self.wmes.get(x).field(f)
                }
            }
        }
    }

    #[inline]
    fn lti(&self, s: Sym) -> u64 {
        if s == NIL {
            0
        } else {
            self.syms.get(s).lti
        }
    }

    #[inline(never)]
    fn test_ok(&self, t: u32, w: &Wme, x: &KTest) -> bool {
        match x {
            KTest::Eq(f, r) => self.ref_sym(t, w, *r) == w.field(*f),
            KTest::Rel(f, op, r) => {
                let b = self.ref_sym(t, w, *r);
                if b == NIL {
                    return false;
                }
                let a = w.field(*f);
                if self.syms.get(a).is_id && self.syms.get(b).is_id && self.syms.get(a).idx != NIL && self.syms.get(b).idx != NIL {
                    // identifiers order by name letter, then number (`compare_symbols`)
                    let (x, y) = (self.ids.get(self.syms.get(a).idx), self.ids.get(self.syms.get(b).idx));
                    let c = (x.letter, x.gnum).cmp(&(y.letter, y.gnum));
                    return match op {
                        RelOp::Lt => c.is_lt(),
                        RelOp::Le => c.is_le(),
                        RelOp::Ge => c.is_ge(),
                        RelOp::Gt => c.is_gt(),
                        RelOp::Ne => a != b,
                        RelOp::SameType => true,
                        _ => false,
                    };
                }
                let l = |n: u64| self.letters.get(&n).copied().unwrap_or(0);
                holds_l(&l, *op, self.syms.sym(a), self.syms.sym(b))
            }
            KTest::Disj(f, cs) => cs.contains(&w.field(*f)),
            KTest::Goal => self.syms.get(w.id).goal,
            KTest::Lti(f, pos) => (self.lti(w.field(*f)) != 0) == *pos,
            KTest::LtiNum(f, pos, c) => {
                let a = self.lti(w.field(*f));
                (a != 0 && a == *c) == *pos
            }
            KTest::LtiNone(pos) => !*pos,
            KTest::LtiRel(f, pos, r) => {
                let a = self.lti(w.field(*f));
                let b = self.ref_sym(t, w, *r);
                if b == NIL {
                    return false;
                }
                (a != 0 && a == self.lti(b)) == *pos
            }
        }
    }

    #[inline(always)]
    fn tests_ok(&self, node: u32, t: u32, w: u32) -> bool {
        let tests = &self.nodes[node as usize].tests;
        if tests.is_empty() {
            return true;
        }
        let w = self.wmes.get(w);
        for x in tests.iter() {
            // (equality tests, nearly all of them, inline; the rest out of line)
            let ok = match x {
                KTest::Eq(f, r) => self.ref_sym(t, w, *r) == w.field(*f),
                _ => self.test_ok(t, w, x),
            };
            if !ok {
                return false;
            }
        }
        true
    }

    #[inline]
    fn hash_ref(&self, h: Option<(u32, u8)>, tok: u32, w: u32) -> Sym {
        match h {
            None => NIL,
            Some((up, f)) => {
                let x = if up == 1 { w } else { self.tok_wme(tok, up - 1) };
                if x == NIL {
                    NIL
                } else {
                    self.wmes.get(x).field(f)
                }
            }
        }
    }

    // ---- unlinking ----

    fn dbg_am(&self, op: &str, node: u32) {
        let Some((da, dv)) = self.dbg_am_key else { return };
        let am = self.nodes[node as usize].am as usize;
        let a = &self.ams[am];
        if a.acc || a.id != NIL || a.attr != da || a.val != dv {
            return;
        }
        let mut d = node;
        let mut g = 0;
        while d != NIL && self.nodes[d as usize].kind != Kind::P && g < 1000 {
            g += 1;
            let x = &self.nodes[d as usize];
            d = if x.kind == Kind::Cnp { self.nodes[x.partner as usize].children.first().copied().unwrap_or(NIL) } else { x.children.first().copied().unwrap_or(NIL) };
        }
        let nm = if d != NIL { self.prods[self.nodes[d as usize].prod as usize].name.as_str() } else { "?" };
        let mut pos = 0;
        let mut x = a.beta.first;
        while x != NIL && x != node {
            pos += 1;
            x = self.nodes[x as usize].amlink.next;
        }
        let k = match self.nodes[node as usize].kind { Kind::Mp => "Mp", Kind::Neg => "Neg", _ => "Pos" };
        eprintln!("DAM {} {} {} pos {} tt {}", op, k, nm, if x != NIL { pos } else { -1 }, self.dbg_cur_tt);
    }

    #[inline(always)]
    fn dbg_mp(&self, op: &str, node: u32) {
        if self.dbg_am_key.is_some() {
            self.dbg_mp_slow(op, node);
        }
    }
    #[cold]
    #[inline(never)]
    fn dbg_mp_slow(&self, op: &str, node: u32) {
        let Some((da, dv)) = self.dbg_am_key else { return };
        let a = &self.ams[self.nodes[node as usize].am as usize];
        if a.acc || a.id != NIL || a.attr != da || a.val != dv {
            return;
        }
        let mut d = node;
        let mut g = 0;
        while d != NIL && self.nodes[d as usize].kind != Kind::P && g < 1000 {
            g += 1;
            let x = &self.nodes[d as usize];
            d = if x.kind == Kind::Cnp { self.nodes[x.partner as usize].children.first().copied().unwrap_or(NIL) } else { x.children.first().copied().unwrap_or(NIL) };
        }
        let nm = if d != NIL { self.prods[self.nodes[d as usize].prod as usize].name.as_str() } else { "?" };
        let x = &self.nodes[node as usize];
        let nt = self.tokens_vec(node).len();
        eprintln!("DMP {} {} lunl {} runl {} toks {} tt {}", op, nm, x.l_unl as u8, x.r_unl as u8, nt, self.dbg_cur_tt);
    }

    fn relink_right(&mut self, node: u32) {
        let mut a = self.nodes[node as usize].nearest;
        while a != NIL && self.nodes[a as usize].r_unl {
            a = self.nodes[a as usize].nearest;
        }
        let am = self.nodes[node as usize].am as usize;
        let mut h = self.ams[am].beta;
        if self.nodes[node as usize].in_am {
            dl::remove::<Node, NodeAm>(&mut self.nodes, &mut h, node);
        }
        if a != NIL && self.nodes[a as usize].in_am {
            dl::insert_before::<Node, NodeAm>(&mut self.nodes, &mut h, a, node);
        } else {
            dl::push_back::<Node, NodeAm>(&mut self.nodes, &mut h, node);
        }
        self.ams[am].beta = h;
        let n = &mut self.nodes[node as usize];
        n.in_am = true;
        n.r_unl = false;
        self.dbg_am("relink", node);
    }

    fn unlink_right(&mut self, node: u32) {
        self.dbg_am("unlink", node);
        if self.nodes[node as usize].in_am {
            let am = self.nodes[node as usize].am as usize;
            let mut h = self.ams[am].beta;
            dl::remove::<Node, NodeAm>(&mut self.nodes, &mut h, node);
            self.ams[am].beta = h;
        }
        let n = &mut self.nodes[node as usize];
        n.in_am = false;
        n.r_unl = true;
    }

    fn relink_left(&mut self, node: u32) {
        let p = self.nodes[node as usize].parent as usize;
        let mut h = self.nodes[p].linked;
        if self.nodes[node as usize].in_linked {
            dl::remove::<Node, NodeLinked>(&mut self.nodes, &mut h, node);
        }
        dl::push_front::<Node, NodeLinked>(&mut self.nodes, &mut h, node);
        self.nodes[p].linked = h;
        let n = &mut self.nodes[node as usize];
        n.in_linked = true;
        n.l_unl = false;
    }

    fn unlink_left(&mut self, node: u32) {
        if self.nodes[node as usize].in_linked {
            let p = self.nodes[node as usize].parent as usize;
            let mut h = self.nodes[p].linked;
            dl::remove::<Node, NodeLinked>(&mut self.nodes, &mut h, node);
            self.nodes[p].linked = h;
        }
        let n = &mut self.nodes[node as usize];
        n.in_linked = false;
        n.l_unl = true;
    }

    // ---- left activations ----

    fn left_add(&mut self, child: u32, tok: u32, w: u32) {
        match self.nodes[child as usize].kind {
            Kind::Mem => self.mem_left(child, tok, w),
            Kind::Mp => self.mp_left(child, tok, w),
            Kind::Neg => self.neg_left(child, tok, w),
            Kind::Cn => self.cn_left(child, tok, w),
            Kind::Cnp => self.cnp_left(child, tok, w),
            Kind::P => self.p_left(child, tok, w),
            Kind::Dm => self.dm_toks.insert(0, (tok, w)),
            _ => {}
        }
    }

    /// `get_all_left_tokens_emerging_from_node`: (token, element) pairs, newest first.
    pub fn emerging(&mut self, node: u32) -> Vec<(u32, u32)> {
        self.dm_toks.clear();
        let d = self.nodes.len() as u32;
        self.nodes.push(Node::new(Kind::Dm, node));
        self.update_from_above(d);
        self.nodes.pop();
        std::mem::take(&mut self.dm_toks)
    }

    /// The elements of a token, from the top of the network down (`print_whole_token`).
    pub fn tok_wmes(&self, t: u32) -> Vec<u32> {
        let mut out = vec![];
        let mut t = t;
        while t != 0 && t != NIL {
            let x = self.toks.get(t);
            if x.w != NIL {
                out.push(x.w);
            }
            t = x.parent;
        }
        out.reverse();
        out
    }

    /// An alpha memory's elements, newest first (`right_mems`).
    pub fn am_wmes(&self, am: u32) -> Vec<u32> {
        let mut v = vec![];
        let mut rm = self.ams[am as usize].right_mems.first;
        while rm != NIL {
            v.push(self.rms.get(rm).w);
            rm = self.rms.get(rm).amlink.next;
        }
        v
    }

    /// `count_rete_tokens_for_production`.
    pub fn count_rete_tokens(&self, pnode: u32) -> u64 {
        if pnode == NIL {
            return 0;
        }
        let mut node = self.nodes[pnode as usize].parent;
        let mut count = 0;
        while self.nodes[node as usize].kind != Kind::Dummy {
            let x = &self.nodes[node as usize];
            if x.kind != Kind::Pos {
                count += self.tokens_vec(node).len() as u64;
            }
            node = if x.kind == Kind::Cn { self.nodes[x.partner as usize].parent } else { x.parent };
        }
        count
    }

    /// A match-set change list (`ms_o_assertions`, `ms_i_assertions`, `ms_retractions`).
    pub fn ms_list(&self, h: Head) -> Vec<u32> {
        dl::to_vec::<super::core::MsChange, super::ms::MsAll>(&self.mscs.items, &h)
    }

    #[inline]
    fn children_add(&mut self, node: u32, tok: u32, w: u32) {
        let n = self.nodes[node as usize].children.len();
        for k in 0..n {
            let c = self.nodes[node as usize].children[k];
            self.left_add(c, tok, w);
        }
    }

    /// Join token `t` with the elements of `am` (those with id `r` when `r` is set).
    fn join_left(&mut self, node: u32, am: u32, t: u32, r: Sym, hashed: bool) {
        let mut rm = if hashed {
            self.rm_in_bucket(self.rbk[hb(am, r)].first, am, r)
        } else {
            self.ams[am as usize].right_mems.first
        };
        while rm != NIL {
            let x = self.rms.get(rm);
            let next = if hashed { self.rm_in_bucket(x.blink.next, am, r) } else { x.amlink.next };
            let w = x.w;
            if self.tests_ok(node, t, w) {
                self.children_add(node, t, w);
            }
            rm = next;
        }
    }

    fn mem_left(&mut self, node: u32, tok: u32, w: u32) {
        let h = self.nodes[node as usize].hash;
        let r = self.hash_ref(h, tok, w);
        let t = self.new_tok(node, tok, w, r);
        let mut c = self.nodes[node as usize].linked.first;
        while c != NIL {
            let next = self.nodes[c as usize].llink.next;
            self.pos_left(c, t, r, h.is_some());
            c = next;
        }
    }

    fn pos_left(&mut self, node: u32, t: u32, r: Sym, hashed: bool) {
        let (r_unl, am) = (self.nodes[node as usize].r_unl, self.nodes[node as usize].am);
        if r_unl {
            self.relink_right(node);
            if self.ams[am as usize].right_mems.is_empty() {
                self.unlink_left(node);
                return;
            }
        }
        self.join_left(node, am, t, r, hashed);
    }

    fn mp_left(&mut self, node: u32, tok: u32, w: u32) {
        self.dbg_mp("mpL", node);
        let x = &self.nodes[node as usize];
        let (h, am, l_unl, r_unl) = (x.hash, x.am, x.l_unl, x.r_unl);
        let r = self.hash_ref(h, tok, w);
        let t = self.new_tok(node, tok, w, r);
        if l_unl {
            return;
        }
        if r_unl {
            self.relink_right(node);
            if self.ams[am as usize].right_mems.is_empty() {
                self.nodes[node as usize].l_unl = true;
                return;
            }
        }
        self.join_left(node, am, t, r, h.is_some());
    }

    fn neg_left(&mut self, node: u32, tok: u32, w: u32) {
        let x = &self.nodes[node as usize];
        let (h, am, r_unl) = (x.hash, x.am, x.r_unl);
        if r_unl {
            self.relink_right(node);
        }
        let r = self.hash_ref(h, tok, w);
        let t = self.new_tok(node, tok, w, r);
        let hashed = h.is_some();
        let mut rm = if hashed {
            self.rm_in_bucket(self.rbk[hb(am, r)].first, am, r)
        } else {
            self.ams[am as usize].right_mems.first
        };
        while rm != NIL {
            let x = self.rms.get(rm);
            let next = if hashed { self.rm_in_bucket(x.blink.next, am, r) } else { x.amlink.next };
            let rw = x.w;
            if self.tests_ok(node, t, rw) {
                self.add_negrm(node, t, rw);
            }
            rm = next;
        }
        if self.toks.get(t).negrm.is_empty() {
            self.children_add(node, t, NIL);
        }
    }

    fn add_negrm(&mut self, node: u32, left: u32, w: u32) {
        let mut x = Tok::new(node, NIL, w, NIL);
        x.left = left;
        let nt = self.toks.alloc(x);
        let items = &mut self.toks.items;
        dl::push_front::<Tok, TokWme>(items, &mut self.wmes.items[w as usize].tokens, nt);
        let mut h = items[left as usize].negrm;
        dl::push_front::<Tok, TokNeg>(items, &mut h, nt);
        items[left as usize].negrm = h;
    }

    fn cn_left(&mut self, node: u32, tok: u32, w: u32) {
        let mut t = self.nodes[node as usize].tokens.first;
        while t != NIL {
            let y = self.toks.get(t);
            if y.parent == tok && y.w == w {
                return;
            }
            t = y.nlink.next;
        }
        let t = self.new_tok(node, tok, w, NIL);
        self.children_add(node, t, NIL);
    }

    pub fn real_parent(&self, i: u32) -> u32 {
        let x = &self.nodes[i as usize];
        if x.kind == Kind::Pos {
            self.nodes[x.parent as usize].parent
        } else {
            x.parent
        }
    }

    fn cnp_left(&mut self, node: u32, tok: u32, w: u32) {
        let partner = self.nodes[node as usize].partner;
        let pp = self.nodes[partner as usize].parent;
        let negrm_tok = self.new_tok(node, tok, w, NIL);
        let mut temp = self.nodes[node as usize].parent;
        let mut tk = tok;
        let mut ww = w;
        while temp != pp {
            temp = self.real_parent(temp);
            let y = self.toks.get(tk);
            ww = y.w;
            tk = if y.parent == NIL { 0 } else { y.parent };
        }
        let mut left = NIL;
        let mut t = self.nodes[partner as usize].tokens.first;
        while t != NIL {
            let y = self.toks.get(t);
            if y.parent == tk && y.w == ww {
                left = t;
                break;
            }
            t = y.nlink.next;
        }
        let l = if left != NIL { left } else { self.new_tok(partner, tk, ww, NIL) };
        self.toks.get_mut(negrm_tok).left = l;
        {
            let items = &mut self.toks.items;
            let mut h = items[l as usize].negrm;
            dl::push_front::<Tok, TokNeg>(items, &mut h, negrm_tok);
            items[l as usize].negrm = h;
        }
        loop {
            let c = self.toks.get(l).children.first;
            if c == NIL {
                break;
            }
            self.remove_tree(c);
        }
    }

    fn p_left(&mut self, node: u32, tok: u32, w: u32) {
        let t = self.new_tok(node, tok, w, NIL);
        if !self.rete_only {
            self.p_node_left_addition(node, tok, w, t);
        }
        if self.track {
            let k = self.match_key(node, tok, w);
            self.step += 1;
            self.live.insert(k, self.step);
        }
    }

    /// The match a production-node activation stands for (checks only).
    pub fn match_key(&self, pn: u32, tok: u32, w: u32) -> MatchKey {
        let pi = self.nodes[pn as usize].prod;
        let info = &self.pinfo[pi as usize];
        let d = info.depths.len();
        let mut above: Vec<u32> = vec![];
        let mut t = tok;
        let mut k = d.saturating_sub(1);
        while k > 0 && t != NIL {
            let y = self.toks.get(t);
            above.push(y.w);
            t = y.parent;
            k -= 1;
        }
        above.reverse();
        above.push(w);
        let mut pairs: Vec<(usize, u64)> = info
            .depths
            .iter()
            .zip(above.iter())
            .filter_map(|(&i, w)| match (i, *w) {
                (i, w) if i != u32::MAX && w != NIL => Some((i as usize, self.wmes.get(w).tt)),
                _ => None,
            })
            .collect();
        pairs.sort_by_key(|x| x.0);
        (pi, pairs.into_iter().map(|x| x.1).collect())
    }

    // ---- right activations ----

    fn right_add(&mut self, node: u32, w: u32) {
        match self.nodes[node as usize].kind {
            Kind::Pos => self.pos_right(node, w),
            Kind::Mp => self.mp_right(node, w),
            Kind::Neg => self.neg_right(node, w),
            _ => {}
        }
    }

    fn pos_right(&mut self, node: u32, w: u32) {
        let parent = self.nodes[node as usize].parent;
        if self.nodes[node as usize].l_unl {
            self.relink_left(node);
            if self.nodes[parent as usize].tokens.is_empty() {
                self.unlink_right(node);
                return;
            }
        }
        let hashed = self.nodes[parent as usize].hash.is_some();
        let id = self.wmes.get(w).id;
        let mut t = self.first_tok(parent, hashed, id);
        while t != NIL {
            let next = self.next_tok(t, hashed);
            if self.tests_ok(node, t, w) {
                self.children_add(node, t, w);
            }
            t = next;
        }
    }

    fn mp_right(&mut self, node: u32, w: u32) {
        self.dbg_mp("mpR", node);
        let x = &self.nodes[node as usize];
        if x.l_unl {
            let empty = x.tokens.is_empty();
            self.nodes[node as usize].l_unl = false;
            if empty {
                self.unlink_right(node);
                return;
            }
        }
        let hashed = self.nodes[node as usize].hash.is_some();
        let id = self.wmes.get(w).id;
        let mut t = self.first_tok(node, hashed, id);
        while t != NIL {
            let next = self.next_tok(t, hashed);
            if self.tests_ok(node, t, w) {
                self.children_add(node, t, w);
            }
            t = next;
        }
    }

    fn neg_right(&mut self, node: u32, w: u32) {
        let hashed = self.nodes[node as usize].hash.is_some();
        let id = self.wmes.get(w).id;
        let mut t = self.first_tok(node, hashed, id);
        while t != NIL {
            let next = self.next_tok(t, hashed);
            if self.tests_ok(node, t, w) {
                self.add_negrm(node, t, w);
                loop {
                    let c = self.toks.get(t).children.first;
                    if c == NIL {
                        break;
                    }
                    self.remove_tree(c);
                }
            }
            t = next;
        }
    }

    // ---- removal ----

    fn unlink_tok(&mut self, tok: u32) {
        let x = self.toks.get(tok);
        let (node, parent, w, r) = (x.node, x.parent, x.w, x.r);
        let items = &mut self.toks.items;
        dl::remove::<Tok, TokNode>(items, &mut self.nodes[node as usize].tokens, tok);
        if parent != NIL {
            let mut h = items[parent as usize].children;
            dl::remove::<Tok, TokSib>(items, &mut h, tok);
            items[parent as usize].children = h;
        }
        if w != NIL {
            dl::remove::<Tok, TokWme>(items, &mut self.wmes.items[w as usize].tokens, tok);
        }
        if r != NIL {
            dl::remove::<Tok, TokRef>(items, &mut self.tbk[hb(node, r)], tok);
        }
    }

    /// `remove_token_and_subtree`: the leftmost leaf first.
    fn remove_tree(&mut self, root: u32) {
        let mut tok = root;
        loop {
            loop {
                let c = self.toks.get(tok).children.first;
                if c == NIL {
                    break;
                }
                tok = c;
            }
            let x = self.toks.get(tok);
            let (node, parent, w, left, negrm) = (x.node, x.parent, x.w, x.left, x.negrm);
            let next = if tok == root {
                NIL
            } else if x.sib.next != NIL {
                x.sib.next
            } else {
                parent
            };
            let kind = self.nodes[node as usize].kind;
            if kind == Kind::P {
                if self.track {
                    let k = self.match_key(node, parent, w);
                    self.live.remove(&k);
                    self.step += 1;
                    self.gone.insert(k, self.step);
                }
                if !self.rete_only {
                    self.p_node_left_removal(node, parent, w);
                }
            }
            self.unlink_tok(tok);
            match kind {
                Kind::Mp => {
                    let n = &self.nodes[node as usize];
                    if !n.l_unl && n.tokens.is_empty() {
                        self.unlink_right(node);
                    }
                }
                Kind::Neg => {
                    if self.nodes[node as usize].tokens.is_empty() {
                        self.unlink_right(node);
                    }
                    let mut t = negrm.first;
                    while t != NIL {
                        let y = self.toks.get(t);
                        let (next, yw) = (y.nrlink.next, y.w);
                        if yw != NIL {
                            dl::remove::<Tok, TokWme>(&mut self.toks.items, &mut self.wmes.items[yw as usize].tokens, t);
                        }
                        self.toks.free(t);
                        t = next;
                    }
                }
                Kind::Mem => {
                    if self.nodes[node as usize].tokens.is_empty() {
                        let mut c = self.nodes[node as usize].linked.first;
                        while c != NIL {
                            let next = self.nodes[c as usize].llink.next;
                            self.unlink_right(c);
                            c = next;
                        }
                    }
                }
                Kind::Cn => {
                    let mut t = negrm.first;
                    while t != NIL {
                        let next = self.toks.get(t).nrlink.next;
                        self.unlink_tok(t);
                        self.toks.free(t);
                        t = next;
                    }
                }
                Kind::Cnp => {
                    if left != NIL {
                        {
                            let items = &mut self.toks.items;
                            let mut h = items[left as usize].negrm;
                            dl::remove::<Tok, TokNeg>(items, &mut h, tok);
                            items[left as usize].negrm = h;
                        }
                        if self.toks.get(left).negrm.is_empty() {
                            let ln = self.toks.get(left).node;
                            self.children_add(ln, left, NIL);
                        }
                    }
                }
                _ => {}
            }
            self.toks.free(tok);
            if tok == root {
                break;
            }
            tok = next;
        }
    }

    // ---- working memory ----

    fn am_add(&mut self, a: u32, w: u32) {
        let id = self.wmes.get(w).id;
        let rm = self.rms.alloc(Rm { w, am: a, id, ..Default::default() });
        let items = &mut self.rms.items;
        dl::push_front::<Rm, RmAm>(items, &mut self.ams[a as usize].right_mems, rm);
        dl::push_front::<Rm, RmBucket>(items, &mut self.rbk[hb(a, id)], rm);
        dl::push_front::<Rm, RmWme>(items, &mut self.wmes.items[w as usize].right_mems, rm);
    }

    #[inline]
    fn am_find(&self, id: Sym, attr: Sym, val: Sym, acc: bool) -> u32 {
        self.am_ix.get(&(id, attr, val, acc)).copied().unwrap_or(NIL)
    }

    /// `add_wme_to_rete`: a new element (made with `make_wme`) goes into the alpha memories in
    /// the order of Soar's tables (* *, a *, * v, a v), each followed by its successors.
    pub fn add_wme(&mut self, w: u32) {
        if self.dbg_am_key.is_some() { self.dbg_cur_tt = self.wmes.get(w).tt as i64; }
        if self.debug_msc {
            self.dbg_wme_tt = self.wmes.get(w).tt as i64;
        }
        dl::push_front::<Wme, WmeRete>(&mut self.wmes.items, &mut self.all_wmes, w);
        let x = self.wmes.get_mut(w);
        x.in_rete = true;
        self.num_wmes_in_rete += 1;
        let x = self.wmes.get_mut(w);
        x.right_mems = Head::default();
        x.tokens = Head::default();
        let (id, attr, val, acc) = (x.id, x.attr, x.val, x.acc);
        let with_id = !self.id_ams.is_empty() && self.id_ams.contains_key(&id);
        for (ki, ka, kv) in [(NIL, NIL, NIL), (id, NIL, NIL), (NIL, attr, NIL), (id, attr, NIL), (NIL, NIL, val), (id, NIL, val), (NIL, attr, val), (id, attr, val)] {
            if ki != NIL && !with_id {
                continue;
            }
            let a = self.am_find(ki, ka, kv, acc);
            if a == NIL {
                continue;
            }
            self.am_add(a, w);
            let mut nd = self.ams[a as usize].beta.first;
            while nd != NIL {
                let next = self.nodes[nd as usize].amlink.next;
                if self.debug_msc && self.dbg_am_tt == self.wmes.get(w).tt as i64 {
                    let mut d = nd;
                    let mut g = 0;
                    while d != NIL && self.nodes[d as usize].kind != Kind::P && g < 1000 {
                        g += 1;
                        let x = &self.nodes[d as usize];
                        d = if x.kind == Kind::Cnp { self.nodes[x.partner as usize].children.first().copied().unwrap_or(NIL) } else { x.children.first().copied().unwrap_or(NIL) };
                    }
                    let nm = if d != NIL { self.prods[self.nodes[d as usize].prod as usize].name.clone() } else { "?".into() };
                    eprintln!("AM-VISIT tt {} am ({},{}) {:?} node {} prod {}", self.dbg_am_tt, ka, kv, self.nodes[nd as usize].kind, nd, nm);
                }
                self.right_add(nd, w);
                nd = next;
            }
        }
        if cfg!(feature = "epmem") && self.ep.db.is_some() {
            self.ep_hook_add(w);
        }
    }

    /// `remove_wme_from_rete`.
    pub fn remove_wme(&mut self, w: u32) {
        if cfg!(feature = "epmem") && self.ep.db.is_some() {
            self.ep_hook_remove(w);
        }
        if self.dbg_am_key.is_some() { self.dbg_cur_tt = -(self.wmes.get(w).tt as i64); }
        if self.debug_msc {
            self.dbg_wme_tt = -(self.wmes.get(w).tt as i64);
        }
        dl::remove::<Wme, WmeRete>(&mut self.wmes.items, &mut self.all_wmes, w);
        self.wmes.get_mut(w).in_rete = false;
        self.num_wmes_in_rete -= 1;
        let id = self.wmes.get(w).id;
        let mut rm = self.wmes.get(w).right_mems.first;
        while rm != NIL {
            let x = self.rms.get(rm);
            let (next, a) = (x.wlink.next, x.am);
            let items = &mut self.rms.items;
            dl::remove::<Rm, RmAm>(items, &mut self.ams[a as usize].right_mems, rm);
            dl::remove::<Rm, RmBucket>(items, &mut self.rbk[hb(a, id)], rm);
            self.rms.free(rm);
            if self.ams[a as usize].right_mems.is_empty() {
                let mut nd = self.ams[a as usize].beta.first;
                while nd != NIL {
                    let next = self.nodes[nd as usize].amlink.next;
                    match self.nodes[nd as usize].kind {
                        Kind::Pos => self.unlink_left(nd),
                        Kind::Mp => self.nodes[nd as usize].l_unl = true,
                        _ => {}
                    }
                    nd = next;
                }
            }
            rm = next;
        }
        self.wmes.get_mut(w).right_mems = Head::default();
        loop {
            let t = self.wmes.get(w).tokens.first;
            if t == NIL {
                break;
            }
            let x = self.toks.get(t);
            if x.parent == NIL {
                let (left, node) = (x.left, x.node);
                dl::remove::<Tok, TokWme>(&mut self.toks.items, &mut self.wmes.items[w as usize].tokens, t);
                if left != NIL {
                    let items = &mut self.toks.items;
                    let mut h = items[left as usize].negrm;
                    dl::remove::<Tok, TokNeg>(items, &mut h, t);
                    items[left as usize].negrm = h;
                    self.toks.free(t);
                    if h.is_empty() {
                        self.children_add(node, left, NIL);
                    }
                } else {
                    self.toks.free(t);
                }
            } else {
                self.remove_tree(t);
            }
        }
    }

    // ---- building the network ----

    /// `find_or_make_alpha_mem`.
    pub fn am_for(&mut self, id: Sym, attr: Sym, val: Sym, acc: bool) -> u32 {
        let a = self.am_find(id, attr, val, acc);
        if a != NIL {
            return a;
        }
        let am = Am { id, attr, val, acc, right_mems: Head::default(), beta: Head::default(), refs: 0 };
        let a = match self.free_ams.pop() {
            Some(i) => {
                self.ams[i as usize] = am;
                i
            }
            None => {
                self.ams.push(am);
                (self.ams.len() - 1) as u32
            }
        };
        self.am_ix.insert((id, attr, val, acc), a);
        if id != NIL {
            *self.id_ams.entry(id).or_insert(0) += 1;
        }
        let mut general = if id != NIL { self.am_find(NIL, attr, val, acc) } else { NIL };
        if general == NIL && val != NIL {
            general = self.am_find(NIL, attr, NIL, acc);
        }
        let src: Vec<u32> = if general != NIL {
            let mut v = vec![];
            let mut rm = self.ams[general as usize].right_mems.first;
            while rm != NIL {
                v.push(self.rms.get(rm).w);
                rm = self.rms.get(rm).amlink.next;
            }
            v
        } else {
            dl::to_vec::<Wme, WmeRete>(&self.wmes.items, &self.all_wmes)
        };
        for w in src {
            let x = self.wmes.get(w);
            if x.acc == acc && (id == NIL || id == x.id) && (attr == NIL || attr == x.attr) && (val == NIL || val == x.val) {
                self.am_add(a, w);
            }
        }
        a
    }

    fn tokens_vec(&self, node: u32) -> Vec<u32> {
        dl::to_vec::<Tok, TokNode>(&self.toks.items, &self.nodes[node as usize].tokens)
    }

    /// `update_node_with_matches_from_above`.
    fn update_from_above(&mut self, child: u32) {
        let parent = self.nodes[child as usize].parent;
        let par = &self.nodes[parent as usize];
        match par.kind {
            Kind::Dummy => self.left_add(child, 0, NIL),
            Kind::Pos | Kind::Mp => {
                if par.r_unl {
                    return;
                }
                let am = par.am;
                let saved = std::mem::replace(&mut self.nodes[parent as usize].children, vec![child]);
                let mut ws = vec![];
                let mut rm = self.ams[am as usize].right_mems.first;
                while rm != NIL {
                    ws.push(self.rms.get(rm).w);
                    rm = self.rms.get(rm).amlink.next;
                }
                for w in ws {
                    self.right_add(parent, w);
                }
                self.nodes[parent as usize].children = saved;
            }
            _ => {
                for t in self.tokens_vec(parent) {
                    if self.toks.get(t).negrm.is_empty() {
                        self.left_add(child, t, NIL);
                    }
                }
            }
        }
    }

    /// A node slot: a deallocated one if any (newest first), else a new one.
    fn alloc_node(&mut self, x: Node) -> u32 {
        if x.am != NIL {
            self.ams[x.am as usize].refs += 1;
        }
        match self.free_nodes.pop() {
            Some(i) => {
                self.nodes[i as usize] = x;
                i
            }
            None => {
                self.nodes.push(x);
                (self.nodes.len() - 1) as u32
            }
        }
    }

    /// Marks a node dead and returns its slot (and its vectors' memory) to the pool.
    fn free_node(&mut self, node: u32) {
        let n = &mut self.nodes[node as usize];
        n.kind = Kind::Dead;
        n.children = vec![];
        n.tests = vec![];
        let am = std::mem::replace(&mut n.am, NIL);
        self.free_nodes.push(node);
        if am != NIL {
            self.ams[am as usize].refs -= 1;
            if self.ams[am as usize].refs == 0 {
                self.remove_alpha_mem(am);
            }
        }
    }

    /// `remove_ref_to_alpha_mem` at zero: the memory leaves the table with its elements.
    fn remove_alpha_mem(&mut self, a: u32) {
        let (id, attr, val, acc) = {
            let x = &self.ams[a as usize];
            (x.id, x.attr, x.val, x.acc)
        };
        self.am_ix.remove(&(id, attr, val, acc));
        if id != NIL {
            if let Some(n) = self.id_ams.get_mut(&id) {
                *n -= 1;
                if *n == 0 {
                    self.id_ams.remove(&id);
                }
            }
        }
        while self.ams[a as usize].right_mems.first != NIL {
            let rm = self.ams[a as usize].right_mems.first;
            let w = self.rms.get(rm).w;
            let id = self.wmes.get(w).id;
            let items = &mut self.rms.items;
            dl::remove::<Rm, RmAm>(items, &mut self.ams[a as usize].right_mems, rm);
            dl::remove::<Rm, RmBucket>(items, &mut self.rbk[hb(a, id)], rm);
            dl::remove::<Rm, RmWme>(items, &mut self.wmes.items[w as usize].right_mems, rm);
            self.rms.free(rm);
        }
        self.ams[a as usize].beta = Head::default();
        self.free_ams.push(a);
    }

    fn add_node(&mut self, x: Node) -> u32 {
        let p = x.parent;
        let i = self.alloc_node(x);
        self.nodes[p as usize].children.insert(0, i);
        i
    }

    fn nearest_same_am(&self, node: u32, am: u32) -> u32 {
        let mut node = node;
        loop {
            let x = &self.nodes[node as usize];
            if x.kind == Kind::Dummy {
                return NIL;
            }
            let up = if x.kind == Kind::Cn { self.nodes[x.partner as usize].parent } else { self.real_parent(node) };
            let y = &self.nodes[up as usize];
            if matches!(y.kind, Kind::Pos | Kind::Mp | Kind::Neg) && y.am == am {
                return up;
            }
            if y.kind == Kind::Dummy {
                return NIL;
            }
            node = up;
        }
    }

    fn new_pos(&mut self, mem: u32, am: u32, ts: Vec<KTest>) -> u32 {
        let mut n = Node::new(Kind::Pos, mem);
        n.am = am;
        n.tests = ts;
        let i = self.add_node(n);
        self.relink_left(i);
        let na = self.nearest_same_am(i, am);
        self.nodes[i as usize].nearest = na;
        self.relink_right(i);
        if self.nodes[mem as usize].tokens.is_empty() {
            self.unlink_right(i);
        }
        if self.ams[am as usize].right_mems.is_empty() && !self.nodes[i as usize].r_unl {
            self.unlink_left(i);
        }
        i
    }

    /// Move a node's tokens to another node (merging or splitting a memory-positive node).
    fn move_toks(&mut self, src: u32, dst: u32) {
        let ts = self.tokens_vec(src);
        for &t in ts.iter().rev() {
            let r = self.toks.get(t).r;
            self.toks.get_mut(t).node = dst;
            if r != NIL {
                let items = &mut self.toks.items;
                dl::remove::<Tok, TokRef>(items, &mut self.tbk[hb(src, r)], t);
                dl::push_front::<Tok, TokRef>(items, &mut self.tbk[hb(dst, r)], t);
            }
        }
        let h = std::mem::take(&mut self.nodes[src as usize].tokens);
        self.nodes[dst as usize].tokens = h;
    }

    fn new_mp(&mut self, parent: u32, hash: Option<(u32, u8)>, am: u32, ts: Vec<KTest>) -> u32 {
        let mut m = Node::new(Kind::Mem, parent);
        m.hash = hash;
        let mem = self.add_node(m);
        self.update_from_above(mem);
        let pos = self.new_pos(mem, am, ts);
        let pn_l_unl = self.nodes[pos as usize].l_unl;
        // `pos` sits on the memory's linked list; the memory goes away.
        self.nodes[mem as usize].linked = Head::default();
        self.move_toks(mem, pos);
        {
            let y = &mut self.nodes[pos as usize];
            y.kind = Kind::Mp;
            y.parent = parent;
            y.hash = hash;
            y.l_unl = pn_l_unl;
            y.in_linked = false;
            y.llink = Link::default();
        }
        {
            let p = &mut self.nodes[parent as usize].children;
            if let Some(k) = p.iter().position(|x| *x == mem) {
                p.remove(k);
            }
            p.insert(0, pos);
        }
        self.free_node(mem);
        pos
    }

    fn split_mp(&mut self, mp: u32) -> u32 {
        let (parent, hash, l_unl) = {
            let x = &self.nodes[mp as usize];
            (x.parent, x.hash, x.l_unl)
        };
        {
            let p = &mut self.nodes[parent as usize].children;
            if let Some(k) = p.iter().position(|x| *x == mp) {
                p.remove(k);
            }
        }
        let mut m = Node::new(Kind::Mem, parent);
        m.hash = hash;
        m.children = vec![mp];
        let mem = self.add_node(m);
        self.move_toks(mp, mem);
        {
            let y = &mut self.nodes[mp as usize];
            y.kind = Kind::Pos;
            y.parent = mem;
            y.l_unl = false;
        }
        self.relink_left(mp);
        if l_unl {
            self.unlink_left(mp);
        }
        mem
    }

    fn pos_cond(&mut self, parent: u32, am: u32, ts: Vec<KTest>, hash: Option<(u32, u8)>) -> u32 {
        let fits = |y: &Node, k: Kind| y.kind == k && y.hash == hash;
        let mem_n = self.nodes[parent as usize].children.iter().copied().find(|c| fits(&self.nodes[*c as usize], Kind::Mem));
        match mem_n {
            Some(m) => {
                for &c in &self.nodes[m as usize].children {
                    let y = &self.nodes[c as usize];
                    if y.kind == Kind::Pos && y.am == am && y.tests == ts {
                        return c;
                    }
                }
                self.new_pos(m, am, ts)
            }
            None => {
                let mp_n = self.nodes[parent as usize].children.iter().copied().find(|c| fits(&self.nodes[*c as usize], Kind::Mp));
                match mp_n {
                    Some(mp) => {
                        let y = &self.nodes[mp as usize];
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

    fn neg_cond(&mut self, parent: u32, am: u32, ts: Vec<KTest>, hash: Option<(u32, u8)>) -> u32 {
        for &c in &self.nodes[parent as usize].children {
            let y = &self.nodes[c as usize];
            if y.kind == Kind::Neg && y.am == am && y.hash == hash && y.tests == ts {
                return c;
            }
        }
        let mut n = Node::new(Kind::Neg, parent);
        n.am = am;
        n.tests = ts;
        n.hash = hash;
        let i = self.add_node(n);
        let na = self.nearest_same_am(i, am);
        self.nodes[i as usize].nearest = na;
        self.relink_right(i);
        self.update_from_above(i);
        if self.nodes[i as usize].tokens.is_empty() {
            self.unlink_right(i);
        }
        i
    }

    fn new_cn(&mut self, parent: u32, bottom: u32) -> u32 {
        let mut sub_top = bottom;
        while self.nodes[sub_top as usize].parent != parent {
            sub_top = self.nodes[sub_top as usize].parent;
        }
        let cn = self.alloc_node(Node::new(Kind::Cn, parent));
        let cnp = self.alloc_node(Node::new(Kind::Cnp, bottom));
        self.nodes[cn as usize].partner = cnp;
        self.nodes[cnp as usize].partner = cn;
        {
            let ch = &mut self.nodes[parent as usize].children;
            if let Some(k) = ch.iter().position(|x| *x == sub_top) {
                ch.remove(k);
            }
            ch.insert(0, cn);
            ch.insert(0, sub_top);
        }
        self.nodes[bottom as usize].children.insert(0, cnp);
        self.update_from_above(cnp);
        self.update_from_above(cn);
        cn
    }

    /// The Rete form of a pattern at depth `d` (`crate::rete::compile`).
    /// (`vs` gains the pattern's new variables.)
    fn compile<'a>(&mut self, vs: &mut Vars<'a>, d: u32, p: &'a Pat) -> (Sym, Sym, Sym, Vec<KTest>, Option<(u32, u8)>) {
        let fields: [(u8, &Test); 3] = [(0, &p.id), (1, &p.attr), (2, &p.val)];
        for (f, t) in fields.iter() {
            for st in t.iter() {
                if let STest::Var(v) = st {
                    if !vs.iter().any(|x| crate::sym::str_eq(x.0, v)) {
                        vs.push((v.as_str(), d, *f));
                    }
                }
            }
        }
        let vs: &Vars = vs;
        let loc = |v: &str| -> KRef {
            match vs.iter().find(|x| crate::sym::str_eq(x.0, v)) {
                Some((_, dv, fv)) => KRef::Loc(d - dv, *fv),
                None => KRef::Loc(0, 0),
            }
        };
        let mut id_k = NIL;
        let mut attr_k = NIL;
        let mut val_k = NIL;
        let mut tests: Vec<KTest> = if p.goal { vec![KTest::Goal] } else { vec![] };
        let mut hash: Option<(u32, u8)> = None;
        for (f, t) in fields.iter() {
            let f = *f;
            for st in t.iter() {
                match st {
                    STest::Var(v) => {
                        if let Some((_, dv, fv)) = vs.iter().find(|x| crate::sym::str_eq(x.0, v)) {
                            if *dv == d && *fv == f {
                            } else if f == 0 && hash.is_none() && *dv < d {
                                hash = Some((d - dv, *fv));
                            } else {
                                tests.push(KTest::Eq(f, KRef::Loc(d - dv, *fv)));
                            }
                        }
                    }
                    STest::Const(c) => {
                        let c = self.syms.intern(c);
                        if f == 0 && id_k == NIL {
                            id_k = c;
                        } else if f == 1 && attr_k == NIL {
                            attr_k = c;
                        } else if f == 2 && val_k == NIL {
                            val_k = c;
                        } else {
                            tests.push(KTest::Eq(f, KRef::Sym(c)));
                        }
                    }
                    STest::Rel(op, Term::Var(y)) => tests.push(KTest::Rel(f, *op, loc(y))),
                    STest::Rel(op, Term::Sym(c)) => {
                        let c = self.syms.intern(c);
                        tests.push(KTest::Rel(f, *op, KRef::Sym(c)))
                    }
                    STest::Disj(cs) => {
                        let cs = cs.iter().map(|c| self.syms.intern(c)).collect();
                        tests.push(KTest::Disj(f, cs))
                    }
                    STest::Lti(pos) => tests.push(KTest::Lti(f, *pos)),
                    STest::LtiRel(pos, Term::Var(y)) => tests.push(KTest::LtiRel(f, *pos, loc(y))),
                    STest::LtiRel(pos, Term::Sym(SSym::Int(c))) => {
                        tests.push(KTest::LtiNum(f, *pos, if c.get() < 0 { 0 } else { c.get() as u64 }))
                    }
                    STest::LtiRel(pos, Term::Sym(_)) => tests.push(KTest::LtiNone(*pos)),
                }
            }
        }
        (id_k, attr_k, val_k, tests, hash)
    }

    fn build<'a>(&mut self, mut vars: Vars<'a>, d: u32, parent: u32, cs: &'a [RC]) -> u32 {
        let (c, rest) = match cs.split_first() {
            None => return parent,
            Some(x) => x,
        };
        match c {
            RC::Pos(p) => {
                let (ki, ka, kv, ts, h) = self.compile(&mut vars, d, p);
                let am = self.am_for(ki, ka, kv, p.acc);
                let nd = self.pos_cond(parent, am, ts, h);
                self.build(vars, d + 1, nd, rest)
            }
            RC::Neg(p) => {
                let n0 = vars.len();
                let (ki, ka, kv, ts, h) = self.compile(&mut vars, d, p);
                vars.truncate(n0);
                let am = self.am_for(ki, ka, kv, p.acc);
                let nd = self.neg_cond(parent, am, ts, h);
                self.build(vars, d + 1, nd, rest)
            }
            RC::Ncc(sub) => {
                let bottom = self.build(vars.clone(), d, parent, sub);
                let mut found = NIL;
                for &ch in &self.nodes[parent as usize].children {
                    let y = &self.nodes[ch as usize];
                    if y.kind == Kind::Cn && self.nodes[y.partner as usize].parent == bottom {
                        found = ch;
                        break;
                    }
                }
                let nd = if found != NIL { found } else { self.new_cn(parent, bottom) };
                self.build(vars, d + 1, nd, rest)
            }
        }
    }

    /// `add_production_to_rete`: the conditions in Soar's order, each positive one with its
    /// index among the rule's positive conditions. Returns the production's index.
    pub fn add_prod(&mut self, name: &str, conds: &[(Option<usize>, Cond)]) -> u32 {
        if let Some(i) = self.prod_ix.get(name) {
            return *i;
        }
        self.add_prod_node(name, conds, NIL)
    }

    /// Build the network for a production and its production node (`prod` is the kernel's
    /// production record, NIL for the matcher checks).
    pub fn add_prod_node(&mut self, name: &str, conds: &[(Option<usize>, Cond)], prod: u32) -> u32 {
        let rcs: Vec<RC> = conds.iter().map(|c| to_rc(&c.1)).collect();
        self.add_prod_node_rcs(name, conds.iter().map(|c| c.0).collect(), &rcs, prod)
    }

    /// `add_prod_node` with the conditions already in the Rete's form.
    pub fn add_prod_node_rcs(&mut self, name: &str, depths: Vec<Option<usize>>, rcs: &[RC], prod: u32) -> u32 {
        let bottom = self.build(vec![], 1, 0, rcs);
        let p = self.make_p_node(name, bottom, prod);
        let pi = self.nodes[p as usize].prod;
        self.pinfo[pi as usize].depths = depths_of(depths);
        self.update_from_above(p);
        pi
    }

    /// The network for a list of conditions: its bottom node and the production nodes
    /// already under it (`build_network_for_condition_list`).
    pub fn build_for_rcs(&mut self, rcs: &[RC]) -> (u32, Vec<u32>) {
        let bottom = self.build(vec![], 1, 0, rcs);
        let ps = self.nodes[bottom as usize].children.iter().copied().filter(|&c| self.nodes[c as usize].kind == Kind::P).collect();
        (bottom, ps)
    }

    /// `make_new_production_node` (not yet filled from above).
    pub fn make_p_node(&mut self, name: &str, bottom: u32, prod: u32) -> u32 {
        let info = PInfo { name: name.to_string(), depths: Box::new([]), node: NIL, prod };
        let pi = match self.free_pinfo.pop() {
            Some(i) => {
                self.pinfo[i as usize] = info;
                i
            }
            None => {
                self.pinfo.push(info);
                (self.pinfo.len() - 1) as u32
            }
        };
        self.prod_ix.insert(name.to_string(), pi);
        let mut n = Node::new(Kind::P, bottom);
        n.prod = pi;
        let p = self.add_node(n);
        self.pinfo[pi as usize].node = p;
        if prod != NIL {
            self.prods[prod as usize].p_node = p;
        }
        p
    }

    /// `update_node_with_matches_from_above` for a production node.
    pub fn update_p_node_from_above(&mut self, p: u32) {
        self.update_from_above(p);
    }

    /// `excise_production_from_rete` from the production node down (its tokens go, then each
    /// node left without children; split memory nodes are not merged back and alpha memories
    /// stay).
    pub fn excise_p_node(&mut self, p: u32) {
        while self.nodes[p as usize].tokens.first != NIL {
            let t = self.nodes[p as usize].tokens.first;
            self.remove_tree(t);
        }
        let parent = self.nodes[p as usize].parent;
        self.nodes[parent as usize].children.retain(|&c| c != p);
        self.free_node(p);
        if self.nodes[parent as usize].children.is_empty() {
            self.deallocate_node(parent);
        }
    }

    /// `deallocate_rete_node`.
    fn deallocate_node(&mut self, node: u32) {
        let kind = self.nodes[node as usize].kind;
        if kind == Kind::Dummy || kind == Kind::Dead {
            return;
        }
        let parent = self.nodes[node as usize].parent;
        if kind == Kind::Cn {
            let partner = self.nodes[node as usize].partner;
            self.deallocate_node(partner);
        }
        let split_bottom = kind == Kind::Pos;
        if !split_bottom {
            while self.nodes[node as usize].tokens.first != NIL {
                let t = self.nodes[node as usize].tokens.first;
                self.remove_tree(t);
            }
        }
        if matches!(kind, Kind::Pos | Kind::Mp | Kind::Neg) && !self.nodes[node as usize].r_unl {
            self.unlink_right(node);
        }
        self.nodes[parent as usize].children.retain(|&c| c != node);
        if split_bottom && !self.nodes[node as usize].l_unl {
            self.unlink_left(node);
        }
        self.free_node(node);
        if self.nodes[parent as usize].children.is_empty() {
            self.deallocate_node(parent);
        }
    }

    /// A new element (not yet in the Rete).
    pub fn make_wme_s(&mut self, id: &SSym, attr: &SSym, val: &SSym, acc: bool, tt: u64) -> u32 {
        let (i, a, v) = (self.syms.intern(id), self.syms.intern(attr), self.syms.intern(val));
        self.wmes.alloc(Wme::new(i, a, v, acc, tt))
    }

    pub fn free_wme(&mut self, w: u32) {
        self.wmes.free(w);
    }

    /// The number of live tokens (excluding the dummy top token).
    pub fn token_count(&self) -> usize {
        self.toks.items.len() - self.toks.free_len() - 1
    }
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

/// `toRC`, taking the condition.
pub fn into_rc(c: Cond) -> RC {
    match c {
        Cond::Pos(p) => RC::Pos(p),
        Cond::Neg(mut ps) if ps.len() == 1 => RC::Neg(ps.pop().unwrap()),
        Cond::Neg(ps) => RC::Ncc(ps.into_iter().map(RC::Pos).collect()),
        Cond::Ncc(ps, ns) => {
            let mut v: Vec<RC> = ps.into_iter().map(RC::Pos).collect();
            for mut n in ns {
                if n.len() == 1 {
                    v.push(RC::Neg(n.pop().unwrap()));
                } else {
                    v.push(RC::Ncc(n.into_iter().map(RC::Pos).collect()));
                }
            }
            RC::Ncc(v)
        }
        c @ Cond::Nccg(_) => to_rc(&c),
    }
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
