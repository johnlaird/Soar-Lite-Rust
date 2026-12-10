//! `preferences` (Soar 9.6.6 `cli_preferences.cpp`): the preferences of a slot, and for a
//! state's operator slot the selection probabilities.

use super::Agent;
use crate::agent::prefmem::pref_before;
use crate::agent::PRec;
use crate::config::Policy;
use crate::explore::{cand_value, tie_cands};
use crate::prefs::{resolve, Decision};
use crate::sym::Sym;
use crate::syntax::PrefKind;

/// Soar's preference types in its order, with their names and characters.
const KINDS: [(PrefKind, &str, char); 11] = [
    (PrefKind::Acceptable, "acceptable", '+'),
    (PrefKind::Require, "require", '!'),
    (PrefKind::Reject, "reject", '-'),
    (PrefKind::Prohibit, "prohibit", '~'),
    (PrefKind::UnaryIndiff, "unary indifferent", '='),
    (PrefKind::Best, "best", '>'),
    (PrefKind::Worst, "worst", '<'),
    (PrefKind::BinaryIndiff, "binary indifferent", '='),
    (PrefKind::Better, "better", '>'),
    (PrefKind::Worse, "worse", '<'),
    (PrefKind::NumericIndiff, "numeric indifferent", '='),
];

fn kind_char(k: PrefKind) -> char {
    KINDS.iter().find(|x| x.0 == k).map(|x| x.2).unwrap_or('?')
}

fn binary(k: PrefKind) -> bool {
    matches!(k, PrefKind::BinaryIndiff | PrefKind::Better | PrefKind::Worse | PrefKind::NumericIndiff)
}

/// C's `%#.16g`, then trailing zeros of the mantissa stripped (`print_preference_and_source`).
pub fn g16_stripped(x: f64) -> String {
    let s = if x == 0.0 {
        format!("{:.15}", 0.0)
    } else {
        let e = x.abs().log10().floor() as i32;
        let sci = format!("{:.15e}", x);
        let (m, ex) = sci.split_once('e').unwrap();
        let ex: i32 = ex.parse().unwrap();
        let e = if ex != e { ex } else { e };
        if !(-4..16).contains(&e) {
            format!("{}e{}{:02}", m, if e < 0 { '-' } else { '+' }, e.abs())
        } else {
            format!("{:.*}", (15 - e).max(0) as usize, x)
        }
    };
    let (mant, exp) = match s.find('e') {
        Some(k) => (s[..k].to_string(), s[k..].to_string()),
        None => (s.clone(), String::new()),
    };
    let mant = if mant.contains('.') { mant.trim_end_matches('0').to_string() } else { format!("{}.", mant) };
    format!("{}{}", mant, exp)
}

impl Agent {
    /// `print_object_trace` with Soar's default object format, `%id %ifdefined[(%v[name])]`.
    pub fn obj_trace(&self, y: &Sym) -> String {
        match y {
            Sym::Id(n) => {
                let names: Vec<String> = self.st.wm().iter().filter(|w| w.id == *n && w.attr == Sym::str("name") && !w.acc).map(|w| self.names.sym(&w.val)).collect();
                if names.is_empty() {
                    self.names.sym(y)
                } else {
                    format!("{} ({})", self.names.sym(y), names.join(" "))
                }
            }
            _ => self.names.sym(y),
        }
    }

