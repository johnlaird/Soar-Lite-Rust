//! Soar-RL (reinforcement_learning.cpp, exploration.cpp's RL parts), for the Soar-Rust build
//! (Cargo feature `rl`). Without the feature `rl_on` is always false, the calls in the decider
//! compile away and the kernel is Soar-Lite's.
//!
//! The port follows Soar 9.6.6: per-goal data (`rl_data`: eligibility traces, the RL rules of
//! the previous operator, discounted reward, gap and hierarchy ages), per-rule values (`ecr`,
//! `efr`, `gql`, update count, delta-bar-delta), the updates at operator selection, state
//! removal and halt, and the parameters and statistics of the `rl` command.

use super::core::*;
use super::list::NIL;
use super::sym::Sym;
use crate::sym::Sym as SSym;

/// `learning_choices` (bit 0: off-policy, bit 4: GQ(λ)).
pub const SARSA: u8 = 0x00;
pub const Q_LEARNING: u8 = 0x01;
pub const ON_POLICY_GQL: u8 = 0x10;
pub const OFF_POLICY_GQL: u8 = 0x11;
pub const OFF_POLICY: u8 = 0x01;
pub const GQL: u8 = 0x10;

/// `decay_choices`.
pub const DECAY_NORMAL: u8 = 0;
pub const DECAY_EXP: u8 = 1;
pub const DECAY_LOG: u8 = 2;
pub const DECAY_DBD: u8 = 3;

/// Soar-RL trace flag (`TRACE_RL_SYSPARAM`, `trace --rl`).
pub const TR_RL: u32 = 1 << 17;

/// `rl_param_container`.
#[derive(Clone, Debug)]
pub struct RlParams {
    pub learning: bool,
    pub discount_rate: f64,
    pub learning_rate: f64,
    pub step_size_parameter: f64,
    pub meta_learning_rate: f64,
    pub learning_policy: u8,
    pub decay_mode: u8,
    pub et_decay_rate: f64,
    pub et_tolerance: f64,
    pub temporal_extension: bool,
    pub hrl_discount: bool,
    pub temporal_discount: bool,
    pub chunk_stop: bool,
    pub meta: bool,
    pub update_log_path: String,
    /// 0 none, 1 chunks, 2 rl-chunks.
    pub apoptosis: u8,
    pub apoptosis_decay: f64,
    pub apoptosis_thresh: f64,
    pub trace: bool,
}

impl Default for RlParams {
    fn default() -> Self {
        RlParams {
            learning: false,
            discount_rate: 0.9,
            learning_rate: 0.3,
            step_size_parameter: 1.0,
            meta_learning_rate: 0.1,
            learning_policy: SARSA,
            decay_mode: DECAY_NORMAL,
            et_decay_rate: 0.0,
            et_tolerance: 0.001,
            temporal_extension: true,
            hrl_discount: false,
            temporal_discount: true,
            chunk_stop: true,
            meta: false,
            update_log_path: String::new(),
            apoptosis: 0,
            apoptosis_decay: 0.5,
            apoptosis_thresh: -2.0,
            trace: false,
        }
    }
}

/// `rl_stat_container`.
#[derive(Clone, Debug, Default)]
pub struct RlStats {
    pub update_error: f64,
    pub total_reward: f64,
    pub global_reward: f64,
}

/// `RL_Manager`'s state.
#[derive(Clone, Debug)]
pub struct Rl {
    pub p: RlParams,
    pub stats: RlStats,
    /// `rl_template_count`.
    pub template_count: i64,
    pub init_count: u64,
}

impl Default for Rl {
    fn default() -> Self {
        Rl { p: RlParams::default(), stats: RlStats::default(), template_count: 1, init_count: 0 }
    }
}

/// A rule's Soar-RL data.
#[derive(Clone, Debug)]
pub struct RlProd {
    /// `rl_rule`: one action, a numeric-indifferent preference.
    pub rule: bool,
    pub update_count: f64,
    pub ecr: f64,
    pub efr: f64,
    pub gql: f64,
    pub dbd_beta: f64,
    pub dbd_h: f64,
    pub ref_count: i64,
    /// The value the action now gives (`rl_set_rule_value` replaced the referent).
    pub value: Option<f64>,
    /// Template rules: the instantiated-condition rule text was built (`rl_template_conds`).
    pub documentation: Option<String>,
}

impl Default for RlProd {
    fn default() -> Self {
        RlProd { rule: false, update_count: 0.0, ecr: 0.0, efr: 0.0, gql: 0.0, dbd_beta: -3.0, dbd_h: 0.0, ref_count: 0, value: None, documentation: None }
    }
}

