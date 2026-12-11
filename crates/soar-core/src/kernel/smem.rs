//! Semantic memory's part of the cycle (semantic_memory.cpp `respond_to_cmd`, smem_instance.cpp
//! `install_memory` / `install_buffered_triple_list`, smem_store.cpp `STM_to_LTM`,
//! smem_query.cpp `process_query`) over the store and query engine of `crate::smem` (the port
//! of soar-lean's store, which models Soar's SQL queries). Learning is off.

use super::core::*;
use super::fx;
use super::list::{self as dl, NIL};
use super::sym::Sym;
use super::wm::PrefAG;
use crate::smem::{CueEl, CueKind, LVal, MathCond, SMemDB};
use crate::sym::Sym as SSym;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Path {
    Blank,
    Bad,
    Retrieve,
    Query,
    StoreNew,
    Store,
    Prohibit,
}

/// (id, attr, value) to become an architectural preference.
type Triple = (Sym, Sym, Sym);

/// `mathCondOf`: `None` if malformed, `Some(None)` if not a condition.
fn math_cond_of(a: &SSym, v: &SSym) -> Option<Option<MathCond>> {
    let name = match a {
        SSym::Str(s) => s.as_str(),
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

impl Kernel {
    fn s_str(&mut self, t: &str) -> Sym {
        self.syms.intern(&SSym::Str(t.into()))
    }

    fn db(&mut self) -> &mut SMemDB {
        self.smem_db.as_mut().expect("semantic memory store")
    }

    /// `get_direct_augs_of_id` (with a transitive-closure mark when `tc` is nonzero).
    fn direct_augs(&mut self, id: Sym, tc: u64) -> Vec<u32> {
        let mut out = vec![];
        if !self.is_id(id) {
            return out;
        }
        if tc != 0 {
            if self.syms.get(id).tc == tc {
                return out;
            }
            self.syms.get_mut(id).tc = tc;
        }
        for w in self.wl_vec(&self.idd(id).impasse_wmes) {
            if !self.wmes.get(w).acc {
                out.push(w);
            }
        }
        out.extend(self.wl_vec(&self.idd(id).input_wmes));
        for s in self.id_slots(id) {
            for w in self.wl_vec(&self.slots.get(s).wmes) {
                if !self.wmes.get(w).acc {
                    out.push(w);
                }
            }
        }
        out
    }

    /// `set_lti_link` (the context counts for spreading are kept by `sp_sync`).
    fn set_lti_link(&mut self, s: Sym, lti: u64) {
        if self.is_id(s) {
            self.syms.get_mut(s).lti = lti;
        }
    }

    /// `SMem_Manager::go`.
    pub fn smem_go(&mut self, store_only: bool) {
        if !self.smem_on || self.smem_db.is_none() {
            return;
        }
        self.smem_respond_to_cmd(store_only);
        self.smem_sp_sync();
    }

    /// `SMem_Manager::reset` for a goal and the goals below it.
    pub fn smem_reset_goal(&mut self, goal: Sym) {
        let mut g = if goal == NIL { self.top_goal } else { goal };
        while g != NIL {
            let ps = std::mem::take(&mut self.idm(g).smem_prefs);
            {
                let d = self.idm(g);
                d.smem_time = [0; 2];
                d.smem_count = [0; 2];
            }
            for p in ps {
                self.pref_remove_ref(p);
            }
            g = self.idd(g).lower_goal;
        }
    }

    /// `SMem_Manager::clear_result`.
    fn smem_clear_result(&mut self, state: Sym) {
        while let Some(p) = self.idm(state).smem_prefs.pop() {
            if self.prefs.get(p).in_tm {
                self.remove_pref_from_tm(p);
            }
            self.pref_remove_ref(p);
        }
    }

    /// `SMem_Manager::respond_to_cmd`.
    fn smem_respond_to_cmd(&mut self, store_only: bool) {
        let (s_store, s_query) = (self.s_str("store"), self.s_str("query"));
        let mut state = self.bottom_goal;
        let mut do_wm_phase = false;
        let slot = store_only as usize;
        while state != NIL {
            let cmd_id = self.idd(state).smem[1];
            let result_id = self.idd(state).smem[2];
            let mut new_cue = false;
            let mut wme_count = 0u64;
            let mut cmds: Option<Vec<u32>> = None;
            let tc = self.new_tc();
            let mut queue: std::collections::VecDeque<(Sym, u32)> = std::collections::VecDeque::new();
            queue.push_back((cmd_id, 0));
            while let Some((parent, level)) = queue.pop_front() {
                let wmes = self.direct_augs(parent, tc);
                for &w in &wmes {
                    let (attr, val, tt) = (self.wmes.get(w).attr, self.wmes.get(w).val, self.wmes.get(w).tt);
                    let looked = level != 0 || ((attr == s_store) == store_only);
                    if looked {
                        wme_count += 1;
                        if tt > self.idd(state).smem_time[slot] {
                            new_cue = true;
                            self.idm(state).smem_time[slot] = tt;
                        }
                        if self.is_id(val) && level == 0 && (attr == s_query || attr == s_store) {
                            queue.push_back((val, level + 1));
                        }
                    }
                }
                if cmds.is_none() {
                    cmds = Some(wmes);
                }
            }
            if self.idd(state).smem_count[slot] != wme_count {
                new_cue = true;
                self.idm(state).smem_count[slot] = wme_count;
            }
            if new_cue {
                self.smem_clear_result(state);
                do_wm_phase = true;
            }
            if new_cue && wme_count != 0 {
                let cmds = cmds.unwrap_or_default();
                if self.smem_process_cmds(state, cmd_id, result_id, &cmds) {
                    do_wm_phase = true;
                }
            }
            state = self.idd(state).higher_goal;
        }
        if do_wm_phase {
            self.do_working_memory_phase();
        }
    }

    /// The command-parsing and dispatch part of `respond_to_cmd` for one state. Returns
    /// whether results were installed.
    fn smem_process_cmds(&mut self, state: Sym, cmd_id: Sym, result_id: Sym, cmds: &[u32]) -> bool {
        let names = ["retrieve", "query", "neg-query", "prohibit", "math-query", "store", "store-new", "link-to-new-ltm", "link-to-ltm", "depth", "yes", "no"];
        let ns: Vec<Sym> = names.iter().map(|n| self.s_str(n)).collect();
        let (a_ret, a_q, a_nq, a_pro, a_math, a_store, a_new, a_over, a_link, a_depth, yes, no) =
            (ns[0], ns[1], ns[2], ns[3], ns[4], ns[5], ns[6], ns[7], ns[8], ns[9], ns[10], ns[11]);
        let mut cue: Vec<u32> = vec![];
        let mut path = Path::Blank;
        let (mut retrieve, mut query, mut negq, mut math) = (NIL, NIL, NIL, NIL);
        let mut store: Vec<Sym> = vec![];
        let mut prohibit: Vec<Sym> = vec![];
        let mut update_links = false;
        let mut link_to_ltm = true;
        let mut depth = 1u64;
        for &w in cmds {
            if !cue.contains(&w) {
                cue.push(w);
            }
            if path == Path::Bad {
                continue;
            }
            let (attr, val) = (self.wmes.get(w).attr, self.wmes.get(w).val);
            let vid = self.is_id(val);
            let q_ok = matches!(path, Path::Blank | Path::Prohibit | Path::Query);
            if attr == a_ret {
                if vid && path == Path::Blank {
                    retrieve = val;
                    path = Path::Retrieve;
                } else {
                    path = Path::Bad;
                }
            } else if attr == a_q {
                if vid && q_ok && query == NIL {
                    query = val;
                    path = Path::Query;
                } else {
                    path = Path::Bad;
                }
            } else if attr == a_nq {
                if vid && q_ok && negq == NIL {
                    negq = val;
                    path = Path::Query;
                } else {
                    path = Path::Bad;
                }
            } else if attr == a_pro {
                if vid && q_ok && self.syms.get(val).lti != 0 {
                    prohibit.push(val);
                    path = if path == Path::Query { Path::Query } else { Path::Prohibit };
                } else {
                    path = Path::Bad;
                }
            } else if attr == a_math {
                if vid && q_ok && math == NIL {
                    math = val;
                    path = Path::Query;
                } else {
                    path = Path::Bad;
                }
            } else if attr == a_store {
                if vid && matches!(path, Path::Blank | Path::Store) {
                    store.push(val);
                    path = Path::Store;
                } else {
                    path = Path::Bad;
                }
            } else if attr == a_new {
                if vid && matches!(path, Path::Blank | Path::StoreNew) {
                    store.push(val);
                    path = Path::StoreNew;
                } else {
                    path = Path::Bad;
                }
            } else if attr == a_over {
                if (val == yes || val == no) && matches!(path, Path::Blank | Path::StoreNew) {
                    update_links = val == yes;
                } else {
                    path = Path::Bad;
                }
            } else if attr == a_link {
                if (val == yes || val == no) && matches!(path, Path::Blank | Path::Retrieve | Path::Query) {
                    link_to_ltm = val == yes;
                } else {
                    path = Path::Bad;
                }
            } else if attr == a_depth {
                match self.syms.sym(val) {
                    SSym::Int(d) => depth = if d.get() > 0 { d.get().min(u64::MAX as i128) as u64 } else { 1 },
                    _ => path = Path::Bad,
                }
            } else {
                path = Path::Bad;
            }
        }
        if (path == Path::Query && query == NIL) || path == Path::Blank {
            path = Path::Bad;
        }
        let mut meta: Vec<Triple> = vec![];
        let mut retr: Vec<Triple> = vec![];
        let (s_success, s_failure, s_bad) = (self.s_str("success"), self.s_str("failure"), self.s_str("bad-cmd"));
        if path != Path::Bad {
            self.lti_to_sti.clear();
            self.sti_to_lti.clear();
            match path {
                Path::Retrieve => {
                    let l = self.syms.get(retrieve).lti;
                    if l == 0 {
                        meta.push((result_id, s_failure, retrieve));
                    } else {
                        meta.push((result_id, s_success, retrieve));
                        self.smem_install_memory(state, result_id, l, true, &mut meta, &mut retr, depth);
                    }
                }
                Path::Query => {
                    let ps: Vec<u64> = prohibit.iter().map(|&x| self.syms.get(x).lti).collect();
                    self.smem_process_query(state, result_id, query, negq, math, &ps, &mut cue, &mut meta, &mut retr, depth);
                }
                Path::StoreNew | Path::Store => {
                    let lookup = path == Path::StoreNew;
                    let over = lookup && update_links;
                    for &x in &store {
                        self.smem_stm_to_ltm(x, lookup, over);
                        meta.push((result_id, s_success, x));
                    }
                }
                Path::Prohibit => {
                    let ps: Vec<u64> = prohibit.iter().map(|&x| self.syms.get(x).lti).collect();
                    self.db().mark_prohibits(&ps);
                }
                _ => {}
            }
        } else {
            meta.push((result_id, s_bad, cmd_id));
        }
        if meta.is_empty() && retr.is_empty() {
            return false;
        }
        self.smem_install_list(state, &cue, &meta, true, false);
        self.smem_install_list(state, &cue, &retr, false, !link_to_ltm);
        true
    }

    // ---------------------------------------------------------------- storing

    /// `get_current_LTI_for_iSTI`.
    fn smem_lti_for_sti(&mut self, sti: Sym, lookup: bool, overwrite: bool) -> u64 {
        let cur = self.syms.get(sti).lti;
        let r = if lookup {
            match self.sti_to_lti.get(&sti) {
                Some(&l) => l,
                None => {
                    let l = self.db().new_lti();
                    self.sti_to_lti.insert(sti, l);
                    l
                }
            }
        } else if cur == 0 {
            self.db().new_lti()
        } else {
            cur
        };
        if overwrite || cur == 0 {
            self.set_lti_link(sti, r);
        }
        r
    }

    /// `STM_to_LTM` (store_level: the identifier's own augmentations).
    fn smem_stm_to_ltm(&mut self, sti: Sym, lookup: bool, overwrite: bool) {
        let children = self.direct_augs(sti, 0);
        let l = self.smem_lti_for_sti(sti, lookup, overwrite);
        let mut augs: Vec<(SSym, LVal)> = vec![];
        for w in children {
            let (a, v) = (self.wmes.get(w).attr, self.wmes.get(w).val);
            if self.is_id(a) {
                continue;
            }
            let attr = self.syms.sym(a).clone();
            if self.is_id(v) {
                let m = self.smem_lti_for_sti(v, lookup, overwrite);
                augs.push((attr, LVal::Lti(m)));
            } else {
                augs.push((attr, LVal::Const(self.syms.sym(v).clone())));
            }
        }
        // (`LTM_to_DB` prints a marker for each identifier it stores)
        self.events.push(crate::agent::Ev::Text("@".into()));
        self.db().write(l, &augs, true, true);
    }

    // ---------------------------------------------------------------- retrieving

    /// The specification numbers a retrieval's new identifiers root first, then breadth first
    /// over each memory's augmentations in row order; Soar makes them in its query's order.
    fn smem_reserve_gnums(&mut self, root: u64, depth: u64) {
        self.smem_gnums.clear();
        let db = self.smem_db.as_ref().unwrap();
        let mut order = vec![root];
        let mut queue: Vec<(u64, u64)> = vec![];
        let mut visited = vec![root];
        let mut cur = Some((root, depth));
        let mut qi = 0;
        while let Some((m, d)) = cur {
            for (_, v) in db.expand(m) {
                if let LVal::Lti(m2) = v {
                    if !order.contains(&m2) {
                        order.push(m2);
                    }
                    if d > 1 {
                        queue.push((m2, d - 1));
                    }
                }
            }
            cur = None;
            while qi < queue.len() {
                let e = queue[qi];
                qi += 1;
                if !visited.contains(&e.0) {
                    visited.push(e.0);
                    cur = Some(e);
                    break;
                }
            }
        }
        for l in order {
            self.smem_gnums.insert(l, self.next_gnum);
            self.next_gnum += 1;
        }
    }

    /// `get_current_iSTI_for_LTI`.
    fn smem_sti_for_lti(&mut self, lti: u64, level: i32) -> Sym {
        if let Some(&s) = self.lti_to_sti.get(&lti) {
            return s;
        }
        if let Some(&g) = self.smem_gnums.get(&lti) {
            self.forced_gnum = g;
        }
        let s = self.make_id(b'L', level);
        self.set_lti_link(s, lti);
        self.lti_to_sti.insert(lti, s);
        s
    }

    /// `install_memory` (wm_install), breadth first from the root.
    fn smem_install_memory(&mut self, _state: Sym, result_id: Sym, lti: u64, activate: bool, meta: &mut Vec<Triple>, retr: &mut Vec<Triple>, depth: u64) {
        self.smem_reserve_gnums(lti, depth);
        let lvl = self.level(result_id);
        let root = self.smem_sti_for_lti(lti, lvl);
        if activate {
            let ne = self.smem_db.as_ref().unwrap().edges_of(lti).len() as u64;
            self.db().activate(lti, true, ne);
        }
        let (s_ret, s_dret) = (self.s_str("retrieved"), self.s_str("depth-retrieved"));
        meta.push((result_id, s_ret, root));
        let mut queue: std::collections::VecDeque<(Sym, u64)> = std::collections::VecDeque::new();
        let mut visited: Vec<u64> = vec![];
        self.smem_expand_into(root, lti, depth, retr, &mut queue);
        visited.push(lti);
        while let Some((child, d)) = queue.pop_front() {
            let cl = self.syms.get(child).lti;
            if visited.contains(&cl) {
                continue;
            }
            meta.push((result_id, s_dret, child));
            self.smem_expand_into(child, cl, d, retr, &mut queue);
            visited.push(cl);
        }
        self.smem_gnums.clear();
    }

    /// One memory's augmentations (`web_expand` rows) as retrieval triples.
    fn smem_expand_into(&mut self, sti: Sym, lti: u64, depth: u64, retr: &mut Vec<Triple>, queue: &mut std::collections::VecDeque<(Sym, u64)>) {
        // (Soar adds a memory's elements in its `web_expand` row order; the specification in
        // the store's insertion order)
        let db = self.smem_db.as_ref().unwrap();
        let rows = if self.spec_compat { db.expand(lti) } else { db.expand_soar(lti) };
        let lvl = self.level(sti);
        for (a, v) in rows {
            let attr = self.syms.intern(&a);
            let val = match v {
                LVal::Const(c) => self.syms.intern(&c),
                LVal::Lti(m) => {
                    let s = self.smem_sti_for_lti(m, lvl);
                    if depth > 1 {
                        queue.push_back((s, depth - 1));
                    }
                    s
                }
            };
            retr.push((sti, attr, val));
        }
    }

    /// `St.cueElements` over the kernel's working memory.
    fn smem_cue_elements(&mut self, q: Sym, neg: Sym, math: Sym) -> Option<Vec<CueEl>> {
        let el_of = |k: &Kernel, w: u32, pos: bool| -> CueEl {
            let x = k.wmes.get(w);
            let attr = k.syms.sym(x.attr).clone();
            if k.is_id(x.val) {
                let l = k.syms.get(x.val).lti;
                CueEl { attr, kind: if l != 0 { CueKind::Lti(l) } else { CueKind::Any }, pos }
            } else {
                CueEl { attr, kind: CueKind::Const(k.syms.sym(x.val).clone()), pos }
            }
        };
        let qa = self.direct_augs(q, 0);
        let mut pos_els = vec![];
        {
            let db = self.smem_db.as_ref().unwrap();
            for &w in &qa {
                let e = el_of(self, w, true);
                if db.syms.contains(&e.attr) && db.weight(&e) > 0 {
                    pos_els.push(e);
                } else {
                    return None;
                }
            }
        }
        if pos_els.is_empty() {
            return None;
        }
        let mut math_els: Option<Vec<CueEl>> = Some(vec![]);
        if math != NIL {
            let mut all = vec![];
            for w in self.direct_augs(math, 0) {
                let (a, v) = (self.wmes.get(w).attr, self.wmes.get(w).val);
                let r: Option<Vec<CueEl>> = if self.is_id(v) {
                    let cs = self.direct_augs(v, 0);
                    if cs.is_empty() {
                        None
                    } else {
                        let mcs: Option<Vec<Option<MathCond>>> = cs.iter().map(|&c| math_cond_of(self.syms.sym(self.wmes.get(c).attr), self.syms.sym(self.wmes.get(c).val))).collect();
                        let an = self.syms.sym(a).clone();
                        mcs.map(|l| l.into_iter().flatten().map(|mc| CueEl { attr: an.clone(), kind: CueKind::Math(mc), pos: true }).collect())
                    }
                } else {
                    None
                };
                match r {
                    Some(v) => all.extend(v),
                    None => {
                        math_els = None;
                        break;
                    }
                }
            }
            if math_els.is_some() {
                math_els = Some(all);
            }
        }
        let db = self.smem_db.as_ref().unwrap();
        let empty = vec![];
        let me_all = math_els.as_ref().unwrap_or(&empty);
        let maxes = me_all.iter().filter(|e| e.kind == CueKind::Math(MathCond::Max)).count();
        let mins = me_all.iter().filter(|e| e.kind == CueKind::Math(MathCond::Min)).count();
        let me: Vec<CueEl> = math_els?.into_iter().filter(|e| db.syms.contains(&e.attr) && db.weight(e) > 0).collect();
        if maxes > 1 || mins > 1 {
            return None;
        }
        let mut neg_els = vec![];
        if neg != NIL {
            for w in self.direct_augs(neg, 0) {
                let e = el_of(self, w, false);
                let db = self.smem_db.as_ref().unwrap();
                let ok = db.syms.contains(&e.attr)
                    && (match &e.kind {
                        CueKind::Const(c) => db.syms.contains(c),
                        _ => true,
                    })
                    && db.weight(&e) > 0;
                if ok {
                    neg_els.push(e);
                }
            }
        }
        let mut out = pos_els;
        out.extend(me);
        out.extend(neg_els);
        Some(out)
    }

    /// `process_query` (one result, full query level).
    #[allow(clippy::too_many_arguments)]
    fn smem_process_query(&mut self, state: Sym, result_id: Sym, q: Sym, neg: Sym, math: Sym, prohib: &[u64], cue: &mut Vec<u32>, meta: &mut Vec<Triple>, retr: &mut Vec<Triple>, depth: u64) {
        self.db().mark_prohibits(prohib);
        for x in [q, neg] {
            if x != NIL {
                for w in self.direct_augs(x, 0) {
                    if !cue.contains(&w) {
                        cue.push(w);
                    }
                }
            }
        }
        let els = self.smem_cue_elements(q, neg, math);
        if let Some(e) = &els {
            let pre = self.wma_spread_sources();
            let db = self.db();
            db.spread_prep(e, &|l| pre.get(&l).copied());
            db.naive_update(e);
        }
        let full = if math != NIL {
            let (s_max, s_min) = (self.s_str("max"), self.s_str("min"));
            let mut f = false;
            for w in self.direct_augs(math, 0) {
                let v = self.wmes.get(w).val;
                if self.is_id(v) && self.direct_augs(v, 0).iter().any(|&c| self.wmes.get(c).attr == s_max || self.wmes.get(c).attr == s_min) {
                    f = true;
                }
            }
            f
        } else {
            false
        };
        let found = match &els {
            Some(e) => self.smem_db.as_ref().unwrap().query(e, prohib, full),
            None => None,
        };
        let (s_success, s_failure) = (self.s_str("success"), self.s_str("failure"));
        match found {
            Some(n) => {
                meta.push((result_id, s_success, q));
                if neg != NIL {
                    meta.push((result_id, s_success, neg));
                }
                let act = self.smem_db.as_ref().unwrap().activate_on_query;
                self.smem_install_memory(state, result_id, n, act, meta, retr, depth);
            }
            None => {
                meta.push((result_id, s_failure, q));
                if neg != NIL {
                    meta.push((result_id, s_failure, neg));
                }
            }
        }
    }

    // ---------------------------------------------------------------- results

    /// `install_buffered_triple_list` with
    /// `make_architectural_instantiation_for_memory_system`.
    fn smem_install_list(&mut self, state: Sym, cue: &[u32], list: &[Triple], meta: bool, strip: bool) {
        if list.is_empty() {
            return;
        }
        let inst = self.new_inst(NIL, NIL, NIL);
        let gl = self.level(state);
        {
            let x = self.insts.get_mut(inst);
            x.match_goal = state;
            x.match_goal_level = gl;
        }
        let mut conds = vec![];
        let sw = self.idd(state).smem_w;
        for (k, &w) in sw.iter().chain(cue.iter()).enumerate() {
            if w == NIL {
                continue;
            }
            let x = self.wmes.get(w);
            let trace = if k < 3 { NIL } else { x.pref };
            conds.push(ICond { kind: 0, w, trace, id: x.id, attr: x.attr, val: x.val, acc: x.acc, level: self.level(x.id) });
        }
        self.insts.get_mut(inst).conds = conds;
        for &(id, attr, val) in list {
            let p = self.make_pref(ACCEPTABLE, id, attr, val, NIL);
            self.add_pref_to_inst(p, inst);
        }
        self.finalize_instantiation(inst, false);
        #[cfg(feature = "chunking")]
        self.ebc_arch_identities(inst);
        for p in self.inst_prefs(inst) {
            if self.add_pref_to_tm(p) {
                let mut h = self.idd(state).prefs_from_goal;
                dl::push_front::<Pref, PrefAG>(&mut self.prefs.items, &mut h, p);
                self.idm(state).prefs_from_goal = h;
                self.prefs.get_mut(p).on_goal_list = true;
                if meta {
                    self.idm(state).smem_prefs.push(p);
                    self.pref_add_ref(p);
                }
            } else if self.prefs.get(p).refs == 0 {
                self.possibly_deallocate_pref_and_clones(p);
                continue;
            }
            if strip {
                let (i, v) = (self.prefs.get(p).id, self.prefs.get(p).value);
                self.set_lti_link(i, 0);
                self.set_lti_link(v, 0);
            }
        }
    }

    /// `St.spSync`: spreading's view of which memories are in working memory.
    fn smem_sp_sync(&mut self) {
        if !self.smem_db.as_ref().map(|d| d.spreading).unwrap_or(false) {
            return;
        }
        let mut now: Vec<(u64, u64)> = vec![];
        let mut lti_of: fx::FxMap<u64, u64> = fx::map();
        for w in self.wmes.items.iter() {
            if !w.in_rete {
                continue;
            }
            let g = self.idd(w.id).gnum;
            now.push((w.tt, g));
            let l = self.syms.get(w.id).lti;
            if l != 0 {
                lti_of.insert(g, l);
            }
        }
        let f = move |i: u64| lti_of.get(&i).copied().unwrap_or(0);
        self.db().sp_sync(&now, &f);
    }
}
