//! Explanation-based chunking (Soar 9.6.6's `ebc_*.cpp`), the `chunking` feature of
//! Soar-Rust. With learning on (`chunk always|only|except`), every instantiation in a
//! substate carries its conditions with identities (`add_explanation_to_condition`,
//! `finalize_instantiation`) and its preferences carry the identities of their symbols; a
//! result is then backtraced, the identities unified along the way, and the grounds turned
//! into a variablized rule (a chunk), or a ground one (a justification) when the state does
//! not learn. With learning off (`chunk never`) the justification path of `ebc.rs` is used,
//! which is what Soar does then.

use super::core::*;
use crate::agent::trace::TP;
use crate::agent::Ev;
use super::fx::FxMap;
use super::list::{self as dl, NIL};
use super::sym::Sym;
use super::wm::{PrefAS, PrefI, SlotL};
use crate::sym::Sym as SSym;
use crate::syntax::*;
use std::rc::Rc;

/// `LITERAL_VALUE`: no identity.
pub const LIT: u64 = 0;

/// A test's type (`TestType`, the ones a condition of an instantiation can hold).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TT {
    Eq,
    Ne,
    Lt,
    Gt,
    Le,
    Ge,
    Same,
    CMatch,
    Disj,
    /// `@+` / `@-`
    Lti(bool),
    /// `@` / `!@` against a referent
    LtiRel(bool),
}

/// A test's referent: a symbol, or a variable (a negation's local variable, or a chunk's).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Rf {
    S(Sym),
    V(Rc<str>),
    None,
}

#[derive(Clone, Debug)]
pub struct ETest {
    pub ty: TT,
    pub r: Rf,
    pub disj: Vec<Sym>,
    pub inst: u64,
    pub cinst: u64,
    /// The identity (index into `Ebc::ids`), or NIL.
    pub ident: u32,
    pub force_lit: bool,
}

impl ETest {
    pub fn new(ty: TT, r: Rf, inst: u64) -> ETest {
        ETest { ty, r, disj: vec![], inst, cinst: LIT, ident: NIL, force_lit: false }
    }
    fn has_referent(&self) -> bool {
        !matches!(self.ty, TT::Disj | TT::Lti(_))
    }
}

/// A field's test: Soar's conjunct list, in the order the tests were added (Soar keeps the
/// reverse); the equality test is the first equality added.
/// (nearly every field holds one test: kept inline)
pub type EField = smallvec::SmallVec<[ETest; 1]>;

thread_local! {
    /// The parser's placeholder variables of the rule being explained (`make_placeholder_var`
    /// then `substitute_for_placeholders`): per-letter counters that skip names in use.
    static PLACEHOLDERS: std::cell::RefCell<(std::collections::HashMap<char, u64>, std::collections::HashSet<String>)> = Default::default();
}

fn placeholders_reset(rcs: &[super::rete::RC]) {
    fn vars(rc: &super::rete::RC, out: &mut std::collections::HashSet<String>) {
        match rc {
            super::rete::RC::Pos(p) | super::rete::RC::Neg(p) => {
                for t in [&p.id, &p.attr, &p.val] {
                    for x in t {
                        match x {
                            STest::Var(v) | STest::Rel(_, Term::Var(v)) | STest::LtiRel(_, Term::Var(v)) => {
                                out.insert(v.clone().to_string());
                            }
                            _ => {}
                        }
                    }
                }
            }
            super::rete::RC::Ncc(v) => v.iter().for_each(|r| vars(r, out)),
        }
    }
    let mut used = std::collections::HashSet::new();
    rcs.iter().for_each(|r| vars(r, &mut used));
    PLACEHOLDERS.with(|c| *c.borrow_mut() = (Default::default(), used));
}

/// The name of the placeholder variable for a field without an equality test.
fn placeholder_name(letter: char) -> String {
    let letter = if letter.is_ascii_alphabetic() { letter } else { 'v' };
    let key = letter.to_ascii_lowercase();
    PLACEHOLDERS.with(|c| {
        let mut c = c.borrow_mut();
        loop {
            let n = {
                let e = c.0.entry(key).or_insert(1);
                let n = *e;
                *e += 1;
                n
            };
            let name = format!("{}*{}", letter, n);
            if c.1.insert(name.clone()) {
                return name;
            }
        }
    })
}

/// The placeholder letter of a field (`first_letter_from_test` of the attribute for a value).
fn placeholder_letter(p: &Pat, k: usize) -> char {
    match k {
        0 => 's',
        1 => 'a',
        _ => match p.attr.iter().find_map(|x| match x {
            STest::Var(v) => Some(v.chars().next().unwrap_or('*')),
            STest::Const(c) => Some(match c {
                SSym::Str(t) => t.chars().next().map(|c| c.to_ascii_lowercase()).unwrap_or('*'),
                SSym::Int(_) => 'i',
                SSym::Float(_) => 'f',
                SSym::Id(_) => '*',
            }),
            _ => None,
        }) {
            Some(l) => l,
            None => 'v',
        },
    }
}

fn eq_ix(f: &EField) -> usize {
    f.iter().position(|t| t.ty == TT::Eq).unwrap_or(0)
}

/// A condition with its explanation (`condition` with tests, identities and `bt`).
#[derive(Clone, Debug, Default)]
pub struct ECond {
    /// 0 positive, 1 negative, 2 conjunctive negation.
    pub kind: u8,
    pub f: [EField; 3],
    pub acc: bool,
    pub w: u32,
    pub trace: u32,
    pub inst: u32,
    pub ncc: Vec<ECond>,
}

impl ECond {
    fn eq(&self, k: usize) -> &ETest {
        &self.f[k][eq_ix(&self.f[k])]
    }
    fn eq_mut(&mut self, k: usize) -> &mut ETest {
        let i = eq_ix(&self.f[k]);
        &mut self.f[k][i]
    }
}

/// An RHS value with identities (`rhs_symbol` / funcall).
#[derive(Clone, Debug)]
pub enum ERhs {
    S { r: Rf, inst: u64, cv: u64, ident: u32, unbound: bool },
    Call(String, Vec<ERhs>),
}

/// A preference's identities (`identities`, `inst_identities`, `chunk_inst_identities`,
/// `rhs_func_inst_identities`, `rhs_func_chunk_inst_identities`, `was_unbound_vars`).
#[derive(Clone, Debug)]
pub struct PrefEbc {
    pub ident: [u32; 4],
    pub inst: [u64; 4],
    pub cinst: [u64; 4],
    pub funcs: [Option<ERhs>; 4],
    pub cfuncs: [Option<ERhs>; 4],
    pub unbound: [bool; 4],
}

impl Default for PrefEbc {
    fn default() -> Self {
        PrefEbc { ident: [NIL; 4], inst: [LIT; 4], cinst: [LIT; 4], funcs: Default::default(), cfuncs: Default::default(), unbound: [false; 4] }
    }
}

/// An identity (`Identity`): a node of the identity graph, with its transient learning data.
#[derive(Clone, Debug)]
pub struct Ident {
    pub idset: u64,
    pub joined: u32,
    pub merged: Vec<u32>,
    pub lit: bool,
    pub var: Option<Rc<str>>,
    pub cinst: u64,
    /// The operational condition (index into the rule being built) and field.
    pub op_cond: u32,
    pub op_field: u8,
    pub dirty: bool,
}

/// `chunk singleton` element types.
pub const SG_ANY: u8 = 0;
pub const SG_STATE: u8 = 1;
pub const SG_OPERATOR: u8 = 2;
pub const SG_IDENTIFIER: u8 = 3;
pub const SG_CONSTANT: u8 = 4;

pub fn sg_name(t: u8) -> &'static str {
    match t {
        SG_ANY => "<any>",
        SG_STATE => "<state>",
        SG_OPERATOR => "<operator>",
        SG_IDENTIFIER => "<identifier>",
        SG_CONSTANT => "<constant>",
        _ => "INVALID",
    }
}

#[derive(Clone, Debug)]
pub struct EbcSettings {
    pub learning_on: bool,
    /// 0 always, 1 never, 2 only, 3 except
    pub mode: u8,
    pub bottom_only: bool,
    pub interrupt: bool,
    pub interrupt_warning: bool,
    pub interrupt_watched: bool,
    pub auto_singletons: bool,
    pub add_ltm_links: bool,
    pub allow_local_negations: bool,
    pub allow_opaque: bool,
    pub numbered: bool,
    pub max_chunks: u64,
    /// Soar-Rust setting (not in Soar): drop a justification's repeated positive tests of one
    /// WME (learning on keeps them, as Soar does; merge_conditions runs only for chunks).
    pub merge_justifications: bool,
}

impl Default for EbcSettings {
    fn default() -> Self {
        EbcSettings {
            learning_on: false,
            mode: 1,
            bottom_only: false,
            interrupt: false,
            interrupt_warning: false,
            interrupt_watched: false,
            auto_singletons: true,
            add_ltm_links: false,
            allow_local_negations: true,
            allow_opaque: true,
            numbered: false,
            max_chunks: 50,
            // on by default in Soar-Rust (John 2026-12-11); KJMERGE=0 turns it off for comparisons with Soar
            merge_justifications: cfg!(feature = "chunking") && std::env::var("KJMERGE").map_or(true, |v| v != "0"),
        }
    }
}

/// A cached transitive constraint (`constraint`): an equality test and a relational test of
/// the same field of a local condition.
#[derive(Clone, Debug)]
struct Constraint {
    eq: ETest,
    c: ETest,
}

/// The chunker (`Explanation_Based_Chunker`).
#[derive(Clone, Debug, Default)]
pub struct Ebc {
    pub s: EbcSettings,
    pub ids: Vec<Ident>,
    pub free_ids: Vec<u32>,
    /// Identities in use (not on `free_ids`) at which the next collection runs.
    pub gc_next: usize,
    pub identity_counter: u64,
    pub inst_identity_counter: u64,
    pub cinst_counter: u64,
    pub inst_map: FxMap<u64, u32>,
    /// `instantiation_identities` for symbols (deep copies): symbol to instantiation identity.
    pub sym_ids: FxMap<Sym, u64>,
    /// `deep_copy_sym_expanded`.
    pub dc_sym: Sym,
    pub dirty: Vec<u32>,
    pub singletons: FxMap<Sym, (u8, u8)>,
    pub singleton_order: Vec<Sym>,
    pub chunky: Vec<Sym>,
    pub chunk_free: Vec<Sym>,
    pub chunk_naming_counter: u64,
    pub justification_naming_counter: u64,
    pub chunks_this_d_cycle: u64,
    pub justifications_this_d_cycle: u64,
    pub learning_for_inst: bool,
    pub backtrace_number: u64,
    pub stat_chunks: u64,
    pub stat_justifications: u64,
    /// Per-learning state.
    grounds_tc: u64,
    goal_level: i32,
    results_mgl: i32,
    results_tc: u64,
    results: Vec<u32>,
    extra: Vec<u32>,
    grounds: Vec<(u32, usize)>,
    locals: Vec<(u32, usize)>,
    negated: Vec<ECond>,
    constraints: Vec<Constraint>,
    last_ground: FxMap<u32, (u32, usize)>,
    tested_quiescence: bool,
    tested_local_negation: bool,
    tested_ltm: bool,
    tested_deep_copy: bool,
    correctness_issue: bool,
    /// `var->instantiated_sym` of the variables made for this rule.
    pub var_sym: FxMap<Rc<str>, Sym>,
    var_counts: [u64; 26],
    vars_used: std::collections::HashSet<Rc<str>>,
    linked_stis: Vec<(Rc<str>, Sym)>,
    /// Conditions a repair added (from this index on) get no goal tests
    /// (`add_goal_or_impasse_tests` ran before the repair).
    goal_test_limit: Option<usize>,
}

const FIELDS: [usize; 3] = [0, 1, 2];

impl Kernel {
    // =====================================================================================
    // identities (ebc_identity.cpp, ebc_identity_graph.cpp)
    // =====================================================================================

    fn new_identity(&mut self) -> u32 {
        self.ebc.identity_counter += 1;
        let x = Ident { idset: self.ebc.identity_counter, joined: NIL, merged: vec![], lit: false, var: None, cinst: LIT, op_cond: NIL, op_field: 0, dirty: false };
        let i = match self.ebc.free_ids.pop() {
            Some(i) => {
                self.ebc.ids[i as usize] = x;
                i
            }
            None => {
                self.ebc.ids.push(x);
                (self.ebc.ids.len() - 1) as u32
            }
        };
        self.ebc.ids[i as usize].joined = i;
        i
    }

    #[inline]
    fn jn(&self, i: u32) -> u32 {
        self.ebc.ids[i as usize].joined
    }
    #[inline]
    fn ident_id(&self, i: u32) -> u64 {
        self.ebc.ids[self.jn(i) as usize].idset
    }
    #[inline]
    fn literalized(&self, i: u32) -> bool {
        self.ebc.ids[self.jn(i) as usize].lit
    }
    fn touch(&mut self, j: u32) {
        if !self.ebc.ids[j as usize].dirty {
            self.ebc.ids[j as usize].dirty = true;
            self.ebc.dirty.push(j);
        }
    }
    fn literalize(&mut self, i: u32) {
        let j = self.jn(i);
        self.ebc.ids[j as usize].lit = true;
        self.touch(j);
    }
    fn ident_var(&self, i: u32) -> Option<Rc<str>> {
        self.ebc.ids[self.jn(i) as usize].var.clone()
    }
    fn ident_cinst(&self, i: u32) -> u64 {
        self.ebc.ids[self.jn(i) as usize].cinst
    }
    fn new_cinst(&mut self) -> u64 {
        self.ebc.cinst_counter += 1;
        self.ebc.cinst_counter
    }
    /// `store_variablization`.
    fn store_variablization(&mut self, i: u32, v: Rc<str>, matched: Sym) {
        self.ebc.var_sym.insert(v.clone(), matched);
        let j = self.jn(i);
        let c = self.new_cinst();
        let x = &mut self.ebc.ids[j as usize];
        x.var = Some(v);
        x.cinst = c;
        self.touch(j);
    }
    /// `update_clone_id`.
    fn update_clone_id(&mut self, i: u32) -> u64 {
        let j = self.jn(i);
        if self.ebc.ids[j as usize].cinst == LIT {
            let c = self.new_cinst();
            self.ebc.ids[j as usize].cinst = c;
            self.touch(j);
        }
        self.ebc.ids[j as usize].cinst
    }
    fn set_operational_cond(&mut self, i: u32, c: u32, f: u8) {
        let j = self.jn(i);
        self.ebc.ids[j as usize].op_cond = c;
        self.ebc.ids[j as usize].op_field = f;
        self.touch(j);
    }

    /// `join_identities`.
    fn join_identities(&mut self, from: u32, to: u32) {
        let mut from = self.jn(from);
        let mut to = self.jn(to);
        if from == to {
            return;
        }
        self.touch(from);
        self.touch(to);
        if self.ebc.ids[from as usize].merged.len() > self.ebc.ids[to as usize].merged.len() {
            std::mem::swap(&mut from, &mut to);
        }
        let fm = std::mem::take(&mut self.ebc.ids[from as usize].merged);
        for &p in &fm {
            self.ebc.ids[p as usize].joined = to;
            if self.literalized(p) {
                self.literalize(to);
            }
        }
        // (the from set's members go to the front)
        let mut nm = fm;
        nm.extend(std::mem::take(&mut self.ebc.ids[to as usize].merged));
        nm.push(from);
        self.ebc.ids[to as usize].merged = nm;
        if self.ebc.ids[from as usize].lit {
            self.literalize(to);
        }
        self.ebc.ids[from as usize].joined = to;
    }

    /// Identity collection (Soar frees an identity when its reference count drops to zero,
    /// `IdentitySet_remove_ref`): between decisions, the identities nothing live refers to (a
    /// working-memory element's superstate identities, a live preference's or instantiation's
    /// explanation, the identity map, an identity joined to or merged into a referenced one)
    /// go back on the free list. `KEBCGC=0` never collects, `KEBCGC=stress` collects every
    /// decision.
    pub fn ebc_maybe_gc_identities(&mut self) {
        let mode = {
            static M: std::sync::OnceLock<u8> = std::sync::OnceLock::new();
            *M.get_or_init(|| match std::env::var("KEBCGC").as_deref() {
                Ok("0") => 0,
                Ok("stress") => 2,
                _ => 1,
            })
        };
        let used = self.ebc.ids.len() - self.ebc.free_ids.len();
        if mode == 0 || (mode == 1 && used < self.ebc.gc_next.max(4096)) {
            return;
        }
        let n = self.ebc.ids.len();
        let mut live = vec![false; n];
        let mut work: Vec<u32> = vec![];
        let mark = |i: u32, live: &mut Vec<bool>, work: &mut Vec<u32>| {
            if i != NIL && (i as usize) < live.len() && !live[i as usize] {
                live[i as usize] = true;
                work.push(i);
            }
        };
        fn mark_rhs(r: &ERhs, f: &mut dyn FnMut(u32)) {
            match r {
                ERhs::S { ident, .. } => f(*ident),
                ERhs::Call(_, xs) => xs.iter().for_each(|x| mark_rhs(x, f)),
            }
        }
        fn mark_conds(cs: &[ECond], f: &mut dyn FnMut(u32)) {
            for c in cs {
                for fl in &c.f {
                    for t in fl.iter() {
                        f(t.ident);
                    }
                }
                mark_conds(&c.ncc, f);
            }
        }
        {
            let mut f = |i: u32| mark(i, &mut live, &mut work);
            let wl = self.wmes.live_mask();
            for (k, w) in self.wmes.items.iter().enumerate() {
                if wl[k] {
                    f(w.ss_ident[0]);
                    f(w.ss_ident[1]);
                }
            }
            let pl = self.prefs.live_mask();
            for (k, p) in self.prefs.items.iter().enumerate() {
                if let (true, Some(e)) = (pl[k], p.ebc.as_ref()) {
                    e.ident.iter().for_each(|&i| f(i));
                    for r in e.funcs.iter().chain(e.cfuncs.iter()).flatten() {
                        mark_rhs(r, &mut f);
                    }
                }
            }
            let il = self.insts.live_mask();
            for (k, it) in self.insts.items.iter().enumerate() {
                if il[k] {
                    mark_conds(&it.ec, &mut f);
                }
            }
            self.ebc.inst_map.values().for_each(|&i| f(i));
            self.ebc.dirty.iter().for_each(|&i| f(i));
        }
        while let Some(i) = work.pop() {
            let x = &self.ebc.ids[i as usize];
            let mut more = vec![x.joined];
            more.extend(x.merged.iter().copied());
            for j in more {
                mark(j, &mut live, &mut work);
            }
        }
        let mut free = vec![false; n];
        for &i in &self.ebc.free_ids {
            free[i as usize] = true;
        }
        // (highest first, so the lowest slots are handed out again first)
        for i in (0..n).rev() {
            if !live[i] && !free[i] {
                let x = &mut self.ebc.ids[i];
                x.merged = vec![];
                x.var = None;
                self.ebc.free_ids.push(i as u32);
            }
        }
        let used = n - self.ebc.free_ids.len();
        self.ebc.gc_next = used * 2;
    }