/// `rl_data` (a goal's).
#[derive(Clone, Debug)]
pub struct RlData {
    /// `eligibility_traces`: a `std::map<production*, double>`, kept sorted by rule.
    pub traces: Vec<(u32, f64)>,
    /// `prev_op_rl_rules`.
    pub prev_rules: Vec<u32>,
    /// The `^reward-link` identifier.
    pub link: Sym,
    pub previous_q: f64,
    pub reward: f64,
    pub rho: f64,
    pub gap_age: u32,
    pub hrl_age: u32,
}

impl RlData {
    pub fn new(link: Sym) -> RlData {
        RlData { traces: vec![], prev_rules: vec![], link, previous_q: 0.0, reward: 0.0, rho: 1.0, gap_age: 0, hrl_age: 0 }
    }
    fn trace_ix(&self, p: u32) -> Result<usize, usize> {
        self.traces.binary_search_by_key(&p, |t| t.0)
    }
}

/// C++ `ostream <<` of a double (6 significant digits).
fn os(x: f64) -> String {
    crate::cli::smemcli::gfmt(x, 6)
}

impl Kernel {
    /// `rl_enabled` (always false without the `rl` feature).
    #[inline]
    pub fn rl_on(&self) -> bool {
        cfg!(feature = "rl") && self.rl.p.learning
    }

    fn rl_tracing(&self) -> bool {
        self.tflags & TR_RL != 0
    }

    fn rl_data(&mut self, goal: Sym) -> &mut RlData {
        self.idm(goal).rl.as_mut().expect("goal without rl data")
    }

    /// `rl_clear_refs`.
    pub fn rl_clear_refs(&mut self, goal: Sym) {
        let Some(d) = self.idm(goal).rl.as_mut() else { return };
        let rules = std::mem::take(&mut d.prev_rules);
        for p in rules {
            self.prods[p as usize].rl.ref_count -= 1;
        }
    }

    /// `rl_add_ref`.
    fn rl_add_ref(&mut self, goal: Sym, p: u32) {
        self.rl_data(goal).prev_rules.push(p);
        self.prods[p as usize].rl.ref_count += 1;
    }

    /// `rl_reset_data` (learning turned off).
    pub fn rl_reset_data(&mut self) {
        let mut g = self.top_goal;
        while g != NIL {
            self.rl_clear_refs(g);
            if let Some(d) = self.idm(g).rl.as_mut() {
                d.traces.clear();
                d.previous_q = 0.0;
                d.reward = 0.0;
                d.rho = 1.0;
                d.gap_age = 0;
                d.hrl_age = 0;
            }
            g = self.idd(g).lower_goal;
        }
    }

    /// `rl_remove_refs_for_prod` (the rule is excised).
    pub fn rl_remove_refs_for_prod(&mut self, p: u32) {
        let mut g = self.top_state;
        while g != NIL {
            if let Some(d) = self.idm(g).rl.as_mut() {
                if let Ok(i) = d.trace_ix(p) {
                    d.traces.remove(i);
                }
                let n = d.prev_rules.iter().filter(|&&q| q == p).count() as i64;
                d.prev_rules.retain(|&q| q != p);
                self.prods[p as usize].rl.ref_count -= n;
            }
            g = self.idd(g).lower_goal;
        }
    }

    /// `rl_get_template_id`'s tracking: `rl_update_template_tracking`.
    pub fn rl_update_template_tracking(&mut self, name: &str) {
        if let Some(id) = rl_get_template_id(name) {
            if id > self.rl.template_count {
                self.rl.template_count = id + 1;
            }
        }
    }

    /// `exploration_compute_value_of_candidate`: the candidate's numeric value (sum, or mean
    /// in average mode, of its numeric and binary indifferent preferences) and whether an RL
    /// rule contributed.
    pub fn compute_value_of_candidate(&mut self, cand: u32, s: u32, default: f64) {
        if cand == NIL {
            return;
        }
        let cv = self.prefs.get(cand).value;
        let mut total = 0u32;
        let mut v = 0.0f64;
        let mut rl = false;
        for ty in [NUMERIC_INDIFFERENT, BINARY_INDIFFERENT] {
            let mut p = self.slots.get(s).prefs[ty as usize].first;
            while p != NIL {
                let x = self.prefs.get(p);
                if x.value == cv {
                    total += 1;
                    v += self.sym_number(x.referent);
                    if ty == NUMERIC_INDIFFERENT && x.inst != NIL {
                        let pr = self.insts.get(x.inst).prod;
                        if pr != NIL && self.prods[pr as usize].rl.rule {
                            rl = true;
                        }
                    }
                }
                p = x.tlink.next;
            }
        }
        if total == 0 {
            v = default;
            total = 1;
        }
        if self.explore.avg {
            v /= total as f64;
        }
        let c = self.prefs.get_mut(cand);
        c.total_prefs_for_candidate = total;
        c.numeric_value = v;
        c.rl_contribution = rl;
    }

