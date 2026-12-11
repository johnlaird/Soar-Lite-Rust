//! Semantic memory: the long-term store (Lean `Soar/SMem.lean`): storage, activation (recency,
//! frequency, base-level, prohibits), queries in Soar's candidate order, and spreading
//! activation. How commands are read and results placed is in `agent::smem`.

use crate::lean::{al_get, al_put, dedup_first, qsort};
use crate::sym::Sym;

/// `LVal`: the value of a long-term augmentation.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum LVal {
    Const(Sym),
    Lti(u64),
}

impl LVal {
    pub fn is_lti(&self) -> bool {
        matches!(self, LVal::Lti(_))
    }
}

/// `Edge`: a long-term augmentation with its row number, activation and edge weight.
#[derive(Clone, Debug)]
pub struct Edge {
    pub row: u64,
    pub lti: u64,
    pub attr: Sym,
    pub val: LVal,
    pub act: f64,
    pub weight: f64,
}

/// `actLow`.
pub const ACT_LOW: f64 = -1000000000.0;
/// `SMemDB.actMax`.
pub const ACT_MAX: f64 = 9223372036854775807u64 as f64;

pub use crate::config::BaseUpdate;

/// `Fake`: the row of an LTI receiving spread.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Fake {
    pub base: f64,
    pub spread: f64,
    pub value: f64,
}

/// `Spread`: spreading activation's state.
#[derive(Clone, Debug, Default)]
pub struct Spread {
    pub in_wm: Vec<(u64, u64)>,
    pub snap: Vec<(u64, u64)>,
    pub links: Vec<(u64, u64)>,
    pub adds: Vec<u64>,
    pub rems: Vec<u64>,
    pub traj: Vec<(u64, Vec<(Vec<u64>, bool)>)>,
    pub like: Vec<(u64, Vec<(u64, f64)>)>,
    pub traj_num: Vec<(u64, f64)>,
    pub cur: Vec<((u64, u64), (f64, f64))>,
    pub recips: Vec<(u64, Vec<u64>)>,
    pub recip_cnt: Vec<(u64, u64)>,
    pub spread_to: Vec<u64>,
    pub fake: Vec<(u64, Fake)>,
    pub edge_upd: Vec<(u64, Vec<(u64, f64, u64)>)>,
    pub invalid: Vec<u64>,
}

/// `SMemDB`: the semantic store.
#[derive(Clone, Debug)]
pub struct SMemDB {
    pub edges: Vec<Edge>,
    pub ltis: Vec<u64>,
    pub counter: u64,
    pub clock: u64,
    pub syms: Vec<Sym>,
    pub lti_act: Vec<(u64, f64)>,
    pub activate_on_query: bool,
    pub activate_on_add: bool,
    pub frequency: bool,
    pub accesses: Vec<(u64, u64)>,
    pub aliases: Vec<(String, u64)>,
    pub base_level: bool,
    pub base_decay: f64,
    pub base_update: BaseUpdate,
    pub base_threshes: Vec<u64>,
    pub base_offset: u64,
    pub base_inhibition: bool,
    pub thresh: u64,
    pub acc_times: Vec<(u64, (u64, u64))>,
    pub history: Vec<(u64, Vec<u64>)>,
    pub prohib: Vec<(u64, bool)>,
    pub prohib_rows: Vec<u64>,
    pub lti_base: Vec<(u64, f64)>,
    pub spreading: bool,
    pub sp_baseline: f64,
    pub sp_continue: f64,
    pub sp_limit: u64,
    pub sp_depth: u64,
    pub sp_loop: bool,
    pub sp_wma_source: bool,
    pub sp_edge_upd: bool,
    pub sp_edge_factor: f64,
    pub spread: Spread,
}

impl Default for SMemDB {
    fn default() -> Self {
        SMemDB {
            edges: vec![],
            ltis: vec![],
            counter: 0,
            clock: 1,
            syms: vec![],
            lti_act: vec![],
            activate_on_query: true,
            activate_on_add: false,
            frequency: false,
            accesses: vec![],
            aliases: vec![],
            base_level: false,
            base_decay: 0.5,
            base_update: BaseUpdate::Stable,
            base_threshes: vec![10],
            base_offset: 0,
            base_inhibition: false,
            thresh: 100,
            acc_times: vec![],
            history: vec![],
            prohib: vec![],
            prohib_rows: vec![],
            lti_base: vec![],
            spreading: false,
            sp_baseline: 0.0001,
            sp_continue: 0.9,
            sp_limit: 300,
            sp_depth: 10,
            sp_loop: false,
            sp_wma_source: false,
            sp_edge_upd: false,
            sp_edge_factor: 0.99,
            spread: Spread::default(),
        }
    }
}

fn nf(n: u64) -> f64 {
    n as f64
}

impl SMemDB {
    pub fn next_row(&self) -> u64 {
        self.edges.iter().map(|e| e.row).fold(0, u64::max) + 1
    }

    /// `newLti`.
    pub fn new_lti(&mut self) -> u64 {
        let mut n = self.counter + 1;
        for _ in 0..self.ltis.len() + 1 {
            if self.ltis.contains(&n) {
                n += 1;
            } else {
                break;
            }
        }
        self.counter = n;
        self.ltis.push(n);
        n
    }

    pub fn ensure_lti(&mut self, n: u64) {
        if !self.ltis.contains(&n) {
            self.ltis.push(n);
        }
    }

    pub fn edges_of(&self, n: u64) -> Vec<&Edge> {
        self.edges.iter().filter(|e| e.lti == n).collect()
    }

    pub fn n_edges(&self, n: u64) -> u64 {
        self.edges.iter().filter(|e| e.lti == n).count() as u64
    }

    /// `setActs`.
    pub fn set_acts(&mut self, n: u64, a: f64) {
        for e in self.edges.iter_mut().filter(|e| e.lti == n) {
            e.act = a;
        }
    }

    /// `spOffset`.
    pub fn sp_offset(&self) -> f64 {
        let p = self.sp_continue;
        let mut bd = p;
        for _ in 0..self.sp_depth {
            bd = bd + bd * p;
        }
        self.sp_baseline / bd
    }

    /// `ageBase`.
    pub fn age_base(&self, t: u64) -> f64 {
        let x = nf(t + self.base_offset).powf(-self.base_decay);
        (x / (1.0 + x)).ln()
    }