    /// `clean_up_identities`.
    fn clean_up_identities(&mut self) {
        for j in std::mem::take(&mut self.ebc.dirty) {
            let x = &mut self.ebc.ids[j as usize];
            x.var = None;
            x.merged.clear();
            x.dirty = false;
            x.joined = j;
            x.cinst = LIT;
            x.lit = false;
            x.op_cond = NIL;
            x.op_field = 0;
        }
    }

    /// `get_or_add_identity`.
    fn get_or_add_identity(&mut self, id: u64, ident: u32) -> u32 {
        if let Some(&i) = self.ebc.inst_map.get(&id) {
            return i;
        }
        let i = if ident != NIL { ident } else { self.new_identity() };
        self.ebc.inst_map.insert(id, i);
        i
    }

    fn identity_for_id(&self, id: u64) -> u32 {
        self.ebc.inst_map.get(&id).copied().unwrap_or(NIL)
    }

    fn new_inst_identity(&mut self) -> u64 {
        self.ebc.inst_identity_counter += 1;
        self.ebc.inst_identity_counter
    }

    /// Identities are kept for instantiations in substates while learning is on.
    #[inline]
    pub fn ebc_ids_on(&self) -> bool {
        cfg!(feature = "chunking") && self.ebc.s.learning_on
    }

    // =====================================================================================
    // the explanation of an instantiation (add_explanation_to_condition, execute_action)
    // =====================================================================================

    /// The conditions of a new instantiation with their tests and instantiation identities
    /// (`p_node_to_conditions_and_rhs` with `Explanation_Trace`). Returns the binding of
    /// each bound variable: its symbol and instantiation identity.
    pub fn ebc_explain_inst(&mut self, inst: u32) -> FxMap<String, (Sym, u64)> {
        let prod = self.insts.get(inst).prod;
        let store = std::mem::take(&mut self.prods[prod as usize].rcs);
        let rcs = store.get_cached(&self.rc_cache);
        let conds = std::mem::take(&mut self.insts.get_mut(inst).conds);
        let mut b: FxMap<String, (Sym, u64)> = FxMap::default();
        let mut out: Vec<ECond> = Vec::with_capacity(rcs.len());
        placeholders_reset(&rcs);
        for (rc, c) in rcs.iter().zip(conds.iter()) {
            let e = match rc {
                super::rete::RC::Pos(p) => {
                    let mut e = ECond { kind: 0, acc: c.acc, w: c.w, trace: c.trace, inst, ..Default::default() };
                    for (k, (t, s)) in [(&p.id, c.id), (&p.attr, c.attr), (&p.val, c.val)].into_iter().enumerate() {
                        let has_const = t.iter().any(|x| matches!(x, STest::Const(_)));
                        let mut id = LIT;
                        if !has_const {
                            match t.iter().find_map(|x| if let STest::Var(v) = x { Some(v) } else { None }) {
                                Some(v) => match b.get(v.as_str()) {
                                    Some(&(_, i)) => id = i,
                                    None => {
                                        id = self.new_inst_identity();
                                        b.insert(v.clone().to_string(), (s, id));
                                    }
                                },
                                None => {
                                    id = self.new_inst_identity();
                                    if !t.iter().any(|x| matches!(x, STest::Var(_))) {
                                        let _ = placeholder_name(placeholder_letter(p, k));
                                    }
                                }
                            }
                        } else {
                            for x in t {
                                if let STest::Var(v) = x {
                                    b.entry(v.clone().to_string()).or_insert((s, LIT));
                                }
                            }
                        }
                        e.f[k].push(ETest::new(TT::Eq, Rf::S(s), id));
                        self.ebc_other_tests(&mut e.f[k], t, &b, true);
                    }
                    e
                }
                super::rete::RC::Neg(p) => self.ebc_neg_cond(p, 1, &b, inst),
                super::rete::RC::Ncc(v) => {
                    let mut local = b.clone();
                    let mut e = ECond { kind: 2, inst, ..Default::default() };
                    for r in v {
                        e.ncc.push(self.ebc_ncc_cond(r, &mut local, inst));
                    }
                    e
                }
            };
            out.push(e);
        }
        drop(rcs);
        self.prods[prod as usize].rcs = store;
        self.insts.get_mut(inst).conds = conds;
        self.insts.get_mut(inst).ec = out;
        b
    }

    /// The relational, disjunction and LTI tests of a field (`add_explanation_to_condition`'s
    /// rete tests); equality tests against a variable bound elsewhere add nothing when they
    /// name the field's own symbol.
    fn ebc_other_tests(&self, f: &mut EField, t: &Test, b: &FxMap<String, (Sym, u64)>, positive: bool) {
        let first_eq = f.first().map(|x| x.r.clone());
        let mut seen_eq = false;
        for x in t {
            let nt = match x {
                STest::Var(v) => {
                    if !seen_eq {
                        seen_eq = true;
                        continue;
                    }
                    match b.get(v.as_str()) {
                        Some(&(s, i)) => ETest::new(TT::Eq, Rf::S(s), i),
                        None => ETest::new(TT::Eq, Rf::V(v.as_str().into()), LIT),
                    }
                }
                STest::Const(c) => {
                    if !seen_eq {
                        seen_eq = true;
                        continue;
                    }
                    ETest::new(TT::Eq, Rf::S(self.syms.find(c)), LIT)
                }
                STest::Rel(op, r) => {
                    let ty = match op {
                        RelOp::Ne => TT::Ne,
                        RelOp::SameType => TT::Same,
                        RelOp::Lt => TT::Lt,
                        RelOp::Le => TT::Le,
                        RelOp::Ge => TT::Ge,
                        RelOp::Gt => TT::Gt,
                        RelOp::ConstMatch => TT::CMatch,
                    };
                    let mut nt = match r {
                        Term::Var(v) => match b.get(v.as_str()) {
                            Some(&(s, i)) => ETest::new(ty, Rf::S(s), i),
                            None => ETest::new(ty, Rf::V(v.as_str().into()), LIT),
                        },
                        Term::Sym(c) => ETest::new(ty, Rf::S(self.syms.find(c)), LIT),
                    };
                    if ty == TT::CMatch {
                        nt.force_lit = true;
                    }
                    nt
                }
                STest::Disj(cs) => {
                    let mut nt = ETest::new(TT::Disj, Rf::None, LIT);
                    nt.disj = cs.iter().map(|c| self.syms.find(c)).collect();
                    nt
                }
                STest::Lti(yes) => ETest::new(TT::Lti(*yes), Rf::None, LIT),
                STest::LtiRel(yes, r) => match r {
                    Term::Var(v) => match b.get(v.as_str()) {
                        Some(&(s, i)) => ETest::new(TT::LtiRel(*yes), Rf::S(s), i),
                        None => ETest::new(TT::LtiRel(*yes), Rf::V(v.as_str().into()), LIT),
                    },
                    Term::Sym(c) => ETest::new(TT::LtiRel(*yes), Rf::S(self.syms.find(c)), LIT),
                },
            };
            // (`add_constraint_to_explanation`: an equality with the field's own referent)
            if nt.ty == TT::Eq && positive && Some(&nt.r) == first_eq.as_ref() {
                continue;
            }
            f.push(nt);
        }
    }

    /// A negated condition of an instantiation: constants, the symbols of variables bound
    /// outside it (with their identities) and its own variables.
    fn ebc_neg_cond(&self, p: &Pat, kind: u8, b: &FxMap<String, (Sym, u64)>, inst: u32) -> ECond {
        let mut e = ECond { kind, acc: p.acc, inst, ..Default::default() };
        for (k, t) in [&p.id, &p.attr, &p.val].into_iter().enumerate() {
            let first = t.iter().find(|x| matches!(x, STest::Var(_) | STest::Const(_)));
            let eq = match first {
                Some(STest::Const(c)) => ETest::new(TT::Eq, Rf::S(self.syms.find(c)), LIT),
                Some(STest::Var(v)) => match b.get(v.as_str()) {
                    Some(&(s, i)) => ETest::new(TT::Eq, Rf::S(s), i),
                    None => ETest::new(TT::Eq, Rf::V(v.as_str().into()), LIT),
                },
                // (the parser's placeholder variable)
                _ => ETest::new(TT::Eq, Rf::V(placeholder_name(placeholder_letter(p, k)).into()), LIT),
            };
            e.f[k].push(eq);
            self.ebc_other_tests(&mut e.f[k], t, b, false);
        }
        e
    }

    fn ebc_ncc_cond(&self, rc: &super::rete::RC, b: &mut FxMap<String, (Sym, u64)>, inst: u32) -> ECond {
        match rc {
            super::rete::RC::Pos(p) => {
                let e = self.ebc_neg_cond(p, 0, b, inst);
                e
            }
            super::rete::RC::Neg(p) => self.ebc_neg_cond(p, 1, b, inst),
            super::rete::RC::Ncc(v) => {
                let mut local = b.clone();
                let mut e = ECond { kind: 2, inst, ..Default::default() };
                for r in v {
                    e.ncc.push(self.ebc_ncc_cond(r, &mut local, inst));
                }
                e
            }
        }
    }

    /// The instantiation identities of an action's values (`rhs_value_to_inst_identity`,
    /// `rhs_func_inst_identities`), set on the preference it made.
    pub fn ebc_action_identities(&mut self, p: u32, a: &RAction, inst: u32, b: &FxMap<String, (Sym, u64)>, unb: &mut FxMap<u32, u64>) {
        let RAction::Make { id, attr, value, referent, .. } = a else {
            return;
        };
        let _ = b;
        let mut pe = PrefEbc::default();
        let vals = [Some(id), Some(attr), Some(value), referent.as_ref()];
        for (k, v) in vals.iter().enumerate() {
            let Some(v) = v else { continue };
            match v {
                RhsV::Call(_, args) if k == 2 && !self.dc_wmes.is_empty() && !args.is_empty() => {
                    // (`get_rhs_function_first_arg_identity`: a deep copy's root has the identity
                    // of what it copies)
                    pe.inst[k] = self.ebc_rhsv_inst(&args[0], inst, unb);
                    self.ebc.dc_sym = match &args[0] {
                        RhsV::Loc(up, f) => {
                            let n = self.insts.get(inst).ec.len();
                            match self.insts.get(inst).ec[n - 1 - *up as usize].eq(*f as usize).r {
                                Rf::S(s) => s,
                                _ => NIL,
                            }
                        }
                        RhsV::Sym(s) => *s,
                        _ => NIL,
                    };
                }
                RhsV::Call(..) => {
                    pe.funcs[k] = Some(self.ebc_rhs_of(v, inst, unb));
                }
                _ => {
                    pe.inst[k] = self.ebc_rhsv_inst(v, inst, unb);
                    pe.unbound[k] = matches!(v, RhsV::Unbound(..));
                }
            }
        }
        self.prefs.get_mut(p).ebc = Some(Box::new(pe));
    }

    /// `get_or_create_inst_identity_for_sym`.
    pub fn ebc_sym_identity(&mut self, s: Sym) -> u64 {
        if let Some(&i) = self.ebc.sym_ids.get(&s) {
            if i != 0 {
                return i;
            }
        }
        self.ebc.inst_identity_counter += 1;
        let i = self.ebc.inst_identity_counter;
        self.ebc.sym_ids.insert(s, i);
        i
    }

    /// The deep-copy part of `create_instantiation` with learning on: the copy's root and the
    /// copied identifier take the root preference's value identity (`force_add_inst_identity`).
    pub fn ebc_deep_copy_root(&mut self, p: u32) {
        let v = self.prefs.get(p).value;
        let i = self.prefs.get(p).ebc.as_ref().map_or(LIT, |e| e.inst[2]);
        if self.is_id(v) {
            self.ebc.sym_ids.insert(v, i);
        }
        let d = std::mem::replace(&mut self.ebc.dc_sym, NIL);
        if d != NIL && self.is_id(d) {
            self.ebc.sym_ids.insert(d, i);
        }
    }

    /// The identities of a deep-copied preference and the architectural condition on the copied
    /// working memory element (`add_deep_copy_prefs_to_inst`, `add_cond_to_arch_inst`).
    pub fn ebc_deep_copy_pref(&mut self, p: u32, orig: u32, inst: u32) {
        let (id, attr, val, acc, tr) = {
            let w = self.wmes.get(orig);
            (w.id, w.attr, w.val, w.acc, w.pref)
        };
        let mut pe = PrefEbc::default();
        pe.inst[0] = self.ebc_sym_identity(id);
        pe.inst[1] = self.ebc_sym_identity(attr);
        pe.inst[2] = self.ebc_sym_identity(val);
        self.prefs.get_mut(p).ebc = Some(Box::new(pe));
        let mut e = ECond { kind: 0, acc, w: orig, trace: tr, inst, ..Default::default() };
        let ii = self.ebc_sym_identity(id);
        let ai = if self.is_id(attr) { self.ebc_sym_identity(attr) } else { LIT };
        let vi = if self.is_id(val) { self.ebc_sym_identity(val) } else { LIT };
        e.f[0].push(ETest::new(TT::Eq, Rf::S(id), ii));
        e.f[1].push(ETest::new(TT::Eq, Rf::S(attr), ai));
        e.f[2].push(ETest::new(TT::Eq, Rf::S(val), vi));
        self.insts.get_mut(inst).ec.push(e);
    }

    /// The identities of an architectural instantiation (`add_cond_to_arch_inst`,
    /// `add_pref_to_arch_inst`, then `finalize_instantiation`'s identity part) with learning on.
    pub fn ebc_arch_identities(&mut self, inst: u32) {
        if !self.ebc_ids_on() || self.insts.get(inst).match_goal_level <= TOP_GOAL_LEVEL {
            return;
        }
        let conds = self.insts.get(inst).conds.clone();
        let mut ec = Vec::with_capacity(conds.len());
        for c in &conds {
            let mut e = ECond { kind: 0, acc: c.acc, w: c.w, trace: c.trace, inst, ..Default::default() };
            let ii = self.ebc_sym_identity(c.id);
            let ai = if self.is_id(c.attr) { self.ebc_sym_identity(c.attr) } else { LIT };
            let vi = if self.is_id(c.val) { self.ebc_sym_identity(c.val) } else { LIT };
            e.f[0].push(ETest::new(TT::Eq, Rf::S(c.id), ii));
            e.f[1].push(ETest::new(TT::Eq, Rf::S(c.attr), ai));
            e.f[2].push(ETest::new(TT::Eq, Rf::S(c.val), vi));
            ec.push(e);
        }
        self.insts.get_mut(inst).ec = ec;
        // (the generated list is newest first; identities are made in the order added)
        let mut ps = self.inst_prefs(inst);
        ps.reverse();
        for p in ps {
            let (id, attr, val) = (self.prefs.get(p).id, self.prefs.get(p).attr, self.prefs.get(p).value);
            let mut pe = PrefEbc::default();
            pe.inst[0] = self.ebc_sym_identity(id);
            if self.is_id(attr) {
                pe.inst[1] = self.ebc_sym_identity(attr);
            }
            if self.is_id(val) {
                pe.inst[2] = self.ebc_sym_identity(val);
            }
            self.prefs.get_mut(p).ebc = Some(Box::new(pe));
        }
        self.ebc.sym_ids.clear();
        self.ebc_finalize_identities(inst, false);
    }

    fn ebc_rhsv_inst(&mut self, v: &RhsV, inst: u32, unb: &mut FxMap<u32, u64>) -> u64 {
        match v {
            RhsV::Loc(up, f) => {
                let n = self.insts.get(inst).ec.len();
                let k = n - 1 - *up as usize;
                let e = &self.insts.get(inst).ec[k];
                e.eq(*f as usize).inst
            }
            RhsV::Unbound(i, _) => *unb.entry(*i).or_insert_with(|| {
                self.ebc.inst_identity_counter += 1;
                self.ebc.inst_identity_counter
            }),
            _ => LIT,
        }
    }