    /// `rl_tabulate_reward_value_for_goal`.
    pub fn rl_tabulate_reward_value_for_goal(&mut self, goal: Sym) {
        let Some(d) = self.idd(goal).rl.as_ref() else { return };
        if d.prev_rules.is_empty() {
            return;
        }
        let link = d.link;
        let s = self.find_slot(link, self.pre.reward);
        let mut reward = 0.0;
        let gamma = self.rl.p.discount_rate;
        if s != NIL {
            let mut w = self.slots.get(s).wmes.first;
            while w != NIL {
                let x = self.wmes.get(w);
                if self.is_id(x.val) {
                    let t = self.find_slot(x.val, self.pre.value);
                    if t != NIL {
                        let mut y = self.slots.get(t).wmes.first;
                        while y != NIL {
                            let v = self.wmes.get(y).val;
                            if matches!(self.syms.sym(v), SSym::Int(_) | SSym::Float(_)) {
                                reward += self.sym_number(v);
                            }
                            y = self.wmes.get(y).slink.next;
                        }
                    }
                }
                w = x.slink.next;
            }
            let td = self.rl.p.temporal_discount;
            let d = self.rl_data(goal);
            let mut age = d.hrl_age;
            if td {
                age += d.gap_age;
            }
            d.reward += reward * gamma.powf(age as f64);
        }
        self.rl.stats.total_reward = reward;
        self.rl.stats.global_reward += reward;
        if goal != self.bottom_goal && self.rl.p.hrl_discount {
            self.rl_data(goal).hrl_age += 1;
        }
    }

    /// `rl_tabulate_reward_values`.
    pub fn rl_tabulate_reward_values(&mut self) {
        let mut g = self.top_goal;
        while g != NIL {
            self.rl_tabulate_reward_value_for_goal(g);
            g = self.idd(g).lower_goal;
        }
    }

    /// `rl_store_data`: the RL rules that support the selected operator.
    pub fn rl_store_data(&mut self, goal: Sym, cand: u32) {
        let op = self.prefs.get(cand).value;
        let using_gaps = self.rl.p.temporal_extension;
        let mut just_fired = 0;
        let os = self.idd(goal).operator_slot;
        let mut p = self.slots.get(os).prefs[NUMERIC_INDIFFERENT as usize].first;
        while p != NIL {
            let x = self.prefs.get(p);
            let next = x.tlink.next;
            if x.value == op && x.inst != NIL {
                let pr = self.insts.get(x.inst).prod;
                if pr != NIL && self.prods[pr as usize].rl.rule {
                    if just_fired == 0 && !self.rl_data(goal).prev_rules.is_empty() {
                        self.rl_clear_refs(goal);
                    }
                    self.rl_add_ref(goal, pr);
                    just_fired += 1;
                }
            }
            p = next;
        }
        let (nv, rho) = (self.prefs.get(cand).numeric_value, self.prefs.get(cand).rl_rho);
        if just_fired > 0 {
            let d = self.rl_data(goal);
            d.previous_q = nv;
            d.rho = rho;
        } else {
            let tracing = self.rl_tracing();
            let d = self.rl_data(goal);
            if tracing && using_gaps && d.gap_age == 0 && !d.prev_rules.is_empty() {
                let msg = format!("gap started ({})", self.id_name(goal));
                self.rl_print(msg, true);
            }
            if !using_gaps {
                if !self.rl_data(goal).prev_rules.is_empty() {
                    self.rl_clear_refs(goal);
                }
                let d = self.rl_data(goal);
                d.previous_q = nv;
                d.rho = 1.0;
            } else {
                let d = self.rl_data(goal);
                if !d.prev_rules.is_empty() {
                    d.gap_age += 1;
                }
            }
        }
    }

    fn id_name(&self, id: Sym) -> String {
        let d = self.idd(id);
        format!("{}{}", d.letter as char, d.num)
    }

