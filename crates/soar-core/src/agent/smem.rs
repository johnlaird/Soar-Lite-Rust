//! Semantic memory's part of the decision cycle (Lean `Soar/Cycle.lean`, "Semantic memory":
//! `St.soarOrder` to `St.smemPass`, and `St.spSync`). Learning is off, so no explanation
//! records are made.

use super::wm::wme_ids;
use super::*;
use crate::lean::{al_get, al_put, erase_dups, qsort};
use crate::smem::{CueEl, CueKind, LVal, MathCond};

/// `CmdPath`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CmdPath {
    Blank,
    Bad,
    Retrieve,
    Query,
    StoreNew,
    Store,
    Prohibit,
}

/// `Cmd`.
#[derive(Clone, Debug)]
pub struct Cmd {
    pub path: CmdPath,
    pub retrieve: Option<u64>,
    pub query: Option<u64>,
    pub neg: Option<u64>,
    pub math: Option<u64>,
    pub stores: Vec<u64>,
    pub prohibits: Vec<u64>,
    pub relink: bool,
    pub link_to_ltm: bool,
    pub depth: u64,
}

impl Default for Cmd {
    fn default() -> Cmd {
        Cmd {
            path: CmdPath::Blank,
            retrieve: None,
            query: None,
            neg: None,
            math: None,
            stores: vec![],
            prohibits: vec![],
            relink: false,
            link_to_ltm: true,
            depth: 1,
        }
    }
}

/// `stWme`.
fn st_wme(r: u64, a: &str, x: u64) -> Wme {
    w(r, a, Sym::Id(x))
}

/// `mathCondOf`: `None` if malformed, `Some(None)` if not a condition.
fn math_cond_of(a: &Sym, v: &Sym) -> Option<Option<MathCond>> {
    let name = match a {
        Sym::Str(s) => s.as_str(),
        _ => return Some(None),
    };
    let x = v.num();
    match (name, x) {
        ("less", Some(x)) => Some(Some(MathCond::Less(x))),
        ("greater", Some(x)) => Some(Some(MathCond::Greater(x))),
        ("less-or-equal", Some(x)) => Some(Some(MathCond::LessEq(x))),
        ("greater-or-equal", Some(x)) => Some(Some(MathCond::GreaterEq(x))),
        ("max", _) => Some(Some(MathCond::Max)),
        ("min", _) => Some(Some(MathCond::Min)),
        ("less", None) | ("greater", None) | ("less-or-equal", None) | ("greater-or-equal", None) => None,
        _ => Some(None),
    }
}

/// The fields of `St` that `St.withDelta` does not carry back (changed by marking slots and
/// adding preferences inside a memory's processing of a state, then discarded).
struct Kept {
    ctx_changed: Vec<u64>,
    ctx_top: Option<u64>,
    marks: Vec<(u64, Sym)>,
    cmarks: Vec<(u64, Sym)>,
    a_next: u64,
    ever_linked: HashSet<u64>,
}

impl St {
    fn kept(&self) -> Kept {
        Kept {
            ctx_changed: self.ctx_changed.clone(),
            ctx_top: self.ctx_top,
            marks: self.marks.clone(),
            cmarks: self.cmarks.clone(),
            a_next: self.a_next,
            ever_linked: self.ever_linked.clone(),
        }
    }
    fn restore(&mut self, k: Kept) {
        self.ctx_changed = k.ctx_changed;
        self.ctx_top = k.ctx_top;
        self.marks = k.marks;
        self.cmarks = k.cmarks;
        self.a_next = k.a_next;
        self.ever_linked = k.ever_linked;
    }

    /// `St.slotPosMap`.
    pub fn slot_pos_map(&self) -> HashMap<(u64, Sym), u64> {
        let mut m = HashMap::new();
        for (i, k) in self.slot_seq.iter().enumerate() {
            m.entry(k.clone()).or_insert(i as u64);
        }
        m
    }