    fn ebc_rhs_of(&mut self, v: &RhsV, inst: u32, unb: &mut FxMap<u32, u64>) -> ERhs {
        match v {
            RhsV::Call(f, args) => ERhs::Call(f.clone(), args.iter().map(|a| self.ebc_rhs_of(a, inst, unb)).collect()),
            RhsV::Sym(s) => ERhs::S { r: Rf::S(*s), inst: LIT, cv: LIT, ident: NIL, unbound: false },
            RhsV::Loc(up, f) => {
                let n = self.insts.get(inst).ec.len();
                let k = n - 1 - *up as usize;
                let t = self.insts.get(inst).ec[k].eq(*f as usize).clone();
                ERhs::S { r: t.r, inst: t.inst, cv: LIT, ident: NIL, unbound: false }
            }
            RhsV::Unbound(i, l) => {
                let id = self.ebc_rhsv_inst(v, inst, unb);
                ERhs::S { r: Rf::V(format!("{}*{}", *l as char, i).into()), inst: id, cv: LIT, ident: NIL, unbound: true }
            }
        }
    }

    /// The identity part of `finalize_instantiation`.
    pub fn ebc_finalize_identities(&mut self, inst: u32, is_chunk_inst: bool) {
        let mgl = self.insts.get(inst).match_goal_level;
        let mg = self.insts.get(inst).match_goal;
        let mut ec = std::mem::take(&mut self.insts.get_mut(inst).ec);
        for k in 0..ec.len() {
            if ec[k].kind != 0 {
                continue;
            }
            let tr = self.insts.get(inst).conds.get(k).map(|c| c.trace).unwrap_or(ec[k].trace);
            ec[k].trace = tr;
            if tr != NIL {
                let same = self.prefs.get(tr).level == mgl;
                for f in FIELDS {
                    let id = ec[k].eq(f).inst;
                    if id != LIT {
                        let pi = if same { self.prefs.get(tr).ebc.as_ref().map(|x| x.ident[f]).unwrap_or(NIL) } else { NIL };
                        let i = self.get_or_add_identity(id, pi);
                        ec[k].eq_mut(f).ident = i;
                    }
                }
            }
            let w = ec[k].w;
            if w != NIL {
                let ss = self.wmes.get(w).ss_ident;
                if ss[1] != NIL && self.wmes.get(w).id == mg {
                    let (a, c) = (ec[k].eq(0).inst, ec[k].eq(2).inst);
                    self.ebc.inst_map.insert(a, ss[0]);
                    self.ebc.inst_map.insert(c, ss[1]);
                    ec[k].eq_mut(0).ident = ss[0];
                    ec[k].eq_mut(2).ident = ss[1];
                }
            }
            for f in FIELDS {
                let t = ec[k].eq(f);
                if t.ident == NIL && t.inst != LIT {
                    let id = t.inst;
                    let i = self.get_or_add_identity(id, NIL);
                    ec[k].eq_mut(f).ident = i;
                }
            }
        }
        // `update_identities_in_condlist`
        fn upd(k: &Kernel, c: &mut ECond) {
            if c.kind == 2 {
                for x in c.ncc.iter_mut() {
                    upd(k, x);
                }
                return;
            }
            for f in c.f.iter_mut() {
                for t in f.iter_mut() {
                    if t.has_referent() && t.inst != LIT {
                        t.ident = k.identity_for_id(t.inst);
                    }
                }
            }
        }
        for c in ec.iter_mut() {
            upd(self, c);
        }
        self.insts.get_mut(inst).ec = ec;
        // `update_identities_in_preferences`
        for p in self.inst_prefs(inst) {
            let Some(mut pe) = self.prefs.get_mut(p).ebc.take() else { continue };
            for f in 0..4 {
                if pe.inst[f] != LIT {
                    pe.ident[f] = self.get_or_add_identity(pe.inst[f], NIL);
                }
                if let Some(fv) = pe.funcs[f].take() {
                    if self.dbg_ebc && is_chunk_inst {
                        let ins: Vec<Vec<u64>> = self.insts.get(inst).ec.iter().map(|c| c.f.iter().map(|x| x[eq_ix(x)].inst).collect()).collect();
                        eprintln!("CIFUNC {:?} conds {:?} map {:?}", fv, ins, self.ebc.inst_map.len());
                    }
                    pe.funcs[f] = Some(if is_chunk_inst { self.update_identities_in_rhs_value(fv) } else { self.copy_rhs_ident(fv) });
                }
            }
            self.prefs.get_mut(p).ebc = Some(pe);
        }
    }

    /// `copy_rhs_value(..., get_identity_set = true)`.
    fn copy_rhs_ident(&self, v: ERhs) -> ERhs {
        match v {
            ERhs::Call(f, a) => ERhs::Call(f, a.into_iter().map(|x| self.copy_rhs_ident(x)).collect()),
            ERhs::S { r, inst, cv, ident, unbound } => {
                let i = if ident != NIL { self.identity_for_id(self.ident_id(ident)) } else if inst != LIT { self.identity_for_id(inst) } else { NIL };
                ERhs::S { r, inst, cv, ident: i, unbound }
            }
        }
    }

    /// `copy_rhs_value(..., get_cloned_identity = true)`.
    fn clone_rhs_ident(&self, v: ERhs) -> ERhs {
        match v {
            ERhs::Call(f, a) => ERhs::Call(f, a.into_iter().map(|x| self.clone_rhs_ident(x)).collect()),
            ERhs::S { r, inst, cv, ident, unbound } => {
                if ident != NIL {
                    ERhs::S { r, inst: self.ident_cinst(ident), cv, ident: NIL, unbound }
                } else {
                    ERhs::S { r, inst, cv, ident, unbound }
                }
            }
        }
    }

    /// `update_identities_in_rhs_value`.
    fn update_identities_in_rhs_value(&self, v: ERhs) -> ERhs {
        match v {
            ERhs::Call(f, a) => ERhs::Call(f, a.into_iter().map(|x| self.update_identities_in_rhs_value(x)).collect()),
            ERhs::S { r, inst, cv, ident, unbound } => {
                let mut id = if ident != NIL { self.ident_cinst(ident) } else { LIT };
                if id == LIT {
                    id = inst;
                }
                if id == LIT {
                    id = cv;
                }
                if id != LIT {
                    ERhs::S { r, inst: id, cv: inst, ident: self.identity_for_id(id), unbound }
                } else {
                    ERhs::S { r, inst: LIT, cv: LIT, ident: NIL, unbound }
                }
            }
        }
    }

    /// The superstate element of a new substate gets two floating identities (local
    /// singleton unification).
    pub fn ebc_superstate_wme(&mut self, w: u32, level: i32) {
        if !self.ebc_ids_on() {
            return;
        }
        if level == TOP_GOAL_LEVEL + 1 {
            // (`reset_identity_counter`)
            self.ebc.identity_counter = 0;
        }
        if level > TOP_GOAL_LEVEL {
            let a = self.new_identity();
            let b = self.new_identity();
            self.wmes.get_mut(w).ss_ident = [a, b];
        }
    }

    // =====================================================================================
    // singletons
    // =====================================================================================

    /// `add_new_singleton` for every string attribute entering working memory
    /// (`automatically-create-singletons`).
    pub fn ebc_auto_singleton(&mut self, attr: Sym) {
        if !self.ebc.s.auto_singletons || !matches!(self.syms.sym(attr), SSym::Str(_)) || self.ebc.singletons.contains_key(&attr) {
            return;
        }
        self.add_new_singleton(SG_ANY, attr, SG_ANY);
    }

    fn arch_singleton_attr(&self, a: Sym) -> bool {
        a == self.pre.operator || a == self.pre.superstate || a == self.pre.smem || a == self.pre.ty || a == self.pre.impasse || a == self.pre.epmem
    }

    pub fn add_new_singleton(&mut self, idt: u8, attr: Sym, valt: u8) -> String {
        let an = self.syms.sym(attr).to_soar();
        if idt == SG_STATE && self.arch_singleton_attr(attr) {
            return format!("Soar cannot override the architectural singleton for ({} ^{} {}).  Ignoring.", sg_name(idt), an, sg_name(valt));
        }
        let mut out = String::new();
        if self.ebc.singletons.contains_key(&attr) {
            out.push_str(&format!("Clearing previous singleton for {}.\n", an));
        } else {
            self.ebc.singleton_order.push(attr);
        }
        out.push_str(&format!("Will unify conditions in super-states that match a WME that fits the pattern:  ({} ^{} {})", sg_name(idt), an, sg_name(valt)));
        self.ebc.singletons.insert(attr, (idt, valt));
        out
    }

    pub fn remove_singleton(&mut self, idt: u8, attr: Sym, valt: u8) -> String {
        let an = self.syms.sym(attr).to_soar();
        if self.arch_singleton_attr(attr) {
            return format!("Soar cannot remove the architectural singleton for {}.  Ignoring.", an);
        }
        if self.ebc.singletons.remove(&attr).is_none() {
            return format!("Could not find pattern ({} ^{} {}).  Did not remove.", sg_name(idt), an, sg_name(valt));
        }
        self.ebc.singleton_order.retain(|&x| x != attr);
        format!("Removed. Will no longer unify conditions in super-states that match a WME\n         that fits the pattern:  ({} ^{} {})\n", sg_name(idt), an, sg_name(valt))
    }

    fn is_operator(&self, s: Sym) -> bool {
        self.is_id(s) && self.idd(s).isa_operator > 0
    }

    /// `wme_is_a_singleton`.
    fn wme_is_a_singleton(&mut self, w: u32) -> bool {
        let x = self.wmes.get(w);
        if x.single != 0 {
            return x.single == 1;
        }
        let (id, attr, val) = (x.id, x.attr, x.val);
        let Some(&(it, vt)) = self.ebc.singletons.get(&attr) else {
            return false;
        };
        if !matches!(self.syms.sym(attr), SSym::Str(_)) {
            return false;
        }
        let idp = match it {
            SG_ANY => true,
            SG_IDENTIFIER => !self.isa_goal(id) && !self.is_operator(id),
            SG_STATE => self.isa_goal(id),
            SG_OPERATOR => self.is_operator(id),
            _ => false,
        };
        let vp = match vt {
            SG_ANY => true,
            SG_STATE => self.isa_goal(val),
            SG_IDENTIFIER => self.is_id(val) && !self.isa_goal(val) && !self.is_operator(val),
            SG_CONSTANT => !self.is_id(val),
            SG_OPERATOR => self.is_operator(val),
            _ => false,
        };
        let r = idp && vp;
        self.wmes.get_mut(w).single = if r { 1 } else { 2 };
        r
    }

    // =====================================================================================
    // results (get_results_for_instantiation)
    // =====================================================================================

    fn pref_ident(&self, p: u32, f: usize) -> u32 {
        self.prefs.get(p).ebc.as_ref().map(|x| x.ident[f]).unwrap_or(NIL)
    }

    fn ebc_add_pref_to_results(&mut self, pref: u32, link: u32, field: usize) {
        let x = self.prefs.get(pref);
        let (xid, xa, xv, xt, xr) = (x.id, x.attr, x.value, x.ty, x.referent);
        for &p in &self.ebc.results {
            let y = self.prefs.get(p);
            if y.id != xid || y.attr != xa || y.value != xv || y.ty != xt {
                continue;
            }
            if !pref_is_binary(xt) {
                return;
            }
            if y.referent != xr {
                continue;
            }
            return;
        }
        let mut pref = pref;
        let mgl = self.ebc.results_mgl;
        if self.insts.get(self.prefs.get(pref).inst).match_goal_level != mgl {
            let mut p = self.prefs.get(pref).next_clone;
            while p != NIL && self.insts.get(self.prefs.get(p).inst).match_goal_level != mgl {
                p = self.prefs.get(p).next_clone;
            }
            if p == NIL {
                p = self.prefs.get(pref).prev_clone;
                while p != NIL && self.insts.get(self.prefs.get(p).inst).match_goal_level != mgl {
                    p = self.prefs.get(p).prev_clone;
                }
            }
            if p == NIL {
                return;
            }
            pref = p;
        }
        // (`m_results` is pushed at its head)
        self.ebc.results.insert(0, pref);
        let pid = self.pref_ident(pref, 0);
        if pid != NIL && field < 4 && link != NIL {
            let li = self.pref_ident(link, field);
            if li != NIL && pid != li && field < 3 {
                self.join_identities(pid, li);
            }
        }
        let (v, r, ty) = (self.prefs.get(pref).value, self.prefs.get(pref).referent, self.prefs.get(pref).ty);
        self.ebc_add_results_if_needed(v, pref, 2);
        if pref_is_binary(ty) {
            self.ebc_add_results_if_needed(r, pref, 3);
        }
    }

    fn ebc_add_results_if_needed(&mut self, s: Sym, link: u32, field: usize) {
        if !self.is_id(s) || self.level(s) < self.ebc.results_mgl || self.syms.get(s).tc == self.ebc.results_tc {
            return;
        }
        let tc = self.ebc.results_tc;
        self.syms.get_mut(s).tc = tc;
        for w in self.wl_vec(&self.idd(s).input_wmes) {
            let (a, v, p) = (self.wmes.get(w).attr, self.wmes.get(w).val, self.wmes.get(w).pref);
            self.ebc_add_results_if_needed(a, p, if p != NIL { 1 } else { 9 });
            self.ebc_add_results_if_needed(v, p, if p != NIL { 2 } else { 9 });
        }
        for sl in dl::to_vec::<Slot, SlotL>(&self.slots.items, &self.idd(s).slots) {
            for p in dl::to_vec::<Pref, PrefAS>(&self.prefs.items, &self.slots.get(sl).all_prefs) {
                self.ebc_add_pref_to_results(p, link, field);
            }
            for w in self.wl_vec(&self.slots.get(sl).wmes) {
                let (a, v, p) = (self.wmes.get(w).attr, self.wmes.get(w).val, self.wmes.get(w).pref);
                self.ebc_add_results_if_needed(a, p, if p != NIL { 1 } else { 9 });
                self.ebc_add_results_if_needed(v, p, if p != NIL { 2 } else { 9 });
            }
        }
        for p in self.ebc.extra.clone() {
            if self.prefs.get(p).id == s {
                self.ebc_add_pref_to_results(p, link, field);
            }
        }
    }

    // =====================================================================================
    // backtracing (ebc_backtrace.cpp, ebc_unify.cpp)
    // =====================================================================================

    fn unify_lhs_rhs_connection(&mut self, lhs: &ECond, pref: u32) {
        let pe = self.prefs.get(pref).ebc.clone().unwrap_or_default();
        for f in FIELDS {
            let l = lhs.eq(f).ident;
            let r = pe.ident[f];
            if r != NIL {
                if l != NIL {
                    if self.jn(r) != self.jn(l) {
                        self.join_identities(r, l);
                    }
                } else {
                    self.literalize(r);
                }
            } else {
                if let Some(fv) = &pe.funcs[f] {
                    if rhs_literalizing(fv) {
                        self.literalize_rhs_function_args(fv);
                    }
                }
                if l != NIL {
                    self.literalize(l);
                }
            }
        }
        if let Some(fv) = &pe.funcs[3] {
            if rhs_literalizing(fv) {
                self.literalize_rhs_function_args(fv);
            }
        }
    }

    fn literalize_rhs_function_args(&mut self, v: &ERhs) {
        if self.dbg_ebc {
            eprintln!("LITFN {:?}", v);
        }
        let ERhs::Call(_, args) = v else { return };
        for a in args {
            match a {
                ERhs::Call(..) => {
                    if rhs_literalizing(a) {
                        self.literalize_rhs_function_args(a);
                    }
                }
                ERhs::S { r, ident, .. } => {
                    let sti = matches!(r, Rf::S(s) if self.is_id(*s));
                    if *ident != NIL && !sti {
                        self.literalize(*ident);
                    }
                }
            }
        }
    }

    fn check_for_singleton_unification(&mut self, c: &ECond, last: &ECond) {
        let w = c.w;
        let cv = c.eq(2).ident;
        let lv = last.eq(2).ident;
        if self.wme_is_a_singleton(w) {
            if cv != NIL || lv != NIL {
                if cv == NIL {
                    self.literalize(lv);
                } else if lv == NIL {
                    self.literalize(cv);
                } else {
                    self.join_identities(cv, lv);
                }
            }
        } else {
            let x = self.wmes.get(w);
            if x.attr == self.pre.operator && self.is_id(x.val) && self.is_operator(x.val) && !c.acc && (cv != NIL || lv != NIL) {
                let a = if cv != NIL { self.jn(cv) } else { NIL };
                let b = if lv != NIL { self.jn(lv) } else { NIL };
                if a != b {
                    // (Soar joins a null identity too: nothing to join here)
                    if cv != NIL && lv != NIL {
                        self.join_identities(cv, lv);
                    }
                }
            }
        }
    }

    fn check_for_constant_match_literalization(&mut self, c: &ECond) {
        for f in FIELDS {
            let t = &c.f[f];
            if t.len() > 1 && t.iter().any(|x| x.ty == TT::CMatch && x.force_lit) {
                let syms: Vec<Rf> = t.iter().filter(|x| x.ty == TT::CMatch && x.force_lit).map(|x| x.r.clone()).collect();
                let ids: Vec<u32> = t.iter().filter(|x| x.ty == TT::Eq && x.ident != NIL && syms.contains(&x.r)).map(|x| x.ident).collect();
                for i in ids {
                    self.literalize(i);
                }
            }
        }
    }

    fn ec_of(&self, r: (u32, usize)) -> ECond {
        self.insts.get(r.0).ec[r.1].clone()
    }

    /// Lend an instantiation's condition out (no copy) while `f` runs.
    fn with_ec<T>(&mut self, r: (u32, usize), f: impl FnOnce(&mut Self, &ECond) -> T) -> T {
        let c = std::mem::take(&mut self.insts.get_mut(r.0).ec[r.1]);
        let out = f(self, &c);
        self.insts.get_mut(r.0).ec[r.1] = c;
        out
    }