    pub fn hist_of(&self, n: u64) -> Option<Vec<u64>> {
        al_get(&self.history, &n)
    }
    pub fn set_hist(&mut self, n: u64, h: Vec<u64>) {
        al_put(&mut self.history, n, h);
    }
    pub fn hist_add(&mut self, n: u64, t: u64) {
        if self.hist_of(n).is_none() {
            self.set_hist(n, vec![t]);
        }
    }
    pub fn hist_push(&mut self, n: u64, t: u64) {
        if let Some(mut h) = self.hist_of(n) {
            h.insert(0, t);
            h.truncate(10);
            self.set_hist(n, h);
        }
    }
    pub fn hist_remove(&mut self, n: u64) {
        if let Some(h) = self.hist_of(n) {
            let t = if h.is_empty() { vec![] } else { h[1..].to_vec() };
            self.set_hist(n, t);
        }
    }
    pub fn hist_head(&self, n: u64) -> u64 {
        match self.hist_of(n) {
            Some(h) if !h.is_empty() => 1,
            _ => 0,
        }
    }
    pub fn prohib_of(&self, n: u64) -> Option<bool> {
        al_get(&self.prohib, &n)
    }
    /// `accOf`: (accesses, last, first).
    pub fn acc_of(&self, n: u64) -> (u64, u64, u64) {
        let c = al_get(&self.accesses, &n).unwrap_or(0);
        let (l, f) = al_get(&self.acc_times, &n).unwrap_or((0, 0));
        (c, l, f)
    }
    pub fn set_acc(&mut self, n: u64, c: u64, l: u64, f: u64) {
        al_put(&mut self.accesses, n, c);
        al_put(&mut self.acc_times, n, (l, f));
    }

    /// `calcBase`.
    pub fn calc_base(&self, n: u64, time_now: u64, n_acc: u64, first: u64) -> f64 {
        let d = self.base_decay;
        let hist = self.hist_of(n).unwrap_or_default();
        let avail = hist.len() as u64;
        let mut sum0 = 0.0;
        for t in &hist {
            sum0 += nf(time_now.saturating_sub(*t)).powf(-d);
        }
        let recent = match hist.first() {
            Some(t) => {
                if n_acc > 0 {
                    time_now.saturating_sub(*t)
                } else {
                    0
                }
            }
            None => 0,
        };
        let sum = if n_acc > avail && avail == 10 {
            let tn = time_now.saturating_sub(first);
            let tk = time_now.saturating_sub(*hist.last().unwrap());
            if tn != tk {
                sum0 + (nf(n_acc - 10) * (nf(tn).powf(1.0 - d) - nf(tk).powf(1.0 - d))) / ((1.0 - d) * nf(tn.saturating_sub(tk)))
            } else {
                sum0 + nf(n_acc - avail) * nf(tn).powf(-d)
            }
        } else {
            sum0
        };
        if sum > 0.0 {
            let b = (sum / (1.0 + sum)).ln();
            if recent != 0 && self.base_inhibition {
                let odds = (1.0 + (nf(recent) / 10.0).powf(-1.0)).powf(-1.0);
                b + (odds / (1.0 + odds)).ln()
            } else {
                b
            }
        } else {
            ACT_LOW
        }
    }

    /// `finishHist`.
    fn finish_hist(&mut self, n: u64, time_now: u64, prev1: u64, access: bool, prohibited: bool) {
        if self.base_level && access {
            if prev1 == 0 && !prohibited {
                self.hist_add(n, time_now)
            } else {
                self.hist_push(n, time_now)
            }
        }
    }

    /// `finishTail`.
    fn finish_tail(&mut self, n: u64, v: f64, num_edges: u64) -> f64 {
        let base = if v == ACT_LOW || v == 0.0 {
            let b = nf(self.clock + self.base_offset).powf(-self.base_decay);
            (b / (1.0 + b)).ln()
        } else {
            v
        };
        if self.spreading && self.spread.spread_to.contains(&n) {
            let sp = self.spread.fake.iter().find(|x| x.0 == n).map(|x| x.1.spread).unwrap_or(0.0);
            let off = self.sp_offset();
            let m = if sp == 0.0 || sp < off { 0.0 } else { sp.ln() - off.ln() };
            for (k, f) in self.spread.fake.iter_mut() {
                if *k == n {
                    *f = Fake { base: v, spread: sp, value: base + m };
                }
            }
            return base + m;
        }
        al_put(&mut self.lti_act, n, base);
        al_put(&mut self.lti_base, n, v);
        self.set_acts(n, if num_edges < self.thresh { base } else { ACT_MAX });
        base
    }

    /// `finish`.
    #[allow(clippy::too_many_arguments)]
    fn finish(&mut self, n: u64, time_now: u64, prev_n: u64, prev_t: u64, prev1: u64, access: bool, prohibited: bool, num_edges: u64) -> f64 {
        let n_new = prev_n + if access { 1 } else { 0 };
        self.set_acc(
            n,
            n_new,
            if access { time_now } else { prev_t },
            if prev_n == 0 {
                if access {
                    time_now
                } else {
                    0
                }
            } else {
                prev1
            },
        );
        self.finish_hist(n, time_now, prev1, access, prohibited);
        let v = if self.base_level {
            self.calc_base(n, time_now + if access { 1 } else { 0 }, n_new, prev1)
        } else if self.frequency {
            nf(n_new)
        } else {
            nf(time_now)
        };
        self.finish_tail(n, v, num_edges)
    }

    /// `activateNA`.
    pub fn activate_na(&mut self, n: u64, num_edges: u64) -> f64 {
        let (prev_n0, prev_t, prev1) = self.acc_of(n);
        let (prev_n, prohibited) = match self.prohib_of(n) {
            Some(true) => {
                let k = self.hist_head(n);
                self.hist_remove(n);
                al_put(&mut self.prohib, n, false);
                (prev_n0.saturating_sub(k), true)
            }
            Some(false) => (prev_n0, true),
            None => (prev_n0, false),
        };
        let clock = self.clock;
        self.finish(n, clock, prev_n, prev_t, prev1, false, prohibited, num_edges)
    }

    /// `refreshIncr`.
    fn refresh_incr(&mut self, time_now: u64) {
        if !(self.base_level && self.base_update == BaseUpdate::Incremental) {
            return;
        }
        for b in self.base_threshes.clone() {
            if b > 0 && time_now > b {
                let mut ids: Vec<u64> = self.acc_times.iter().filter(|x| x.1 .0 == time_now - b).map(|x| x.0).collect();
                qsort(&mut ids, &|a, b| a < b);
                for m in ids {
                    let ne = self.n_edges(m);
                    self.activate_na(m, ne);
                }
            }
        }
    }

    /// `activateA`.
    pub fn activate_a(&mut self, n: u64, num_edges: u64) -> f64 {
        let (prev_n0, prev_t, prev1) = self.acc_of(n);
        let time_now = self.clock;
        let (prev_n, prohibited) = match self.prohib_of(n) {
            Some(dirty) => {
                let k = if dirty { self.hist_head(n) } else { 0 };
                if dirty {
                    self.hist_remove(n);
                }
                self.prohib.retain(|x| x.0 != n);
                (prev_n0.saturating_sub(k), true)
            }
            None => (prev_n0, false),
        };
        self.clock = time_now + 1;
        self.refresh_incr(time_now);
        self.finish(n, time_now, prev_n, prev_t, prev1, true, prohibited, num_edges)
    }

    /// `activate`.
    pub fn activate(&mut self, n: u64, access: bool, num_edges: u64) -> f64 {
        if access {
            self.activate_a(n, num_edges)
        } else {
            self.activate_na(n, num_edges)
        }
    }

    /// `lowAct`.
    pub fn low_act(&mut self, n: u64) {
        self.set_acts(n, ACT_LOW);
    }

