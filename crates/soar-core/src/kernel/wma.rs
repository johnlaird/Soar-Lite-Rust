//! Working-memory activation (working_memory_activation.cpp), for the Soar-Rust build (Cargo
//! feature `wma`). Without the feature `wma_on` is always false and the hooks compile away.
//!
//! Soar keeps a decay element on each o-supported element (`wme::wma_decay_el`), an o-set on
//! each i-supported preference whose element was referenced (`preference::wma_o_set`) and a
//! map of pending references on a slot (`slot::wma_val_references`). Here they are side tables
//! keyed by element, preference and slot handle, so Soar-Lite's records do not grow.
//!
//! Soar orders its element sets by pointer (`std::set<wme*>`, `std::set<wma_decay_element*>`);
//! here they are ordered by timetag.

use super::core::*;
use super::fx::{FxMap, FxSet};
use super::list::{Arena, NIL};
use super::sym::Sym;
use crate::sym::Sym as SSym;
use std::collections::{BTreeMap, BTreeSet};

pub const WMA_DECAY_HISTORY: usize = 10;
pub const WMA_REFERENCES_PER_DECISION: u64 = 50;
pub const WMA_ACTIVATION_NONE: f64 = 1.0;
pub const WMA_TIME_SUM_NONE: f64 = 2.71828182845905;
pub const WMA_ACTIVATION_LOW: f64 = -1000000000.0;
pub const WMA_FORGOTTEN_CYCLE: u64 = 0;

/// `trace --wma` (`TRACE_WMA_SYSPARAM`).
pub const TR_WMA: u32 = 1 << 19;

/// `forgetting_choices` (the `on` setting is `approx`).
pub const FORGET_OFF: u8 = 0;
pub const FORGET_NAIVE: u8 = 1;
pub const FORGET_BSEARCH: u8 = 2;
pub const FORGET_APPROX: u8 = 3;

/// `wma_param_container`. `decay_rate` and `decay_thresh` are stored negated, as Soar's
/// `wma_decay_param::set_value` stores them.
#[derive(Clone, Debug)]
pub struct WmaParams {
    pub activation: bool,
    pub decay_rate: f64,
    pub decay_thresh: f64,
    pub petrov_approx: bool,
    pub forgetting: u8,
    pub forget_wme_lti: bool,
    pub fake_forgetting: bool,
    pub timers: bool,
    pub max_pow_cache: i64,
}

impl Default for WmaParams {
    fn default() -> Self {
        WmaParams {
            activation: false,
            decay_rate: -0.5,
            decay_thresh: -2.0,
            petrov_approx: false,
            forgetting: FORGET_OFF,
            forget_wme_lti: false,
            fake_forgetting: false,
            timers: false,
            max_pow_cache: 10,
        }
    }
}

/// `wma_decay_element` with its `wma_history`.
#[derive(Clone, Debug, Default)]
pub struct DecayEl {
    pub w: u32,
    pub tt: u64,
    pub just_removed: bool,
    pub just_created: bool,
    pub num_references: u64,
    /// `access_history`: (references, decision cycle).
    pub hist: [(u64, u64); WMA_DECAY_HISTORY],
    pub next_p: usize,
    pub history_ct: usize,
    pub history_references: u64,
    pub total_references: u64,
    pub first_reference: u64,
    pub forget_cycle: u64,
    /// On `wma_touched_elements`.
    pub touched: bool,
    /// The LTI its identifier stood for when it was made (`smem_wmas`), 0 if none, and the
    /// order in which decay elements were made.
    pub lti: u64,
    pub born: u64,
}

/// The activation state of `WM` (`wma_*` fields of `WM_Manager`).
#[derive(Clone, Debug, Default)]
pub struct Wma {
    pub p: WmaParams,
    pub forgotten_wmes: i64,
    pub initialized: bool,
    pub d_cycle_count: u64,
    pub power: Vec<f64>,
    pub approx: Vec<u64>,
    pub thresh_exp: f64,
    pub els: Arena<DecayEl>,
    /// Element -> its decay element.
    pub el_of: FxMap<u32, u32>,
    /// Preference -> its o-set (elements, by timetag).
    pub oset: FxMap<u32, Vec<u32>>,
    /// Slot -> references to values it has no element for yet.
    pub slot_refs: FxMap<u32, Vec<(Sym, u64)>>,
    /// `wma_touched_elements` (elements; sorted by timetag when used).
    pub touched: Vec<u32>,
    /// `wma_forget_pq`: cycle -> decay elements (by timetag).
    pub pq: BTreeMap<u64, BTreeSet<(u64, u32)>>,
    pub touched_sets: BTreeSet<u64>,
    pub born: u64,
}