    fn add_to_grounds(&mut self, r: (u32, usize)) {
        self.with_ec(r, |k, c| k.add_to_grounds_c(r, c));
        // (kept tail-first: Soar's list has the newest at its head)
        self.ebc.grounds.push(r);
    }

    fn add_to_grounds_c(&mut self, r: (u32, usize), c: &ECond) {
        let w = c.w;
        let gtc = self.ebc.grounds_tc;
        if self.wmes.get(w).tc != gtc {
            self.wmes.get_mut(w).tc = gtc;
            self.ebc.last_ground.insert(w, r);
            self.check_for_constant_match_literalization(c);
        }
        let last = self.ebc.last_ground.get(&w).copied();
        if last != Some(r) {
            if let Some(l) = last {
                let lc = self.ec_of(l);
                self.check_for_singleton_unification(c, &lc);
            }
            self.check_for_constant_match_literalization(c);
        }
    }

    fn add_to_locals(&mut self, r: (u32, usize)) {
        self.with_ec(r, |k, c| k.check_for_constant_match_literalization(c));
        // (a stack: Soar pushes and pops at the list's head)
        self.ebc.locals.push(r);
    }

    fn cache_constraints_in_cond(&mut self, c: &ECond) {
        for f in FIELDS {
            let t = &c.f[f];
            if t.len() > 1 {
                let eq = t[eq_ix(t)].clone();
                // (the conjunct list is in reverse addition order)
                for x in t.iter().rev() {
                    if test_can_be_transitive_constraint(x) {
                        if self.dbg_ebc {
                            let rs = |r: &Rf| match r { Rf::S(s) => self.sym_str(*s), Rf::V(v) => v.to_string(), Rf::None => String::new() };
                            eprintln!("CACHE {} {:?} {}", rs(&eq.r), x.ty, rs(&x.r));
                        }
                        self.ebc.constraints.push(Constraint { eq: eq.clone(), c: x.clone() });
                    }
                }
            }
        }
    }

    fn dbg_lhs(&self, lhs: &[ECond]) -> String {
        let f = |t: &EField| -> String {
            let one = |x: &ETest| -> String {
                let r = match &x.r {
                    Rf::S(s) => self.sym_str(*s),
                    Rf::V(v) => format!("<{}>", v),
                    Rf::None => String::new(),
                };
                match x.ty {
                    TT::Eq => r,
                    TT::Ne => format!("<> {}", r),
                    TT::Lt => format!("< {}", r),
                    TT::Gt => format!("> {}", r),
                    TT::Le => format!("<= {}", r),
                    TT::Ge => format!(">= {}", r),
                    _ => format!("{:?} {}", x.ty, r),
                }
            };
            if t.len() == 1 { one(&t[0]) } else { format!("{{ {} }}", t.iter().map(one).collect::<Vec<_>>().join(" ")) }
        };
        let mut o = String::new();
        for (i, c) in lhs.iter().enumerate() {
            o.push_str(&format!("          {}: {}({} ^{} {})\n", i + 1, if c.kind == 1 { "-" } else if c.kind == 2 { "NCC" } else { "" }, f(&c.f[0]), f(&c.f[1]), f(&c.f[2])));
        }
        o
    }

    fn ebc_backtrace_through_instantiation(&mut self, pref: u32, trace: Option<&ECond>) {
        let inst = self.prefs.get(pref).inst;
        if let Some(tc) = trace {
            self.unify_lhs_rhs_connection(tc, pref);
        }
        if self.dbg_ebc && inst != NIL {
            eprintln!("BT {} freed={} lvl={} q={}", self.inst_name(inst), self.insts.get(inst).freed, self.insts.get(inst).match_goal_level, self.insts.get(inst).tested_quiescence);
        }
        if inst == NIL || self.insts.get(inst).freed {
            return;
        }
        if self.insts.get(inst).backtrace_number == self.ebc.backtrace_number {
            return;
        }
        self.insts.get_mut(inst).backtrace_number = self.ebc.backtrace_number;
        {
            let x = self.insts.get(inst);
            if x.match_goal_level == TOP_GOAL_LEVEL {
                self.ebc.correctness_issue = true;
            }
            let (q, l, ltm, dc) = (x.tested_quiescence, x.tested_local_negation, x.tested_ltm, x.creates_deep_copy);
            if q {
                self.ebc.tested_quiescence = true;
            }
            if l {
                self.ebc.tested_local_negation = true;
            }
            if ltm {
                self.ebc.tested_ltm = true;
            }
            if dc {
                self.ebc.tested_deep_copy = true;
            }
        }
        for p in self.insts.get(inst).osk_prefs.clone() {
            self.ebc_backtrace_through_instantiation(p, None);
        }
        for p in self.insts.get(inst).osk_proposal_prefs.clone() {
            self.ebc_backtrace_through_instantiation(p, None);
        }
        let n = self.insts.get(inst).ec.len();
        for k in 0..n {
            let kind = self.insts.get(inst).ec[k].kind;
            if kind == 0 {
                let id = match self.insts.get(inst).ec[k].eq(0).r {
                    Rf::S(s) => s,
                    _ => NIL,
                };
                if self.level(id) <= self.ebc.goal_level {
                    self.add_to_grounds((inst, k));
                } else {
                    self.with_ec((inst, k), |kk, c| kk.cache_constraints_in_cond(c));
                    self.add_to_locals((inst, k));
                }
            } else {
                let c = self.ec_of((inst, k));
                self.add_negated(c);
            }
        }
    }

    /// `add_to_chunk_cond_set` (the negated set, without duplicates; pushed at its head).
    fn add_negated(&mut self, c: ECond) {
        if self.ebc.negated.iter().any(|x| cond_same(x, &c)) {
            return;
        }
        self.ebc.negated.insert(0, c);
    }

    fn ebc_trace_locals(&mut self) {
        while !self.ebc.locals.is_empty() {
            let r = self.ebc.locals.pop().unwrap();
            let c = self.ec_of(r);
            let mut btp = NIL;
            if c.trace != NIL {
                btp = if self.prefs.get(c.trace).level != self.ebc.results_mgl { self.find_clone_for_level(c.trace, self.ebc.results_mgl) } else { c.trace };
            }
            if btp != NIL {
                self.ebc_backtrace_through_instantiation(btp, Some(&c));
                continue;
            }
            let x = self.wmes.get(c.w);
            if self.dbg_ebc && x.attr == self.pre.quiescence {
                eprintln!("QLOCAL goal={} v_t={} acc={} inst={}", self.isa_goal(x.id), x.val == self.pre.t, c.acc, self.inst_name(r.0));
            }
            if self.isa_goal(x.id) {
                let (a, v) = (x.attr, x.val);
                if self.insts.get(r.0).tested_quiescence || (a == self.pre.quiescence && v == self.pre.t && !c.acc) {
                    self.ebc.tested_quiescence = true;
                    self.insts.get_mut(r.0).tested_quiescence = true;
                }
            }
        }
    }

    // =====================================================================================
    // building the rule (ebc_build.cpp, ebc_variablize.cpp, ebc_constraints.cpp, ...)
    // =====================================================================================

    /// `copy_test` with `pUseUnifiedIdentitySet` and the stripping options.
    fn copy_field(&self, t: &EField, unify: bool, strip_lit: bool) -> EField {
        let in_null = |x: &ETest| x.ident == NIL || self.literalized(x.ident);
        if t.len() > 1 && strip_lit && self.ebc.s.learning_on && in_null(&t[eq_ix(t)]) {
            let e = &t[eq_ix(t)];
            let mut n = ETest::new(e.ty, e.r.clone(), e.inst);
            n.cinst = e.cinst;
            if unify && e.ident != NIL {
                n.inst = self.ident_id(e.ident);
                n.ident = self.jn(e.ident);
                n.cinst = self.ident_cinst(e.ident);
            } else {
                n.ident = e.ident;
            }
            return smallvec::smallvec![n];
        }
        t.iter()
            .map(|x| {
                let mut n = x.clone();
                if unify && self.ebc.s.learning_on && n.ident != NIL {
                    n.inst = self.ident_id(n.ident);
                    n.cinst = self.ident_cinst(n.ident);
                    n.ident = self.jn(n.ident);
                }
                n
            })
            .collect()
    }

    fn copy_cond(&self, c: &ECond, unify: bool, strip_lit: bool) -> ECond {
        let mut n = ECond { kind: c.kind, acc: c.acc, w: c.w, trace: c.trace, inst: c.inst, ..Default::default() };
        if c.kind == 2 {
            n.ncc = c.ncc.iter().map(|x| self.copy_cond(x, unify, strip_lit)).collect();
        } else {
            for f in FIELDS {
                n.f[f] = self.copy_field(&c.f[f], unify, strip_lit && c.kind == 0);
            }
        }
        n
    }

    /// `cond_is_in_tc` for a negated condition, against the grounds' identifiers.
    fn ecnd_in_tc(&mut self, c: &ECond, tc: u64) -> bool {
        let mut new_ids: Vec<Sym> = vec![];
        let r = self.ecnd_in_tc_local(c, tc, &Default::default(), &mut new_ids);
        for s in new_ids {
            self.syms.get_mut(s).tc = 0;
        }
        r
    }

    /// `cond_is_in_tc` with the variables a conjunctive negation bound so far (Soar marks
    /// them with the same tc).
    fn ecnd_in_tc_local(&mut self, c: &ECond, tc: u64, outer: &std::collections::HashSet<Rc<str>>, new_ids: &mut Vec<Sym>) -> bool {
        match c.kind {
            2 => {
                let _ = new_ids;
                let mut mine: Vec<Sym> = vec![];
                let new_ids = &mut mine;
                let mut done = vec![false; c.ncc.len()];
                let mut local = outer.clone();
                loop {
                    let mut changed = false;
                    for (i, x) in c.ncc.iter().enumerate() {
                        if !done[i] && self.ecnd_in_tc_local(x, tc, &local, new_ids) {
                            if x.kind == 0 {
                                for f in [0, 2] {
                                    match &x.eq(f).r {
                                        Rf::S(s) if self.is_id(*s) && self.syms.get(*s).tc != tc => {
                                            self.syms.get_mut(*s).tc = tc;
                                            new_ids.push(*s);
                                        }
                                        Rf::V(v) => {
                                            local.insert(v.clone());
                                        }
                                        _ => {}
                                    }
                                }
                            }
                            done[i] = true;
                            changed = true;
                        }
                    }
                    if !changed {
                        break;
                    }
                }
                for s in mine {
                    self.syms.get_mut(s).tc = 0;
                }
                done.iter().all(|x| *x)
            }
            _ => match &c.eq(0).r {
                Rf::S(s) => self.is_id(*s) && self.syms.get(*s).tc == tc,
                Rf::V(v) => outer.contains(v),
                Rf::None => false,
            },
        }
    }

    /// `create_initial_chunk_condition_lists` and `add_additional_constraints`.
    fn create_initial_chunk_condition_lists(&mut self, mgl: i32) -> Option<Vec<ECond>> {
        let unify_simplify = self.ebc.learning_for_inst;
        let tc = self.new_tc();
        let mut lhs: Vec<ECond> = vec![];
        let grounds = std::mem::take(&mut self.ebc.grounds);
        for r in grounds.into_iter().rev() {
            let g = self.ec_of(r);
            let mut c = self.copy_cond(&g, true, unify_simplify);
            // (`copy_condition` drops goal and impasse tests: none are kept here)
            let k = lhs.len() as u32;
            for f in [2usize, 1, 0] {
                let i = c.eq(f).ident;
                if i != NIL && self.ebc.ids[self.jn(i) as usize].op_cond == NIL {
                    self.set_operational_cond(i, k, f as u8);
                }
            }
            c.inst = r.0;
            lhs.push(c);
            // `add_cond_to_tc`
            for s in [g.eq(0).r.clone(), g.eq(2).r.clone()] {
                if let Rf::S(s) = s {
                    if self.is_id(s) {
                        self.syms.get_mut(s).tc = tc;
                    }
                }
            }
        }
        let mut local_neg = false;
        let negs = std::mem::take(&mut self.ebc.negated);
        for cc in negs {
            if self.ecnd_in_tc(&cc, tc) {
                let c = self.copy_cond(&cc, true, false);
                lhs.push(c);
            } else {
                local_neg = true;
            }
        }
        if local_neg {
            self.ebc.tested_local_negation = true;
            if self.ebc.s.interrupt_warning {
                self.stop_soar = true;
                self.reason_for_stopping = "Chunking issue detected:  Problem-solving contained negated reasoning about sub-state structures.".into();
            }
        }
        let _ = mgl;
        // `add_additional_constraints`
        for k in std::mem::take(&mut self.ebc.constraints) {
            let eqi = k.eq.ident;
            let ci = k.c.ident;
            let opc = if eqi != NIL { self.ebc.ids[self.jn(eqi) as usize].op_cond } else { NIL };
            let opcc = if ci != NIL { self.ebc.ids[self.jn(ci) as usize].op_cond } else { NIL };
            if self.dbg_ebc {
                let rs = |r: &Rf| match r { Rf::S(s) => self.sym_str(*s), Rf::V(v) => v.to_string(), Rf::None => String::new() };
                eprintln!("CONSTRAINT {} {:?} {} opc={} opcc={}", rs(&k.eq.r), k.c.ty, rs(&k.c.r), opc as i64 + 1, opcc as i64 + 1);
            }
            if opc != NIL && !self.literalized(eqi) {
                let t = self.copy_field(&smallvec::smallvec![k.c.clone()], true, false).remove(0);
                let f = self.ebc.ids[self.jn(eqi) as usize].op_field as usize;
                attach_relational_test(&mut lhs[opc as usize].f[f], t);
            } else if opcc != NIL && !self.literalized(ci) {
                let mut e = self.copy_field(&smallvec::smallvec![k.eq.clone()], true, false).remove(0);
                let mut t = self.copy_field(&smallvec::smallvec![k.c.clone()], true, false).remove(0);
                // `invert_relational_test`: the constraint becomes the equality, the equality the
                // inverted relation
                e.ty = match t.ty {
                    TT::Ne => TT::Ne,
                    TT::Lt => TT::Gt,
                    TT::Gt => TT::Lt,
                    TT::Le => TT::Ge,
                    TT::Ge => TT::Le,
                    TT::Same => TT::Same,
                    _ => e.ty,
                };
                t.ty = TT::Eq;
                let f = self.ebc.ids[self.jn(ci) as usize].op_field as usize;
                attach_relational_test(&mut lhs[opcc as usize].f[f], e);
                let _ = t;
            }
        }
        if lhs.is_empty() {
            None
        } else {
            Some(lhs)
        }
    }

    /// `generate_new_variable` for a prefix letter (lowercase), skipping names in use.
    fn gen_var(&mut self, prefix: char) -> Rc<str> {
        let first = if prefix.is_ascii_alphabetic() { prefix.to_ascii_lowercase() } else { 'v' };
        loop {
            let i = (first as u8 - b'a') as usize;
            let n: Rc<str> = format!("{}{}", prefix, self.ebc.var_counts[i]).into();
            self.ebc.var_counts[i] += 1;
            if !self.ebc.vars_used.contains(&n) {
                self.ebc.vars_used.insert(n.clone());
                return n;
            }
        }
    }

    /// `reset_variable_generator`.
    fn reset_var_gen(&mut self, lhs: &[ECond]) {
        self.ebc.var_counts = [1; 26];
        self.ebc.vars_used.clear();
        fn walk(c: &ECond, out: &mut std::collections::HashSet<Rc<str>>) {
            for x in &c.ncc {
                walk(x, out);
            }
            for f in &c.f {
                for t in f {
                    if let Rf::V(v) = &t.r {
                        out.insert(v.clone());
                    }
                }
            }
        }
        let mut used = std::mem::take(&mut self.ebc.vars_used);
        for c in lhs {
            walk(c, &mut used);
        }
        self.ebc.vars_used = used;
    }

    /// `variablize_equality_tests`.
    fn variablize_equality_test(&mut self, t: &mut ETest) {
        let Rf::S(s) = t.r.clone() else { return };
        if t.ident != NIL && !self.literalized(t.ident) {
            if let Some(v) = self.ident_var(t.ident) {
                t.r = Rf::V(v);
                t.inst = self.ident_id(t.ident);
                t.cinst = self.ident_cinst(t.ident);
                t.ident = NIL;
            } else {
                let mut p = 'c';
                if self.is_id(s) {
                    let l = (self.idd(s).letter as char).to_ascii_lowercase();
                    p = if (l == 's' && !self.isa_goal(s)) || (l == 'o' && !self.is_operator(s)) { 'c' } else { l };
                }
                let v = self.gen_var(p);
                self.store_variablization(t.ident, v.clone(), s);
                t.r = Rf::V(v);
                t.inst = self.ident_id(t.ident);
                t.cinst = self.ident_cinst(t.ident);
                t.ident = NIL;
            }
        } else {
            t.inst = LIT;
            t.cinst = LIT;
            t.ident = NIL;
        }
    }

    /// `variablize_test_by_lookup`: false when the test has no variable.
    fn variablize_test_by_lookup(&mut self, t: &mut ETest, skip_eq: bool) -> bool {
        if skip_eq && t.ty == TT::Eq {
            return true;
        }
        let v = if t.ident != NIL { self.ident_var(t.ident) } else { None };
        match v {
            Some(v) => {
                t.r = Rf::V(v);
                t.inst = self.ident_id(t.ident);
                t.cinst = self.ident_cinst(t.ident);
                t.ident = NIL;
                true
            }
            None => {
                t.inst = LIT;
                t.cinst = LIT;
                t.ident = NIL;
                false
            }
        }
    }