    /// RL trace output (`printa` plus an XML warning or message).
    fn rl_print(&mut self, msg: String, warning: bool) {
        use crate::agent::trace::{xml_string, TP};
        let mut v = xml_string(if warning { "warning" } else { "message" }, &msg);
        v.push(TP::L(if warning { msg } else { format!("{}\n", msg) }));
        self.events.push(crate::agent::Ev::Tr(v));
    }

    /// `rl_set_rule_value`: the rule's action and its instantiations' preferences take the
    /// rule's new value.
    fn rl_set_rule_value(&mut self, p: u32) {
        let v = self.prods[p as usize].rl.ecr + self.prods[p as usize].rl.efr;
        let f = self.syms.intern(&SSym::of_float(v));
        self.prods[p as usize].rl.value = Some(v);
        if let Some(RAction::Make { referent, .. }) = self.prods[p as usize].actions.first_mut() {
            *referent = Some(RhsV::Sym(f));
        }
        let mut i = self.prods[p as usize].insts.first;
        while i != NIL {
            let mut q = self.insts.get(i).prefs.first;
            while q != NIL {
                self.prefs.get_mut(q).referent = f;
                q = self.prefs.get(q).ilink.next;
            }
            i = self.insts.get(i).plink.next;
        }
    }

    /// `rl_perform_update`.
    pub fn rl_perform_update(&mut self, op_value: f64, op_rl: bool, goal: Sym, update_efr: bool) {
        let using_gaps = self.rl.p.temporal_extension;
        if using_gaps && !op_rl {
            return;
        }
        if self.idd(goal).rl.is_none() {
            return;
        }
        if !self.rl_data(goal).prev_rules.is_empty() {
            let pr = self.rl.p.clone();
            let (alpha, eta, lambda, gamma, tolerance, theta) = (pr.learning_rate, pr.step_size_parameter, pr.et_decay_rate, pr.discount_rate, pr.et_tolerance, pr.meta_learning_rate);
            let tracing = self.rl_tracing();
            let has_lower = self.idd(goal).lower_goal != NIL;
            let gname = self.id_name(goal);
            let mut d = self.idm(goal).rl.take().unwrap();
            let mut age = d.hrl_age + 1;
            if pr.temporal_discount {
                age += d.gap_age;
            }
            let discount = gamma.powf(age as f64);
            if d.gap_age != 0 && using_gaps && tracing {
                self.rl_print(format!("gap ended ({})", gname), true);
            }
            if lambda == 0.0 {
                d.traces.clear();
            } else {
                d.traces.retain_mut(|t| {
                    t.1 *= lambda;
                    t.1 *= discount;
                    t.1 >= tolerance
                });
            }
            if pr.learning_policy & GQL != 0 {
                for t in d.traces.iter_mut() {
                    t.1 *= d.rho;
                }
            }
            let mut sum_old_ecr = 0.0;
            let mut sum_old_efr = 0.0;
            let mut dot_w_phi = 0.0;
            if !d.prev_rules.is_empty() {
                let i = if has_lower { 0.0 } else { 1.0 };
                let inc = i * (1.0 / d.prev_rules.len() as f64);
                for k in 0..d.prev_rules.len() {
                    let p = d.prev_rules[k];
                    let r = &self.prods[p as usize].rl;
                    sum_old_ecr += r.ecr;
                    sum_old_efr += r.efr;
                    match d.trace_ix(p) {
                        Ok(j) => d.traces[j].1 += inc,
                        Err(j) => d.traces.insert(j, (p, inc)),
                    }
                    dot_w_phi += self.prods[p as usize].rl.gql;
                }
            }
            let delta_t = (d.reward + discount * op_value) - (sum_old_ecr + sum_old_efr);
            let mut dot_w_e = 0.0;
            for t in &d.traces {
                dot_w_e += self.prods[t.0 as usize].rl.gql * t.1;
            }
            for &(p, e) in &d.traces {
                let r = &mut self.prods[p as usize].rl;
                let (old_ecr, old_efr, old_gql) = (r.ecr, r.efr, r.gql);
                let adjusted_alpha = match pr.decay_mode {
                    DECAY_EXP => 1.0 / (r.update_count + 1.0),
                    DECAY_LOG => 1.0 / ((r.update_count + 1.0).ln() + 1.0),
                    DECAY_DBD => {
                        r.dbd_beta = r.dbd_beta + theta * delta_t * 1.0 * r.dbd_h;
                        let a = r.dbd_beta.exp();
                        let mut decay_term = 1.0 - a * 1.0 * 1.0;
                        if decay_term < 0.0 {
                            decay_term = 0.0;
                        }
                        r.dbd_h = r.dbd_h * decay_term + a * delta_t * 1.0;
                        a
                    }
                    _ => alpha,
                };
                let delta_ecr = adjusted_alpha * e * (d.reward - sum_old_ecr);
                let delta_efr = if update_efr { adjusted_alpha * e * ((discount * op_value) - sum_old_efr) } else { 0.0 };
                let new_ecr = old_ecr + delta_ecr;
                let new_efr = old_efr + delta_efr;
                let new_combined = new_ecr + new_efr;
                let new_gql = old_gql + eta * (delta_ecr + delta_efr);
                r.update_count += 1.0;
                r.ecr = new_ecr;
                r.efr = new_efr;
                r.gql = new_gql;
                if tracing {
                    let line = format!(
                        "RL update {} {} {} {} -> {} {} {}",
                        self.prods[p as usize].name,
                        os(old_ecr),
                        os(old_efr),
                        os(old_ecr + old_efr),
                        os(new_ecr),
                        os(new_efr),
                        os(new_combined)
                    );
                    if !pr.update_log_path.is_empty() {
                        use std::io::Write;
                        if let Ok(mut f) = std::fs::OpenOptions::new().append(true).create(true).open(&pr.update_log_path) {
                            let _ = writeln!(f, "{}", line);
                        }
                    }
                    self.rl_print(line, false);
                }
            }
            // (a `std::set<production*>` of the rules to give their new values)
            let mut changed: Vec<u32> = d.traces.iter().map(|t| t.0).collect();
            if pr.learning_policy & GQL != 0 {
                let os_ = self.idd(goal).operator_slot;
                let mut q = self.slots.get(os_).prefs[NUMERIC_INDIFFERENT as usize].first;
                while q != NIL {
                    let x = self.prefs.get(q);
                    if x.inst != NIL {
                        let p = self.insts.get(x.inst).prod;
                        if p != NIL && self.prods[p as usize].rl.rule {
                            self.prods[p as usize].rl.efr -= alpha * gamma * (1.0 - lambda) * dot_w_e;
                            changed.push(p);
                        }
                    }
                    q = self.prefs.get(q).tlink.next;
                }
                for &p in &d.prev_rules {
                    self.prods[p as usize].rl.gql -= alpha * eta * dot_w_phi;
                }
            }
            changed.sort_unstable();
            changed.dedup();
            for p in changed {
                if pr.meta {
                    let r = &self.prods[p as usize].rl;
                    self.prods[p as usize].rl.documentation = Some(format!("rl-updates={};delta-bar-delta-h={};", crate::cli::smemcli::cxx_double(r.update_count, 16, false), crate::cli::smemcli::cxx_double(r.dbd_h, 16, false)));
                }
                self.rl_set_rule_value(p);
            }
            self.idm(goal).rl = Some(d);
        }
        let d = self.rl_data(goal);
        d.gap_age = 0;
        d.hrl_age = 0;
        d.reward = 0.0;
    }