    /// `appendEdge`.
    pub fn append_edge(&mut self, n: u64, a: f64, xv: (Sym, LVal)) {
        let row = self.next_row();
        self.edges.push(Edge { row, lti: n, attr: xv.0, val: xv.1, act: a, weight: 0.0 });
    }

    /// `setWeights`.
    pub fn set_weights(&mut self, p: impl Fn(&Edge) -> bool, w: f64) {
        for e in self.edges.iter_mut() {
            if p(e) {
                e.weight = w;
            }
        }
    }

    /// `invalidateFrom`.
    pub fn invalidate_from(&mut self, p: u64) {
        let follows = |path: &Vec<u64>| path.iter().take(10).enumerate().any(|(i, x)| *x == p && i + 1 < path.len());
        for (_, rows) in self.spread.traj.iter_mut() {
            for (path, v) in rows.iter_mut() {
                *v = *v && !follows(path);
            }
        }
    }

    /// `write`: `LTM_to_DB`.
    pub fn write(&mut self, n: u64, aug: &[(Sym, LVal)], remove_old: bool, act: bool) {
        self.ensure_lti(n);
        if remove_old {
            self.edges.retain(|e| e.lti != n);
        }
        let existing: Vec<Edge> = self.edges.iter().filter(|e| e.lti == n).cloned().collect();
        let added_edges = aug.iter().any(|x| x.1.is_lti());
        let existing_lti = existing.iter().filter(|e| e.val.is_lti()).count() as u64;
        let aug: Vec<(Sym, LVal)> = crate::lean::erase_dups(aug)
            .into_iter()
            .filter(|(a, v)| !existing.iter().any(|e| e.attr == *a && e.val == *v))
            .collect();
        let new_lti = aug.iter().filter(|x| x.1.is_lti()).count() as u64;
        let fan = 1.0 / nf(existing_lti + new_lti);
        let mut aug2: Vec<(Sym, LVal)> = aug.iter().filter(|x| !x.1.is_lti()).cloned().collect();
        aug2.extend(aug.iter().filter(|x| x.1.is_lti()).cloned());
        let aug = aug2;
        let total = existing.len() as u64 + aug.len() as u64;
        let above = total >= self.thresh;
        if (existing.len() as u64) < self.thresh && above {
            self.low_act(n);
        }
        let pa = if act {
            let aoa = self.activate_on_add;
            self.activate(n, aoa, total)
        } else {
            ACT_LOW
        };
        let web_act = if act && !above { pa } else { ACT_LOW };
        let mut syms: Vec<Sym> = vec![];
        for (x, v) in &aug {
            syms.push(x.clone());
            if let LVal::Const(c) = v {
                syms.push(c.clone());
            }
        }
        if !self.prohib_rows.contains(&n) {
            self.prohib_rows.push(n);
        }
        let new_syms: Vec<Sym> = syms.into_iter().filter(|y| !self.syms.contains(y)).collect();
        self.syms.extend(new_syms);
        for xv in aug.iter().cloned() {
            self.append_edge(n, web_act, xv);
        }
        let ex_rows: Vec<u64> = existing.iter().map(|e| e.row).collect();
        self.set_weights(|e| e.lti == n && e.val.is_lti() && (added_edges || ex_rows.iter().all(|r| *r != e.row)), fan);
        if self.spreading && new_lti > 0 {
            self.invalidate_from(n);
        }
        for (_, v) in &aug {
            if let LVal::Lti(m) = v {
                self.ensure_lti(*m);
            }
        }
    }
}


// ---------------------------------------------------------------- queries

/// `MathCond`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MathCond {
    Less(f64),
    Greater(f64),
    LessEq(f64),
    GreaterEq(f64),
    Max,
    Min,
}

/// `CueKind`.
#[derive(Clone, Debug, PartialEq)]
pub enum CueKind {
    Any,
    Const(Sym),
    Lti(u64),
    Math(MathCond),
}

/// `CueEl`.
#[derive(Clone, Debug, PartialEq)]
pub struct CueEl {
    pub attr: Sym,
    pub kind: CueKind,
    pub pos: bool,
}

/// libstdc++'s binary heap (`heapUp`): `lt a b` means `a` has lower priority.
pub fn heap_up<T: Clone>(lt: &dyn Fn(&T, &T) -> bool, h: &mut [T], hole0: usize, top: usize, v: T) {
    let mut hole = hole0;
    for _ in 0..64 {
        if hole > top {
            let parent = (hole - 1) / 2;
            if lt(&h[parent], &v) {
                h[hole] = h[parent].clone();
                hole = parent;
            } else {
                break;
            }
        } else {
            break;
        }
    }
    h[hole] = v;
}

/// `heapPush`.
pub fn heap_push<T: Clone>(lt: &dyn Fn(&T, &T) -> bool, h: &mut Vec<T>, v: T) {
    let n = h.len();
    h.push(v.clone());
    heap_up(lt, h, n, 0, v);
}

/// `heapPop`: the top element (the heap keeps the rest).
pub fn heap_pop<T: Clone>(lt: &dyn Fn(&T, &T) -> bool, h: &mut Vec<T>) -> Option<T> {
    if h.is_empty() {
        return None;
    }
    let top = h[0].clone();
    if h.len() == 1 {
        h.clear();
        return Some(top);
    }
    let len = h.len() - 1;
    let v = h[len].clone();
    h[len] = top.clone();
    let mut hole = 0usize;
    let mut second = 0usize;
    for _ in 0..64 {
        if second < (len - 1) / 2 {
            second = 2 * (second + 1);
            if lt(&h[second], &h[second - 1]) {
                second -= 1;
            }
            h[hole] = h[second].clone();
            hole = second;
        } else {
            break;
        }
    }
    if len % 2 == 0 && second == (len - 2) / 2 {
        second = 2 * (second + 1);
        h[hole] = h[second - 1].clone();
        hole = second - 1;
    }
    heap_up(lt, h, hole, 0, v);
    h.pop();
    Some(top)
}

/// `heapOrder`.
pub fn heap_order<T: Clone>(lt: &dyn Fn(&T, &T) -> bool, xs: Vec<T>) -> Vec<T> {
    let n = xs.len();
    let mut h: Vec<T> = Vec::new();
    for x in xs {
        heap_push(lt, &mut h, x);
    }
    let mut out = vec![];
    for _ in 0..n + 1 {
        match heap_pop(lt, &mut h) {
            Some(x) => out.push(x),
            None => break,
        }
    }
    out
}

/// `actLess`.
fn act_less(x: &(f64, u64), y: &(f64, u64)) -> bool {
    y.0 > x.0
}

#[derive(Clone, Copy, Debug, Default)]
struct Bound {
    committed: Option<f64>,
    staged: Option<f64>,
}

fn best_above(is_max: bool, v: f64, b: Option<f64>) -> bool {
    match b {
        None => true,
        Some(b) => {
            if is_max {
                v > b
            } else {
                v < b
            }
        }
    }
}

fn stage(is_max: bool, v: f64, b: Option<f64>) -> Option<f64> {
    match b {
        None => Some(v),
        Some(b) => {
            if if is_max { v > b } else { v < b } {
                Some(v)
            } else {
                Some(b)
            }
        }
    }
}