    /// `variablize_tests_by_lookup`.
    fn variablize_tests_by_lookup(&mut self, f: &mut EField, skip_eq: bool) {
        if f.len() > 1 {
            let mut out = EField::with_capacity(f.len());
            for mut t in std::mem::take(f) {
                if t.has_referent() {
                    match &t.r {
                        Rf::S(s) if self.is_id(*s) => {
                            if !self.variablize_test_by_lookup(&mut t, skip_eq) {
                                continue;
                            }
                        }
                        Rf::S(_) if t.ident != NIL => {
                            self.variablize_test_by_lookup(&mut t, skip_eq);
                        }
                        _ => {}
                    }
                }
                out.push(t);
            }
            *f = out;
        } else if let Some(t) = f.first_mut() {
            if t.has_referent() && t.ident != NIL {
                let mut x = t.clone();
                self.variablize_test_by_lookup(&mut x, skip_eq);
                *t = x;
            }
        }
    }

    /// `variablize_condition_list`.
    fn variablize_condition_list(&mut self, lhs: &mut [ECond], in_neg: bool) {
        if !in_neg {
            for c in lhs.iter_mut() {
                if c.kind != 2 {
                    for f in FIELDS {
                        let i = eq_ix(&c.f[f]);
                        let mut t = c.f[f][i].clone();
                        self.variablize_equality_test(&mut t);
                        c.f[f][i] = t;
                    }
                }
            }
        }
        for c in lhs.iter_mut() {
            match c.kind {
                0 => {
                    for f in FIELDS {
                        if c.f[f].len() > 1 || in_neg {
                            let mut x = std::mem::take(&mut c.f[f]);
                            self.variablize_tests_by_lookup(&mut x, !in_neg);
                            c.f[f] = x;
                        }
                    }
                }
                1 => {
                    for f in FIELDS {
                        let mut x = std::mem::take(&mut c.f[f]);
                        self.variablize_tests_by_lookup(&mut x, !in_neg);
                        c.f[f] = x;
                    }
                }
                _ => {
                    let mut x = std::mem::take(&mut c.ncc);
                    self.variablize_condition_list(&mut x, true);
                    c.ncc = x;
                }
            }
        }
    }

    /// `merge_conditions`.
    fn merge_conditions(&self, lhs: Vec<ECond>) -> Vec<ECond> {
        let mut out: Vec<ECond> = Vec::with_capacity(lhs.len());
        let mut seen: FxMap<(Rf, Rf, Rf), usize> = FxMap::default();
        for c in lhs {
            if c.kind == 0 {
                let key = (c.eq(0).r.clone(), c.eq(1).r.clone(), c.eq(2).r.clone());
                if let Some(&i) = seen.get(&key) {
                    // `copy_non_identical_tests` of the attribute and value
                    for f in [1, 2] {
                        for t in &c.f[f] {
                            // (`copy_non_identical_test`: equality tests are not copied, a
                            // disjunction merges into one already there)
                            if t.ty != TT::Eq && !out[i].f[f].iter().any(|x| tests_identical(x, t)) {
                                attach_relational_test(&mut out[i].f[f], t.clone());
                            }
                        }
                    }
                    continue;
                }
                seen.insert(key, out.len());
            }
            out.push(c);
        }
        out
    }

    /// `update_identities_in_condition_list` (justifications).
    fn update_identities_in_condition_list(&mut self, lhs: &mut [ECond], in_neg: bool) {
        if !in_neg {
            for c in lhs.iter_mut() {
                if c.kind != 2 {
                    for f in FIELDS {
                        let i = eq_ix(&c.f[f]);
                        let t = &mut c.f[f][i];
                        if matches!(t.r, Rf::S(_)) {
                            if t.ident != NIL {
                                let id = t.ident;
                                if !self.literalized(id) {
                                    t.inst = self.update_clone_id(id);
                                    t.cinst = self.ident_id(id);
                                } else {
                                    t.inst = LIT;
                                    t.cinst = LIT;
                                }
                                t.ident = NIL;
                            } else {
                                t.inst = LIT;
                                t.cinst = LIT;
                            }
                        }
                    }
                }
            }
        }
        for c in lhs.iter_mut() {
            match c.kind {
                0 | 1 => {
                    for f in FIELDS {
                        if c.kind == 1 || c.f[f].len() > 1 || in_neg {
                            let skip = !in_neg;
                            let mut x = std::mem::take(&mut c.f[f]);
                            if x.len() > 1 {
                                let mut out = EField::new();
                                for mut t in x {
                                    let keep = match &t.r {
                                        Rf::S(s) if t.has_referent() && self.is_id(*s) => self.update_identity_by_lookup(&mut t, skip),
                                        Rf::S(_) if t.has_referent() && t.ident != NIL => {
                                            self.update_identity_by_lookup(&mut t, skip);
                                            true
                                        }
                                        _ => true,
                                    };
                                    if keep {
                                        out.push(t);
                                    }
                                }
                                x = out;
                            } else if let Some(t) = x.first_mut() {
                                if t.has_referent() && t.ident != NIL {
                                    let mut y = t.clone();
                                    self.update_identity_by_lookup(&mut y, skip);
                                    *t = y;
                                }
                            }
                            c.f[f] = x;
                        }
                    }
                }
                _ => {
                    let mut x = std::mem::take(&mut c.ncc);
                    self.update_identities_in_condition_list(&mut x, true);
                    c.ncc = x;
                }
            }
        }
    }

    fn update_identity_by_lookup(&mut self, t: &mut ETest, skip_eq: bool) -> bool {
        if skip_eq && t.ty == TT::Eq {
            return true;
        }
        if t.ident != NIL {
            let id = t.ident;
            t.inst = if !self.literalized(id) && self.ident_cinst(id) != LIT { self.ident_cinst(id) } else { LIT };
            t.cinst = self.ident_id(id);
            t.ident = NIL;
            t.inst != LIT
        } else {
            t.inst = LIT;
            t.cinst = LIT;
            false
        }
    }

    /// `variablize_rhs_value`: the value as an RHS term, and its clone identity.
    fn variablize_rhs_value(&mut self, v: &mut ERhs, lti_tc: u64) -> u64 {
        match v {
            ERhs::Call(_, args) => {
                for a in args.iter_mut() {
                    self.variablize_rhs_value(a, 0);
                }
                LIT
            }
            ERhs::S { r, inst, cv, ident, .. } => {
                let sym = match r {
                    Rf::S(s) => *s,
                    _ => NIL,
                };
                let mut has = false;
                if *ident != NIL {
                    has = self.ident_var(*ident).is_some();
                } else if self.is_id(sym) {
                    return LIT;
                }
                if !has && self.is_id(sym) {
                    let l = (self.idd(sym).letter as char).to_ascii_lowercase();
                    let nv = self.gen_var(l);
                    self.store_variablization(*ident, nv, sym);
                    has = true;
                }
                if has {
                    let nv = self.ident_var(*ident).unwrap();
                    if lti_tc != 0 && self.is_id(sym) && self.syms.get(sym).lti != 0 && self.level(sym) == self.insts.get(self.ebc_m_inst).match_goal_level && self.syms.get(sym).tc != lti_tc {
                        self.syms.get_mut(sym).tc = lti_tc;
                        self.ebc.linked_stis.push((nv.clone(), sym));
                    }
                    *r = Rf::V(nv);
                    *inst = self.ident_id(*ident);
                    let c = self.ident_cinst(*ident);
                    *cv = c;
                    *ident = NIL;
                    return c;
                }
                *ident = NIL;
                *inst = LIT;
                *cv = LIT;
                LIT
            }
        }
    }

    /// The RHS term of a result's field before variablization (`allocate_rhs_value_for_symbol`).
    fn result_rhs(&self, p: u32, f: usize) -> ERhs {
        let x = self.prefs.get(p);
        let sym = [x.id, x.attr, x.value, x.referent][f];
        let pe = x.ebc.as_deref();
        match pe {
            Some(pe) => match &pe.funcs[f] {
                Some(fv) => fv.clone(),
                None => ERhs::S { r: Rf::S(sym), inst: pe.inst[f], cv: pe.cinst[f], ident: pe.ident[f], unbound: pe.unbound[f] },
            },
            None => ERhs::S { r: Rf::S(sym), inst: LIT, cv: LIT, ident: NIL, unbound: false },
        }
    }

    /// `variablize_results_into_actions`: (type, id, attr, value, referent) per result.
    fn variablize_results_into_actions(&mut self, lhs: &[ECond]) -> Vec<(u8, [Option<ERhs>; 4])> {
        self.ebc.linked_stis.clear();
        self.reset_var_gen(lhs);
        let lti_tc = self.new_tc();
        let mut out = vec![];
        for p in self.ebc.results.clone() {
            let ty = self.prefs.get(p).ty;
            let n = if pref_is_binary(ty) { 4 } else { 3 };
            let mut a: [Option<ERhs>; 4] = Default::default();
            for f in 0..n {
                let mut v = self.result_rhs(p, f);
                let is_func = matches!(v, ERhs::Call(..));
                let c = self.variablize_rhs_value(&mut v, lti_tc);
                let pe = self.prefs.get_mut(p).ebc.get_or_insert_with(Default::default);
                if !is_func {
                    pe.cinst[f] = c;
                } else {
                    pe.cinst[f] = LIT;
                    // (`reinstantiate_rhs_symbol` on the chunk instance's copy)
                    let rv = self.reinstantiate_rhs(v.clone());
                    let pe = self.prefs.get_mut(p).ebc.get_or_insert_with(Default::default);
                    pe.cfuncs[f] = Some(rv);
                }
                a[f] = Some(v);
            }
            out.push((ty, a));
        }
        out
    }

    /// `convert_results_into_actions` (justifications): the results' symbols.
    fn convert_results_into_actions(&mut self, lhs: &[ECond]) -> Vec<(u8, [Option<ERhs>; 4])> {
        self.reset_var_gen(lhs);
        let mut out = vec![];
        for p in self.ebc.results.clone() {
            let ty = self.prefs.get(p).ty;
            let n = if pref_is_binary(ty) { 4 } else { 3 };
            let mut a: [Option<ERhs>; 4] = Default::default();
            for f in 0..n {
                let mut pe = self.prefs.get_mut(p).ebc.take().unwrap_or_default();
                if pe.inst[f] != LIT {
                    if pe.ident[f] == NIL {
                        pe.ident[f] = self.get_or_add_identity(pe.inst[f], NIL);
                    }
                    pe.cinst[f] = self.update_clone_id(pe.ident[f]);
                } else {
                    pe.cinst[f] = LIT;
                }
                if let Some(fv) = pe.funcs[f].clone() {
                    pe.cfuncs[f] = Some(self.clone_rhs_ident(fv));
                }
                self.prefs.get_mut(p).ebc = Some(pe);
                a[f] = Some(self.result_rhs(p, f));
            }
            out.push((ty, a));
        }
        out
    }

    /// `generate_name_for_new_rule`.
    fn generate_name_for_new_rule(&mut self, chunk: bool, inst: u32) -> String {
        if !self.ebc.s.learning_on || self.ebc.s.numbered {
            let (prefix, ctr) = if chunk { ("chunk", &mut self.ebc.chunk_naming_counter) } else { ("justify", &mut self.ebc.justification_naming_counter) };
            *ctr += 1;
            let _ = prefix;
            loop {
                let c = if chunk { &mut self.ebc.chunk_naming_counter } else { &mut self.ebc.justification_naming_counter };
                let n = format!("{}{}", prefix, *c);
                *c += 1;
                if !self.str_constant_in_use(&n) {
                    return n;
                }
            }
        }
        let mut name = String::from(if chunk { "chunk" } else { "justify" });
        let prod = self.insts.get(inst).prod;
        let depth = self.insts.get(inst).naming_depth;
        if prod != NIL {
            if depth != 0 {
                name.push('x');
                name.push_str(&(depth + 1).to_string());
            }
            name.push('*');
            name.push_str(&self.original_rule_name(prod));
        }
        let mg = self.insts.get(inst).match_goal;
        name.push_str(match self.idd(mg).impasse_type {
            CONSTRAINT_FAILURE_IMPASSE => "*Failure",
            CONFLICT_IMPASSE => "*Conflict",
            TIE_IMPASSE => "*Tie",
            ONC_IMPASSE => "*OpNoChange",
            SNC_IMPASSE => "*StateNoChange",
            _ => "",
        });
        name.push_str("*t");
        if self.init_count != 0 {
            name.push_str(&(self.init_count + 1).to_string());
            name.push('-');
        }
        name.push_str(&self.d_cycle_count.to_string());
        name.push('-');
        name.push_str(&(if chunk { self.ebc.chunks_this_d_cycle } else { self.ebc.justifications_this_d_cycle }).to_string());
        if self.str_constant_in_use(&name) || self.syms.find(&SSym::Str(crate::sym::IStr::from(name.clone()))) != NIL {
            let mut c = 2;
            loop {
                let n = format!("{}{}", name, c);
                c += 1;
                if !self.str_constant_in_use(&n) && self.syms.find(&SSym::Str(crate::sym::IStr::from(n.clone()))) == NIL {
                    return n;
                }
            }
        }
        name
    }

    fn original_rule_name(&self, prod: u32) -> String {
        let p = &self.prods[prod as usize];
        match &p.original_name {
            Some(n) => n.clone(),
            None => p.name.clone(),
        }
    }

    /// `set_learning_for_instantiation`.
    pub fn set_learning_for_instantiation(&mut self, inst: u32) -> bool {
        let x = self.insts.get(inst);
        let (mgl, mg) = (x.match_goal_level, x.match_goal);
        if !self.ebc.s.learning_on || mgl == TOP_GOAL_LEVEL {
            self.ebc.learning_for_inst = false;
            return false;
        }
        let why = if self.ebc.s.mode == 3 && self.ebc.chunk_free.contains(&mg) {
            Some("was flagged to prevent learning")
        } else if self.ebc.s.mode == 2 && !self.ebc.chunky.contains(&mg) {
            Some("was not flagged for learning")
        } else if self.ebc.s.bottom_only && !self.idd(mg).allow_bottom_up_chunks {
            Some("is not the bottom state")
        } else {
            None
        };
        if let Some(why) = why {
            if self.trace_chunk_warnings() {
                let m = format!("\nWill not attempt to learn a chunk for match of {} because state {} {}", self.inst_name(inst), self.sym_str(mg), why);
                self.ebc_warn(&m);
            }
            self.ebc.learning_for_inst = false;
            return false;
        }
        self.ebc.learning_for_inst = true;
        true
    }