    /// `St.bornMap`.
    pub fn born_map(&self) -> HashMap<Wme, u64> {
        let mut m = HashMap::new();
        for (w, k) in &self.elem_seq {
            m.entry(w.clone()).or_insert(*k);
        }
        m
    }

    /// `St.soarOrderWith`.
    pub fn soar_order_with(&self, pos_m: &HashMap<(u64, Sym), u64>, born_m: &HashMap<Wme, u64>, ws: &[Wme]) -> Vec<Wme> {
        let id0 = ws.first().map(|w| w.id).unwrap_or(0);
        let dflt = self.slot_seq.len() as u64;
        let pos = |a: &Sym| -> u64 { pos_m.get(&(id0, a.clone())).copied().unwrap_or(dflt) };
        let mut attrs: Vec<Sym> = erase_dups(&ws.iter().map(|w| w.attr.clone()).collect::<Vec<_>>());
        qsort(&mut attrs, &|a: &Sym, b: &Sym| pos(a) > pos(b));
        let born = |w: &Wme| -> u64 { born_m.get(w).copied().unwrap_or(self.wave_no) };
        let mut out = vec![];
        for a in &attrs {
            let in_slot: Vec<&Wme> = ws.iter().filter(|w| &w.attr == a).collect();
            let mut waves: Vec<u64> = erase_dups(&in_slot.iter().map(|w| born(w)).collect::<Vec<_>>());
            qsort(&mut waves, &|x: &u64, y: &u64| x > y);
            for k in waves {
                out.extend(in_slot.iter().filter(|w| born(w) == k).map(|w| (*w).clone()));
            }
        }
        out
    }

    /// `St.soarOrder`.
    pub fn soar_order(&self, ws: &[Wme]) -> Vec<Wme> {
        self.soar_order_with(&self.slot_pos_map(), &self.born_map(), ws)
    }

    /// `St.augs` over a given `St.wm`.
    pub fn augs_in(&self, wm: &[Wme], n: u64) -> Vec<Wme> {
        let ws: Vec<Wme> = wm.iter().filter(|w| w.id == n && !w.acc).cloned().collect();
        self.soar_order(&ws)
    }

    /// `St.linkLti`.
    pub fn link_lti(&mut self, n: u64, l: u64) {
        al_put(&mut self.lti_of, n, l);
    }

    /// `St.memLinks`.
    pub fn mem_links(&self, name: &str, g: u64) -> Option<(u64, u64, u64)> {
        let find = |i: u64, a: &str| -> Option<u64> {
            match self.arch.iter().find(|w| w.id == i && w.attr == Sym::str(a)).map(|w| &w.val) {
                Some(Sym::Id(n)) => Some(*n),
                _ => None,
            }
        };
        let l = find(g, name)?;
        match (find(l, "command"), find(l, "result")) {
            (Some(c), Some(r)) => Some((l, c, r)),
            _ => None,
        }
    }

    /// `St.ltiFor`.
    fn lti_for(&mut self, x: u64, lookup: bool, relink: bool, tbl: &mut Vec<(u64, u64)>) -> u64 {
        let n = if lookup {
            match tbl.iter().find(|e| e.0 == x) {
                Some((_, n)) => *n,
                None => {
                    let n = self.smem.new_lti();
                    tbl.push((x, n));
                    n
                }
            }
        } else {
            match self.lti_of_id(x) {
                Some(n) => n,
                None => self.smem.new_lti(),
            }
        };
        if relink || self.lti_of_id(x).is_none() {
            self.link_lti(x, n);
        }
        n
    }