#[inline]
fn hist_next(c: usize) -> usize {
    if c == WMA_DECAY_HISTORY - 1 {
        0
    } else {
        c + 1
    }
}

#[inline]
fn hist_prev(c: usize) -> usize {
    if c == 0 {
        WMA_DECAY_HISTORY - 1
    } else {
        c - 1
    }
}

impl Wma {
    /// `wma_init`.
    pub fn init(&mut self) {
        if self.initialized {
            return;
        }
        let decay_rate = self.p.decay_rate;
        let decay_thresh = self.p.decay_thresh;
        let cache_full = ((decay_thresh - (WMA_REFERENCES_PER_DECISION as f64).ln()) / decay_rate).exp();
        let cache_bound = (((self.p.max_pow_cache * 1024 * 1024) as u32) / (std::mem::size_of::<f64>() as u32)) as f64;
        let size = (if cache_full > cache_bound { cache_bound } else { cache_full }).ceil() as u32 as usize;
        self.power = vec![0.0; size.max(1)];
        for i in 1..size {
            self.power[i] = (i as f64).powf(decay_rate);
        }
        self.power.truncate(size);
        self.thresh_exp = decay_thresh.exp();
        if self.p.forgetting == FORGET_APPROX {
            self.approx = vec![0; WMA_REFERENCES_PER_DECISION as usize];
            for i in 1..WMA_REFERENCES_PER_DECISION as usize {
                self.approx[i] = ((decay_thresh - (i as f64).ln()) / decay_rate).exp().ceil() as u64;
            }
        }
        self.initialized = true;
    }

    /// `wma_deinit` (decay elements stay on their elements, as in Soar).
    pub fn deinit(&mut self) {
        if !self.initialized {
            return;
        }
        self.power.clear();
        self.approx.clear();
        for &w in &self.touched {
            if let Some(&e) = self.el_of.get(&w) {
                self.els.items[e as usize].touched = false;
            }
        }
        self.touched.clear();
        self.touched_sets.clear();
        self.pq.clear();
        self.initialized = false;
    }

    /// `wma_pow`.
    #[inline]
    fn pow(&self, diff: u64) -> f64 {
        if (diff as usize) < self.power.len() {
            self.power[diff as usize]
        } else {
            (diff as f64).powf(self.p.decay_rate)
        }
    }

    /// `wma_sum_history`.
    fn sum_history(&self, e: &DecayEl, current: u64) -> f64 {
        let mut r = 0.0;
        let mut p = e.next_p;
        let mut counter = e.history_ct;
        let mut cycle_diff: u64 = 0;
        while counter > 0 {
            p = hist_prev(p);
            cycle_diff = current.wrapping_sub(e.hist[p].1);
            r += e.hist[p].0 as f64 * self.pow(cycle_diff);
            counter -= 1;
        }
        if self.p.petrov_approx && e.total_references > e.history_references {
            let d_inv = 1.0 + self.p.decay_rate;
            let extra = (e.total_references - e.history_references) as f64;
            let tn = current.wrapping_sub(e.first_reference) as f64;
            let tk = cycle_diff as f64;
            if tn > tk {
                if d_inv.abs() < 1.0e-12 {
                    r += if tk > 0.0 { extra * (tn.ln() - tk.ln()) / (tn - tk) } else { 0.0 };
                } else {
                    r += extra * (tn.powf(d_inv) - tk.powf(d_inv)) / (d_inv * (tn - tk));
                }
            }
        }
        r
    }

    /// `wma_calculate_decay_activation`.
    pub fn decay_activation(&self, e: &DecayEl, current: u64, log_result: bool) -> f64 {
        if e.history_ct > 0 {
            let s = self.sum_history(e, current);
            if !log_result {
                return s;
            }
            if s > 0.0 {
                s.ln()
            } else {
                WMA_ACTIVATION_LOW
            }
        } else if log_result {
            WMA_ACTIVATION_LOW
        } else {
            0.0
        }
    }