impl SMemDB {
    /// `weight`.
    pub fn weight(&self, el: &CueEl) -> u64 {
        match &el.kind {
            CueKind::Const(c) => self.edges.iter().filter(|e| e.attr == el.attr && e.val == LVal::Const(c.clone())).count() as u64,
            CueKind::Lti(n) => self.edges.iter().filter(|e| e.attr == el.attr && e.val == LVal::Lti(*n)).count() as u64,
            _ => {
                let ls: Vec<u64> = self.edges.iter().filter(|e| e.attr == el.attr).map(|e| e.lti).collect();
                dedup_first(&ls).len() as u64
            }
        }
    }

    /// `rowsFor`.
    pub fn rows_for(&self, el: &CueEl) -> Vec<&Edge> {
        self.edges
            .iter()
            .filter(|e| {
                e.attr == el.attr
                    && match &el.kind {
                        CueKind::Const(c) => e.val == LVal::Const(c.clone()),
                        CueKind::Lti(n) => e.val == LVal::Lti(*n),
                        _ => true,
                    }
            })
            .collect()
    }

    /// `numsOf`.
    pub fn nums_of(&self, cand: u64, attr: &Sym) -> Vec<f64> {
        self.edges
            .iter()
            .filter(|e| e.lti == cand && e.attr == *attr)
            .filter_map(|e| match &e.val {
                LVal::Const(c) => c.num(),
                _ => None,
            })
            .collect()
    }

    /// `weighted`.
    pub fn weighted(&self, els: &[CueEl]) -> Vec<CueEl> {
        let xs: Vec<(u64, CueEl)> = els.iter().map(|e| (self.weight(e), e.clone())).collect();
        heap_order(&|a: &(u64, CueEl), b: &(u64, CueEl)| a.0 > b.0, xs).into_iter().map(|x| x.1).collect()
    }

    /// `candOrder`.
    pub fn cand_order(&self, rows: Vec<&Edge>) -> Vec<u64> {
        let mut rows = rows;
        qsort(&mut rows, &|a: &&Edge, b: &&Edge| a.act > b.act || (a.act == b.act && a.row > b.row));
        let fake_of = |l: u64| al_get(&self.spread.fake, &l);
        let (sp_rows, rows): (Vec<&Edge>, Vec<&Edge>) = if self.spreading {
            let mut sp: Vec<&Edge> = rows.iter().filter(|e| fake_of(e.lti).is_some()).copied().collect();
            sp.reverse();
            (sp, rows.iter().filter(|e| fake_of(e.lti).is_none()).copied().collect())
        } else {
            (vec![], rows)
        };
        let nbig = rows.iter().take_while(|e| e.act == ACT_MAX).count();
        let mut q: Vec<(f64, u64)> = vec![];
        for e in &rows[..nbig] {
            heap_push(&act_less, &mut q, (al_get(&self.lti_act, &e.lti).unwrap_or(0.0), e.lti));
        }
        for e in &sp_rows {
            heap_push(&act_less, &mut q, (fake_of(e.lti).map(|f| f.value).unwrap_or(0.0), e.lti));
        }
        let rest = &rows[nbig..];
        let mut out = vec![];
        let mut i = 0;
        for _ in 0..rows.len() + sp_rows.len() + 1 {
            let top = q.first().cloned();
            match (rest.get(i), top) {
                (None, None) => break,
                (Some(r), None) => {
                    out.push(r.lti);
                    i += 1;
                }
                (None, Some(_)) => {
                    let t = heap_pop(&act_less, &mut q).unwrap();
                    out.push(t.1);
                }
                (Some(r), Some(t)) => {
                    if r.act > t.0 {
                        out.push(r.lti);
                        i += 1;
                    } else {
                        heap_pop(&act_less, &mut q);
                        out.push(t.1);
                    }
                }
            }
        }
        out
    }

    /// `query`: the retrieved LTI, if any.
    pub fn query(&self, els: &[CueEl], prohibit: &[u64], full: bool) -> Option<u64> {
        self.query_n(els, prohibit, full, 1).last().copied()
    }

    /// The query's matches in the order found, stopping after `limit` unless `full`
    /// (`process_query`'s `number_to_retrieve`, used by `smem --query`).
    pub fn query_n(&self, els: &[CueEl], prohibit: &[u64], full: bool, limit: usize) -> Vec<u64> {
        let sorted = self.weighted(els);
        let Some(ci) = sorted.iter().position(|e| e.pos) else { return vec![] };
        let mut found: Vec<u64> = vec![];
        let cands = self.cand_order(self.rows_for(&sorted[ci]));
        let feats: Vec<std::collections::HashSet<u64>> = sorted.iter().map(|el| self.rows_for(el).iter().map(|e| e.lti).collect()).collect();
        let mut matched = false;
        let mut prohib: Vec<u64> = prohibit.to_vec();
        let mut first = false;
        let mut bounds: Vec<(usize, Bound)> = vec![];
        for cand in cands {
            if (!full && matched && found.len() >= limit) || prohib.contains(&cand) {
                continue;
            }
            let mut ok = true;
            let mut bs = bounds.clone();
            for (i, el) in sorted.iter().enumerate() {
                if !ok {
                    break;
                }
                let is_math = matches!(el.kind, CueKind::Math(_));
                if i == ci && !is_math {
                    continue;
                }
                match &el.kind {
                    CueKind::Math(m) => {
                        let vs = self.nums_of(cand, &el.attr);
                        let mut b = al_get(&bs, &i).unwrap_or_default();
                        let mut met = false;
                        for v in vs {
                            match m {
                                MathCond::Less(x) => met = met || v < *x,
                                MathCond::Greater(x) => met = met || v > *x,
                                MathCond::LessEq(x) => met = met || v <= *x,
                                MathCond::GreaterEq(x) => met = met || v >= *x,
                                MathCond::Max => {
                                    if best_above(true, v, b.committed) {
                                        met = true;
                                        b.staged = stage(true, v, b.staged);
                                    }
                                }
                                MathCond::Min => {
                                    if best_above(false, v, b.committed) {
                                        met = true;
                                        b.staged = stage(false, v, b.staged);
                                    }
                                }
                            }
                        }
                        al_put(&mut bs, i, b);
                        ok = met;
                    }
                    _ => ok = if el.pos { feats[i].contains(&cand) } else { !feats[i].contains(&cand) },
                }
            }
            if ok {
                bounds = bs.into_iter().map(|(i, b)| (i, Bound { committed: b.staged, ..b })).collect();
                matched = true;
                found.push(cand);
                prohib.push(cand);
                first = true;
            } else if first {
                bounds = bs.into_iter().map(|(i, b)| (i, Bound { staged: b.committed, ..b })).collect();
            } else {
                bounds = bs;
            }
        }
        found
    }

    /// `candElem`.
    pub fn cand_elem(&self, els: &[CueEl]) -> Option<CueEl> {
        let sorted = self.weighted(els);
        sorted.iter().position(|e| e.pos).map(|i| sorted[i].clone())
    }