    /// `learn_rule_from_instance` with learning on.
    pub fn ebc_learn_rule_from_instance(&mut self, inst: u32) {
        if self.ebc.chunks_this_d_cycle >= self.ebc.s.max_chunks {
            if self.trace_chunk_warnings() {
                self.tr_push(crate::agent::trace::TR_CHUNKW, vec![TP::Fresh, TP::L("Warning: Maximum number of chunks reached.  Skipping opportunity to learn new rule.\n".into())]);
            }
            self.ebc_clean_up();
            return;
        }
        let mg = self.insts.get(inst).match_goal;
        if mg == NIL {
            return;
        }
        let mgl = self.insts.get(inst).match_goal_level;
        let own = self.inst_prefs(inst);
        if !own.iter().any(|&p| self.level(self.prefs.get(p).id) < mgl) {
            return;
        }
        // results
        self.ebc.results.clear();
        self.ebc.results_mgl = mgl;
        self.ebc.results_tc = self.new_tc();
        // (`m_extra_results`: the instantiation's preferences, head first)
        self.ebc.extra = own.clone();
        for &p in &own {
            let id = self.prefs.get(p).id;
            if self.level(id) < mgl && self.syms.get(id).tc != self.ebc.results_tc {
                self.ebc_add_pref_to_results(p, NIL, 9);
            }
        }
        if self.ebc.results.is_empty() {
            self.ebc_clean_up();
            return;
        }
        let iprod = self.insts.get(inst).prod;
        if iprod != NIL {
            let p = &self.prods[iprod as usize];
            if self.d_cycle_count == p.last_duplicate_dc && p.duplicate_chunks_this_cycle >= self.max_dupes {
                if self.trace_chunk_warnings() {
                    let n = self.prods[iprod as usize].name.clone();
                    self.tr_push(
                        crate::agent::trace::TR_CHUNKW,
                        vec![
                            TP::Fresh,
                            TP::L("Warning: Rule has produced maximum number of duplicate chunks this decision cycle.  Skipping opportunity to learn new rule.\n".into()),
                            TP::L("         Rule that has reached the max-dupes limit: ".into()),
                            TP::Prod(n),
                            TP::L("\n".into()),
                        ],
                    );
                }
                self.ebc_clean_up();
                return;
            }
        }
        self.ebc_m_inst = inst;
        self.instantiation_count += 1;
        let chunk_i_id = self.instantiation_count;
        // (bottom-up chunking: the goals above may not learn now)
        let mut g = self.idd(mg).higher_goal;
        while g != NIL && self.idd(g).allow_bottom_up_chunks {
            self.idm(g).allow_bottom_up_chunks = false;
            g = self.idd(g).higher_goal;
        }
        self.ebc.correctness_issue = false;
        self.ebc.tested_deep_copy = false;
        self.ebc.tested_local_negation = false;
        self.ebc.tested_ltm = false;
        self.ebc.tested_quiescence = false;
        // `perform_dependency_analysis`
        self.ebc.goal_level = mgl - 1;
        self.ebc_backtrace_number += 1;
        self.ebc.backtrace_number = self.ebc_backtrace_number;
        self.ebc.grounds_tc = self.new_tc();
        self.ebc.grounds.clear();
        self.ebc.locals.clear();
        self.ebc.negated.clear();
        self.ebc.last_ground.clear();
        for p in self.ebc.results.clone() {
            self.ebc_backtrace_through_instantiation(p, None);
        }
        self.ebc_trace_locals();
        let Some(mut lhs) = self.create_initial_chunk_condition_lists(mgl) else {
            if self.trace_chunk_warnings() {
                let n = self.inst_name(inst);
                self.ebc_warn(&format!("\nWarning: Soar has created a chunk or justification with no conditions.  Ignoring.\n\n         Any results created will lose support when the sub-state disappears.\n         To avoid this issue, the problem-solving in the sub-state must\n         positively test at least one item in the super-state.\n\nRule firing that led to invalid chunk: {}\n", n));
            }
            if self.ebc.s.interrupt_warning {
                self.stop_soar = true;
                self.reason_for_stopping = "Chunking issue detected:  Rule learned had no conditions.".into();
            }
            self.ebc_clean_up();
            return;
        };
        let mut chunk = self.ebc.learning_for_inst;
        if (self.ebc.tested_local_negation && !self.ebc.s.allow_local_negations) || (self.ebc.tested_ltm && !self.ebc.s.allow_opaque) || self.ebc.tested_quiescence {
            self.ebc.correctness_issue = true;
        }
        if self.dbg_ebc {
            eprintln!("DECIDE learn={} q={} ln={} ltm={} ci={} inst={}", chunk, self.ebc.tested_quiescence, self.ebc.tested_local_negation, self.ebc.tested_ltm, self.ebc.correctness_issue, self.inst_name(inst));
        }
        if chunk && self.ebc.correctness_issue {
            chunk = false;
        }
        // `set_up_rule_name`
        if chunk {
            self.ebc.chunks_this_d_cycle += 1;
        } else {
            self.ebc.justifications_this_d_cycle += 1;
        }
        let naming_depth = if iprod != NIL { self.insts.get(inst).naming_depth + 1 } else { 0 };
        let mut name = self.generate_name_for_new_rule(chunk, inst);
        if self.tr_on(crate::kernel::trace::TR_LEARN_NAMES) {
            // (`set_up_rule_name`)
            // (`start_fresh_line` also looks at a global column that is rarely at the start)
            self.events.push(Ev::Tr(vec![
                TP::L("\n".into()),
                TP::L("\nLearning new rule ".into()),
                TP::Prod(name.clone()),
                TP::L("\n".into()),
                TP::XB("learning"),
                TP::XB("production"),
                TP::XP("name", name.clone()),
                TP::XE,
                TP::XE,
            ]));
        }
        let mut acts;
        if chunk {
            let snap = lhs.clone();
            self.reset_var_gen(&snap);
            if self.dbg_ebc {
                eprintln!("EBCPRE {}\n{}", name, self.dbg_lhs(&lhs));
            }
            self.variablize_condition_list(&mut lhs, false);
            if self.dbg_ebc {
                eprintln!("EBCVAR\n{}", self.dbg_lhs(&lhs));
            }
            lhs = self.merge_conditions(lhs);
            if self.dbg_ebc {
                eprintln!("EBCMERGE\n{}", self.dbg_lhs(&lhs));
            }
            acts = self.variablize_results_into_actions(&lhs);
        } else {
            self.update_identities_in_condition_list(&mut lhs, false);
            acts = self.convert_results_into_actions(&lhs);
            if std::env::var("KJDUP").is_ok() {
                // (diagnosis: conditions of a justification that test a WME another one tests)
                let mut seen = std::collections::HashSet::new();
                let pos = lhs.iter().filter(|c| c.kind == 0).count();
                let dup = lhs.iter().filter(|c| c.kind == 0 && !seen.insert(c.w)).count();
                eprintln!("KJDUP {} {} {}", name, pos, dup);
            }
            if self.ebc.s.merge_justifications {
                // `chunk merge-justifications on`: no repeated tests of one WME
                let mut seen = std::collections::HashSet::new();
                lhs.retain(|c| c.kind != 0 || seen.insert((c.w, c.acc)));
            }
        }
        let mut reverted = false;
        let mut built: Option<(Production, Vec<(Option<usize>, Cond)>)> = None;
        if chunk {
            let ok = self.ebc_reorder_and_validate_chunk(&name, &mut lhs, &mut acts, mgl);
            match if ok { self.ebc_chunk_production(&name, &lhs, &acts, true) } else { None } {
                Some(x) => built = Some(x),
                None => {
                    // (an unconnected chunk: a justification instead)
                    chunk = false;
                    reverted = true;
                    name = self.generate_name_for_new_rule(false, inst);
                    if self.trace_chunk_warnings() {
                        self.ebc_warn("Soar will learn a justification instead of a variablized rule.");
                    }
                }
            }
        }
        let _ = reverted;
        // (a justification is ordered the same way; kept for `trace --learning fullprint`)
        let mut jorder: Option<(Production, Vec<(Option<usize>, Cond)>)> = None;
        if !chunk {
            if let Some((p, o)) = self.ebc_chunk_production(&name, &lhs, &acts, false) {
                if self.tr_on(crate::kernel::trace::TR_LEARN_FULL) {
                    self.just_print.push(p.clone());
                }
                jorder = Some((p, o));
            }
        }
        // (the chunk's instantiation keeps its conditions in the rule's Rete order, which
        // refraction compares against the match's token; the order's index counts positive
        // conditions only, a negation is found by its condition)
        // (a justification is not reordered: `make_production` keeps the built order)
        let _ = &jorder;
        if let Some((p, o)) = built.as_ref() {
            // (`simplify_condition_list` before the reorder, in the merged order)
            let mut saved = simplify_econds(&mut lhs);
            let pos: Vec<usize> = (0..lhs.len()).filter(|&i| lhs[i].kind == 0).collect();
            let mut used = vec![false; lhs.len()];
            let mut re: Vec<ECond> = Vec::with_capacity(lhs.len());
            for (i, c) in o {
                let li = match *i {
                    Some(k) => pos.get(k).copied().filter(|&x| !used[x]),
                    None => (0..lhs.len())
                        .find(|&x| !used[x] && lhs[x].kind != 0 && p.conds.get(x) == Some(c))
                        .or_else(|| (0..lhs.len()).find(|&x| !used[x] && lhs[x].kind != 0)),
                };
                if let Some(x) = li {
                    used[x] = true;
                    re.push(lhs[x].clone());
                }
            }
            for (i, c) in lhs.iter().enumerate() {
                if !used[i] {
                    re.push(c.clone());
                }
            }
            lhs = re;
            // (`restore_and_deallocate_saved_tests` in the rule's order)
            restore_saved_econds(&mut lhs, &mut saved);
        }
        // the chunk's instantiation: the conditions with their matched symbols back
        let chunk_ec: Vec<ECond> = lhs.iter().map(|c| self.reinstantiate_cond(c, chunk)).collect();
        if self.dbg_ebc {
            eprintln!("CHUNKEC {}\n{}", name, self.dbg_lhs(&chunk_ec));
        }
        if !chunk {
            // (a justification's actions are the results' symbols)
            acts = acts.into_iter().map(|(t, a)| (t, a.map(|x| x.map(|v| self.reinstantiate_rhs(v))))).collect();
        }
        let mut chunk_src: Option<Production> = None;
        let prod_index = if let Some((p, o)) = built {
            let i = self.ebc_add_chunk_production(&p, o, iprod);
            chunk_src = Some(p);
            i
        } else {
            self.ebc_add_justification_production(&name, &chunk_ec, &acts, iprod)
        };
        // the instantiation
        self.prods[prod_index as usize].naming_depth = naming_depth;
        let ci = self.new_inst(prod_index, NIL, NIL);
        self.instantiation_count -= 1;
        self.insts.get_mut(ci).i_id = chunk_i_id;
        self.stat_chunks_attempted += 1;
        {
            let (tq, tl) = (self.ebc.tested_quiescence, self.ebc.tested_local_negation);
            let (ltm, dc) = (self.ebc.tested_ltm, self.ebc.tested_deep_copy);
            let conds: Vec<ICond> = chunk_ec
                .iter()
                .map(|c| {
                    if c.kind == 0 {
                        let s = |k: usize| match c.eq(k).r {
                            Rf::S(s) => s,
                            _ => NIL,
                        };
                        let level = if c.w != NIL { self.level(self.wmes.get(c.w).id) } else { 0 };
                        ICond { kind: 0, w: c.w, trace: c.trace, id: s(0), attr: s(1), val: s(2), acc: c.acc, level }
                    } else {
                        ICond { kind: c.kind, w: NIL, trace: NIL, id: NIL, attr: NIL, val: NIL, acc: false, level: 0 }
                    }
                })
                .collect();
            let x = self.insts.get_mut(ci);
            x.conds = conds;
            x.ec = chunk_ec;
            x.in_ms = true;
            x.in_newly_created = false;
            x.tested_quiescence = tq;
            x.tested_local_negation = tl;
            x.tested_ltm = ltm;
            x.creates_deep_copy = dc;
            x.naming_depth = naming_depth;
        }
        for k in 0..self.insts.get(ci).ec.len() {
            self.insts.get_mut(ci).ec[k].inst = ci;
        }
        self.find_match_goal(ci);
        // `make_clones_of_results`
        let cmgl = self.insts.get(ci).match_goal_level;
        for r in self.ebc.results.clone() {
            let x = self.prefs.get(r).clone();
            let cp = self.make_pref(x.ty, x.id, x.attr, x.value, x.referent);
            let mut pe = PrefEbc::default();
            if let Some(xe) = &x.ebc {
                pe.inst = xe.cinst;
                pe.unbound = xe.unbound;
                for f in 0..4 {
                    if let Some(fv) = &xe.cfuncs[f] {
                        pe.funcs[f] = Some(fv.clone());
                    }
                    if xe.ident[f] != NIL {
                        pe.cinst[f] = self.ident_id(xe.ident[f]);
                    }
                }
            }
            {
                let y = self.prefs.get_mut(cp);
                y.inst = ci;
                y.level = cmgl;
                y.ebc = Some(Box::new(pe));
            }
            let mut h = self.insts.get(ci).prefs;
            dl::push_front::<Pref, PrefI>(&mut self.prefs.items, &mut h, cp);
            self.insts.get_mut(ci).prefs = h;
            let pc = x.prev_clone;
            {
                let y = self.prefs.get_mut(cp);
                y.next_clone = r;
                y.prev_clone = pc;
            }
            self.prefs.get_mut(r).prev_clone = cp;
            if pc != NIL {
                self.prefs.get_mut(pc).next_clone = cp;
            }
        }
        self.finalize_instantiation(ci, true);
        if cmgl > TOP_GOAL_LEVEL {
            self.ebc_finalize_identities(ci, true);
        }
        self.calculate_support(ci, inst);
        let ok = self.ebc_add_to_rete(prod_index, ci, chunk, inst);
        if ok {
            if let Some(p) = chunk_src {
                self.chunks_new.push(p);
            }
            if chunk {
                self.ebc.stat_chunks += 1;
            } else {
                self.stat_justifications += 1;
            }
            self.newly_created_insts.push(ci);
            self.insts.get_mut(ci).in_newly_created = true;
            self.on_justification(ci);
            self.ebc_clean_up();
            if cmgl > TOP_GOAL_LEVEL {
                self.set_learning_for_instantiation(ci);
                self.learn_rule_from_instance(ci);
            }
        } else {
            self.insts.get_mut(ci).in_newly_created = false;
            self.clean_up_identities();
            self.excise_production(prod_index);
            if !chunk {
                self.free_justification(prod_index);
            }
            self.insts.get_mut(ci).prod = NIL;
            self.insts.get_mut(ci).in_ms = false;
            for p in self.inst_prefs(ci) {
                self.remove_pref_from_clones_and_deallocate(p);
            }
            self.ebc_clean_up();
        }
    }

    fn trace_chunk_warnings(&self) -> bool {
        self.tr_on(crate::agent::trace::TR_CHUNKW)
    }

    fn ebc_warn(&mut self, s: &str) {
        if self.trace_chunk_warnings() {
            self.tr_push(crate::agent::trace::TR_CHUNKW, vec![crate::agent::trace::l(s)]);
        }
    }

    /// `clean_up`.
    fn ebc_clean_up(&mut self) {
        self.ebc.goal_test_limit = None;
        self.ebc.results.clear();
        self.ebc.extra.clear();
        self.ebc.inst_map.clear();
        self.clean_up_identities();
        self.ebc.constraints.clear();
        self.ebc.var_sym.clear();
        self.ebc_m_inst = NIL;
    }

    /// `reinstantiate_condition`: a condition of the rule with its matched symbols back; the
    /// instantiation identities become the clone identities.
    fn reinstantiate_cond(&self, c: &ECond, chunk: bool) -> ECond {
        let mut n = c.clone();
        // (a justification's instantiation copies the conditions; only a chunk's swaps the
        // identities, `reinstantiate_test` with `pIsInstantiationCond`)
        fn walk(k: &Kernel, c: &mut ECond, chunk: bool) {
            for x in c.ncc.iter_mut() {
                walk(k, x, chunk);
            }
            for f in c.f.iter_mut() {
                for t in f.iter_mut() {
                    if let Rf::V(v) = &t.r {
                        if t.inst != LIT {
                            if let Some(&s) = k.ebc.var_sym.get(v) {
                                t.r = Rf::S(s);
                            }
                        }
                    }
                    if chunk && t.has_referent() && t.inst != LIT {
                        std::mem::swap(&mut t.inst, &mut t.cinst);
                    }
                    t.ident = NIL;
                }
            }
        }
        walk(self, &mut n, chunk);
        n
    }

    fn reinstantiate_rhs(&self, v: ERhs) -> ERhs {
        match v {
            ERhs::Call(f, a) => ERhs::Call(f, a.into_iter().map(|x| self.reinstantiate_rhs(x)).collect()),
            ERhs::S { r, inst, cv, ident, unbound } => match &r {
                Rf::V(v) => {
                    let s = self.ebc.var_sym.get(v).copied().map(Rf::S).unwrap_or(r.clone());
                    if ident != NIL {
                        ERhs::S { r: s, inst: self.ident_id(ident), cv: self.ident_cinst(ident), ident: NIL, unbound }
                    } else {
                        ERhs::S { r: s, inst: cv, cv: inst, ident: NIL, unbound }
                    }
                }
                _ => ERhs::S { r, inst: LIT, cv: LIT, ident: NIL, unbound },
            },
        }
    }

    // =====================================================================================
    // the learned rule as a production
    // =====================================================================================

    fn rf_stest(&self, r: &Rf) -> STest {
        match r {
            Rf::S(s) => {
                if self.is_id(*s) {
                    // (a justification's identifier: its name)
                    STest::Const(self.syms.sym(*s).clone())
                } else {
                    STest::Const(self.syms.sym(*s).clone())
                }
            }
            Rf::V(v) => STest::Var(crate::sym::IStr::from(v.to_string())),
            Rf::None => STest::Var("v*".into()),
        }
    }

    fn rf_term(&self, r: &Rf) -> Term {
        match r {
            Rf::S(s) => Term::Sym(self.syms.sym(*s).clone()),
            Rf::V(v) => Term::Var(crate::sym::IStr::from(v.to_string())),
            Rf::None => Term::Var("v*".into()),
        }
    }

    fn efield_test(&self, f: &EField) -> Test {
        // (Soar's conjunct list is in reverse addition order; the equality test prints first)
        let mut out: Test = smallvec::smallvec![];
        let e = eq_ix(f);
        out.push(self.rf_stest(&f[e].r));
        for (i, t) in f.iter().enumerate().rev() {
            if i == e {
                continue;
            }
            out.push(match t.ty {
                TT::Eq => self.rf_stest(&t.r),
                TT::Ne => STest::Rel(RelOp::Ne, self.rf_term(&t.r)),
                TT::Lt => STest::Rel(RelOp::Lt, self.rf_term(&t.r)),
                TT::Gt => STest::Rel(RelOp::Gt, self.rf_term(&t.r)),
                TT::Le => STest::Rel(RelOp::Le, self.rf_term(&t.r)),
                TT::Ge => STest::Rel(RelOp::Ge, self.rf_term(&t.r)),
                TT::Same => STest::Rel(RelOp::SameType, self.rf_term(&t.r)),
                TT::CMatch => STest::Rel(RelOp::ConstMatch, self.rf_term(&t.r)),
                TT::Disj => STest::Disj(t.disj.iter().map(|s| self.syms.sym(*s).clone()).collect()),
                TT::Lti(y) => STest::Lti(y),
                TT::LtiRel(y) => STest::LtiRel(y, self.rf_term(&t.r)),
            });
        }
        out
    }

    fn ecnd_pat(&self, c: &ECond) -> Pat {
        Pat { id: self.efield_test(&c.f[0]), attr: self.efield_test(&c.f[1]), val: self.efield_test(&c.f[2]), acc: c.acc, goal: false }
    }

    fn erhs_rval(&self, v: &ERhs) -> RVal {
        match v {
            ERhs::Call(f, a) => RVal::Call(f.clone(), a.iter().map(|x| self.erhs_rval(x)).collect()),
            ERhs::S { r, .. } => match r {
                Rf::S(s) => RVal::Sym(self.syms.sym(*s).clone()),
                Rf::V(v) => RVal::Var(v.to_string()),
                Rf::None => RVal::Var("v*".into()),
            },
        }
    }