    /// `St.storeId`.
    fn store_id(&mut self, wm: &[Wme], x: u64, lookup: bool, relink: bool, tbl: &mut Vec<(u64, u64)>) {
        let kids = self.augs_in(wm, x);
        let n = self.lti_for(x, lookup, relink, tbl);
        let mut augs: Vec<(Sym, LVal)> = vec![];
        for w in kids {
            if let Sym::Id(_) = w.attr {
                continue;
            }
            match w.val {
                Sym::Id(y) => {
                    let m = self.lti_for(y, lookup, relink, tbl);
                    augs.push((w.attr.clone(), LVal::Lti(m)));
                }
                c => augs.push((w.attr.clone(), LVal::Const(c))),
            }
        }
        self.smem.write(n, &augs, true, true);
        // (`LTM_to_DB` prints a marker for each identifier it stores)
        self.events.push(super::Ev::Text("@".into()));
    }

    /// `St.stiFor`.
    fn sti_for(&mut self, tbl: &mut Vec<(u64, u64)>, m: u64) -> u64 {
        match tbl.iter().find(|e| e.0 == m) {
            Some((_, x)) => *x,
            None => {
                let x = self.next_id;
                self.next_id = x + 1;
                self.smem_ids.insert(x);
                self.link_lti(x, m);
                tbl.push((m, x));
                x
            }
        }
    }

    /// `installOne`.
    fn install_one(&mut self, tbl: &mut Vec<(u64, u64)>, ws: &mut Vec<Wme>, queue: &mut Vec<(u64, u64, u64)>, x: u64, m: u64, d: u64) {
        for (a, v) in self.smem.expand(m) {
            match v {
                LVal::Const(c) => ws.push(Wme { id: x, attr: a, val: c, acc: false, dup: 0 }),
                LVal::Lti(m2) => {
                    let y = self.sti_for(tbl, m2);
                    ws.push(Wme { id: x, attr: a, val: Sym::Id(y), acc: false, dup: 0 });
                    if d > 1 {
                        queue.push((y, m2, d - 1));
                    }
                }
            }
        }
    }

    /// `St.install`: returns the status elements and the retrieved augmentations.
    fn install(&mut self, r: u64, n: u64, given: Option<u64>, act: bool, depth: u64) -> (Vec<Wme>, Vec<Wme>) {
        let fuel = self.smem.edges.len() + 1;
        // the only change to the store: the LTI's activation (installing reads no activation)
        if act {
            let ne = self.smem.edges_of(n).len() as u64;
            self.smem.activate(n, true, ne);
        }
        let mut tbl: Vec<(u64, u64)> = vec![];
        let x = match given {
            Some(x) => x,
            None => self.sti_for(&mut tbl, n),
        };
        let mut ws = vec![];
        let mut queue = vec![];
        self.install_one(&mut tbl, &mut ws, &mut queue, x, n, depth);
        let mut meta = vec![st_wme(r, "retrieved", x)];
        let mut visited = vec![n];
        let mut qi = 0usize;
        for _ in 0..fuel {
            if qi >= queue.len() {
                break;
            }
            let (y, m, d) = queue[qi];
            qi += 1;
            if visited.contains(&m) {
                continue;
            }
            let mut q2 = vec![];
            self.install_one(&mut tbl, &mut ws, &mut q2, y, m, d);
            meta.push(st_wme(r, "depth-retrieved", y));
            queue.extend(q2);
            visited.push(m);
        }
        self.note_name_order(n, given.is_none(), depth, &tbl);
        (meta, ws)
    }

