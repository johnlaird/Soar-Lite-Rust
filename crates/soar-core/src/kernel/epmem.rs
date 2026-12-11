//! Episodic memory in the kernel (Soar 9.6.6 `episodic_memory.cpp` and the encoding hooks in
//! `rete.cpp`): the working-memory hooks, recording episodes, the `^epmem` link's commands and
//! the reconstruction of episodes. The store and the cue-based search are `crate::epmem`.

use super::core::Kernel;
use super::fx::{self, FxMap, FxSet};
use super::list::NIL;
use super::sym::Sym;
use crate::epmem::{Cue, EVal, EpDB, Lit, HASH_ACC};
use crate::sym::Sym as SSym;

pub const TR_EPMEM: u32 = 1 << 20;

#[derive(Clone, Debug)]
pub struct EpParams {
    pub learning: bool,
    pub database_file: bool,
    pub append: bool,
    pub path: String,
    pub lazy_commit: bool,
    pub phase_output: bool,
    /// 0 output, 1 dc, 2 none
    pub trigger: u8,
    /// 0 off, 1 remember, 2 ignore
    pub force: u8,
    pub exclusions: Vec<String>,
    pub balance: f64,
    pub merge_add: bool,
    pub graph_match: bool,
    /// 0 undefined, 1 dfs, 2 mcv
    pub gm_order: u8,
    pub cache_size: i64,
    pub page_size: String,
    pub optimization: String,
    pub timers: String,
}