    /// The chunk as a production, ordered as Soar's reorderer does; None when it is not
    /// connected (`reorder_and_validate_chunk` fails).
    fn ebc_chunk_production(&mut self, name: &str, lhs: &[ECond], acts: &[(u8, [Option<ERhs>; 4])], chunk: bool) -> Option<(Production, Vec<(Option<usize>, Cond)>)> {
        let mut p = self.ebc_build_production(name, lhs, acts, chunk)?;
        if chunk {
            remove_contradictory_tests(&mut p.conds);
        }
        // the order (`reorder_and_validate_lhs_and_rhs`)
        let ord = self.tmpl_ord.take()?;
        let o = crate::agent::matchglue::place_goals(crate::cli::prodprint::OrdView { ord: &ord }.soar_net_order(&p));
        self.tmpl_ord = Some(ord);
        Some((p, o))
    }

    /// The rule as conditions and actions in the built order (`make_production`'s input).
    fn ebc_build_production(&mut self, name: &str, lhs: &[ECond], acts: &[(u8, [Option<ERhs>; 4])], chunk: bool) -> Option<Production> {
        let mut conds: Vec<Cond> = vec![];
        let tc = self.new_tc();
        let mut gvars: std::collections::HashSet<String> = std::collections::HashSet::new();
        let limit = self.ebc.goal_test_limit.unwrap_or(usize::MAX);
        for (ci, c) in lhs.iter().enumerate() {
            match c.kind {
                0 => {
                    let mut p = self.ecnd_pat(c);
                    // `add_goal_or_impasse_tests`
                    let gs = if ci >= limit {
                        None
                    } else {
                        match &c.eq(0).r {
                        Rf::V(v) => self.ebc.var_sym.get(v).copied(),
                        Rf::S(s) if self.is_id(*s) => Some(*s),
                        _ => None,
                        }
                    };
                    // (the mark goes on the variable, or on the identifier of an unvariablized
                    // condition: two variables for one goal both get the test)
                    if let Some(s) = gs {
                        if self.isa_goal(s) || self.idd(s).isa_impasse {
                            let fresh = match &c.eq(0).r {
                                Rf::V(v) => gvars.insert(v.to_string()),
                                _ => self.syms.get(s).tc != tc,
                            };
                            if fresh {
                                if self.isa_goal(s) {
                                    p.goal = true;
                                }
                                if !matches!(&c.eq(0).r, Rf::V(_)) {
                                    self.syms.get_mut(s).tc = tc;
                                }
                            }
                        }
                    }
                    conds.push(Cond::Pos(p));
                }
                1 => conds.push(Cond::Neg(vec![self.ecnd_pat(c)])),
                _ => {
                    // (as the parser builds it: a negated conjunction, one with negated
                    // children, or preorder nodes with depths for deeper nesting)
                    fn nodes(k: &Kernel, c: &ECond, d: usize, out: &mut NegNodes) {
                        out.push((d, c.ncc.iter().filter(|x| x.kind == 0).map(|x| k.ecnd_pat(x)).collect()));
                        for x in &c.ncc {
                            match x.kind {
                                0 => {}
                                1 => out.push((d + 1, vec![k.ecnd_pat(x)])),
                                _ => nodes(k, x, d + 1, out),
                            }
                        }
                    }
                    let mut ns: NegNodes = vec![];
                    nodes(self, c, 0, &mut ns);
                    let root = ns.remove(0).1;
                    if ns.is_empty() {
                        conds.push(Cond::Neg(root));
                    } else if ns.iter().all(|n| n.0 == 1) {
                        conds.push(Cond::Ncc(root, ns.into_iter().map(|n| n.1).collect()));
                    } else {
                        let mut all = vec![(0, root)];
                        all.extend(ns);
                        conds.push(Cond::Nccg(all));
                    }
                }
            }
        }
        let mut out_acts: Vec<Action> = vec![];
        for (ty, a) in acts {
            let id = match a[0].as_ref().map(|v| self.erhs_rval(v)) {
                Some(RVal::Var(v)) => v,
                // (a justification's identifier, printed as its name)
                Some(RVal::Sym(SSym::Id(g))) if !chunk => format!("\u{1}{}", self.gname(g)),
                x => {
                    if self.dbg_ebc {
                        eprintln!("CHUNK-NONE id {:?}", x);
                    }
                    return None;
                }
            };
            let attr = self.erhs_rval(a[1].as_ref().unwrap());
            let val = self.erhs_rval(a[2].as_ref().unwrap());
            let r = a[3].as_ref().map(|v| self.erhs_rval(v));
            let act = if attr == RVal::Sym(SSym::Str("operator".into())) && *ty != REJECT || (*ty != ACCEPTABLE && *ty != REJECT) {
                let k = match *ty {
                    ACCEPTABLE => PrefKind::Acceptable,
                    REJECT => PrefKind::Reject,
                    REQUIRE => PrefKind::Require,
                    PROHIBIT => PrefKind::Prohibit,
                    BEST => PrefKind::Best,
                    WORST => PrefKind::Worst,
                    BETTER => PrefKind::Better,
                    WORSE => PrefKind::Worse,
                    UNARY_INDIFFERENT => PrefKind::UnaryIndiff,
                    NUMERIC_INDIFFERENT => PrefKind::NumericIndiff,
                    _ => PrefKind::BinaryIndiff,
                };
                if attr != RVal::Sym(SSym::Str("operator".into())) {
                    if self.dbg_ebc {
                        eprintln!("CHUNK-NONE pref {:?} {:?}", attr, k);
                    }
                    return None;
                }
                match (k, r) {
                    (PrefKind::NumericIndiff, Some(RVal::Sym(n))) => Action::Pref(id, val, PrefKind::NumericIndiff, None, Some(n)),
                    (k, r) => Action::Pref(id, val, k, r, None),
                }
            } else if *ty == REJECT {
                Action::Remove(id, attr, val)
            } else {
                Action::Make(id, attr, val)
            };
            out_acts.push(act);
        }
        if self.ebc.s.add_ltm_links {
            for (v, s) in self.ebc.linked_stis.clone() {
                let n = self.syms.get(s).lti;
                out_acts.push(Action::Cmd(vec!["link-stm-to-ltm".into(), v.to_string(), n.to_string()]));
            }
        }
        Some(Production { name: name.to_string(), conds, acts: out_acts, lits: vec![], support: None, template: false, chunk, src: Default::default() })
    }

    fn ebc_add_chunk_production(&mut self, p: &Production, o: Vec<(Option<usize>, Cond)>, iprod: u32) -> u32 {
        let pi = self.add_production_unlinked(p, o, ProdType::Chunk);
        self.mark_rl_rule(p, pi, ProdType::Chunk);
        let orig = if iprod != NIL { self.original_rule_name(iprod) } else { "Architecture".into() };
        self.prods[pi as usize].original_name = Some(orig);
        pi
    }

    /// A justification's production: ground conditions and actions.
    fn ebc_add_justification_production(&mut self, name: &str, ec: &[ECond], acts: &[(u8, [Option<ERhs>; 4])], iprod: u32) -> u32 {
        let mut rcs = vec![];
        for c in ec {
            rcs.push(self.ecnd_rc(c));
        }
        let rv = |k: &mut Kernel, v: &Option<ERhs>| -> RhsV {
            match v {
                Some(ERhs::S { r: Rf::S(s), .. }) => RhsV::Sym(*s),
                Some(ERhs::S { r: Rf::V(v), .. }) => RhsV::Sym(k.syms.intern(&SSym::Str(crate::sym::IStr::from(v.to_string())))),
                Some(x @ ERhs::Call(..)) => k.erhs_rhsv(x),
                _ => RhsV::Sym(NIL),
            }
        };
        let mut actions = vec![];
        for (ty, a) in acts {
            let id = rv(self, &a[0]);
            let attr = rv(self, &a[1]);
            let value = rv(self, &a[2]);
            let referent = if pref_is_binary(*ty) { Some(rv(self, &a[3])) } else { None };
            actions.push(RAction::Make { id, attr, value, ty: *ty, referent, support: 0 });
        }
        let mut pr = Prod::new(name.to_string(), NIL, ProdType::Justification);
        self.prod_seq += 1;
        pr.seq = self.prod_seq;
        pr.actions = actions;
        pr.rcs = super::rccodec::Rcs::new(rcs);
        pr.original_name = Some(if iprod != NIL { self.original_rule_name(iprod) } else { "Architecture".into() });
        match self.free_prods.pop() {
            Some(i) => {
                self.prods[i as usize] = pr;
                i
            }
            None => {
                self.prods.push(pr);
                (self.prods.len() - 1) as u32
            }
        }
    }

    fn erhs_rhsv(&mut self, v: &ERhs) -> RhsV {
        match v {
            ERhs::Call(f, a) => {
                let args = a.iter().map(|x| self.erhs_rhsv(x)).collect();
                RhsV::Call(f.clone(), args)
            }
            ERhs::S { r: Rf::S(s), .. } => RhsV::Sym(*s),
            ERhs::S { r: Rf::V(v), .. } => RhsV::Sym(self.syms.intern(&SSym::Str(crate::sym::IStr::from(v.to_string())))),
            _ => RhsV::Sym(NIL),
        }
    }

    fn ecnd_rc(&self, c: &ECond) -> super::rete::RC {
        match c.kind {
            0 => super::rete::RC::Pos(self.ecnd_pat(c)),
            1 => super::rete::RC::Neg(self.ecnd_pat(c)),
            _ => super::rete::RC::Ncc(c.ncc.iter().map(|x| self.ecnd_rc(x)).collect()),
        }
    }

    /// `add_production_to_rete` for a learned rule with its instantiation refracted, and
    /// `add_chunk_to_rete`'s handling of the outcome. False for a duplicate.
    fn ebc_add_to_rete(&mut self, prod: u32, inst: u32, chunk: bool, orig: u32) -> bool {
        let warn = self.tr_on(crate::kernel::trace::TR_LEARN_NAMES);
        if self.dbg_ebc {
            eprintln!("ADDING {} conds={} chunk={}", self.prods[prod as usize].name, self.prods[prod as usize].rcs.len(), chunk);
        }
        let r = self.add_learned_to_rete(prod, inst, chunk, warn);
        if r != 0 && self.tr_on(crate::kernel::trace::TR_LEARN_FULL) {
            let n = self.prods[prod as usize].name.clone();
            self.events.push(Ev::Tr(vec![TP::L("\n".into()), TP::XB("learning"), TP::FullProd(n), TP::XE]));
        }
        if self.dbg_ebc {
            eprintln!("ADD-LEARNED {} -> {}", self.prods[prod as usize].name, r);
        }
        match r {
            0 => {
                // a duplicate
                let ip = self.insts.get(orig).prod;
                if ip != NIL {
                    let dc = self.d_cycle_count;
                    let p = &mut self.prods[ip as usize];
                    if dc == p.last_duplicate_dc {
                        p.duplicate_chunks_this_cycle += 1;
                    } else {
                        p.duplicate_chunks_this_cycle = 1;
                        p.last_duplicate_dc = dc;
                    }
                }
                false
            }
            1 => {
                if self.ebc.s.interrupt {
                    self.stop_soar = true;
                    self.reason_for_stopping = if chunk { "Soar learned a new rule." } else { "Soar learned a new justification." }.into();
                }
                true
            }
            _ => {
                if self.ebc.s.interrupt_warning {
                    self.stop_soar = true;
                    self.reason_for_stopping = if chunk { "Warning:  Chunk did not match working memory.  Potential issue." } else { "Warning:  Justification did not match working memory.  Potential issue." }.into();
                }
                self.insts.get_mut(inst).in_ms = false;
                true
            }
        }
    }
}

fn rhs_literalizing(v: &ERhs) -> bool {
    // (`rhs_value_is_literalizing_function`: functions that cannot be variablized)
    match v {
        // (`add_rhs_function`'s `literalize_arguments`: the math functions and `string`)
        ERhs::Call(f, _) => matches!(
            f.as_str(),
            "+" | "*" | "-" | "/" | "div" | "size" | "sum" | "product" | "mod" | "min" | "max" | "set-count" | "set-sum" | "set-multiply" | "set-min"
                | "set-max" | "set-range" | "set-mean" | "set-stdev" | "sin" | "cos" | "atan2" | "sqrt" | "abs" | "int" | "float"
                | "round-off-heading" | "round-off" | "compute-heading" | "compute-range" | "extrapolate-x-position"
                | "extrapolate-y-position" | "select-point-closest-to-vector" | "haversine" | "compute-dice-probability" | "rand-int"
                | "rand-float" | "string"
        ),
        _ => false,
    }
}

/// `attach_relational_test` (`add_test` merging disjunctions: a second disjunction keeps only
/// the values both allow, in the first one's order).
fn attach_relational_test(f: &mut EField, t: ETest) {
    if t.ty == TT::Disj {
        if let Some(d) = f.iter_mut().find(|x| x.ty == TT::Disj) {
            d.disj.retain(|s| t.disj.contains(s));
            return;
        }
    }
    f.push(t);
}

/// A test the reorderer took off its condition (`saved_test`).
struct SavedTest {
    var: Rf,
    inst: u64,
    cinst: u64,
    ident: u32,
    t: ETest,
}

/// `simplify_condition_list`: the non-equality tests of the positive conditions' conjunctions
/// come off, indexed by the field's equality referent; the list's head (index 0) is the last
/// test taken.
fn simplify_econds(lhs: &mut [ECond]) -> Vec<SavedTest> {
    let mut sts: Vec<SavedTest> = vec![];
    for c in lhs.iter_mut() {
        if c.kind != 0 {
            continue;
        }
        for f in FIELDS {
            let fld = &mut c.f[f];
            if fld.len() < 2 || !fld.iter().any(|t| t.ty == TT::Eq) {
                continue;
            }
            let e = fld[eq_ix(fld)].clone();
            // (Soar's conjunct list is this one reversed)
            for i in (0..fld.len()).rev() {
                if fld[i].ty != TT::Eq && !matches!(fld[i].ty, TT::Lti(_)) {
                    let t = fld.remove(i);
                    sts.insert(0, SavedTest { var: e.r.clone(), inst: e.inst, cinst: e.cinst, ident: e.ident, t });
                }
            }
        }
    }
    sts
}

/// `restore_and_deallocate_saved_tests`: each saved test goes back on the first field (in the
/// rule's order) whose equality is its variable or (reversed) its referent, once the other
/// side is bound; a test that never fits is dropped.
fn restore_saved_econds(lhs: &mut [ECond], sts: &mut Vec<SavedTest>) {
    let mut bound: std::collections::HashSet<Rc<str>> = std::collections::HashSet::new();
    let is_bound = |b: &std::collections::HashSet<Rc<str>>, r: &Rf| match r {
        Rf::V(v) => b.contains(v),
        _ => true,
    };
    for c in lhs.iter_mut() {
        if c.kind != 0 {
            continue;
        }
        for f in FIELDS {
            if !c.f[f].iter().any(|t| t.ty == TT::Eq) {
                continue;
            }
            let eqr = c.eq(f).r.clone();
            let mut k = 0;
            while k < sts.len() {
                let st = &sts[k];
                let mut add: Option<ETest> = None;
                if st.t.ty == TT::Disj {
                    if eqr == st.var {
                        add = Some(st.t.clone());
                    }
                } else if eqr == st.var {
                    if is_bound(&bound, &st.t.r) || st.var == st.t.r {
                        add = Some(st.t.clone());
                    }
                } else if eqr == st.t.r && (is_bound(&bound, &st.var) || st.var == st.t.r) {
                    let mut t = st.t.clone();
                    t.ty = match t.ty {
                        TT::Lt => TT::Gt,
                        TT::Gt => TT::Lt,
                        TT::Le => TT::Ge,
                        TT::Ge => TT::Le,
                        x => x,
                    };
                    t.r = st.var.clone();
                    t.inst = st.inst;
                    t.cinst = st.cinst;
                    t.ident = st.ident;
                    add = Some(t);
                }
                if let Some(t) = add {
                    // (`add_test_if_not_already_there`)
                    if !c.f[f].iter().any(|x| tests_identical(x, &t)) {
                        attach_relational_test(&mut c.f[f], t);
                    }
                    sts.remove(k);
                } else {
                    k += 1;
                }
            }
            for t in c.f[f].iter() {
                if t.ty == TT::Eq {
                    if let Rf::V(v) = &t.r {
                        bound.insert(v.clone());
                    }
                }
            }
        }
    }
}

fn test_can_be_transitive_constraint(t: &ETest) -> bool {
    t.ty != TT::Eq
}

fn tests_identical(a: &ETest, b: &ETest) -> bool {
    a.ty == b.ty && a.r == b.r && a.disj == b.disj
}

fn cond_same(a: &ECond, b: &ECond) -> bool {
    if a.kind != b.kind || a.acc != b.acc || a.ncc.len() != b.ncc.len() {
        return false;
    }
    for f in FIELDS {
        if a.f[f].len() != b.f[f].len() || !a.f[f].iter().zip(b.f[f].iter()).all(|(x, y)| tests_identical(x, y)) {
            return false;
        }
    }
    a.ncc.iter().zip(b.ncc.iter()).all(|(x, y)| cond_same(x, y))
}

/// `remove_contradictory_tests_from_chunk`: in a positive condition's field, a `<>`, `<` or `>`
/// test against a symbol the field also tests for equality goes.
fn remove_contradictory_tests(o: &mut [Cond]) {
    fn fix(t: &mut Test) {
        if t.len() < 2 {
            return;
        }
        let pos: Vec<Term> = t
            .iter()
            .filter_map(|x| match x {
                STest::Var(v) => Some(Term::Var(v.clone())),
                STest::Const(c) => Some(Term::Sym(c.clone())),
                _ => None,
            })
            .collect();
        t.retain(|x| !matches!(x, STest::Rel(RelOp::Ne | RelOp::Lt | RelOp::Gt, r) if pos.contains(r)));
    }
    for c in o.iter_mut() {
        if let Cond::Pos(p) = c {
            fix(&mut p.id);
            fix(&mut p.attr);
            fix(&mut p.val);
        }
    }
}