    /// Soar makes the identifiers of a retrieval in the row order of its `web_expand` query,
    /// which reads the covering index (lti, attribute, constant, value lti); the model makes
    /// them in insertion order. Record Soar's order so that printing names them as Soar does.
    fn note_name_order(&mut self, n: u64, root_new: bool, depth: u64, tbl: &[(u64, u64)]) {
        let mut order: Vec<u64> = vec![];
        let mut seen: Vec<u64> = vec![];
        let mut add = |m: u64, order: &mut Vec<u64>| {
            if !seen.contains(&m) {
                seen.push(m);
                if let Some((_, x)) = tbl.iter().find(|e| e.0 == m) {
                    order.push(*x);
                }
            }
        };
        if root_new {
            add(n, &mut order);
        }
        let mut queue: Vec<(u64, u64)> = vec![];
        let mut visited: Vec<u64> = vec![];
        let mut cur = Some((n, depth));
        let mut qi = 0usize;
        let fuel = self.smem.edges.len() + 1;
        for _ in 0..fuel {
            let Some((m, d)) = cur else { break };
            let kids = self.smem.expand_soar(m);
            for (_, v) in kids {
                if let LVal::Lti(l) = v {
                    add(l, &mut order);
                    if d > 1 {
                        queue.push((l, d - 1));
                    }
                }
            }
            visited.push(m);
            cur = None;
            while qi < queue.len() {
                let e = queue[qi];
                qi += 1;
                if !visited.contains(&e.0) {
                    cur = Some(e);
                    break;
                }
            }
        }
        if order.len() > 1 {
            self.name_batches.push(order);
        }
    }

    /// `St.cueElements`.
    pub fn cue_elements(&self, wm: &[Wme], q: u64, neg: Option<u64>, math: Option<u64>) -> Option<Vec<CueEl>> {
        let db = &self.smem;
        let known = |x: &Sym| db.syms.contains(x);
        let el_of = |w: &Wme, pos: bool| -> CueEl {
            match w.val {
                Sym::Id(y) => match self.lti_of_id(y) {
                    Some(m) => CueEl { attr: w.attr.clone(), kind: CueKind::Lti(m), pos },
                    None => CueEl { attr: w.attr.clone(), kind: CueKind::Any, pos },
                },
                ref c => CueEl { attr: w.attr.clone(), kind: CueKind::Const(c.clone()), pos },
            }
        };
        let pos_els: Vec<Option<CueEl>> = self
            .augs_in(wm, q)
            .iter()
            .map(|w| {
                let e = el_of(w, true);
                if known(&w.attr) && db.weight(&e) > 0 {
                    Some(e)
                } else {
                    None
                }
            })
            .collect();
        if pos_els.is_empty() || pos_els.iter().any(|e| e.is_none()) {
            return None;
        }
        let pos_els: Vec<CueEl> = pos_els.into_iter().flatten().collect();
        let math_els: Option<Vec<CueEl>> = match math {
            None => Some(vec![]),
            Some(m) => {
                let mut all = vec![];
                let mut ok = true;
                for w in self.augs_in(wm, m) {
                    let r: Option<Vec<CueEl>> = match w.val {
                        Sym::Id(y) => {
                            let cs = self.augs_in(wm, y);
                            if cs.is_empty() {
                                None
                            } else {
                                let mcs: Option<Vec<Option<MathCond>>> = cs.iter().map(|c| math_cond_of(&c.attr, &c.val)).collect();
                                mcs.map(|l| {
                                    l.into_iter()
                                        .flatten()
                                        .map(|mc| CueEl { attr: w.attr.clone(), kind: CueKind::Math(mc), pos: true })
                                        .collect()
                                })
                            }
                        }
                        _ => None,
                    };
                    match r {
                        Some(v) => all.extend(v),
                        None => {
                            ok = false;
                            break;
                        }
                    }
                }
                if ok {
                    Some(all)
                } else {
                    None
                }
            }
        };
        let empty = vec![];
        let me_all = math_els.as_ref().unwrap_or(&empty);
        let maxes = me_all.iter().filter(|e| e.kind == CueKind::Math(MathCond::Max)).count();
        let mins = me_all.iter().filter(|e| e.kind == CueKind::Math(MathCond::Min)).count();
        let me: Vec<CueEl> = math_els?.into_iter().filter(|e| known(&e.attr) && db.weight(e) > 0).collect();
        if maxes > 1 || mins > 1 {
            return None;
        }
        let neg_els: Vec<CueEl> = match neg {
            None => vec![],
            Some(ng) => self
                .augs_in(wm, ng)
                .iter()
                .map(|w| el_of(w, false))
                .filter(|e| {
                    known(&e.attr)
                        && (match &e.kind {
                            CueKind::Const(c) => known(c),
                            _ => true,
                        })
                        && db.weight(e) > 0
                })
                .collect(),
        };
        let mut out = pos_els;
        out.extend(me);
        out.extend(neg_els);
        Some(out)
    }