    /// `rl_watkins_clear`.
    pub fn rl_watkins_clear(&mut self, goal: Sym) {
        self.rl_data(goal).traces.clear();
    }

    /// `rl_update_for_one_candidate` (decide.cpp).
    pub fn rl_update_for_one_candidate(&mut self, s: u32, consistency: bool, cand: u32) {
        if !consistency && self.rl_on() {
            self.rl_tabulate_reward_values();
            self.compute_value_of_candidate(cand, s, 0.0);
            let (v, c) = (self.prefs.get(cand).numeric_value, self.prefs.get(cand).rl_contribution);
            let goal = self.slots.get(s).id;
            self.rl_perform_update(v, c, goal, true);
        }
    }

    /// The end of a run by `halt`: each goal, bottom up, sees its reward with no next state.
    pub fn rl_halt_updates(&mut self) {
        if !self.rl_on() {
            return;
        }
        let mut g = self.bottom_goal;
        while g != NIL {
            self.rl_tabulate_reward_value_for_goal(g);
            self.rl_perform_update(0.0, true, g, true);
            g = self.idd(g).higher_goal;
        }
    }
}

/// `rl_get_template_id`: the number after the last `*` of an `rl*...*N` name.
pub fn rl_get_template_id(name: &str) -> Option<i64> {
    if name.len() < 6 || !name.starts_with("rl*") {
        return None;
    }
    let star = name.rfind('*')?;
    let id = &name[star + 1..];
    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    // (`from_string` into an int)
    id.parse::<i64>().ok().map(|x| x as i32 as i64)
}