impl Default for EpParams {
    fn default() -> Self {
        EpParams {
            learning: false,
            database_file: false,
            append: false,
            path: String::new(),
            lazy_commit: true,
            phase_output: true,
            trigger: 1,
            force: 0,
            exclusions: vec!["epmem".into(), "smem".into()],
            balance: 1.0,
            merge_add: false,
            graph_match: true,
            gm_order: 0,
            cache_size: 10000,
            page_size: "8k".into(),
            optimization: "performance".into(),
            timers: "off".into(),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct EpStats {
    pub retrievals: i64,
    pub queries: i64,
    pub nexts: i64,
    pub prevs: i64,
    pub ncb_wmes: i64,
    pub qry_pos: i64,
    pub qry_neg: i64,
    pub qry_ret: i64,
    pub qry_card: i64,
    pub qry_lits: i64,
}

/// A state's `epmem_info`.
#[derive(Clone, Debug, Default)]
pub struct EpInfo {
    pub link_w: u32,
    pub cmd_w: u32,
    pub result_w: u32,
    pub time_w: u32,
    pub header: Sym,
    pub cmd: Sym,
    pub result: Sym,
    pub last_ol_time: u64,
    pub last_cmd_time: u64,
    pub last_cmd_count: u64,
    pub last_memory: u64,
    pub prefs: Vec<u32>,
}

/// Episodic memory's state in the agent.
#[derive(Clone, Debug, Default)]
pub struct Ep {
    pub p: EpParams,
    pub st: EpStats,
    /// The store while connected.
    pub db: Option<EpDB>,
    /// Identifiers with a node (`id->epmem_id`).
    pub known: FxMap<Sym, u64>,
    /// Encoded elements and their edges (`w->epmem_id`; index into wcs or wis).
    pub enc: FxMap<u32, usize>,
    /// For each node, the encoded elements that have it as value (`epmem_id_ref_counts`).
    pub refs: FxMap<u64, Vec<u32>>,
    /// Edges free for re-use per (parent node, attribute): (child node, edge), front first.
    pub pools: FxMap<(u64, u32), Vec<(u64, usize)>>,
    /// Where each identifier edge returns to when its element goes.
    pub repl: FxMap<usize, ((u64, u32), u64)>,
    pub node_rem: Vec<(usize, bool)>,
    pub edge_rem: Vec<(usize, bool)>,
    /// Identifiers with a node that have new elements (`epmem_wme_adds`).
    pub adds: Vec<Sym>,
    adds_set: FxSet<Sym>,
    pub info: FxMap<Sym, EpInfo>,
    /// Exclusion attributes as kernel symbols (rebuilt when the setting changes).
    pub excl: Vec<Sym>,
}

fn al_set(v: &mut Vec<(usize, bool)>, k: usize, b: bool) {
    match v.iter_mut().find(|x| x.0 == k) {
        Some(x) => x.1 = b,
        None => v.push((k, b)),
    }
}

impl Kernel {
    pub fn ep_on(&self) -> bool {
        cfg!(feature = "epmem") && self.ep.p.learning
    }
    fn ep_connected(&self) -> bool {
        cfg!(feature = "epmem") && self.ep.db.is_some()
    }
    fn ep_trace_on(&self) -> bool {
        self.tflags & TR_EPMEM != 0
    }
    /// `print_sysparam_trace`: an XML warning only (nothing is printed).
    fn ep_print(&mut self, msg: String) {
        use crate::agent::trace::xml_string;
        let v = xml_string("warning", &msg);
        self.events.push(crate::agent::Ev::Tr(v));
    }
    /// `printa_sf` followed by `xml_generate_warning`.
    fn ep_print_warn(&mut self, msg: String) {
        use crate::agent::trace::{xml_string, TP};
        let mut v = vec![TP::L(msg.clone())];
        v.extend(xml_string("warning", &msg));
        self.events.push(crate::agent::Ev::Tr(v));
    }
    fn ep_hash_sym(&mut self, s: Sym) -> u32 {
        let x = self.syms.sym(s).clone();
        self.ep.db.as_mut().unwrap().hash_add(&x)
    }
    fn ep_excluded(&self, a: Sym) -> bool {
        self.ep.excl.contains(&a)
    }
    /// Rebuild the exclusion symbols from the setting.
    pub fn ep_set_exclusions(&mut self) {
        let xs: Vec<Sym> = self.ep.p.exclusions.clone().iter().map(|t| self.syms.intern(&SSym::Str(crate::sym::IStr::from(t.clone())))).collect();
        self.ep.excl = xs;
    }

    /// `epmem_get_augs_of_id` (no transitive-closure check).
    pub fn ep_augs(&self, id: Sym) -> Vec<u32> {
        let mut out = vec![];
        if !self.is_id(id) {
            return out;
        }
        out.extend(self.wl_vec(&self.idd(id).impasse_wmes));
        out.extend(self.wl_vec(&self.idd(id).input_wmes));
        for s in self.id_slots(id) {
            out.extend(self.wl_vec(&self.slots.get(s).wmes));
            out.extend(self.wl_vec(&self.slots.get(s).acc_wmes));
        }
        out
    }

    // ------------------------------------------------------------------ hooks

    /// `add_wme_to_rete`'s episodic memory part.
    pub fn ep_hook_add(&mut self, w: u32) {
        if !self.ep_connected() {
            return;
        }
        self.ep.enc.remove(&w);
        let (id, val) = (self.wmes.get(w).id, self.wmes.get(w).val);
        if self.is_id(val) {
            if let Some(&n) = self.ep.known.get(&val) {
                let rs = self.ep.refs.entry(n).or_default();
                if !rs.contains(&w) {
                    rs.push(w);
                }
            }
        }
        if self.ep.known.contains_key(&id) && self.ep.adds_set.insert(id) {
            self.ep.adds.push(id);
        }
    }

    /// `_epmem_remove_wme`.
    fn ep_remove_one(&mut self, w: u32, stack: &mut Vec<Sym>) {
        let val = self.wmes.get(w).val;
        let e = self.ep.enc.get(&w).copied();
        if self.is_id(val) {
            if let Some(wi) = e {
                al_set(&mut self.ep.edge_rem, wi, true);
                if let Some((key, cn)) = self.ep.repl.remove(&wi) {
                    self.ep.pools.entry(key).or_default().insert(0, (cn, wi));
                }
            }
            if let Some(&n) = self.ep.known.get(&val) {
                if let Some(rs) = self.ep.refs.get_mut(&n) {
                    if let Some(k) = rs.iter().position(|&x| x == w) {
                        rs.remove(k);
                        if rs.is_empty() && n != 0 {
                            stack.push(val);
                        }
                    }
                }
            }
            self.ep.enc.remove(&w);
        } else if let Some(wc) = e {
            al_set(&mut self.ep.node_rem, wc, true);
            self.ep.enc.remove(&w);
        }
    }

    /// `remove_wme_from_rete`'s episodic memory part (`_epmem_remove_wme`, `_epmem_process_ids`).
    pub fn ep_hook_remove(&mut self, w: u32) {
        if !self.ep_connected() {
            return;
        }
        let mut stack: Vec<Sym> = vec![];
        self.ep_remove_one(w, &mut stack);
        while let Some(x) = stack.pop() {
            if self.ep.known.remove(&x).is_none() {
                continue;
            }
            for w2 in self.ep_augs(x) {
                self.ep_remove_one(w2, &mut stack);
            }
        }
    }

    // ------------------------------------------------------------------ connecting

    /// `epmem_init_db` (memory database, or a file store kept with `append`).
    pub fn ep_attach(&mut self) {
        if !cfg!(feature = "epmem") || self.ep.db.is_some() {
            return;
        }
        let file = self.ep_file();
        let mut reopened = false;
        let db = match &file {
            Some(f) if self.ep.p.append => match std::fs::read_to_string(f).ok().and_then(|t| EpDB::from_text(&t)) {
                Some(old) => {
                    reopened = true;
                    reopen(old)
                }
                None => EpDB::default(),
            },
            _ => EpDB::default(),
        };
        self.ep.db = Some(db);
        self.ep.known.clear();
        self.ep.enc.clear();
        self.ep.refs.clear();
        self.ep.pools.clear();
        if reopened {
            // (the identifier edges' pools, rebuilt from every stored edge in number order)
            let db = self.ep.db.as_ref().unwrap();
            for (k, e) in db.wis.iter().enumerate() {
                if let EVal::Node(c) = e.child {
                    self.ep.pools.entry((e.parent, e.attr)).or_default().insert(0, (c, k));
                }
            }
        }
        self.ep.repl.clear();
        self.ep.node_rem.clear();
        self.ep.edge_rem.clear();
        self.ep.adds.clear();
        self.ep.adds_set.clear();
        if self.top_goal != NIL {
            let tg = self.top_goal;
            self.ep.known.insert(tg, 0);
            self.ep.refs.insert(0, vec![]);
            self.ep.adds.push(tg);
            self.ep.adds_set.insert(tg);
        }
        self.ep_set_exclusions();
    }

    /// The file of a file database (`database file` with a path).
    fn ep_file(&self) -> Option<String> {
        if self.ep.p.database_file && !self.ep.p.path.is_empty() {
            Some(self.ep.p.path.clone())
        } else {
            None
        }
    }

    /// `epmem_close`.
    pub fn ep_close(&mut self) {
        if let Some(db) = self.ep.db.take() {
            if let Some(f) = self.ep_file() {
                let _ = std::fs::write(f, db.to_text());
            }
            self.ep.known.clear();
            self.ep.enc.clear();
            self.ep.refs.clear();
            self.ep.pools.clear();
            self.ep.repl.clear();
            self.ep.adds.clear();
            self.ep.adds_set.clear();
        }
    }

    /// `epmem_reinit` (init-soar).
    pub fn ep_reinit(&mut self) {
        if self.ep.db.is_some() {
            if !self.ep.p.database_file && self.ep.p.append {
                self.ep_print("Note: Episodic memory can currently only append to an an on-disk database.  Ignoring append = on.\n".into());
            }
            self.ep_print("Episodic memory re-initializing.\n".into());
            self.ep_close();
        }
    }

    /// The `^present-id` a new state starts with.
    pub fn ep_time(&self) -> u64 {
        self.ep.db.as_ref().map(|d| d.time).unwrap_or(1).max(1)
    }

    /// A new state's `epmem_info`.
    pub fn ep_new_state(&mut self, goal: Sym, info: EpInfo) {
        if cfg!(feature = "epmem") {
            self.ep.info.insert(goal, info);
        }
    }

    /// `epmem_reset` for a goal and the goals below it.
    pub fn ep_reset(&mut self, goal: Sym) {
        if !cfg!(feature = "epmem") {
            return;
        }
        let mut g = if goal == NIL { self.top_goal } else { goal };
        while g != NIL {
            let ps = match self.ep.info.get_mut(&g) {
                Some(d) => {
                    d.last_ol_time = 0;
                    d.last_cmd_time = 0;
                    d.last_cmd_count = 0;
                    d.last_memory = 0;
                    std::mem::take(&mut d.prefs)
                }
                None => vec![],
            };
            for p in ps {
                self.pref_remove_ref(p);
            }
            g = self.idd(g).lower_goal;
        }
    }

    /// A removed goal's `epmem_info` goes.
    pub fn ep_free_state(&mut self, goal: Sym) {
        if cfg!(feature = "epmem") {
            self.ep.info.remove(&goal);
        }
    }

    // ------------------------------------------------------------------ recording

    /// `epmem_go`.
    pub fn ep_go(&mut self) {
        if !self.ep_on() {
            return;
        }
        self.ep_consider_new_episode();
        self.ep_respond_to_cmd();
    }

    /// `epmem_consider_new_episode`.
    fn ep_consider_new_episode(&mut self) {
        let new_memory = if self.ep.p.force == 0 {
            match self.ep.p.trigger {
                0 => {
                    let mut nm = false;
                    let ol = self.io_header_output;
                    let tg = self.top_goal;
                    if ol != NIL && self.is_id(ol) {
                        let mut last = self.ep.info.get(&tg).map(|d| d.last_ol_time).unwrap_or(0);
                        for s in self.id_slots(ol) {
                            for w in self.wl_vec(&self.slots.get(s).wmes) {
                                let tt = self.wmes.get(w).tt;
                                if tt > last {
                                    nm = true;
                                    last = tt;
                                }
                            }
                        }
                        if let Some(d) = self.ep.info.get_mut(&tg) {
                            d.last_ol_time = last;
                        }
                    }
                    nm
                }
                1 => true,
                _ => false,
            }
        } else {
            let r = self.ep.p.force == 1;
            self.ep.p.force = 0;
            r
        };
        if new_memory {
            self.ep_new_episode();
        }
    }

    fn ep_take_pool(&mut self, key: (u64, u32), p: &dyn Fn(&Self, (u64, usize)) -> bool) -> Option<(u64, usize)> {
        let pool = self.ep.pools.get(&key)?;
        let i = pool.iter().position(|&e| p(self, e))?;
        Some(self.ep.pools.get_mut(&key).unwrap().remove(i))
    }

    /// `epmem_new_episode` (`_epmem_store_level` for each identifier with new elements).
    fn ep_new_episode(&mut self) {
        self.ep_attach();
        let t = self.ep.db.as_ref().unwrap().time;
        if self.ep_trace_on() {
            self.ep_print(format!("New episodic memory recorded for time {}.\n", t));
        }
        let mut nodes_q: Vec<usize> = vec![];
        let mut edges_q: Vec<(usize, u64)> = vec![];
        let mut visited: FxSet<Sym> = fx::set();
        let mut new_ids: FxSet<Sym> = fx::set();
        let adds = std::mem::take(&mut self.ep.adds);
        self.ep.adds_set.clear();
        for p in adds {
            let Some(&n) = self.ep.known.get(&p) else { continue };
            let mut queue: std::collections::VecDeque<(Sym, u64)> = std::collections::VecDeque::new();
            queue.push_back((p, n));
            while let Some((x, pid)) = queue.pop_front() {
                if !visited.insert(x) {
                    continue;
                }
                let ws = self.ep_augs(x);
                if ws.is_empty() {
                    continue;
                }
                self.ep_store_level(pid, &ws, &mut queue, &visited, &mut new_ids, &mut nodes_q, &mut edges_q, t);
            }
        }
        let node_rem = std::mem::take(&mut self.ep.node_rem);
        let edge_rem = std::mem::take(&mut self.ep.edge_rem);
        let db = self.ep.db.as_mut().unwrap();
        db.open_close(t, &nodes_q, &edges_q, &node_rem, &edge_rem);
        db.time = t + 1;
        // every state's ^present-id is the next episode
        let tsym = self.syms.intern(&SSym::int((t + 1) as i128));
        let mut state = self.bottom_goal;
        while state != NIL {
            let (hdr, old) = match self.ep.info.get(&state) {
                Some(d) => (d.header, d.time_w),
                None => (NIL, NIL),
            };
            if hdr != NIL {
                if old != NIL {
                    self.ep_remove_module_wme(old);
                }
                let a = self.pre.present_id;
                let w = self.add_module_wme(hdr, a, tsym);
                if let Some(d) = self.ep.info.get_mut(&state) {
                    d.time_w = w;
                }
            }
            state = self.idd(state).higher_goal;
        }
    }

    /// `soar_module::remove_module_wme`.
    pub fn remove_module_wme(&mut self, w: u32) {
        self.ep_remove_module_wme(w)
    }

    fn ep_remove_module_wme(&mut self, w: u32) {
        let (id, attr) = (self.wmes.get(w).id, self.wmes.get(w).attr);
        let s = self.find_slot(id, attr);
        if s != NIL {
            self.slot_wme_remove(s, w);
            let g = self.wmes.get(w).gds;
            if g != NIL && self.gdss.get(g).goal != NIL {
                self.gds_invalid_so_remove_goal(w);
            }
            self.remove_wme_from_wm(w);
        }
    }

    /// `_epmem_store_level`.
    #[allow(clippy::too_many_arguments)]
    fn ep_store_level(
        &mut self,
        pid: u64,
        ws: &[u32],
        queue: &mut std::collections::VecDeque<(Sym, u64)>,
        visited: &FxSet<Sym>,
        new_ids: &mut FxSet<Sym>,
        nodes_q: &mut Vec<usize>,
        edges_q: &mut Vec<(usize, u64)>,
        _t: u64,
    ) {
        // reservations for elements whose identifier value already has a node
        let mut resv: Vec<(u32, (u64, u32), Option<usize>)> = vec![];
        for &w in ws {
            if self.ep.enc.contains_key(&w) {
                continue;
            }
            let (attr, val, acc) = (self.wmes.get(w).attr, self.wmes.get(w).val, self.wmes.get(w).acc);
            if !self.is_id(val) {
                continue;
            }
            let Some(&n) = self.ep.known.get(&val) else { continue };
            if self.ep_excluded(attr) {
                continue;
            }
            let h = if acc { HASH_ACC } else { self.ep_hash_sym(attr) };
            let key = (pid, h);
            let r = self.ep_take_pool(key, &|_, e| e.0 == n);
            resv.push((w, key, r.map(|e| e.1)));
        }
        for &w in ws {
            if self.ep.enc.contains_key(&w) {
                continue;
            }
            let (attr, val, acc) = (self.wmes.get(w).attr, self.wmes.get(w).val, self.wmes.get(w).acc);
            if self.ep_excluded(attr) {
                continue;
            }
            if self.is_id(val) {
                let h = if acc { HASH_ACC } else { self.ep_hash_sym(attr) };
                let key = (pid, h);
                let lti = self.syms.get(val).lti;
                let wid: Option<usize> = match self.ep.known.get(&val).copied() {
                    Some(n) => {
                        if let Some(k) = resv.iter().position(|r| r.0 == w) {
                            let r = resv.remove(k);
                            if let Some(i) = r.2 {
                                self.ep.repl.insert(i, (r.1, n));
                            }
                            r.2
                        } else {
                            match self.ep_take_pool(key, &|_, e| e.0 == n) {
                                Some(e) => {
                                    self.ep.repl.insert(e.1, (key, n));
                                    Some(e.1)
                                }
                                None => None,
                            }
                        }
                    }
                    None => {
                        new_ids.insert(val);
                        match self.ep_take_pool(key, &|k, e| k.ep.refs.get(&e.0).map(|v| v.is_empty()).unwrap_or(true)) {
                            Some(e) => {
                                self.ep.known.insert(val, e.0);
                                self.ep.repl.insert(e.1, (key, e.0));
                                Some(e.1)
                            }
                            None => None,
                        }
                    }
                };
                match wid {
                    None => {
                        // a new edge (and node, if the value has none)
                        let xn = match self.ep.known.get(&val) {
                            Some(&xn) => xn,
                            None => {
                                let db = self.ep.db.as_mut().unwrap();
                                let xn = db.next_node;
                                db.next_node += 1;
                                self.ep.known.insert(val, xn);
                                self.ep.refs.insert(xn, vec![]);
                                xn
                            }
                        };
                        let wi = self.ep.db.as_mut().unwrap().wi_add(pid, h, xn, lti);
                        self.ep.enc.insert(w, wi);
                        self.ep.repl.insert(wi, (key, xn));
                        edges_q.push((wi, lti));
                    }
                    Some(wi) => {
                        self.ep.enc.insert(w, wi);
                        al_set(&mut self.ep.edge_rem, wi, false);
                        let db = self.ep.db.as_mut().unwrap();
                        if db.wis[wi].maxed {
                            db.wis[wi].maxed = false;
                            edges_q.push((wi, lti));
                        }
                    }
                }
                let xn = self.ep.known.get(&val).copied().unwrap_or(0);
                if new_ids.contains(&val) {
                    let rs = self.ep.refs.entry(xn).or_default();
                    if !rs.contains(&w) {
                        rs.push(w);
                    }
                }
                if !visited.contains(&val) {
                    queue.push_back((val, xn));
                }
            } else {
                let h = self.ep_hash_sym(attr);
                let v = self.ep_hash_sym(val);
                let db = self.ep.db.as_mut().unwrap();
                let (i, new) = db.wc_find_or_add(pid, h, v);
                self.ep.enc.insert(w, i);
                if new {
                    nodes_q.push(i);
                } else {
                    al_set(&mut self.ep.node_rem, i, false);
                    if db.wcs[i].maxed {
                        db.wcs[i].maxed = false;
                        nodes_q.push(i);
                    }
                }
            }
        }
    }

    // ------------------------------------------------------------------ commands

    /// `epmem_clear_result`.
    fn ep_clear_result(&mut self, state: Sym) {
        loop {
            let p = match self.ep.info.get_mut(&state).and_then(|d| d.prefs.pop()) {
                Some(p) => p,
                None => break,
            };
            if self.prefs.get(p).in_tm {
                self.remove_pref_from_tm(p);
            }
            self.pref_remove_ref(p);
        }
    }

    /// `epmem_respond_to_cmd`.
    fn ep_respond_to_cmd(&mut self) {
        self.ep_attach();
        let mut state = self.bottom_goal;
        let mut do_wm_phase = false;
        while state != NIL {
            let Some(info) = self.ep.info.get(&state) else {
                state = self.idd(state).higher_goal;
                continue;
            };
            let (cmd, last_time, last_count) = (info.cmd, info.last_cmd_time, info.last_cmd_count);
            let mut new_cue = false;
            let mut wme_count = 0u64;
            let mut cmds: Option<Vec<u32>> = None;
            let mut seen: FxSet<Sym> = fx::set();
            let mut queue: std::collections::VecDeque<Sym> = std::collections::VecDeque::new();
            queue.push_back(cmd);
            let mut newest = last_time;
            while let Some(parent) = queue.pop_front() {
                if !seen.insert(parent) {
                    if cmds.is_none() {
                        cmds = Some(vec![]);
                    }
                    continue;
                }
                let wmes = self.ep_augs(parent);
                for &w in &wmes {
                    wme_count += 1;
                    let tt = self.wmes.get(w).tt;
                    if tt > newest {
                        new_cue = true;
                        newest = tt;
                    }
                    let v = self.wmes.get(w).val;
                    if self.is_id(v) {
                        queue.push_back(v);
                    }
                }
                if cmds.is_none() {
                    cmds = Some(wmes);
                }
            }
            if let Some(d) = self.ep.info.get_mut(&state) {
                d.last_cmd_time = newest;
                if d.last_cmd_count != wme_count {
                    new_cue = true;
                    d.last_cmd_count = wme_count;
                }
            }
            let _ = last_count;
            if new_cue {
                self.ep_clear_result(state);
                do_wm_phase = true;
            }
            if new_cue && wme_count > 0 {
                let cmds = cmds.unwrap_or_default();
                if self.ep_process_cmds(state, &cmds) {
                    do_wm_phase = true;
                }
            }
            state = self.idd(state).higher_goal;
        }
        if do_wm_phase {
            self.do_working_memory_phase();
        }
    }

    fn s_ep(&mut self, t: &str) -> Sym {
        self.syms.intern(&SSym::Str(t.into()))
    }

    /// `_epmem_respond_to_cmd_parse` and the dispatch of `epmem_respond_to_cmd`.
    fn ep_process_cmds(&mut self, state: Sym, cmds: &[u32]) -> bool {
        let names = ["retrieve", "next", "previous", "query", "neg-query", "before", "after", "prohibit"];
        let ns: Vec<Sym> = names.iter().map(|n| self.s_ep(n)).collect();
        let mut cue: Vec<u32> = vec![];
        let mut retrieve = 0u64;
        let (mut next, mut previous, mut query, mut negq) = (NIL, NIL, NIL, NIL);
        let mut prohibit: Vec<i64> = vec![];
        let (mut before, mut after) = (0i64, 0i64);
        let mut good = true;
        let mut path = 0;
        for &w in cmds {
            if !cue.contains(&w) {
                cue.push(w);
            }
            if !good {
                continue;
            }
            let (a, v) = (self.wmes.get(w).attr, self.wmes.get(w).val);
            let int = match self.syms.sym(v) {
                SSym::Int(i) => Some(i.get() as i64),
                _ => None,
            };
            let vid = self.is_id(v);
            if a == ns[0] {
                match int {
                    Some(i) if path == 0 && i > 0 => {
                        retrieve = i as u64;
                        path = 1;
                    }
                    _ => good = false,
                }
            } else if a == ns[1] {
                if vid && path == 0 {
                    next = v;
                    path = 2;
                } else {
                    good = false;
                }
            } else if a == ns[2] {
                if vid && path == 0 {
                    previous = v;
                    path = 2;
                } else {
                    good = false;
                }
            } else if a == ns[3] {
                if vid && (path == 0 || path == 3) && query == NIL {
                    query = v;
                    path = 3;
                } else {
                    good = false;
                }
            } else if a == ns[4] {
                if vid && (path == 0 || path == 3) && negq == NIL {
                    negq = v;
                    path = 3;
                } else {
                    good = false;
                }
            } else if a == ns[5] {
                match int {
                    Some(i) if path == 0 || path == 3 => {
                        if before == 0 || i < before {
                            before = i;
                        }
                        path = 3;
                    }
                    _ => good = false,
                }
            } else if a == ns[6] {
                match int {
                    Some(i) if path == 0 || path == 3 => {
                        if after < i {
                            after = i;
                        }
                        path = 3;
                    }
                    _ => good = false,
                }
            } else if a == ns[7] {
                match int {
                    Some(i) if path == 0 || path == 3 => {
                        prohibit.push(i);
                        path = 3;
                    }
                    _ => good = false,
                }
            } else {
                good = false;
            }
        }
        if (path == 3 && query == NIL) || path == 0 {
            good = false;
        }
        let result = self.ep.info.get(&state).map(|d| d.result).unwrap_or(NIL);
        let mut meta: Vec<(Sym, Sym, Sym)> = vec![];
        let mut retr: Vec<(Sym, Sym, Sym)> = vec![];
        if good {
            match path {
                1 => {
                    self.ep_install_memory(state, retrieve, &mut meta, &mut retr, None);
                    self.ep.st.retrievals += 1;
                }
                2 => {
                    let last = self.ep.info.get(&state).map(|d| d.last_memory).unwrap_or(0);
                    let db_time = self.ep.db.as_ref().unwrap().time;
                    let t = if next != NIL {
                        self.ep.st.nexts += 1;
                        // `epmem_next_episode`: the first episode after the last one
                        if last != 0 && last + 1 < db_time { last + 1 } else { 0 }
                    } else {
                        self.ep.st.prevs += 1;
                        if last > 1 { last - 1 } else { 0 }
                    };
                    self.ep_install_memory(state, t, &mut meta, &mut retr, None);
                    let lm = self.ep.info.get(&state).map(|d| d.last_memory).unwrap_or(0);
                    let s = if lm == 0 { self.s_ep("failure") } else { self.s_ep("success") };
                    meta.push((result, s, if next != NIL { next } else { previous }));
                }
                _ => {
                    self.ep_process_query(state, query, negq, &prohibit, before, after, &mut cue, &mut meta, &mut retr);
                    self.ep.st.queries += 1;
                }
            }
        } else {
            let (s, b) = (self.s_ep("status"), self.s_ep("bad-cmd"));
            meta.push((result, s, b));
        }
        if meta.is_empty() && retr.is_empty() {
            return false;
        }
        self.ep_install_list(state, &cue, &meta, true);
        self.ep_install_list(state, &cue, &retr, false);
        true
    }

    /// `_epmem_process_buffered_wme_list`.
    fn ep_install_list(&mut self, state: Sym, cue: &[u32], list: &[(Sym, Sym, Sym)], meta: bool) {
        use super::core::{ICond, ACCEPTABLE};
        use super::list as dl;
        use super::wm::PrefAG;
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
        let lw = self.ep.info.get(&state).map(|d| [d.link_w, d.cmd_w, d.result_w]).unwrap_or([NIL; 3]);
        for (k, &w) in lw.iter().chain(cue.iter()).enumerate() {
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
                dl::push_front::<super::core::Pref, PrefAG>(&mut self.prefs.items, &mut h, p);
                self.idm(state).prefs_from_goal = h;
                self.prefs.get_mut(p).on_goal_list = true;
                if meta {
                    if let Some(d) = self.ep.info.get_mut(&state) {
                        d.prefs.push(p);
                    }
                    self.pref_add_ref(p);
                }
            } else if self.prefs.get(p).refs == 0 {
                self.possibly_deallocate_pref_and_clones(p);
                continue;
            }
        }
    }

    /// `epmem_install_memory`.
    fn ep_install_memory(&mut self, state: Sym, t: u64, meta: &mut Vec<(Sym, Sym, Sym)>, retr: &mut Vec<(Sym, Sym, Sym)>, mut id_record: Option<&mut Vec<(u64, Sym)>>) {
        let result = self.ep.info.get(&state).map(|d| d.result).unwrap_or(NIL);
        self.ep.st.ncb_wmes = 0;
        let s_ret = self.s_ep("retrieved");
        let valid = t != 0 && self.ep.db.as_ref().unwrap().valid_ep(t as i64);
        if !valid {
            let nm = self.s_ep("no-memory");
            meta.push((result, s_ret, nm));
            if let Some(d) = self.ep.info.get_mut(&state) {
                d.last_memory = 0;
            }
            return;
        }
        if let Some(d) = self.ep.info.get_mut(&state) {
            d.last_memory = t;
        }
        let lvl = self.level(result);
        let hdr = self.make_id(b'R', lvl);
        if let Some(r) = id_record.as_deref_mut() {
            for e in r.iter_mut() {
                if e.0 == 0 {
                    e.1 = hdr;
                }
            }
        }
        meta.push((result, s_ret, hdr));
        let (s_mid, s_pid) = (self.s_ep("memory-id"), self.s_ep("present-id"));
        let tm = self.syms.intern(&SSym::int(t as i128));
        meta.push((result, s_mid, tm));
        let now = self.ep.db.as_ref().unwrap().time;
        let nm = self.syms.intern(&SSym::int(now as i128));
        meta.push((result, s_pid, nm));
        let (ies, cs) = self.ep.db.as_ref().unwrap().episode_edges(t);
        let mut ids: FxMap<u64, Sym> = fx::map();
        ids.insert(0, hdr);
        let mut n = 0i64;
        let mut orphans: Vec<(u64, u32, u64, u64)> = vec![];
        let install = |k: &mut Kernel, ids: &mut FxMap<u64, Sym>, e: (u64, u32, u64, u64), retr: &mut Vec<(Sym, Sym, Sym)>, idr: &mut Option<&mut Vec<(u64, Sym)>>| -> bool {
            let (p, a, c, lti) = e;
            let Some(&ps) = ids.get(&p) else { return false };
            let attr_s = k.ep.db.as_ref().unwrap().rhash(a).clone();
            let attr = k.syms.intern(&attr_s);
            let child = match ids.get(&c) {
                Some(&y) => y,
                None => {
                    let letter = match &attr_s {
                        SSym::Str(t) => t.bytes().next().unwrap_or(b'L'),
                        _ => if lti != 0 { b'L' } else { b'E' },
                    };
                    let y = k.make_id(letter, k.level(ps));
                    if lti != 0 && k.smem_lti_exists(lti) {
                        k.syms.get_mut(y).lti = lti;
                    }
                    ids.insert(c, y);
                    if let Some(r) = idr.as_deref_mut() {
                        for e in r.iter_mut() {
                            if e.0 == c {
                                e.1 = y;
                            }
                        }
                    }
                    y
                }
            };
            retr.push((ps, attr, child));
            true
        };
        for e in ies {
            if install(self, &mut ids, e, retr, &mut id_record) {
                n += 1;
            } else {
                orphans.push(e);
            }
        }
        loop {
            if orphans.is_empty() {
                break;
            }
            let left = orphans.len();
            let mut still = vec![];
            for e in std::mem::take(&mut orphans) {
                if install(self, &mut ids, e, retr, &mut id_record) {
                    n += 1;
                } else {
                    still.push(e);
                }
            }
            orphans = still;
            if orphans.len() == left {
                break;
            }
        }
        for (p, a, v) in cs {
            if let Some(&ps) = ids.get(&p) {
                let (asym, vsym) = {
                    let db = self.ep.db.as_ref().unwrap();
                    (db.rhash(a).clone(), db.rhash(v).clone())
                };
                let attr = self.syms.intern(&asym);
                let val = self.syms.intern(&vsym);
                retr.push((ps, attr, val));
                n += 1;
            }
        }
        self.ep.st.ncb_wmes = n;
    }

    fn smem_lti_exists(&self, lti: u64) -> bool {
        self.smem_db.as_ref().map(|d| d.ltis.contains(&lti)).unwrap_or(false)
    }

    /// `epmem_build_dnf`.
    #[allow(clippy::too_many_arguments)]
    fn ep_build_dnf(&mut self, w: u32, lits: &mut Vec<Lit>, cache: &mut Vec<(u32, usize)>, leaves: &mut Vec<usize>, sym_inc: &mut FxMap<u32, u64>, dfs: &mut Vec<usize>, neg: bool, visiting: &mut Vec<Sym>, cue: &mut Vec<u32>) -> Option<usize> {
        let (id, attr, val) = (self.wmes.get(w).id, self.wmes.get(w).attr, self.wmes.get(w).val);
        if visiting.contains(&val) {
            return None;
        }
        if let Some(&(_, i)) = cache.iter().find(|c| c.0 == w) {
            return Some(i);
        }
        if !cue.contains(&w) {
            cue.push(w);
        }
        let idx = lits.len();
        let ah = self.ep_hash_sym(attr);
        let weight = (if neg { -1.0 } else { 1.0 }) * if self.ep.p.balance >= 1.0 - 1.0e-8 { 1.0 } else { self.wma_activation(w, true) };
        let mut base = Lit { id_sym: Some(id), val_sym: val, val_is_id: false, is_leaf: true, attr: Some(ah), child: None, is_neg: neg, weight, ..Default::default() };
        if !self.is_id(val) {
            let vh = self.ep_hash_sym(val);
            base.child = Some(EVal::Const(vh));
            lits.push(base);
            leaves.push(idx);
        } else {
            base.val_is_id = true;
            lits.push(base);
            let kids = self.ep_augs(val);
            if kids.is_empty() {
                leaves.push(idx);
            } else {
                let mut cyc = false;
                let mut chs: Vec<usize> = vec![];
                visiting.push(val);
                for k in kids {
                    match self.ep_build_dnf(k, lits, cache, leaves, sym_inc, dfs, neg, visiting, cue) {
                        Some(c) => {
                            crate::epmem::sorted_insert(&mut lits[c].parents, idx);
                            crate::epmem::sorted_insert(&mut chs, c);
                        }
                        None => cyc = true,
                    }
                }
                visiting.pop();
                if cyc && chs.is_empty() {
                    return None;
                }
                lits[idx].is_leaf = false;
                lits[idx].children = chs;
                *sym_inc.entry(val).or_insert(0) += 1;
            }
        }
        if !neg {
            dfs.insert(0, idx);
            self.ep.st.qry_pos += 1;
        } else {
            self.ep.st.qry_neg += 1;
        }
        cache.push((w, idx));
        Some(idx)
    }

    /// `epmem_process_query`.
    #[allow(clippy::too_many_arguments)]
    fn ep_process_query(&mut self, state: Sym, pos: Sym, neg: Sym, prohibit: &[i64], before: i64, after: i64, cue_w: &mut Vec<u32>, meta: &mut Vec<(Sym, Sym, Sym)>, retr: &mut Vec<(Sym, Sym, Sym)>) {
        let result = self.ep.info.get(&state).map(|d| d.result).unwrap_or(NIL);
        if pos == NIL || (before != 0 && after != 0 && before <= after) {
            let (s, b) = (self.s_ep("status"), self.s_ep("bad-cmd"));
            meta.push((result, s, b));
            return;
        }
        self.ep.st.qry_pos = 0;
        self.ep.st.qry_neg = 0;
        let root = Lit { id_sym: None, val_sym: pos, val_is_id: true, is_leaf: false, attr: None, child: Some(EVal::Node(0)), is_neg: false, weight: 0.0, ..Default::default() };
        let mut lits = vec![root];
        let mut cache: Vec<(u32, usize)> = vec![];
        let mut leaves: Vec<usize> = vec![];
        let mut sym_inc: FxMap<u32, u64> = FxMap::default();
        sym_inc.insert(pos, 1);
        let mut dfs: Vec<usize> = vec![];
        let mut visiting: Vec<Sym> = vec![pos];
        if neg != NIL {
            visiting.push(neg);
        }
        for (qr, is_neg) in [(pos, false), (neg, true)] {
            if qr == NIL {
                continue;
            }
            for w in self.ep_augs(qr) {
                if let Some(c) = self.ep_build_dnf(w, &mut lits, &mut cache, &mut leaves, &mut sym_inc, &mut dfs, is_neg, &mut visiting, cue_w) {
                    lits[c].id_sym = Some(pos);
                    crate::epmem::sorted_insert(&mut lits[c].parents, 0);
                    crate::epmem::sorted_insert(&mut lits[0].children, c);
                }
            }
        }
        self.ep.st.qry_lits = self.ep.st.qry_pos + self.ep.st.qry_neg;
        let pos_leaves: Vec<usize> = leaves.iter().copied().filter(|&i| !lits[i].is_neg).collect();
        let perfect_score: f64 = pos_leaves.iter().map(|&i| lits[i].weight).sum();
        let perfect_card = pos_leaves.len() as i64;
        let order: Vec<usize> = if self.ep.p.gm_order == 0 {
            let mut o: Vec<usize> = cache.iter().map(|c| c.1).filter(|&i| !lits[i].is_neg).collect();
            o.sort();
            o
        } else {
            dfs.clone()
        };
        let n_leaves = leaves.len();
        let lit_val: Vec<(bool, u32)> = lits.iter().map(|l| (l.val_is_id, l.val_sym)).collect();
        let cue = Cue { lits, sym_inc, perfect_card, order };
        let mut tr: Vec<String> = vec![];
        let trace = self.ep_trace_on();
        let r = crate::epmem::run_query(self.ep.db.as_ref().unwrap(), cue, prohibit, before, after, self.ep.p.graph_match, self.ep.p.gm_order == 2, if trace { Some(&mut tr) } else { None });
        for m in tr {
            if m.starts_with("NEW KING") {
                self.ep_print_warn(m);
            } else if !m.is_empty() {
                self.ep_print(m);
            }
        }
        let negl: Vec<Sym> = if neg != NIL { vec![neg] } else { vec![] };
        if r.best == 0 {
            let f = self.s_ep("failure");
            for x in std::iter::once(pos).chain(negl) {
                meta.push((result, f, x));
            }
            return;
        }
        self.ep.st.qry_ret = r.best as i64;
        self.ep.st.qry_card = r.card;
        let names = ["cue-size", "match-cardinality", "match-score", "normalized-match-score", "success", "graph-match", "mapping", "node", "cue"];
        let ns: Vec<Sym> = names.iter().map(|n| self.s_ep(n)).collect();
        let v = self.syms.intern(&SSym::int(n_leaves as i128));
        meta.push((result, ns[0], v));
        let v = self.syms.intern(&SSym::int(r.card as i128));
        meta.push((result, ns[1], v));
        let v = self.syms.intern(&SSym::of_float(r.score));
        meta.push((result, ns[2], v));
        let v = self.syms.intern(&SSym::of_float(r.score / perfect_score));
        meta.push((result, ns[3], v));
        for x in std::iter::once(pos).chain(negl) {
            meta.push((result, ns[4], x));
        }
        let mut node_map: Vec<(u64, Sym)> = vec![];
        let mut node_mem: Vec<(u64, Sym)> = vec![];
        if self.ep.p.graph_match {
            let v = self.syms.intern(&SSym::Int(if r.gm { crate::sym::I128::from(1) } else { crate::sym::I128::from(0) }));
            meta.push((result, ns[5], v));
            if r.gm {
                let lvl = self.level(result);
                let m = self.make_id(b'M', lvl);
                meta.push((result, ns[6], m));
                let mut binds = r.binds.clone();
                binds.sort_by_key(|b| b.0);
                for (li, (_, c)) in binds {
                    let (vid, vs) = lit_val[li];
                    if !vid {
                        continue;
                    }
                    let nsym = self.make_id(b'N', lvl);
                    meta.push((m, ns[7], nsym));
                    meta.push((nsym, ns[8], vs));
                    if let EVal::Node(cn) = c {
                        match node_map.iter_mut().find(|e| e.0 == cn) {
                            Some(e) => e.1 = nsym,
                            None => node_map.push((cn, nsym)),
                        }
                        if !node_mem.iter().any(|e| e.0 == cn) {
                            node_mem.push((cn, NIL));
                        }
                    }
                }
            }
        }
        self.ep_install_memory(state, r.best, meta, retr, Some(&mut node_mem));
        if r.gm {
            node_mem.sort_by_key(|e| e.0);
            let s_ret = self.s_ep("retrieved");
            for (cn, y) in node_mem {
                if y == NIL {
                    continue;
                }
                if let Some(&(_, nsym)) = node_map.iter().find(|e| e.0 == cn) {
                    meta.push((nsym, s_ret, y));
                }
            }
        }
    }
}

/// `epmem_init_db` on a file store with `append` on: every interval still open is closed at the
/// last episode; the encoder starts over.
fn reopen(mut db: EpDB) -> EpDB {
    let tl = db.time - 1;
    for e in db.wis.iter_mut() {
        if let Some(s) = e.now.take() {
            e.closed.insert(0, (s, tl));
            e.closed_lti.insert(0, e.lti);
            e.last_ep = tl as i64;
        }
        e.maxed = true;
    }
    for e in db.wcs.iter_mut() {
        if let Some(s) = e.now.take() {
            e.closed.insert(0, (s, tl));
        }
        e.maxed = true;
    }
    db
}