    /// `St.parseCmd`.
    pub fn parse_cmd(&self, cmds: &[Wme]) -> Cmd {
        let mut c = Cmd::default();
        for w in cmds {
            if c.path == CmdPath::Bad {
                break;
            }
            let p = c.path;
            let q_ok = p == CmdPath::Blank || p == CmdPath::Prohibit || p == CmdPath::Query;
            let a = match &w.attr {
                Sym::Str(s) => s.as_str(),
                _ => "",
            };
            match (a, &w.val) {
                ("retrieve", Sym::Id(x)) => {
                    if p == CmdPath::Blank {
                        c.retrieve = Some(*x);
                        c.path = CmdPath::Retrieve;
                    } else {
                        c.path = CmdPath::Bad;
                    }
                }
                ("query", Sym::Id(x)) => {
                    if q_ok && c.query.is_none() {
                        c.query = Some(*x);
                        c.path = CmdPath::Query;
                    } else {
                        c.path = CmdPath::Bad;
                    }
                }
                ("neg-query", Sym::Id(x)) => {
                    if q_ok && c.neg.is_none() {
                        c.neg = Some(*x);
                        c.path = CmdPath::Query;
                    } else {
                        c.path = CmdPath::Bad;
                    }
                }
                ("prohibit", Sym::Id(x)) => {
                    if q_ok && self.lti_of_id(*x).is_some() {
                        c.prohibits.push(*x);
                        c.path = if p == CmdPath::Query { CmdPath::Query } else { CmdPath::Prohibit };
                    } else {
                        c.path = CmdPath::Bad;
                    }
                }
                ("math-query", Sym::Id(x)) => {
                    if q_ok && c.math.is_none() {
                        c.math = Some(*x);
                        c.path = CmdPath::Query;
                    } else {
                        c.path = CmdPath::Bad;
                    }
                }
                ("store", Sym::Id(x)) => {
                    if p == CmdPath::Blank || p == CmdPath::Store {
                        c.stores.push(*x);
                        c.path = CmdPath::Store;
                    } else {
                        c.path = CmdPath::Bad;
                    }
                }
                ("store-new", Sym::Id(x)) => {
                    if p == CmdPath::Blank || p == CmdPath::StoreNew {
                        c.stores.push(*x);
                        c.path = CmdPath::StoreNew;
                    } else {
                        c.path = CmdPath::Bad;
                    }
                }
                ("link-to-new-ltm", Sym::Str(v)) => {
                    if (v == "yes" || v == "no") && (p == CmdPath::Blank || p == CmdPath::StoreNew) {
                        c.relink = v == "yes";
                    } else {
                        c.path = CmdPath::Bad;
                    }
                }
                ("link-to-ltm", Sym::Str(v)) => {
                    if (v == "yes" || v == "no") && (p == CmdPath::Blank || p == CmdPath::Retrieve || p == CmdPath::Query) {
                        c.link_to_ltm = v == "yes";
                    } else {
                        c.path = CmdPath::Bad;
                    }
                }
                ("depth", Sym::Int(d)) => {
                    c.depth = if *d > 0 { (*d).min(u64::MAX as i128) as u64 } else { 1 };
                }
                _ => c.path = CmdPath::Bad,
            }
        }
        if (c.path == CmdPath::Query && c.query.is_none()) || c.path == CmdPath::Blank {
            c.path = CmdPath::Bad;
        }
        c
    }