    /// `markProhibits`.
    pub fn mark_prohibits(&mut self, ps: &[u64]) {
        for p in ps {
            if self.prohib_rows.contains(p) && !self.prohib.iter().any(|x| x.0 == *p) {
                self.prohib.push((*p, true));
            }
        }
    }

    /// `naiveUpdate`.
    pub fn naive_update(&mut self, els: &[CueEl]) {
        if !(self.base_level && self.base_update == BaseUpdate::Naive) {
            return;
        }
        if let Some(cs) = self.cand_elem(els) {
            let ls: Vec<u64> = self.rows_for(&cs).iter().map(|e| e.lti).collect();
            let mut ids = crate::lean::erase_dups(&ls);
            qsort(&mut ids, &|a, b| a < b);
            for m in ids {
                let ne = self.n_edges(m);
                self.activate_na(m, ne);
            }
        }
    }

    /// An LTI's augmentations in the row order of Soar's `web_expand` query, which reads the
    /// covering index (lti, attribute, constant, value lti): symbols by their hash id (the order
    /// the store first saw them), constants after the LTI-valued rows of an attribute.
    pub fn expand_soar(&self, n: u64) -> Vec<(Sym, LVal)> {
        let rank = |s: &Sym| self.syms.iter().position(|y| y == s).map(|k| k as u64 + 1).unwrap_or(u64::MAX);
        let mut kids = self.expand(n);
        kids.sort_by_key(|(a, v)| match v {
            LVal::Const(c) => (rank(a), rank(c), 0),
            LVal::Lti(l) => (rank(a), 0, *l),
        });
        kids
    }

    /// `expand`: an LTI's augmentations in row order.
    pub fn expand(&self, n: u64) -> Vec<(Sym, LVal)> {
        self.edges.iter().filter(|e| e.lti == n).map(|e| (e.attr.clone(), e.val.clone())).collect()
    }
}

// ---------------------------------------------------------------- spreading activation

/// `mset`: association lists kept in increasing key order (`std::map`).
pub fn mset(m: &mut Vec<(u64, f64)>, k: u64, v: f64) {
    if let Some(e) = m.iter_mut().find(|e| e.0 == k) {
        e.1 = v;
        return;
    }
    let pos = m.iter().position(|e| e.0 > k).unwrap_or(m.len());
    m.insert(pos, (k, v));
}

type HeapItem = (f64, Vec<(u64, f64)>);

impl SMemDB {
    /// `spChildren`.
    pub fn sp_children(&self, x: u64) -> Vec<(u64, f64)> {
        let mut rows: Vec<(u64, f64, u64)> = self
            .edges
            .iter()
            .filter_map(|e| match e.val {
                LVal::Lti(c) if e.lti == x => Some((c, e.weight, e.row)),
                _ => None,
            })
            .collect();
        qsort(&mut rows, &|a, b| a.0 < b.0 || (a.0 == b.0 && (a.1 < b.1 || (a.1 == b.1 && a.2 < b.2))));
        rows.into_iter().map(|(c, w, _)| (c, w)).collect()
    }

    /// `applyEdgeUpd`.
    pub fn apply_edge_upd(&mut self, p: u64) {
        let Some(us) = al_get(&self.spread.edge_upd, &p) else { return };
        let u = self.sp_edge_factor;
        let fin = |old: &Vec<(u64, f64)>, upd: &Vec<(u64, f64)>, tt: f64| -> Vec<(u64, f64)> {
            let mut o2 = vec![];
            let mut sum = 0.0;
            for (ch, w) in old {
                let w2 = match al_get(upd, ch) {
                    None => u.powf(tt) * w,
                    Some(d) => w + d,
                };
                o2.push((*ch, w2));
                sum += w2;
            }
            o2.into_iter().map(|(ch, w)| (ch, w / sum)).collect()
        };
        let kids = self.sp_children(p);
        let mut old: Vec<(u64, f64)> = vec![];
        let mut upd: Vec<(u64, f64)> = vec![];
        let mut tt = 0.0;
        let mut first = true;
        let mut prev_t = 0u64;
        for (ch, n, t) in us {
            if t != prev_t && !first {
                old = fin(&old, &upd, tt);
                upd = vec![];
                tt = 0.0;
            }
            if first {
                for (c, w) in &kids {
                    mset(&mut old, *c, *w);
                    mset(&mut upd, *c, 0.0);
                }
            }
            tt += n;
            let nn = if n >= 0.0 { n as u64 } else { 0 };
            for k in 0..nn + 1 {
                let k = k + 1;
                if (k as f64) <= n {
                    let oldv = al_get(&old, &ch).unwrap_or(0.0);
                    if al_get(&old, &ch).is_none() {
                        mset(&mut old, ch, 0.0);
                    }
                    match al_get(&upd, &ch) {
                        Some(d) => mset(&mut upd, ch, d + ((1.0 - oldv) * (1.0 - u)) * u.powf(k as f64 - 1.0)),
                        None => mset(&mut upd, ch, 0.0 + (1.0 - oldv) * (1.0 - u)),
                    }
                }
            }
            first = false;
            prev_t = t;
        }
        let old = fin(&old, &upd, tt);
        for e in self.edges.iter_mut() {
            if let LVal::Lti(c) = e.val {
                if e.lti == p {
                    if let Some(w) = al_get(&old, &c) {
                        e.weight = w;
                    }
                }
            }
        }
        self.spread.edge_upd.retain(|x| x.0 != p);
    }

    /// `construct`: a source's fingerprint.
    pub fn construct(&mut self, s: u64) {
        let p = self.sp_continue;
        let b = self.sp_baseline;
        let dl = self.sp_depth;
        let lm = self.sp_limit;
        let lt = |x: &HeapItem, y: &HeapItem| y.0 > x.0;
        let mut h: Vec<HeapItem> = vec![(1.0, vec![(s, 1.0)])];
        let mut count = 0u64;
        let mut sp: Vec<(u64, f64)> = vec![];
        let mut rows: Vec<Vec<u64>> = vec![];
        for _ in 0..lm + 2 {
            if h.is_empty() || count >= lm {
                break;
            }
            let (prio, path) = h[0].clone();
            let cur = path.last().map(|x| x.0).unwrap_or(s);
            self.apply_edge_upd(cur);
            let kids = self.sp_children(cur);
            let ia = p * prio;
            heap_pop(&lt, &mut h);
            for (c, w) in kids {
                if !(count < lm && ia > b) {
                    break;
                }
                let good = if self.sp_loop { !path.iter().any(|(i, x)| *i == c && *x == w) } else { c != 0 && !(w < b) };
                if !good {
                    continue;
                }
                let mut newp = path.clone();
                newp.push((c, w));
                let contrib = ia * w;
                match al_get(&sp, &c) {
                    Some(v) => mset(&mut sp, c, v + contrib),
                    None => mset(&mut sp, c, contrib),
                }
                rows.push(newp.iter().map(|x| x.0).take(11).collect());
                count += 1;
                if (newp.len() as u64) < dl + 1 && count < lm && (p * ia) * w > b {
                    heap_push(&lt, &mut h, (ia * w, newp));
                }
            }
        }
        let rows: Vec<(Vec<u64>, bool)> = if rows.is_empty() { vec![(vec![s], true)] } else { rows.into_iter().map(|r| (r, true)).collect() };
        al_put(&mut self.spread.traj, s, rows);
        al_put(&mut self.spread.like, s, sp);
    }

