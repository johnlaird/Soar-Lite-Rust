//! Exploration: choosing among mutually indifferent operators (Lean `Soar/Explore.lean`).

use crate::config::{ExploreCfg, Policy, Reducible, Reduction};
use crate::prefs::*;
use crate::rand::Mt;
use crate::sym::Sym;
use crate::syntax::PrefKind;

fn nil() -> Sym {
    Sym::str("nil")
}

fn tie5(ps: &[Pref], c: Vec<Sym>) -> Option<Vec<Sym>> {
    if c.len() < 2 {
        None
    } else if mutually_indifferent(ps, &c) {
        Some(c)
    } else {
        None
    }
}
fn tie4(ps: &[Pref], c: Vec<Sym>) -> Option<Vec<Sym>> {
    if c.len() < 2 { None } else { tie5(ps, after_worst(ps, &c)) }
}
fn tie3(ps: &[Pref], c2: Vec<Sym>) -> Option<Vec<Sym>> {
    let c3 = after_better_worse(ps, &c2);
    if c3.len() < 2 { None } else { tie4(ps, after_best(ps, &c3)) }
}
fn tie2(ps: &[Pref]) -> Option<Vec<Sym>> {
    let c2 = after_reject(ps);
    if c2.len() < 2 { None } else { tie3(ps, c2) }
}

/// `tieCands`: the candidates `resolve` hands to `choose`, if it does.
pub fn tie_cands(ps: &[Pref]) -> Option<Vec<Sym>> {
    if required(ps).is_empty() { tie2(ps) } else { None }
}

impl Reducible {
    /// `Reducible.reduce`.
    pub fn reduce(self, valid: impl Fn(f64) -> bool) -> Reducible {
        let v = match self.policy {
            Reduction::Exponential => {
                if self.exp_rate != 1.0 { self.value * self.exp_rate } else { self.value }
            }
            Reduction::Linear => {
                if self.value > 0.0 && self.lin_rate != 0.0 { f64::max(self.value - self.lin_rate, 0.0) } else { self.value }
            }
        };
        if valid(v) { Reducible { value: v, ..self } } else { self }
    }
}

impl ExploreCfg {
    /// `ExploreCfg.update`.
    pub fn update(self) -> ExploreCfg {
        if !self.auto_reduce {
            return self;
        }
        ExploreCfg {
            epsilon: self.epsilon.reduce(|v| (0.0..=1.0).contains(&v)),
            temperature: self.temperature.reduce(|v| v > 0.0),
            ..self
        }
    }

    /// `ExploreCfg.select`.
    pub fn select(&self, first: &dyn Fn(&[Sym]) -> Sym, ps: &[Pref], c: &[Sym], r: &mut Mt) -> Sym {
        let cv: Vec<(Sym, f64)> = c.iter().map(|o| (o.clone(), cand_value(self.avg, ps, o))).collect();
        match self.policy {
            Policy::First => first(c),
            Policy::Last => c.last().cloned().unwrap_or_else(nil),
            Policy::Softmax => pick_softmax(&cv, r),
            Policy::EpsilonGreedy => pick_epsilon_greedy(self.epsilon.value, &cv, r),
            Policy::Boltzmann => pick_boltzmann(self.temperature.value, &cv, r),
        }
    }
}

/// `candValue`.
pub fn cand_value(avg: bool, ps: &[Pref], o: &Sym) -> f64 {
    let mine: Vec<&Pref> =
        ps.iter().filter(|p| p.op == *o && (p.kind == PrefKind::NumericIndiff || p.kind == PrefKind::BinaryIndiff)).collect();
    if mine.is_empty() {
        return 0.0;
    }
    let num = |p: &Pref| -> f64 {
        let x = if p.kind == PrefKind::NumericIndiff { &p.num } else { &p.other };
        x.as_ref().and_then(|y| y.num()).unwrap_or(0.0)
    };
    let mut total = 0.0;
    for p in &mine {
        total += num(p);
    }
    if avg { total / mine.len() as f64 } else { total }
}

/// `pickRandom`.
pub fn pick_random(c: &[Sym], r: &mut Mt) -> Sym {
    let i = r.rand_int_n(c.len().saturating_sub(1) as u32);
    c.get(i as usize).cloned().unwrap_or_else(nil)
}

/// `pickCumulative`.
pub fn pick_cumulative(cv: &[(Sym, f64)], w: &dyn Fn(f64) -> Option<f64>, x: f64) -> Sym {
    let mut sum = 0.0;
    for (o, v) in cv {
        if let Some(wv) = w(*v) {
            if x <= sum + wv {
                return o.clone();
            }
            sum += wv;
        }
    }
    nil()
}

fn top_of(cv: &[(Sym, f64)]) -> f64 {
    let mut a = cv[0].1;
    for (_, v) in cv {
        if *v > a {
            a = *v;
        }
    }
    a
}

/// `pickSoftmax`.
pub fn pick_softmax(cv: &[(Sym, f64)], r: &mut Mt) -> Sym {
    let mut total = 0.0;
    for (_, v) in cv {
        if *v > 0.0 {
            total += v;
        }
    }
    if total == 0.0 {
        let c: Vec<Sym> = cv.iter().map(|x| x.0.clone()).collect();
        return pick_random(&c, r);
    }
    let u = r.rand();
    pick_cumulative(cv, &|v| if v > 0.0 { Some(v) } else { None }, u * total)
}

/// `pickGreedy`.
pub fn pick_greedy(cv: &[(Sym, f64)], r: &mut Mt) -> Sym {
    if cv.is_empty() {
        return nil();
    }
    let top = top_of(cv);
    let best: Vec<Sym> = cv.iter().filter(|x| x.1 == top).map(|x| x.0.clone()).collect();
    if best.len() == 1 { best[0].clone() } else { pick_random(&best, r) }
}

/// `pickEpsilonGreedy`.
pub fn pick_epsilon_greedy(eps: f64, cv: &[(Sym, f64)], r: &mut Mt) -> Sym {
    let u = r.rand();
    if u < eps {
        let c: Vec<Sym> = cv.iter().map(|x| x.0.clone()).collect();
        pick_random(&c, r)
    } else {
        pick_greedy(cv, r)
    }
}

/// `pickBoltzmann`.
pub fn pick_boltzmann(t: f64, cv: &[(Sym, f64)], r: &mut Mt) -> Sym {
    if cv.is_empty() {
        return nil();
    }
    let maxq = top_of(cv);
    let mut total = 0.0;
    for (_, v) in cv {
        total += ((v - maxq) / t).exp();
    }
    let u = r.rand();
    pick_cumulative(cv, &|v| Some(((v - maxq) / t).exp()), u * total)
}