    /// `St.runRetrieve`.
    fn run_retrieve(&mut self, r: u64, c: &Cmd, x: u64) -> (Vec<Wme>, Vec<Wme>) {
        match self.lti_of_id(x) {
            None => (vec![st_wme(r, "failure", x)], vec![]),
            Some(n) => {
                let (m, ws) = self.install(r, n, None, true, c.depth);
                let mut meta = vec![st_wme(r, "success", x)];
                meta.extend(m);
                (meta, ws)
            }
        }
    }

    fn prohibs(&self, c: &Cmd) -> Vec<u64> {
        c.prohibits.iter().filter_map(|x| self.lti_of_id(*x)).collect()
    }

    /// `St.queryResult`.
    fn query_result(&self, wm: &[Wme], c: &Cmd, q: u64) -> Option<u64> {
        let prohib = self.prohibs(c);
        let full = match c.math {
            Some(m) => self.augs_in(wm, m).iter().any(|w| match w.val {
                Sym::Id(y) => self.augs_in(wm, y).iter().any(|x| x.attr == Sym::str("max") || x.attr == Sym::str("min")),
                _ => false,
            }),
            None => false,
        };
        let els = self.cue_elements(wm, q, c.neg, c.math)?;
        self.smem.query(&els, &prohib, full)
    }

    /// `St.prepQuery`.
    fn prep_query(&mut self, wm: &[Wme], c: &Cmd, q: u64) {
        let ps = self.prohibs(c);
        self.smem.mark_prohibits(&ps);
        if let Some(els) = self.cue_elements(wm, q, c.neg, c.math) {
            // `St.spPre` is `none` without working-memory activation
            self.smem.spread_prep(&els, &|_| None);
            self.smem.naive_update(&els);
        }
    }

    /// `St.runQuery`.
    fn run_query(&mut self, wm: &[Wme], r: u64, c: &Cmd, q: u64) -> (Vec<Wme>, Vec<Wme>) {
        self.prep_query(wm, c, q);
        let neg_st = |a: &str| -> Vec<Wme> {
            match c.neg {
                Some(ng) => vec![st_wme(r, a, ng)],
                None => vec![],
            }
        };
        match self.query_result(wm, c, q) {
            Some(n) => {
                let act = self.smem.activate_on_query;
                let (m, ws) = self.install(r, n, None, act, c.depth);
                let mut meta = vec![st_wme(r, "success", q)];
                meta.extend(neg_st("success"));
                meta.extend(m);
                (meta, ws)
            }
            None => {
                let mut meta = vec![st_wme(r, "failure", q)];
                meta.extend(neg_st("failure"));
                (meta, vec![])
            }
        }
    }

    /// `St.runStore`.
    fn run_store(&mut self, wm: &[Wme], r: u64, c: &Cmd) -> (Vec<Wme>, Vec<Wme>) {
        let lookup = c.path == CmdPath::StoreNew;
        let relink = c.path == CmdPath::StoreNew && c.relink;
        let mut tbl = vec![];
        for x in &c.stores {
            self.store_id(wm, *x, lookup, relink, &mut tbl);
        }
        (c.stores.iter().map(|x| st_wme(r, "success", *x)).collect(), vec![])
    }

    /// `St.runCmd`.
    fn run_cmd(&mut self, wm: &[Wme], r: u64, cid: u64, c: &Cmd) -> (Vec<Wme>, Vec<Wme>) {
        match c.path {
            CmdPath::Retrieve => match c.retrieve {
                None => (vec![], vec![]),
                Some(x) => self.run_retrieve(r, c, x),
            },
            CmdPath::Query => match c.query {
                None => (vec![], vec![]),
                Some(q) => self.run_query(wm, r, c, q),
            },
            CmdPath::Store | CmdPath::StoreNew => self.run_store(wm, r, c),
            CmdPath::Prohibit => (vec![], vec![]),
            _ => (vec![st_wme(r, "bad-cmd", cid)], vec![]),
        }
    }