    /// `wma_forgetting_estimate_cycle`.
    fn estimate_cycle(&self, e: &DecayEl, fresh_reference: bool) -> u64 {
        let mut r = self.d_cycle_count;
        if fresh_reference && self.p.forgetting == FORGET_APPROX {
            let mut to_add: u64 = 0;
            let mut p = e.next_p;
            let mut counter = e.history_ct;
            while counter > 0 {
                p = hist_prev(p);
                let cycle_diff = r.wrapping_sub(e.hist[p].1);
                let approx_ref = if e.hist[p].0 < WMA_REFERENCES_PER_DECISION { e.hist[p].0 } else { WMA_REFERENCES_PER_DECISION - 1 };
                let a = self.approx[approx_ref as usize];
                if a > cycle_diff {
                    to_add = to_add.wrapping_add(a - cycle_diff);
                }
                counter -= 1;
            }
            r = r.wrapping_add(to_add);
        }
        if r == self.d_cycle_count {
            let th = self.thresh_exp;
            let mut to_add: u64 = 1;
            let mut act = self.decay_activation(e, r.wrapping_add(to_add), false);
            if act >= th {
                while act >= th && to_add < (1u64 << 62) {
                    to_add = to_add.wrapping_mul(2);
                    act = self.decay_activation(e, r.wrapping_add(to_add), false);
                }
                let upper0 = to_add;
                let mut upper = upper0;
                let mut lower = if to_add < 4 { upper } else { to_add / 2 };
                while lower != upper {
                    let mid = (lower + upper) / 2;
                    act = self.decay_activation(e, r.wrapping_add(mid), false);
                    if act < th {
                        upper = mid;
                        if upper - lower <= 1 {
                            lower = mid;
                        }
                    } else {
                        lower = mid;
                        if upper - lower <= 1 {
                            lower = upper;
                        }
                    }
                }
                to_add = upper;
            }
            r = r.wrapping_add(to_add);
        }
        r
    }

    fn pq_add(&mut self, e: u32, cycle: u64) {
        let tt = self.els.items[e as usize].tt;
        self.els.items[e as usize].forget_cycle = cycle;
        self.pq.entry(cycle).or_default().insert((tt, e));
    }

    fn pq_remove(&mut self, e: u32) {
        let (fc, tt) = (self.els.items[e as usize].forget_cycle, self.els.items[e as usize].tt);
        if let Some(set) = self.pq.get_mut(&fc) {
            if set.remove(&(tt, e)) && set.is_empty() {
                self.touched_sets.insert(fc);
            }
        }
    }

    fn pq_move(&mut self, e: u32, cycle: u64) {
        if self.els.items[e as usize].forget_cycle != cycle {
            self.pq_remove(e);
            self.pq_add(e, cycle);
        }
    }
}

impl Kernel {
    #[inline]
    pub fn wma_on(&self) -> bool {
        cfg!(feature = "wma") && self.wma.p.activation
    }

    fn wma_trace_on(&self) -> bool {
        self.tflags & TR_WMA != 0
    }

    fn wma_print(&mut self, msg: String, warning: bool) {
        use crate::agent::trace::{xml_string, TP};
        let mut v = xml_string(if warning { "warning" } else { "message" }, &msg);
        v.push(TP::L(msg));
        self.events.push(crate::agent::Ev::Tr(v));
    }

    /// `wma_activation_param::set_value`.
    pub fn wma_set_activation(&mut self, on: bool) {
        if on != self.wma.p.activation {
            self.wma.p.activation = on;
            if on {
                self.wma.init();
            } else {
                self.wma.deinit();
            }
        }
    }

    /// `wma_should_have_decay_element`.
    fn wma_should_have_decay(&self, w: u32) -> bool {
        let p = self.wmes.get(w).pref;
        p != NIL && self.prefs.get(p).refs > 0 && self.prefs.get(p).o_supported
    }

    /// `wma_get_wme_activation`.
    pub fn wma_activation(&self, w: u32, log_result: bool) -> f64 {
        match self.wma.el_of.get(&w) {
            Some(&e) => self.wma.decay_activation(&self.wma.els.items[e as usize], self.wma.d_cycle_count, log_result),
            None => {
                if log_result {
                    WMA_ACTIVATION_NONE
                } else {
                    WMA_TIME_SUM_NONE
                }
            }
        }
    }