    /// `spInvalidate`.
    pub fn sp_invalidate(&mut self) {
        if self.spread.invalid.is_empty() {
            return;
        }
        let mut inv = self.spread.invalid.clone();
        qsort(&mut inv, &|a, b| a < b);
        for p in inv {
            self.invalidate_from(p);
        }
        self.spread.invalid.clear();
    }

    /// `spAdds`.
    pub fn sp_adds(&self) -> Vec<u64> {
        let mut a = self.spread.adds.clone();
        qsort(&mut a, &|a, b| a < b);
        a
    }

    fn sp_fp_num(&mut self, s: u64) {
        let lk = al_get(&self.spread.like, &s).unwrap_or_default();
        if lk.is_empty() {
            return;
        }
        let mut t = 0.0;
        for (_, v) in &lk {
            t += v;
        }
        al_put(&mut self.spread.traj_num, s, t);
    }

    /// `spFingerprint1`.
    fn sp_fingerprint1(&mut self, s: u64) {
        let rows = al_get(&self.spread.traj, &s).unwrap_or_default();
        let was_invalid = rows.iter().any(|r| !r.1);
        let no_traj = !rows.iter().any(|r| r.1);
        if was_invalid || no_traj {
            if was_invalid {
                self.spread.like.retain(|x| x.0 != s);
                self.spread.traj_num.retain(|x| x.0 != s);
            }
            self.construct(s);
            self.sp_fp_num(s);
        }
    }

    /// `spEnterRow`.
    fn sp_enter_row(&mut self, s: u64, n_n: f64, r: u64, n: f64) {
        let sp = &mut self.spread;
        if !sp.cur.iter().any(|x| x.0 == (s, r)) {
            sp.cur.push(((s, r), (n, n_n)));
        }
        let mut rs = al_get(&sp.recips, &s).unwrap_or_default();
        if !rs.contains(&r) {
            rs.push(r);
        }
        al_put(&mut sp.recips, s, rs);
        let c = al_get(&sp.recip_cnt, &r).unwrap_or(0);
        al_put(&mut sp.recip_cnt, r, c + 1);
    }

    /// `spEnter`.
    fn sp_enter(&mut self, adds: &[u64]) {
        for s in adds {
            if let Some(n_n) = al_get(&self.spread.traj_num, s) {
                let lk = al_get(&self.spread.like, s).unwrap_or_default();
                for (r, n) in lk {
                    self.sp_enter_row(*s, n_n, r, n);
                }
            }
        }
        self.spread.adds.clear();
    }

    /// `spMigrate`.
    fn sp_migrate(&mut self, r: u64, augs: bool) {
        let pb = self.spread.fake.iter().find(|x| x.0 == r).map(|x| x.1.base).unwrap_or(0.0);
        self.spread.fake.retain(|x| x.0 != r);
        self.spread.spread_to.retain(|x| *x != r);
        al_put(&mut self.lti_base, r, if pb == 0.0 { ACT_LOW } else { pb });
        al_put(&mut self.lti_act, r, pb);
        if augs {
            self.set_acts(r, pb);
        }
    }

    /// `spRemoveReach`.
    fn sp_remove_reach(&mut self, r: u64) {
        let c = self.spread.recip_cnt.iter().find(|x| x.0 == r).map(|x| x.1).unwrap_or(0);
        if c == 1 {
            self.spread.recip_cnt.retain(|x| x.0 != r);
            if self.spread.spread_to.contains(&r) {
                self.sp_migrate(r, true);
            }
        } else {
            for x in self.spread.recip_cnt.iter_mut() {
                if x.0 == r {
                    x.1 = x.1.saturating_sub(1);
                }
            }
        }
    }

    /// `spRemove`.
    fn sp_remove(&mut self) {
        let mut rems = self.spread.rems.clone();
        qsort(&mut rems, &|a, b| a < b);
        for s in rems {
            if let Some(rs) = self.spread.recips.iter().find(|x| x.0 == s).map(|x| x.1.clone()) {
                let mut rs = rs;
                qsort(&mut rs, &|a, b| a < b);
                for r in rs {
                    self.sp_remove_reach(r);
                }
                self.spread.recips.retain(|x| x.0 != s);
            }
            self.spread.cur.retain(|x| x.0 .0 != s);
        }
        self.spread.rems.clear();
    }

    /// `spCand1`.
    fn sp_cand1(&mut self, off: f64, age: f64, f_of: &dyn Fn(u64) -> f64, c: u64) {
        if self.spread.spread_to.contains(&c) {
            self.sp_migrate(c, false);
        }
        let mut rows: Vec<((u64, u64), (f64, f64))> = self.spread.cur.iter().filter(|x| x.0 .1 == c).cloned().collect();
        qsort(&mut rows, &|a, b| a.0 .0 < b.0 .0);
        let mut stop = false;
        let mut updated = false;
        for ((s, _), (n, n_n)) in rows {
            if stop || n == 0.0 {
                stop = true;
                continue;
            }
            let (prev_base, spr0) = if self.spread.spread_to.contains(&c) {
                let f = self.spread.fake.iter().find(|x| x.0 == c).map(|x| x.1);
                (f.map(|f| f.base).unwrap_or(0.0), f.map(|f| f.spread).unwrap_or(0.0))
            } else {
                (al_get(&self.lti_base, &c).unwrap_or(0.0), 0.0)
            };
            let spr0 = if updated { spr0 } else { 0.0 };
            let raw = f_of(s) * (n / n_n);
            let add = if raw > off { raw } else { off };
            let spr = if spr0 == 0.0 { add } else { add + spr0 };
            let m = spr.ln() - off.ln();
            let nb = if prev_base == ACT_LOW || prev_base == 0.0 { age } else { prev_base };
            let stored = if prev_base == 0.0 { ACT_LOW } else { prev_base };
            let f = Fake { base: stored, spread: spr, value: m + nb };
            if !self.spread.spread_to.contains(&c) {
                self.spread.spread_to.push(c);
            }
            al_put(&mut self.spread.fake, c, f);
            updated = true;
        }
    }

    /// `spCands`.
    pub fn sp_cands(&mut self, cands: &[u64], pre: &dyn Fn(u64) -> Option<f64>) {
        let off = self.sp_offset();
        let age = self.age_base(self.clock);
        let clock = self.clock;
        let bo = self.base_offset;
        let bd = self.base_decay;
        let f_of = |s: u64| -> f64 {
            let dflt = || {
                let y = nf(clock + bo).powf(-bd);
                y / (1.0 + y)
            };
            match pre(s) {
                Some(x) => {
                    if x == 0.0 {
                        dflt()
                    } else {
                        x / (1.0 + x)
                    }
                }
                None => dflt(),
            }
        };
        let mut cs = crate::lean::erase_dups(cands);
        qsort(&mut cs, &|a, b| a < b);
        for c in cs {
            self.sp_cand1(off, age, &f_of, c);
        }
    }