    /// `St.memResults`.
    pub fn mem_results(&mut self, g: &Goal, cue: Vec<Wme>, ws: Vec<Wme>, uid: String) {
        if ws.is_empty() {
            return;
        }
        let os = self.firing == Firing::Pe;
        let iid = self.i_next;
        let mut i = Inst::new("memory".into(), cue.clone(), g.level);
        i.iid = iid;
        i.kind = InstKind::Memory;
        i.tts = cue.iter().map(|w| self.tt_of(w)).collect();
        i.goal = g.id;
        i.osup = os;
        i.in_ms = false;
        i.made = ws.clone();
        i.uid = uid;
        let ps: Vec<PRec> = ws
            .iter()
            .enumerate()
            .map(|(k, w)| PRec {
                pid: self.p_next + k as u64,
                id: w.id,
                attr: w.attr.clone(),
                val: w.val.clone(),
                kind: PrefKind::Acceptable,
                r#ref: None,
                num: None,
                osup: os,
                inst: iid,
                level: g.level,
                goal: g.id,
                pass: 0,
                aseq: 0,
            })
            .collect();
        self.insts.push(i);
        self.i_next += 1;
        self.p_next += ps.len() as u64;
        if self.tr_on(super::trace::TR_PREFS) {
            let rs: Vec<PRec> = ps.iter().rev().cloned().collect();
            self.tr_prefs("+ ", &rs);
        }
        self.assert_prefs(ps, true);
    }

    /// `St.dropMemPrefs`.
    pub fn drop_mem_prefs(&mut self, g: u64, ws: &[Wme]) {
        if ws.is_empty() {
            return;
        }
        let mem: HashSet<u64> = self.insts.iter().filter(|i| i.kind == InstKind::Memory).map(|i| i.iid).collect();
        self.drop_prefs(
            |p| {
                p.goal == g
                    && p.kind == PrefKind::Acceptable
                    && ws.iter().any(|w| w.id == p.id && w.attr == p.attr && w.val == p.val)
                    && mem.contains(&p.inst)
            },
            true,
        );
    }

    /// The elements a state's command consists of for a pass (`St.smemDelta`'s `top` and `seen`).
    fn smem_seen(&self, wm: &[Wme], cid: u64, store_only: bool) -> (Vec<Wme>, Vec<Wme>) {
        let cmd_ws: Vec<Wme> = wm.iter().filter(|w| w.id == cid && !w.acc).cloned().collect();
        let top = self.soar_order(&cmd_ws);
        let looked: Vec<&Wme> = top.iter().filter(|w| (w.attr == Sym::str("store")) == store_only).collect();
        let mut seen: Vec<Wme> = looked.iter().map(|w| (*w).clone()).collect();
        for w in &looked {
            if let Sym::Id(v) = w.val {
                if w.attr == Sym::str("query") || w.attr == Sym::str("store") {
                    seen.extend(wm.iter().filter(|x| x.id == v && !x.acc && v != cid).cloned());
                }
            }
        }
        (top, seen)
    }

    fn smem_changed(&self, key: (u64, bool), seen: &[Wme]) -> bool {
        match al_get(&self.smem_snap, &key) {
            Some(p) => !(p.iter().all(|x| seen.contains(x)) && seen.iter().all(|x| p.contains(x))),
            None => !seen.is_empty(),
        }
    }