    fn pref_line(&self, p: &PRec, prob: Option<(f64, f64)>) -> String {
        let is_op = p.attr == Sym::str("operator");
        let mut o = String::from("  ");
        if is_op {
            o.push_str(&self.obj_trace(&p.val));
            o.push_str(&format!(" {} ", kind_char(p.kind)));
        } else {
            o.push_str(&format!("({} ^{} {}) ", self.names.name(p.id), self.names.sym(&p.attr), self.names.sym(&p.val)));
        }
        if binary(p.kind) {
            let r = if p.kind == PrefKind::NumericIndiff { p.num.clone() } else { p.r#ref.clone() };
            if let Some(r) = r {
                o.push_str(&self.obj_trace(&r));
            }
        }
        if let Some((v, _)) = prob {
            o.push_str(&format!(" = {}", g16_stripped(v)));
        }
        o.push_str(if p.osup { " :O " } else { " :I " });
        if p.level > 1 && prob.is_none() {
            o.push_str(&format!(" [level {}] ", p.level));
        }
        if let Some((_, pr)) = prob {
            o.push_str(&format!("({:.2}%)", pr * 100.0));
        }
        o.push('\n');
        if let Some(wtt) = self.pref_src {
            o.push_str("    From ");
            o.push_str(&self.inst_text(p.inst, wtt));
            o.push('\n');
        }
        o
    }

    /// `print_instantiation_with_wmes` (printing): the rule's name, then with a wme trace
    /// (1 timetags, 2 wmes) each matched element.
    fn inst_text(&self, iid: u64, wtt: u8) -> String {
        let Some(i) = self.st.inst_by_id(iid) else { return String::new() };
        let mut o = format!("{}\n", i.name);
        if wtt == 0 {
            return o;
        }
        let tts: Vec<u64> = if i.rkey.is_empty() {
            i.tts.clone()
        } else {
            match self.st.ord_cache.get(&i.name) {
                Some(e) => e.rord.iter().filter_map(|(k, _)| k.and_then(|k| i.rkey.get(k).copied())).collect(),
                None => i.rkey.clone(),
            }
        };
        for t in tts.into_iter().filter(|t| *t != 0) {
            let w = self.st.rete.wm.get(&t).cloned();
            let st = match &w {
                Some(w) => self.st.soar_tt(w, t),
                None => t,
            };
            if wtt == 1 {
                o.push_str(&format!(" {}", st));
            } else {
                match w {
                    Some(w) if self.st.id_level(w.id) > 1 => {
                        o.push(' ');
                        o.push_str(&self.wme_text(&w, st));
                    }
                    _ => o.push_str(&format!("WME with time tag {}\n", st)),
                }
            }
        }
        o
    }

    pub fn cmd_preferences(&mut self, argv: &[String]) -> Result<String, String> {
        let mut args = vec![];
        let mut src: Option<u8> = None;
        for a in &argv[1..] {
            match a.as_str() {
                "-0" | "--none" => src = None,
                "-1" | "-n" | "-N" | "--names" => src = Some(0),
                "-2" | "-t" | "--timetags" => src = Some(1),
                "-3" | "-w" | "--wmes" => src = Some(2),
                x if x.starts_with('-') => return Err(format!("Warning: 'preferences {}' is not yet implemented in Soar-Lite.\n", x)),
                _ => args.push(a.clone()),
            }
        }
        self.pref_src = src;
        self.names.sync(&self.st);
        let bottom = self.st.goals.iter().max_by_key(|g| g.level).map(|g| g.id).unwrap_or(1);
        let id = match args.first() {
            Some(t) => match if t.starts_with('<') { self.read_context_id(t).ok() } else { self.names.lookup(t) } {
                Some(n) => n,
                None => {
                    self.print(&format!("Could not find the id '{}'\n", t));
                    return Ok(String::new());
                }
            },
            None => bottom,
        };
        let attr_s = if args.is_empty() { "operator".to_string() } else { args.get(1).cloned().unwrap_or_else(|| "operator".into()) };
        let attr_s = attr_s.strip_prefix('^').unwrap_or(&attr_s).to_string();
        if !self.st.is_goal(id) && attr_s == "operator" {
            return Err("Warning: preferences for a non-state identifier are not yet implemented in Soar-Lite.\n".into());
        }
        let attr = match self.names.lookup(&attr_s) {
            Some(n) => Sym::Id(n),
            None => crate::parse::const_of(&attr_s),
        };
        let mut ps: Vec<PRec> = self.st.prefs.iter().filter(|p| p.id == id && p.attr == attr).cloned().collect();
        if ps.is_empty() && !(self.st.is_goal(id) && attr_s == "operator") {
            let name = self.names.name(id);
            if self.st.wm().iter().any(|w| w.id == id && w.attr == attr) {
                self.print("  This is probably an io- or arch-wme and does not have preferences\n");
            } else {
                self.print(&format!("Could not find prefs for the id,attribute pair: {} {}\n", name, attr_s));
            }
            return Ok(String::new());
        }
        // a slot's preference lists: highest match goal first, then most recently added first
        let mut sorted: Vec<PRec> = vec![];
        for p in ps.drain(..) {
            let k = sorted.iter().position(|q| pref_before(&p, q)).unwrap_or(sorted.len());
            sorted.insert(k, p);
        }
        let mut o = format!("\nPreferences for {} ^{}:\n", self.names.name(id), self.names.sym(&attr));
        for (k, name, _) in KINDS {
            let mine: Vec<&PRec> = sorted.iter().filter(|p| p.kind == k).collect();
            if !mine.is_empty() {
                o.push_str(&format!("\n{}s:\n", name));
                for p in mine {
                    o.push_str(&self.pref_line(p, None));
                }
            }
        }
        if self.st.is_goal(id) && attr_s == "operator" {
            let pl = self.st.prefs_for(id);
            let cands: Option<Vec<Sym>> = match resolve(|c: &[Sym]| c[0].clone(), &pl) {
                Decision::Winner(w) => Some(match tie_cands(&pl) {
                    Some(c) if c.len() > 1 && c.contains(&w) => self.st.cand_order(id, &c),
                    _ => vec![w],
                }),
                _ => None,
            };
            if let Some(cs) = cands {
                o.push_str("\nselection probabilities:\n");
                let vals: Vec<f64> = cs.iter().map(|c| cand_value(self.st.explore.avg, &pl, c)).collect();
                for (i, c) in cs.iter().enumerate() {
                    let pr = self.probability(&vals, i);
                    if let Some(p) = self.st.win_pref(id, c) {
                        o.push_str(&self.pref_line(&p, Some((vals[i], pr))));
                    }
                }
            }
        }
        self.print(&o);
        Ok(String::new())
    }

    /// `exploration_probability_according_to_policy`.
    fn probability(&self, vals: &[f64], i: usize) -> f64 {
        let n = vals.len() as f64;
        match self.st.explore.policy {
            Policy::First => {
                if i == 0 {
                    1.0
                } else {
                    0.0
                }
            }
            Policy::Last => {
                if i + 1 == vals.len() {
                    1.0
                } else {
                    0.0
                }
            }
            Policy::Softmax => {
                let tot: f64 = vals.iter().filter(|v| **v > 0.0).sum();
                if tot > 0.0 {
                    if vals[i] > 0.0 {
                        vals[i] / tot
                    } else {
                        0.0
                    }
                } else {
                    1.0 / n
                }
            }
            Policy::EpsilonGreedy => {
                let eps = self.st.explore.epsilon.value;
                let top = vals.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
                let tc = vals.iter().filter(|v| **v == top).count() as f64;
                if vals[i] == top {
                    (1.0 - eps) / tc + eps / n
                } else {
                    eps / n
                }
            }
            Policy::Boltzmann => {
                let t = self.st.explore.temperature.value;
                let top = vals.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
                let tot: f64 = vals.iter().map(|v| ((v - top) / t).exp()).sum();
                ((vals[i] - top) / t).exp() / tot
            }
        }
    }
}