    /// `calcSpread`.
    pub fn calc_spread(&mut self, cands: &[u64], pre: &dyn Fn(u64) -> Option<f64>, crawl: Option<&CueEl>) {
        self.sp_invalidate();
        let adds = self.sp_adds();
        for s in &adds {
            self.sp_fingerprint1(*s);
        }
        self.sp_enter(&adds);
        self.sp_remove();
        let cands: Vec<u64> = match crawl {
            Some(cs) => {
                let feat: std::collections::HashSet<u64> = self.rows_for(cs).iter().map(|e| e.lti).collect();
                self.spread.cur.iter().map(|x| x.0 .1).filter(|l| feat.contains(l)).collect()
            }
            None => cands.to_vec(),
        };
        self.sp_cands(&cands, pre);
    }

    /// `spreadPrep`.
    pub fn spread_prep(&mut self, els: &[CueEl], pre: &dyn Fn(u64) -> Option<f64>) {
        if !self.spreading {
            return;
        }
        let Some(cs) = self.cand_elem(els) else { return };
        let mut rows = self.rows_for(&cs);
        qsort(&mut rows, &|a: &&Edge, b: &&Edge| a.act > b.act || (a.act == b.act && a.row > b.row));
        rows.truncate(400);
        let ltis: Vec<u64> = rows.iter().map(|e| e.lti).collect();
        if ltis.len() >= 400 {
            self.calc_spread(&[], pre, Some(&cs));
        } else if ltis.len() >= 2 {
            self.calc_spread(&ltis, pre, None);
        }
    }

    /// `spSync`: the working-memory hooks.
    pub fn sp_sync(&mut self, now: &[(u64, u64)], lti_of: &dyn Fn(u64) -> u64) {
        let mut sp = std::mem::take(&mut self.spread);
        let old_links: std::collections::HashMap<u64, u64> = sp.links.iter().cloned().collect();
        let mut per_id: Vec<(u64, u64)> = vec![];
        for (_, i) in &sp.snap {
            match per_id.iter_mut().find(|x| x.0 == *i) {
                Some(x) => x.1 += 1,
                None => per_id.push((*i, 1)),
            }
        }
        for (i, n) in per_id {
            let o = old_links.get(&i).copied().unwrap_or(0);
            let l = lti_of(i);
            if o != l {
                sp_count(&mut sp, o, -(n as i64));
                sp_count(&mut sp, l, n as i64);
            }
        }
        let mut now_s: Vec<(u64, u64)> = now.to_vec();
        qsort(&mut now_s, &|a, b| a.0 < b.0);
        // merge of two lists sorted by timetag: (arrived, departed)
        let (mut added, mut removed) = (vec![], vec![]);
        let (mut i, mut j) = (0, 0);
        while i < now_s.len() || j < sp.snap.len() {
            if i == now_s.len() {
                removed.push(sp.snap[j]);
                j += 1;
            } else if j == sp.snap.len() {
                added.push(now_s[i]);
                i += 1;
            } else if now_s[i].0 == sp.snap[j].0 {
                i += 1;
                j += 1;
            } else if now_s[i].0 < sp.snap[j].0 {
                added.push(now_s[i]);
                i += 1;
            } else {
                removed.push(sp.snap[j]);
                j += 1;
            }
        }
        let ids: Vec<u64> = crate::lean::erase_dups(&now_s.iter().map(|x| x.1).collect::<Vec<_>>());
        let links: Vec<(u64, u64)> = ids.into_iter().map(|i| (i, lti_of(i))).collect();
        if added.is_empty() && removed.is_empty() {
            sp.links = links;
            self.spread = sp;
            return;
        }
        for (_, i) in &added {
            let l = lti_of(*i);
            if l == 0 {
                continue;
            }
            sp_count(&mut sp, l, 1);
        }
        for (_, i) in &removed {
            let l = lti_of(*i);
            if l == 0 {
                continue;
            }
            sp_count(&mut sp, l, -1);
        }
        sp.snap = now_s;
        sp.links = links;
        self.spread = sp;
    }
}

/// `spCount`.
pub fn sp_count(sp: &mut Spread, l: u64, delta: i64) {
    if l == 0 || delta == 0 {
        return;
    }
    let c = al_get(&sp.in_wm, &l).unwrap_or(0);
    if delta > 0 {
        let d = delta as u64;
        if c == 0 {
            sp.in_wm.push((l, d));
            if !sp.adds.contains(&l) {
                sp.adds.push(l);
            }
            sp.rems.retain(|x| *x != l);
        } else {
            for x in sp.in_wm.iter_mut().filter(|x| x.0 == l) {
                x.1 += d;
            }
        }
    } else if c == 0 {
    } else if c <= (-delta) as u64 {
        sp.in_wm.retain(|x| x.0 != l);
        if sp.adds.contains(&l) {
            sp.adds.retain(|x| *x != l);
        } else if !sp.rems.contains(&l) {
            sp.rems.push(l);
        }
    } else {
        let d = (-delta) as u64;
        for x in sp.in_wm.iter_mut().filter(|x| x.0 == l) {
            x.1 -= d;
        }
    }
}

// ---------------------------------------------------------------- command-line operations

use crate::config::SMemConfig;
use crate::parse::{AddClause, AddRef, CliVal, SMemOp};

impl SMemDB {
    /// `smemInit`: the empty store with the settings read from the file.
    pub fn init(cfg: &SMemConfig) -> SMemDB {
        SMemDB {
            activate_on_query: cfg.activate_on_query,
            frequency: cfg.frequency,
            base_level: cfg.base_level,
            base_decay: cfg.base_decay,
            base_update: cfg.base_update,
            base_threshes: cfg.base_threshes.clone(),
            base_offset: cfg.base_offset,
            base_inhibition: cfg.base_inhibition,
            thresh: cfg.thresh,
            activate_on_add: cfg.activate_on_add,
            spreading: cfg.spreading,
            sp_baseline: cfg.sp_baseline,
            sp_continue: cfg.sp_continue,
            sp_limit: cfg.sp_limit,
            sp_depth: cfg.sp_depth,
            sp_loop: cfg.sp_loop,
            sp_wma_source: cfg.sp_wma_source,
            sp_edge_upd: cfg.sp_edge_upd,
            sp_edge_factor: cfg.sp_edge_factor,
            ..SMemDB::default()
        }
    }