    /// `wma_calculate_initial_boost`.
    fn wma_initial_boost(&self, w: u32) -> u64 {
        let mut seen: FxSet<u32> = FxSet::default();
        let mut n: u64 = 0;
        let mut sum = 0.0;
        let value = self.wmes.get(w).val;
        let s = self.prefs.get(self.wmes.get(w).pref).slot;
        let mut p = self.slots.get(s).prefs[ACCEPTABLE as usize].first;
        while p != NIL {
            let x = self.prefs.get(p);
            if x.value == value && x.o_supported {
                for c in &self.insts.get(x.inst).conds {
                    if c.kind != 0 || seen.contains(&c.w) {
                        continue;
                    }
                    let cw = c.w;
                    seen.insert(cw);
                    if let Some(&e) = self.wma.el_of.get(&cw) {
                        if !self.wma.els.items[e as usize].just_created {
                            n += 1;
                            sum += self.wma_activation(cw, false);
                        }
                    } else if self.wmes.get(cw).removed {
                    } else if self.wmes.get(cw).pref != NIL {
                        if let Some(os) = self.wma.oset.get(&self.wmes.get(cw).pref) {
                            for &o in os {
                                let jc = self.wma.el_of.get(&o).map(|&e| self.wma.els.items[e as usize].just_created).unwrap_or(false);
                                if !seen.contains(&o) && !jc {
                                    n += 1;
                                    sum += self.wma_activation(o, false);
                                    seen.insert(o);
                                }
                            }
                        }
                    } else {
                        n += 1;
                        sum += self.wma_activation(cw, false);
                    }
                }
            }
            p = x.tlink.next;
        }
        if n == 0 {
            return 0;
        }
        let avg = (sum / n as f64).floor();
        if avg <= 0.0 {
            0
        } else if avg >= u64::MAX as f64 {
            u64::MAX
        } else {
            avg as u64
        }
    }

    fn wma_touch(&mut self, w: u32, e: u32, n: u64) {
        let el = &mut self.wma.els.items[e as usize];
        el.num_references = el.num_references.wrapping_add(n);
        if !el.touched {
            el.touched = true;
            self.wma.touched.push(w);
        }
    }

    /// Insert into an o-set (a set of elements ordered by timetag).
    fn wma_oset_insert(&self, os: &mut Vec<u32>, w: u32) {
        let tt = self.wmes.get(w).tt;
        match os.binary_search_by(|&x| self.wmes.get(x).tt.cmp(&tt)) {
            Ok(_) => {}
            Err(i) => os.insert(i, w),
        }
    }

    /// `wma_activate_wme`.
    pub fn wma_activate_wme(&mut self, w: u32, n: u64, mut o_set: Option<&mut Vec<u32>>, o_only: bool) {
        if self.wmes.get(w).removed {
            return;
        }
        if self.wma_should_have_decay(w) {
            let e = match self.wma.el_of.get(&w) {
                Some(&e) => e,
                None => {
                    let boost = self.wma_initial_boost(w);
                    let (id, tt) = (self.wmes.get(w).id, self.wmes.get(w).tt);
                    let lti = self.lti_id_of(id);
                    let born = self.wma.born;
                    self.wma.born += 1;
                    let e = self.wma.els.alloc(DecayEl { w, tt, just_created: true, num_references: boost, forget_cycle: u64::MAX, lti, born, ..Default::default() });
                    self.wma.el_of.insert(w, e);
                    if self.wma_trace_on() {
                        let msg = self.wma_add_msg(w);
                        self.wma_print(msg, true);
                    }
                    e
                }
            };
            match o_set.as_deref_mut() {
                Some(os) => self.wma_oset_insert(os, w),
                None => self.wma_touch(w, e, n),
            }
            self.wma_edge_update(w, n);
        } else if !o_only && self.wmes.get(w).pref != NIL && self.prefs.get(self.wmes.get(w).pref).refs > 0 {
            let p = self.wmes.get(w).pref;
            if !self.wma.oset.contains_key(&p) {
                let mut my: Vec<u32> = vec![];
                let conds: Vec<u32> = self.insts.get(self.prefs.get(p).inst).conds.iter().filter(|c| c.kind == 0).map(|c| c.w).collect();
                for cw in conds {
                    self.wma_activate_wme(cw, 0, Some(&mut my), false);
                }
                for &x in &my {
                    self.wme_add_ref(x);
                }
                self.wma.oset.insert(p, my);
            }
            let my = self.wma.oset.get(&p).cloned().unwrap_or_default();
            for x in my {
                match o_set.as_deref_mut() {
                    Some(os) => self.wma_oset_insert(os, x),
                    None => {
                        if let Some(&e) = self.wma.el_of.get(&x) {
                            self.wma_touch(x, e, n);
                        }
                    }
                }
            }
        } else if !o_only && self.wmes.get(w).pref == NIL && self.wmes.get(w).refs != 0 {
            if let Some(os) = o_set {
                self.wma_oset_insert(os, w);
            }
        }
    }