/// An ungrounded symbol (`chunk_element`): its variable, matched symbol, identities.
#[derive(Clone)]
struct Dangling {
    var: Rc<str>,
    sym: Sym,
    inst: u64,
    cv: u64,
}

/// The result of `reorder_and_validate_lhs_and_rhs`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reord {
    Ok,
    Rhs,
    Unconnected,
    NoRoots,
}

fn erhs_vars(v: &ERhs, out: &mut Vec<Rc<str>>) {
    match v {
        ERhs::S { r: Rf::V(x), .. } => out.push(x.clone()),
        ERhs::S { .. } => {}
        ERhs::Call(_, a) => a.iter().for_each(|x| erhs_vars(x, out)),
    }
}

fn erhs_bound(v: &ERhs, b: &std::collections::HashSet<Rc<str>>) -> bool {
    match v {
        ERhs::S { r: Rf::V(x), .. } => b.contains(x),
        ERhs::S { .. } => true,
        ERhs::Call(_, a) => a.iter().all(|x| erhs_bound(x, b)),
    }
}

fn pref_type_char(t: u8) -> char {
    match t {
        ACCEPTABLE => '+',
        REQUIRE => '!',
        REJECT => '-',
        PROHIBIT => '~',
        RECONSIDER => '@',
        BEST | BETTER => '>',
        WORST | WORSE => '<',
        _ => '=',
    }
}

impl Kernel {
    fn erhs_text(&self, v: &ERhs) -> String {
        match v {
            ERhs::S { r: Rf::V(x), .. } => format!("<{}>", x),
            ERhs::S { r: Rf::S(s), .. } => self.sym_str(*s),
            ERhs::S { .. } => "<v*>".into(),
            ERhs::Call(f, a) => {
                let mut p = vec![f.clone()];
                p.extend(a.iter().map(|x| self.erhs_text(x)));
                format!("({})", p.join(" "))
            }
        }
    }

    /// `reorder_and_validate_lhs_and_rhs` for a chunk: the failure (with Soar's messages)
    /// and the ungrounded symbols found when `add_ungrounded`; the actions come back in
    /// Soar's executable order.
    fn ebc_validate(&mut self, name: &str, lhs: &[ECond], acts: &mut Vec<(u8, [Option<ERhs>; 4])>, dangling: &mut Vec<Dangling>, add_ungrounded: bool) -> Reord {
        let mut b: std::collections::HashSet<Rc<str>> = Default::default();
        for c in lhs.iter().filter(|c| c.kind == 0) {
            for f in &c.f {
                for t in f {
                    if t.ty == TT::Eq {
                        if let Rf::V(v) = &t.r {
                            b.insert(v.clone());
                        }
                    }
                }
            }
        }
        // `reorder_action_list`
        let mut rest = std::mem::take(acts);
        let mut out = vec![];
        loop {
            let k = rest.iter().position(|(ty, a)| {
                let isc = |x: &Option<ERhs>| matches!(x, Some(ERhs::Call(..)));
                a[0].as_ref().map(|x| erhs_bound(x, &b)).unwrap_or(true)
                    && (!isc(&a[1]) || erhs_bound(a[1].as_ref().unwrap(), &b))
                    && (!isc(&a[2]) || erhs_bound(a[2].as_ref().unwrap(), &b))
                    && (!(pref_is_binary(*ty) && isc(&a[3])) || erhs_bound(a[3].as_ref().unwrap(), &b))
            });
            let Some(k) = k else { break };
            let a = rest.remove(k);
            let mut vs = vec![];
            for x in a.1.iter().flatten() {
                erhs_vars(x, &mut vs);
            }
            b.extend(vs);
            out.push(a);
        }
        let rhs_failed = !rest.is_empty();
        if rhs_failed {
            self.pre_string_cleared = true;
            let mut txt = String::new();
            for (ty, a) in &rest {
                let f = |x: &Option<ERhs>| x.as_ref().map(|v| self.erhs_text(v)).unwrap_or_default();
                let mut s = format!("        ({} ^{} {} {}", f(&a[0]), f(&a[1]), f(&a[2]), pref_type_char(*ty));
                if pref_is_binary(*ty) && a[3].is_some() {
                    s.push(' ');
                    s.push_str(&f(&a[3]));
                }
                s.push_str(")\n");
                txt.push_str(&s);
                if add_ungrounded {
                    if let Some(ERhs::S { r, inst, cv, unbound: false, .. }) = &a[0] {
                        let (var, sym) = match r {
                            Rf::V(v) => (v.clone(), self.ebc.var_sym.get(v).copied().unwrap_or(NIL)),
                            Rf::S(s) if self.is_id(*s) => (Rc::from(self.sym_str(*s).as_str()), *s),
                            _ => continue,
                        };
                        if sym != NIL && !dangling.iter().any(|d| d.sym == sym && d.inst == *inst) {
                            dangling.push(Dangling { var, sym, inst: *inst, cv: *cv });
                        }
                    }
                }
            }
            self.events.push(Ev::Tr(vec![
                TP::Fresh,
                TP::L(format!("Attempted to add rule with ungrounded action(s).\nThe following RHS actions contain variables that are not tested\nin a positive condition on the LHS: \n\n{}\n", txt)),
            ]));
        }
        out.extend(rest);
        *acts = out;
        // `reorder_lhs` / `collect_root_variables`
        let lhs_add = add_ungrounded;
        let mut in_val: std::collections::HashSet<Rc<str>> = Default::default();
        for c in lhs.iter().filter(|c| c.kind == 0) {
            if let Rf::V(v) = &c.eq(2).r {
                in_val.insert(v.clone());
            }
        }
        let mut roots: Vec<(Rc<str>, u64)> = vec![];
        for c in lhs.iter().filter(|c| c.kind == 0) {
            if let Rf::V(v) = &c.eq(0).r {
                if !in_val.contains(v) && !roots.iter().any(|r| &r.0 == v) {
                    roots.push((v.clone(), c.eq(0).inst));
                }
            }
        }
        let mut n_ungrounded = 0;
        let limit = self.ebc.goal_test_limit.unwrap_or(usize::MAX);
        for (v, inst) in &roots {
            let s = self.ebc.var_sym.get(v).copied().unwrap_or(NIL);
            let goal = s != NIL
                && self.is_id(s)
                && (self.isa_goal(s) || self.idd(s).isa_impasse)
                && lhs.iter().take(limit).any(|c| c.kind == 0 && c.eq(0).r == Rf::V(v.clone()));
            if goal {
                continue;
            }
            if lhs_add && !rhs_failed {
                if !dangling.iter().any(|d| d.sym == s && d.inst == *inst) {
                    dangling.push(Dangling { var: v.clone(), sym: s, inst: *inst, cv: LIT });
                    n_ungrounded += 1;
                }
            } else if !(lhs_add && rhs_failed) {
                self.events.push(Ev::Tr(vec![TP::L(format!(
                    "\nWarning: On the LHS of production {}, identifier <{}> is not connected to any goal or impasse.\n",
                    name, v
                ))]));
            }
        }
        if rhs_failed {
            return Reord::Rhs;
        }
        if lhs_add && n_ungrounded > 0 {
            let s: Vec<String> = dangling.iter().map(|d| format!("<{}>", d.var)).collect();
            self.events.push(Ev::Tr(vec![
                TP::Fresh,
                TP::L(format!("Conditions on the LHS contain tests that are not connected \nto a goal: {}\n\n", s.join(", "))),
            ]));
            return Reord::Unconnected;
        }
        let any_goal = roots.iter().any(|(v, _)| {
            let s = self.ebc.var_sym.get(v).copied().unwrap_or(NIL);
            s != NIL && self.is_id(s) && (self.isa_goal(s) || self.idd(s).isa_impasse)
        });
        if roots.is_empty() && !any_goal {
            let has_goal_cond = lhs.iter().filter(|c| c.kind == 0).any(|c| match &c.eq(0).r {
                Rf::V(v) => self.ebc.var_sym.get(v).map(|&s| self.is_id(s) && (self.isa_goal(s) || self.idd(s).isa_impasse)).unwrap_or(false),
                _ => false,
            });
            if !has_goal_cond {
                self.events.push(Ev::Tr(vec![TP::L(format!(
                    "Error: production {} has no positive conditions that reference a goal state.\nDid you forget to add \"^type state\" or \"^superstate nil\"?\n",
                    name
                ))]));
                return Reord::NoRoots;
            }
        }
        Reord::Ok
    }

    /// `print_current_built_rule`.
    fn ebc_print_built_rule(&mut self, header: &str, name: &str, lhs: &[ECond], acts: &[(u8, [Option<ERhs>; 4])], reordered: bool) {
        let conds: Vec<Cond> = if reordered {
            match self.ebc_chunk_production(name, lhs, acts, false) {
                Some((_, o)) => o.into_iter().map(|x| x.1).collect(),
                None => return,
            }
        } else {
            match self.ebc_build_production(name, lhs, acts, false) {
                Some(p) => p.conds,
                None => return,
            }
        };
        let Some(p) = self.ebc_build_production(name, lhs, acts, false) else { return };
        let body = crate::cli::prodprint::built_rule_text(&conds, &p.acts);
        self.events.push(Ev::Tr(vec![TP::L(format!("\n{}\n   \nsp {{{}\n   {}}}\n\n", header, name, body))]));
    }

    /// `reorder_and_validate_chunk` with `Repair_Manager::repair_rule`.
    fn ebc_reorder_and_validate_chunk(&mut self, name: &str, lhs: &mut Vec<ECond>, acts: &mut Vec<(u8, [Option<ERhs>; 4])>, mgl: i32) -> bool {
        let mut dangling = vec![];
        self.ebc.goal_test_limit = None;
        let r = self.ebc_validate(name, lhs, acts, &mut dangling, true);
        if r == Reord::Ok {
            return true;
        }
        let msg = match r {
            Reord::Rhs => "Chunking issue detected. Soar has learned a rule with ungrounded action(s). Repair required.",
            Reord::Unconnected => "Chunking issue detected. Soar has learned a rule with with ungrounded condition(s). Repair required.\n   This is likely caused by a condition that tested a working memory element \n   that was created in the sub-state but later became connected to the \n   super-state because it was a child of an identifier that was an element\n   of a previous result in that same sub-state.",
            _ => "Chunking issue detected. Soar has learned a rule with no conditions that match a goal state.",
        };
        let warn = self.trace_chunk_warnings();
        if warn {
            self.ebc_print_built_rule(msg, name, lhs, acts, r == Reord::Rhs);
        }
        if self.ebc.s.interrupt_warning {
            self.stop_soar = true;
            self.reason_for_stopping = msg.into();
        }
        if r == Reord::Rhs || r == Reord::Unconnected {
            if warn {
                self.events.push(Ev::Tr(vec![TP::L("Attempting to repair rule.\n".into())]));
            }
            self.ebc.goal_test_limit = Some(lhs.len());
            self.ebc_repair_rule(lhs, &dangling, mgl);
            if warn {
                self.events.push(Ev::Tr(vec![TP::L("Validating repaired rule.\n".into())]));
            }
            let mut d2 = vec![];
            if self.ebc_validate(name, lhs, acts, &mut d2, false) == Reord::Ok {
                if warn {
                    self.events.push(Ev::Tr(vec![TP::L("...repair succeeded.\n".into())]));
                    self.ebc_print_built_rule("Repaired rule:", name, lhs, acts, true);
                }
                return true;
            }
        }
        if warn {
            self.events.push(Ev::Tr(vec![TP::L("...repair failed.\n".into())]));
        }
        false
    }

    /// `Repair_Manager::repair_rule`.
    fn ebc_repair_rule(&mut self, lhs: &mut Vec<ECond>, dangling: &[Dangling], mgl: i32) {
        let mut target = self.level(self.bottom_goal);
        for d in dangling {
            if self.is_id(d.sym) && self.level(d.sym) < target {
                target = self.level(d.sym);
            }
        }
        let tc = self.new_tc();
        // `mark_states_WMEs_and_store_variablizations`
        let mut sti: FxMap<Sym, (Rc<str>, u64, u64)> = Default::default();
        for c in lhs.iter().filter(|c| c.kind == 0) {
            if c.w != NIL {
                self.wmes.get_mut(c.w).tc = tc;
            }
            // (id and value fields only: the attr check came after the 9.6.6 release)
            for f in [0, 2] {
                let t = c.eq(f);
                let (sym, matched, var) = match &t.r {
                    Rf::V(v) => (NIL, self.ebc.var_sym.get(v).copied().unwrap_or(NIL), Some(v.clone())),
                    Rf::S(s) => (*s, NIL, None),
                    Rf::None => (NIL, NIL, None),
                };
                for s in [sym, matched] {
                    if s != NIL && self.is_id(s) && self.isa_goal(s) {
                        self.syms.get_mut(s).tc = tc;
                        break;
                    }
                }
                if matched != NIL && (f == 0 || self.is_id(matched)) {
                    sti.insert(matched, (var.unwrap(), t.inst, t.cinst));
                }
            }
        }
        for d in dangling {
            sti.insert(d.sym, (d.var.clone(), d.inst, d.cv));
        }
        let snapshot: Vec<ECond> = lhs.clone();
        self.reset_var_gen(&snapshot);
        let mut repair: Vec<u32> = vec![];
        // `add_state_link_WMEs`
        let mut g = self.bottom_goal;
        let mut last = NIL;
        while g != NIL && self.level(g) > target {
            if self.syms.get(g).tc != tc && self.level(g) < mgl && last != NIL {
                let mut w = self.idd(last).impasse_wmes.first;
                while w != NIL {
                    if self.wmes.get(w).attr == self.pre.superstate && !repair.contains(&w) {
                        repair.push(w);
                    }
                    w = self.wmes.get(w).slink.next;
                }
            }
            last = g;
            g = self.idd(g).higher_goal;
        }
        // `add_path_to_goal_WMEs`
        for d in dangling {
            if !self.is_id(d.sym) || self.isa_goal(d.sym) {
                continue;
            }
            if let Some(path) = self.ebc_path_to_goal(d.sym) {
                for w in path {
                    let x = self.wmes.get(w);
                    if x.tc == tc && x.val != d.sym {
                        continue;
                    }
                    if !repair.contains(&w) {
                        repair.push(w);
                    }
                }
            }
        }
        // (Soar keeps them in a set ordered by address: here by timetag)
        repair.sort_by_key(|&w| self.wmes.get(w).tt);
        for w in repair {
            let (id, attr, val, acc, pref) = {
                let x = self.wmes.get(w);
                (x.id, x.attr, x.val, x.acc, x.pref)
            };
            let mut vt = |k: &mut Kernel, s: Sym| -> ETest {
                if let Some((v, i, c)) = sti.get(&s) {
                    let mut t = ETest::new(TT::Eq, Rf::V(v.clone()), *i);
                    t.cinst = *c;
                    return t;
                }
                let l = (k.idd(s).letter as char).to_ascii_lowercase();
                let l = if (l == 's' && !k.isa_goal(s)) || (l == 'o' && k.idd(s).isa_operator == 0) { 'c' } else { l };
                let nv = k.gen_var(l);
                k.ebc.var_sym.insert(nv.clone(), s);
                let i = k.new_inst_identity();
                sti.insert(s, (nv.clone(), i, LIT));
                ETest::new(TT::Eq, Rf::V(nv), i)
            };
            let ti = vt(self, id);
            let tv = if self.is_id(val) { vt(self, val) } else { ETest::new(TT::Eq, Rf::S(val), LIT) };
            let inst = if pref != NIL { self.prefs.get(pref).inst } else { NIL };
            lhs.push(ECond {
                kind: 0,
                f: [smallvec::smallvec![ti], smallvec::smallvec![ETest::new(TT::Eq, Rf::S(attr), LIT)], smallvec::smallvec![tv]],
                acc,
                w,
                trace: pref,
                inst,
                ncc: vec![],
            });
        }
    }

    /// `find_path_to_goal_for_symbol`: the WMEs from the goal at the symbol's level down to it
    /// (searching depth first over non-architectural WMEs with identifier values).
    fn ebc_path_to_goal(&mut self, target: Sym) -> Option<Vec<u32>> {
        let tc = self.new_tc();
        let mut g = self.top_goal;
        while g != NIL && self.level(g) < self.level(target) {
            g = self.idd(g).lower_goal;
        }
        if g == NIL {
            return None;
        }
        self.syms.get_mut(g).tc = tc;
        let mut stack: Vec<(Sym, Vec<u32>)> = vec![(g, vec![])];
        while let Some((root, path)) = stack.pop() {
            let mut sl = self.idd(root).slots.first;
            while sl != NIL {
                let mut w = self.slots.get(sl).wmes.first;
                while w != NIL {
                    let (val, pref, next) = {
                        let x = self.wmes.get(w);
                        (x.val, x.pref, x.slink.next)
                    };
                    if pref != NIL && self.is_id(val) && self.syms.get(val).tc != tc {
                        self.syms.get_mut(val).tc = tc;
                        let mut np = vec![w];
                        np.extend(path.iter().copied());
                        if val == target {
                            return Some(np);
                        }
                        stack.push((val, np));
                    }
                    w = next;
                }
                sl = self.slots.get(sl).link.next;
            }
        }
        None
    }
}