    /// `St.smemState` (`St.smemDelta` applied with `St.withDelta`).
    pub fn smem_state(&mut self, store_only: bool, g: &Goal) {
        let Some((lnk, cid, r)) = self.mem_links("smem", g.id) else { return };
        let wm = self.wm();
        let (top, seen) = self.smem_seen(&wm, cid, store_only);
        let key = (g.id, store_only);
        if !self.smem_changed(key, &seen) {
            return;
        }
        let kept = self.kept();
        let old = al_get(&self.smem_meta, &g.id).unwrap_or_default();
        self.drop_mem_prefs(g.id, &old);
        self.smem_meta.retain(|e| e.0 != g.id);
        al_put(&mut self.smem_snap, key, seen.clone());
        if seen.is_empty() {
            self.restore(kept);
            return;
        }
        let wm1 = if old.is_empty() { wm.clone() } else { self.wm() };
        let c = self.parse_cmd(&top);
        let (meta, ws) = self.run_cmd(&wm1, r, cid, &c);
        if !c.link_to_ltm {
            let ids: Vec<u64> = ws.iter().flat_map(|w| {
                let mut v = vec![w.id];
                v.extend(wme_ids(w));
                v
            }).collect();
            self.lti_of.retain(|p| !ids.contains(&p.0));
        }
        let is_bad = meta.iter().any(|w| w.attr == Sym::str("bad-cmd"));
        let mut cue = top.clone();
        if !is_bad {
            for x in [c.query, c.neg].into_iter().flatten() {
                cue.extend(wm.iter().filter(|w| w.id == x && !w.acc).cloned());
            }
        }
        let mut conds = vec![w(g.id, "smem", Sym::Id(lnk)), w(lnk, "command", Sym::Id(cid)), w(lnk, "result", Sym::Id(r))];
        conds.extend(cue);
        self.smem_meta.push((g.id, meta.clone()));
        let mut made = ws;
        made.extend(meta);
        self.mem_results(g, conds, made, String::new());
        self.restore(kept);
    }

    /// Would `St.smemFold` change anything (some state's command elements changed)?
    fn smem_any_change(&self, store_only: bool) -> bool {
        let mut wm: Option<Vec<Wme>> = None;
        for g in &self.goals {
            if let Some((_, cid, _)) = self.mem_links("smem", g.id) {
                let wm = wm.get_or_insert_with(|| self.wm());
                let (_, seen) = self.smem_seen(wm, cid, store_only);
                if self.smem_changed((g.id, store_only), &seen) {
                    return true;
                }
            }
        }
        false
    }

    /// `St.smemFold`.
    pub fn smem_fold(&mut self, store_only: bool) {
        let mut states = self.goals.clone();
        qsort(&mut states, &|a: &Goal, b: &Goal| a.level > b.level);
        for g in &states {
            self.smem_state(store_only, g);
        }
    }

    /// `St.smemPass` with `St.noteLti`.
    pub fn smem_pass(&mut self, store_only: bool) {
        if !self.smem_on {
            return;
        }
        let pre = self.snap();
        if self.smem_any_change(store_only) {
            let before = self.clone();
            self.smem_fold(store_only);
            // (Soar runs a working-memory phase after a command)
            if self.tr_apply && self.tr_on(super::trace::TR_PHASES) {
                let t = if self.firing == super::Firing::Pe { "PE" } else { "IE" };
                self.tr_text(super::trace::TR_PHASES, &format!("\t--- Change Working Memory ({}) ---\n", t));
            }
            if self.lti_of == before.lti_of {
                self.lti_pre.clear();
                self.lti_hold.clear();
            } else {
                let mut s0 = before;
                let rete_wm = &self.rete.wm;
                s0.sync(4);
                self.lti_pre = s0.lti_of.clone();
                self.lti_hold = s0.tt.iter().filter(|(_, t)| !rete_wm.contains_key(t)).map(|(w, _)| w.clone()).collect();
            }
        } else {
            self.lti_pre.clear();
            self.lti_hold.clear();
        }
        self.wm_phase(&pre);
        self.sp_sync();
    }

    /// `St.spSync` (no edge updates: they come from working-memory activation, which is off).
    pub fn sp_sync(&mut self) {
        if !self.smem.spreading {
            return;
        }
        let tm = self.tt_map();
        let now: Vec<(u64, u64)> = self.wm().iter().map(|w| (tm.get(w).copied().unwrap_or(0), w.id)).collect();
        let lti_of = self.lti_of.clone();
        let f = move |i: u64| lti_of.iter().find(|e| e.0 == i).map(|e| e.1).unwrap_or(0);
        self.smem.sp_sync(&now, &f);
    }
}