    /// The `add` trace line (Soar's `to_string` leaves the previous text for a field whose
    /// symbol is an identifier).
    fn wma_add_msg(&self, w: u32) -> String {
        let x = self.wmes.get(w);
        let d = self.idd(x.id);
        let mut msg = format!("WMA @{}: add {} {}{} ", self.d_cycle_count, x.tt, d.letter as char, d.num);
        let mut temp = d.num.to_string();
        let field = |s: Sym, temp: &mut String| match self.syms.sym(s) {
            SSym::Int(i) => *temp = i.to_string(),
            SSym::Float(b) => *temp = crate::cli::smemcli::cxx_double(f64::from_bits(*b), 6, false),
            SSym::Str(t) => *temp = t.clone().to_string(),
            _ => {}
        };
        field(x.attr, &mut temp);
        msg.push_str(&temp);
        msg.push(' ');
        field(x.val, &mut temp);
        msg.push_str(&temp);
        msg.push('\n');
        msg
    }

    /// An identifier's LTI (`id->LTI_ID`), 0 if none or not an identifier.
    pub fn lti_id_of(&self, s: Sym) -> u64 {
        if self.is_id(s) {
            self.syms.get(s).lti
        } else {
            0
        }
    }

    /// `wma_activate_wme`'s spreading edge update: a reference to an element from one LTI to
    /// another (with `spreading-edge-updating`) updates that edge and invalidates the parent's
    /// spread.
    fn wma_edge_update(&mut self, w: u32, n: u64) {
        let (id, val) = (self.wmes.get(w).id, self.wmes.get(w).val);
        let p = self.lti_id_of(id);
        if p == 0 {
            return;
        }
        let ch = self.lti_id_of(val);
        let t = self.wma.d_cycle_count;
        let Some(db) = self.smem_db.as_mut() else {
            return;
        };
        if !db.sp_edge_upd || ch == 0 {
            return;
        }
        let sp = &mut db.spread;
        match sp.edge_upd.iter_mut().find(|x| x.0 == p) {
            Some(x) => x.1.push((ch, n as f64, t)),
            None => sp.edge_upd.push((p, vec![(ch, n as f64, t)])),
        }
        if !sp.invalid.contains(&p) {
            sp.invalid.push(p);
        }
    }

    /// With `spreading-wma-source`, each source LTI's working-memory activation (`calc_spread`):
    /// over the decay elements made for elements of that LTI's identifiers, most recently made
    /// first, each history entry's references times its age to the decay rate (entries by
    /// array index from `history_ct - 1` down, as Soar reads them).
    pub fn wma_spread_sources(&self) -> FxMap<u64, f64> {
        let mut out: FxMap<u64, f64> = FxMap::default();
        if !self.wma_on() || !self.smem_db.as_ref().map(|d| d.sp_wma_source).unwrap_or(false) {
            return out;
        }
        let mut els: Vec<&DecayEl> = self.wma.el_of.values().map(|&e| &self.wma.els.items[e as usize]).filter(|e| e.lti != 0 && !e.just_removed).collect();
        els.sort_by(|a, b| b.born.cmp(&a.born));
        for e in els {
            let mut acc = *out.get(&e.lti).unwrap_or(&0.0);
            let mut c = e.history_ct;
            while c > 0 {
                let (n, dc) = e.hist[c - 1];
                let diff = self.wma.d_cycle_count.wrapping_sub(dc) as i32;
                acc += n as f64 * if diff >= 0 && (diff as usize) < self.wma.power.len() { self.wma.power[diff as usize] } else { (diff as f64).powf(self.wma.p.decay_rate) };
                c -= 1;
            }
            out.insert(e.lti, acc);
        }
        out
    }