    /// `addClauses`: `smem --add`.
    pub fn add_clauses(&mut self, cls: &[AddClause]) {
        let mut names: Vec<(String, u64)> = vec![];
        for cl in cls {
            let mut refs: Vec<&AddRef> = vec![&cl.id];
            for (p, _, v) in &cl.augs {
                refs.push(p);
                refs.push(v);
            }
            for r in refs {
                if let AddRef::Alias(a) = r {
                    if !self.aliases.iter().any(|x| x.0 == *a) {
                        let n = self.new_lti();
                        self.aliases.push((a.clone(), n));
                    }
                }
            }
            let mut order: Vec<&AddRef> = cl.augs.iter().map(|x| &x.2).collect();
            order.push(&cl.id);
            for r in order {
                match r {
                    AddRef::Var(v) => {
                        if !names.iter().any(|x| x.0 == *v) {
                            let n = self.new_lti();
                            names.push((v.clone(), n));
                        }
                    }
                    AddRef::Lti(n) => self.ensure_lti(*n),
                    _ => {}
                }
            }
            let resolve = |db: &SMemDB, r: &AddRef| -> Option<LVal> {
                match r {
                    AddRef::Var(v) => names.iter().find(|x| x.0 == *v).map(|p| LVal::Lti(p.1)),
                    AddRef::Lti(n) => Some(LVal::Lti(*n)),
                    AddRef::Alias(a) => db.aliases.iter().find(|x| x.0 == *a).map(|p| LVal::Lti(p.1)),
                    AddRef::Const(c) => Some(LVal::Const(c.clone())),
                }
            };
            let parents = crate::lean::erase_dups(&cl.augs.iter().map(|x| x.0.clone()).collect::<Vec<_>>());
            for par in parents {
                if let Some(LVal::Lti(n)) = resolve(self, &par) {
                    let augs: Vec<(Sym, LVal)> =
                        cl.augs.iter().filter(|x| x.0 == par).filter_map(|(_, a, v)| resolve(self, v).map(|y| (a.clone(), y))).collect();
                    self.write(n, &augs, false, false);
                }
            }
        }
    }

    /// `cliLti`.
    pub fn cli_lti(&self, v: &CliVal) -> Option<u64> {
        match v {
            CliVal::Lti(n) => Some(*n),
            CliVal::Alias(a) => al_get(&self.aliases, a),
            _ => None,
        }
    }

    /// `cliRemove`: `smem --remove`.
    pub fn cli_remove(&mut self, r: &CliVal, attrs: &[(Sym, Vec<CliVal>)], agent_sym: &dyn Fn(&Sym) -> bool) {
        let Some(n) = self.cli_lti(r) else { return };
        if !self.ltis.contains(&n) {
            return;
        }
        let mut ch: Vec<(Sym, LVal)> = if attrs.is_empty() { vec![] } else { self.expand(n) };
        let erase = |ch: &mut Vec<(Sym, LVal)>, x: (Sym, LVal)| {
            if let Some(i) = ch.iter().position(|y| *y == x) {
                ch.remove(i);
            }
        };
        for (a, vs) in attrs {
            if !agent_sym(a) && !ch.iter().any(|x| x.0 == *a) {
                return;
            }
            if vs.is_empty() {
                ch.retain(|x| x.0 != *a);
            } else {
                for v in vs {
                    match v {
                        CliVal::Const(c) => erase(&mut ch, (a.clone(), LVal::Const(c.clone()))),
                        v => {
                            if let Some(m) = self.cli_lti(v) {
                                erase(&mut ch, (a.clone(), LVal::Lti(m)));
                            }
                        }
                    }
                }
            }
        }
        self.write(n, &ch, true, false);
    }

    /// `cliQuery`: `smem --query`.
    pub fn cli_query(&mut self, els: &[(Sym, CliVal, bool)]) {
        let bad_lti = els.iter().any(|(_, v, _)| match v {
            CliVal::Lti(_) | CliVal::Alias(_) => match self.cli_lti(v) {
                Some(m) => !self.ltis.contains(&m),
                None => true,
            },
            _ => false,
        });
        if bad_lti {
            return;
        }
        let known = |x: &Sym| self.syms.contains(x);
        let el = |a: &Sym, v: &CliVal, pos: bool| -> Option<CueEl> {
            match v {
                CliVal::Any => Some(CueEl { attr: a.clone(), kind: CueKind::Any, pos }),
                CliVal::Const(c) => Some(CueEl { attr: a.clone(), kind: CueKind::Const(c.clone()), pos }),
                v => self.cli_lti(v).map(|m| CueEl { attr: a.clone(), kind: CueKind::Lti(m), pos }),
            }
        };
        let pos_els: Vec<Option<CueEl>> = els
            .iter()
            .filter(|x| x.2)
            .map(|(a, v, _)| el(a, v, true).filter(|e| known(a) && self.weight(e) > 0))
            .collect();
        if pos_els.is_empty() || pos_els.iter().any(|x| x.is_none()) {
            return;
        }
        let neg_els: Vec<CueEl> = els
            .iter()
            .filter(|x| !x.2)
            .filter_map(|(a, v, _)| {
                el(a, v, false).filter(|e| {
                    known(a)
                        && (match &e.kind {
                            CueKind::Const(c) => known(c),
                            _ => true,
                        })
                        && self.weight(e) > 0
                })
            })
            .collect();
        let mut all: Vec<CueEl> = pos_els.into_iter().flatten().collect();
        all.extend(neg_els);
        self.naive_update(&all);
    }

    /// `clearStore`.
    pub fn clear_store(&mut self) {
        self.edges.clear();
        self.ltis.clear();
        self.counter = 0;
        self.clock = 1;
        self.syms.clear();
        self.lti_act.clear();
        self.accesses.clear();
        self.aliases.clear();
        self.acc_times.clear();
        self.history.clear();
        self.prohib.clear();
        self.prohib_rows.clear();
        self.lti_base.clear();
        self.spread = Spread::default();
    }

    /// `runOp`.
    pub fn run_op(&mut self, agent_sym: &dyn Fn(&Sym) -> bool, op: &SMemOp) {
        match op {
            SMemOp::Add(cls) => self.add_clauses(cls),
            SMemOp::Remove(r, attrs) => self.cli_remove(r, attrs, agent_sym),
            SMemOp::Query(els) => self.cli_query(els),
            SMemOp::Clear => self.clear_store(),
            SMemOp::Backup(_) | SMemOp::Init => {}
        }
    }

    /// `reopen`: the store a new agent finds in a file database with `append` on.
    pub fn reopen(stored: &SMemDB, fresh: &SMemDB) -> SMemDB {
        let m = stored.ltis.iter().copied().fold(0, u64::max);
        SMemDB {
            edges: stored.edges.clone(),
            ltis: stored.ltis.clone(),
            counter: if m > 1 { m } else { 0 },
            clock: stored.clock,
            syms: stored.syms.clone(),
            lti_act: stored.lti_act.clone(),
            accesses: stored.accesses.clone(),
            aliases: stored.aliases.clone(),
            acc_times: stored.acc_times.clone(),
            history: stored.history.clone(),
            prohib: stored.prohib.clone(),
            prohib_rows: stored.prohib_rows.clone(),
            lti_base: stored.lti_base.clone(),
            thresh: stored.thresh,
            frequency: stored.frequency,
            base_level: stored.base_level,
            spread: Spread {
                traj: stored.spread.traj.clone(),
                like: stored.spread.like.clone(),
                traj_num: stored.spread.traj_num.clone(),
                invalid: stored.spread.invalid.clone(),
                ..Spread::default()
            },
            ..fresh.clone()
        }
    }
}