    /// `wma_deactivate_element`.
    fn wma_deactivate_element(&mut self, e: u32) {
        if self.wma.els.items[e as usize].just_removed {
            return;
        }
        let w = self.wma.els.items[e as usize].w;
        if self.wma.els.items[e as usize].touched {
            self.wma.els.items[e as usize].touched = false;
            if let Some(i) = self.wma.touched.iter().position(|&x| x == w) {
                self.wma.touched.swap_remove(i);
            }
        }
        if self.wma.p.forgetting == FORGET_APPROX || self.wma.p.forgetting == FORGET_BSEARCH {
            self.wma.pq_remove(e);
        }
        self.wma.els.items[e as usize].just_removed = true;
    }

    /// `wma_remove_decay_element` (from `deallocate_wme`).
    pub fn wma_remove_decay_element(&mut self, w: u32) {
        let Some(e) = self.wma.el_of.remove(&w) else {
            return;
        };
        if !self.wma_on() {
            // (Soar leaves a decay element on an element freed while activation is off)
            self.wma.els.free(e);
            return;
        }
        self.wma_deactivate_element(e);
        if self.wma_trace_on() {
            let msg = format!("WMA @{}: remove {}\n", self.d_cycle_count, self.wmes.get(w).tt);
            self.wma_print(msg, true);
        }
        self.wma.els.free(e);
    }

    /// `wma_remove_pref_o_set` (from `deallocate_preference_contents`).
    pub fn wma_remove_pref_o_set(&mut self, p: u32) {
        if let Some(os) = self.wma.oset.remove(&p) {
            for w in os {
                self.wme_remove_ref(w);
            }
        }
    }

    /// `wma_activate_wmes_in_pref`.
    pub fn wma_activate_wmes_in_pref(&mut self, p: u32) {
        if self.prefs.get(p).ty != ACCEPTABLE {
            return;
        }
        let (s, v) = (self.prefs.get(p).slot, self.prefs.get(p).value);
        let mut w = self.slots.get(s).wmes.first;
        while w != NIL {
            let next = self.wmes.get(w).slink.next;
            if self.wmes.get(w).val == v {
                self.wma_activate_wme(w, 1, None, false);
            }
            w = next;
        }
    }

    /// `wma_activate_wmes_tested_in_prods`.
    pub fn wma_activate_wmes_tested_in_prods(&mut self) {
        for h in [self.ms_o_assertions, self.ms_i_assertions] {
            for m in self.ms_list(h) {
                let (tok, w) = (self.mscs.get(m).tok, self.mscs.get(m).w);
                if w != NIL {
                    self.wma_activate_wme(w, 1, None, false);
                }
                let mut t = tok;
                while t != 0 && t != NIL {
                    let tw = self.toks.get(t).w;
                    if tw != NIL {
                        self.wma_activate_wme(tw, 1, None, false);
                    }
                    t = self.toks.get(t).parent;
                }
            }
        }
    }

    /// `add_preference_to_tm`'s references for values a slot has no element for (non-context
    /// slots); `changed` is whether the slot was already marked changed.
    pub fn wma_slot_pref_added(&mut self, s: u32, p: u32, was_changed: bool) {
        if !was_changed {
            if let Some(r) = self.wma.slot_refs.get_mut(&s) {
                r.clear();
            }
        }
        let v = self.prefs.get(p).value;
        let mut w = self.slots.get(s).wmes.first;
        while w != NIL {
            if self.wmes.get(w).val == v {
                return;
            }
            w = self.wmes.get(w).slink.next;
        }
        let r = self.wma.slot_refs.entry(s).or_default();
        match r.iter_mut().find(|x| x.0 == v) {
            Some(x) => x.1 += 1,
            None => r.push((v, 1)),
        }
    }

    /// `decide_non_context_slot`: a new element takes its slot's pending references.
    pub fn wma_new_slot_wme(&mut self, s: u32, w: u32) {
        let v = self.wmes.get(w).val;
        let Some(r) = self.wma.slot_refs.get_mut(&s) else {
            return;
        };
        let Some(i) = r.iter().position(|x| x.0 == v) else {
            return;
        };
        let n = r.remove(i).1;
        if r.is_empty() {
            self.wma.slot_refs.remove(&s);
        }
        self.wma_activate_wme(w, n, None, true);
    }

    /// `wma_update_decay_histories`.
    fn wma_update_decay_histories(&mut self) {
        let current = self.wma.d_cycle_count;
        let forgetting = self.wma.p.forgetting == FORGET_APPROX || self.wma.p.forgetting == FORGET_BSEARCH;
        let mut touched = std::mem::take(&mut self.wma.touched);
        touched.sort_by_key(|&w| self.wmes.get(w).tt);
        for w in touched {
            let e = self.wma.el_of[&w];
            {
                let el = &mut self.wma.els.items[e as usize];
                el.touched = false;
                let np = el.next_p;
                el.history_references = el.history_references.wrapping_add(el.num_references.wrapping_sub(el.hist[np].0));
                el.hist[np] = (el.num_references, current);
            }
            if self.wma_trace_on() {
                let el = &self.wma.els.items[e as usize];
                let msg = format!("WMA @{}: activate {} {}\n", self.d_cycle_count, self.wmes.get(w).tt, el.num_references);
                self.wma_print(msg, true);
            }
            let jc = {
                let el = &mut self.wma.els.items[e as usize];
                if el.total_references == 0 {
                    el.first_reference = current;
                }
                if el.history_ct < WMA_DECAY_HISTORY {
                    el.history_ct += 1;
                }
                el.next_p = hist_next(el.next_p);
                el.total_references = el.total_references.wrapping_add(el.num_references);
                el.num_references = 0;
                el.just_created
            };
            if forgetting {
                let c = self.wma.estimate_cycle(&self.wma.els.items[e as usize], true);
                if jc {
                    self.wma.pq_add(e, c);
                } else {
                    self.wma.pq_move(e, c);
                }
            }
            self.wma.els.items[e as usize].just_created = false;
        }
    }

    /// `wma_forgetting_forget_wme`.
    fn wma_forget_wme(&mut self, w: u32) -> bool {
        let mut r = false;
        let fake = self.wma.p.fake_forgetting;
        let pw = self.wmes.get(w).pref;
        if pw != NIL && self.prefs.get(pw).slot != NIL {
            let v = self.wmes.get(w).val;
            let s = self.prefs.get(pw).slot;
            let mut p = self.slots.get(s).all_prefs.first;
            while p != NIL {
                let next = self.prefs.get(p).aslink.next;
                let x = self.prefs.get(p);
                if x.o_supported && x.in_tm && x.value == v && !fake {
                    self.remove_pref_from_tm(p);
                    r = true;
                }
                p = next;
            }
        }
        r
    }

    /// `wma_forgetting_update_p_queue`.
    fn wma_forgetting_update_p_queue(&mut self) -> bool {
        let mut r = false;
        if self.wma.pq.is_empty() {
            return false;
        }
        let current = self.wma.d_cycle_count;
        let th = self.wma.thresh_exp;
        let only_lti = self.wma.p.forget_wme_lti;
        let first = *self.wma.pq.keys().next().unwrap();
        if first == current {
            let set: Vec<(u64, u32)> = self.wma.pq[&first].iter().copied().collect();
            for (_, e) in set {
                // (the set is walked as it changes: an element moved to this cycle again is
                // not seen twice, one removed is skipped)
                if !self.wma.pq.get(&first).map(|s| s.contains(&(self.wma.els.items[e as usize].tt, e))).unwrap_or(false) {
                    continue;
                }
                let act = self.wma.decay_activation(&self.wma.els.items[e as usize], current, false);
                if act < th {
                    self.wma.els.items[e as usize].forget_cycle = WMA_FORGOTTEN_CYCLE;
                    let w = self.wma.els.items[e as usize].w;
                    let id = self.wmes.get(w).id;
                    if !only_lti || self.lti_id_of(id) != 0 {
                        let mut do_forget = true;
                        if only_lti {
                            'outer: for s in self.id_slots(id) {
                                let mut x = self.slots.get(s).wmes.first;
                                while x != NIL {
                                    let px = self.wmes.get(x).pref;
                                    let forgotten = self.wma.el_of.get(&x).map(|&e2| self.wma.els.items[e2 as usize].forget_cycle == WMA_FORGOTTEN_CYCLE).unwrap_or(false);
                                    if self.prefs.get(px).o_supported && !forgotten {
                                        do_forget = false;
                                        break 'outer;
                                    }
                                    x = self.wmes.get(x).slink.next;
                                }
                            }
                        }
                        if do_forget {
                            if only_lti {
                                for s in self.id_slots(id) {
                                    let mut x = self.slots.get(s).wmes.first;
                                    while x != NIL {
                                        let next = self.wmes.get(x).slink.next;
                                        if self.wma_forget_wme(x) {
                                            r = true;
                                        }
                                        x = next;
                                    }
                                }
                            } else if self.wma_forget_wme(w) {
                                r = true;
                            }
                        }
                    }
                } else {
                    let c = self.wma.estimate_cycle(&self.wma.els.items[e as usize], false);
                    self.wma.pq_move(e, c);
                }
            }
            self.wma.touched_sets.insert(first);
            if let Some(s) = self.wma.pq.get_mut(&first) {
                s.clear();
            }
        }
        let ts = std::mem::take(&mut self.wma.touched_sets);
        for c in ts {
            if self.wma.pq.get(&c).map(|s| s.is_empty()).unwrap_or(false) {
                self.wma.pq.remove(&c);
            }
        }
        r
    }

    /// `wma_forgetting_naive_sweep`.
    fn wma_forgetting_naive_sweep(&mut self) -> bool {
        let current = self.wma.d_cycle_count;
        let th = self.wma.thresh_exp;
        let only_lti = self.wma.p.forget_wme_lti;
        let mut r = false;
        let mut w = self.all_wmes.first;
        while w != NIL {
            let next = self.wmes.get(w).rete.next;
            if let Some(&e) = self.wma.el_of.get(&w) {
                let id = self.wmes.get(w).id;
                if !only_lti || self.lti_id_of(id) != 0 {
                    let el = &self.wma.els.items[e as usize];
                    if el.total_references > 0 && el.hist[hist_prev(el.next_p)].1 < current && self.wma.decay_activation(el, current, false) < th && self.wma_forget_wme(w) {
                        r = true;
                    }
                }
            }
            w = next;
        }
        r
    }

    /// `wma_go(wma_histories)`.
    pub fn wma_go_histories(&mut self) {
        self.wma_update_decay_histories();
    }

    /// `wma_go(wma_forgetting)`.
    pub fn wma_go_forgetting(&mut self) {
        let f = self.wma.p.forgetting;
        if f == FORGET_OFF {
            return;
        }
        let forgot = if f == FORGET_NAIVE { self.wma_forgetting_naive_sweep() } else { self.wma_forgetting_update_p_queue() };
        if forgot {
            if self.wma_trace_on() {
                self.wma_print("\n\nWMA: BEGIN FORGOTTEN WME LIST\n\n".into(), false);
            }
            let before = self.wme_removal_count;
            self.do_working_memory_phase();
            let diff = self.wme_removal_count - before;
            if diff > 0 {
                self.wma.forgotten_wmes += diff as i64;
            }
            if self.wma_trace_on() {
                self.wma_print("\nWMA: END FORGOTTEN WME LIST\n\n".into(), false);
            }
        }
    }

    /// `wma_get_wme_history`.
    pub fn wma_history(&self, w: u32) -> String {
        let Some(&e) = self.wma.el_of.get(&w) else {
            return "WME has no decay history".into();
        };
        let el = &self.wma.els.items[e as usize];
        let current = self.wma.d_cycle_count;
        let mut b = format!("history ({}/{}, first @ d{}):", el.history_references, el.total_references, el.first_reference);
        let mut p = el.next_p;
        let mut counter = el.history_ct;
        while counter > 0 {
            p = hist_prev(p);
            counter -= 1;
            b.push_str(&format!("\n {} @ d{} (-{})", el.hist[p].0, el.hist[p].1, current.wrapping_sub(el.hist[p].1)));
        }
        if self.wma.p.forgetting == FORGET_BSEARCH || self.wma.p.forgetting == FORGET_APPROX {
            b.push_str(&format!("\n\nconsidering WME for decay @ d{}", el.forget_cycle));
        }
        b
    }

    /// The `[activation]` that `print_wme` adds when activation is on (`%0.2g`).
    pub fn wma_wme_suffix(&self, w: u32) -> Option<String> {
        if !self.wma_on() {
            return None;
        }
        Some(format!(" [{}]", crate::cli::smemcli::gfmt(self.wma_activation(w, true), 2)))
    }
}
