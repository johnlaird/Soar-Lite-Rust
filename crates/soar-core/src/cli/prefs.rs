//! `preferences` (Soar 9.6.6 `cli_preferences.cpp`): the preferences of a slot, and for a
//! state's operator slot the selection probabilities.

use super::Agent;
use crate::config::Policy;
use crate::kernel::core::*;
use crate::kernel::list::NIL;
use crate::kernel::sym::Sym as KSym;
use crate::sym::Sym;

/// `preference_name` and `preference_to_char`, by Soar's preference type number.
const KINDS: [(&str, char); NUM_PREF_TYPES] = [
    ("acceptable", '+'),
    ("require", '!'),
    ("reject", '-'),
    ("prohibit", '~'),
    ("reconsider", '@'),
    ("unary indifferent", '='),
    ("unary parallel", '&'),
    ("best", '>'),
    ("worst", '<'),
    ("binary indifferent", '='),
    ("binary parallel", '&'),
    ("better", '>'),
    ("worse", '<'),
    ("numeric indifferent", '='),
];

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
        if let Sym::Id(n) = y {
            let s = self.k.gsym(*n);
            let name = self.k.syms.find(&Sym::str("name"));
            if s != NIL && name != NIL {
                if let Some(v) = self.k.values_of(s, name) {
                    return format!("{} ({})", self.k.sname(y), v);
                }
            }
        }
        self.k.sname(y)
    }

    fn kobj_trace(&self, y: KSym) -> String {
        self.obj_trace(&self.k.ssym(y))
    }

    /// `print_preference_and_source`.
    fn pref_line(&self, p: u32, prob: Option<f64>) -> String {
        let k = &self.k;
        let x = k.prefs.get(p);
        let is_op = k.syms.sym(x.attr) == &Sym::str("operator");
        let mut o = String::from("  ");
        if is_op {
            o.push_str(&self.kobj_trace(x.value));
            o.push_str(&format!(" {} ", KINDS[x.ty as usize].1));
        } else {
            o.push_str(&format!("({} ^{} {}) ", k.sname(&k.ssym(x.id)), k.sname(&k.ssym(x.attr)), k.sname(&k.ssym(x.value))));
        }
        if pref_is_binary(x.ty) {
            o.push_str(&self.kobj_trace(x.referent));
        }
        if prob.is_some() {
            o.push_str(&format!(" = {}", g16_stripped(x.numeric_value)));
        }
        o.push_str(if x.o_supported { " :O " } else { " :I " });
        if x.level > 1 && prob.is_none() {
            o.push_str(&format!(" [level {}] ", x.level));
        }
        if let Some(pr) = prob {
            o.push_str(&format!("({:.2}%)", pr * 100.0));
        }
        o.push('\n');
        if let Some(wtt) = self.pref_src {
            o.push_str("    From ");
            if x.inst != NIL {
                o.push_str(&self.inst_text(x.inst, wtt));
            }
            o.push('\n');
        }
        o
    }

    /// `read_attribute_from_string`: the attribute symbol (NIL if it doesn't exist) and
    /// whether the identifier has a slot for it.
    fn read_attr(&self, id: KSym, t: &str) -> (KSym, bool) {
        let t = t.strip_prefix('^').unwrap_or(t);
        let a = if t.starts_with('<') && t.ends_with('>') {
            match self.read_context_id(t) {
                Ok(g) => self.k.gsym(g),
                Err(_) => return (NIL, false),
            }
        } else {
            let b = t.as_bytes();
            if b.len() > 1 && b[0].is_ascii_alphabetic() && t[1..].bytes().all(|c| c.is_ascii_digit()) {
                self.k.find_id_name(t).map(|g| self.k.gsym(g)).unwrap_or(NIL)
            } else {
                self.k.syms.find(&crate::parse::const_of(t))
            }
        };
        if a == NIL {
            return (NIL, false);
        }
        (a, self.k.find_slot(id, a) != NIL)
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
        let gs = self.k.goal_stack();
        let bottom = gs.last().map(|g| self.k.idd(*g).gnum);
        let sz_id = args.first().cloned().unwrap_or_else(|| "<s>".into());
        let id = match args.first() {
            Some(t) => if t.starts_with('<') { self.read_context_id(t).ok() } else { self.k.find_id_name(t) },
            None => bottom,
        };
        let Some(id) = id.map(|g| self.k.gsym(g)).filter(|s| *s != NIL) else {
            self.print(&format!("Could not find the id '{}'\n", sz_id));
            return Ok(String::new());
        };
        let sz_attr = args.get(1).cloned().unwrap_or_else(|| "operator".into());
        let goal = self.k.isa_goal(id);
        let mut o = String::new();
        if !goal && sz_attr == "operator" {
            // the preferences of the elements whose value is the identifier
            let mut w = self.k.all_wmes.first;
            while w != NIL {
                let x = self.k.wmes.get(w).clone();
                if x.val == id {
                    o.push_str(&format!("Support for ({}: ", x.tt));
                    o.push_str(&format!("{} ^{} {})\n", self.k.sname(&self.k.ssym(x.id)), self.k.sname(&self.k.ssym(x.attr)), self.k.sname(&self.k.ssym(x.val))));
                    if x.pref != NIL {
                        let s = self.k.find_slot(x.id, x.attr);
                        if s == NIL {
                            o.push_str("    This is an arch-wme and has no prefs.\n");
                        } else {
                            for i in 0..NUM_PREF_TYPES {
                                let first = self.k.slots.get(s).prefs[i].first;
                                let mut p = first;
                                while p != NIL {
                                    if self.k.prefs.get(p).value == id {
                                        if i == ACCEPTABLE as usize {
                                            let pr = self.probability(s, first, p);
                                            o.push_str(&self.pref_line(p, Some(pr)));
                                        } else {
                                            o.push_str(&self.pref_line(p, None));
                                        }
                                    }
                                    p = self.k.prefs.get(p).tlink.next;
                                }
                            }
                        }
                    } else {
                        o.push_str("    This is an input-wme and has no prefs.\n");
                    }
                }
                w = x.rete.next;
            }
            self.print(&o);
            return Ok(String::new());
        }
        let (attr, has_slot) = self.read_attr(id, &sz_attr);
        if !has_slot {
            if attr != NIL {
                self.print("  This is probably an io- or arch-wme and does not have preferences\n");
            } else {
                self.print(&format!("Could not find prefs for the id,attribute pair: {} {}\n", sz_id, sz_attr));
            }
            return Ok(String::new());
        }
        let s = self.k.find_slot(id, attr);
        o.push_str(&format!("\nPreferences for {} ^{}:\n", self.k.sname(&self.k.ssym(id)), self.k.sname(&self.k.ssym(attr))));
        for i in 0..NUM_PREF_TYPES {
            let mut p = self.k.slots.get(s).prefs[i].first;
            if p != NIL {
                o.push_str(&format!("\n{}s:\n", KINDS[i].0));
            }
            while p != NIL {
                o.push_str(&self.pref_line(p, None));
                p = self.k.prefs.get(p).tlink.next;
            }
        }
        if goal && sz_attr == "operator" {
            let (imp, cand) = self.k.run_preference_semantics(s, true);
            if imp == NONE_IMPASSE && cand != NIL {
                o.push_str("\nselection probabilities:\n");
                let mut p = cand;
                while p != NIL {
                    let pr = self.probability(s, cand, p);
                    o.push_str(&self.pref_line(p, Some(pr)));
                    p = self.k.prefs.get(p).next_candidate;
                }
            }
        }
        self.print(&o);
        Ok(String::new())
    }

    /// `exploration_probability_according_to_policy` (which first stores each candidate's
    /// value in its `numeric_value`).
    fn probability(&mut self, s: u32, cands: u32, sel: u32) -> f64 {
        let mut cl = vec![];
        let mut c = cands;
        while c != NIL && cl.len() < 100_000 {
            cl.push(c);
            c = self.k.prefs.get(c).next_candidate;
        }
        for &c in &cl {
            let v = self.k.candidate_value(s, c);
            self.k.prefs.get_mut(c).numeric_value = v;
        }
        let vals: Vec<f64> = cl.iter().map(|c| self.k.prefs.get(*c).numeric_value).collect();
        let selv = self.k.prefs.get(sel).numeric_value;
        let n = vals.len() as f64;
        match self.k.explore.policy {
            Policy::First => {
                if cands == sel {
                    1.0
                } else {
                    0.0
                }
            }
            Policy::Last => {
                if self.k.prefs.get(sel).next_candidate != NIL {
                    0.0
                } else {
                    1.0
                }
            }
            Policy::Softmax => {
                let tot: f64 = vals.iter().filter(|v| **v > 0.0).sum();
                if tot > 0.0 {
                    if selv > 0.0 {
                        selv / tot
                    } else {
                        0.0
                    }
                } else {
                    1.0 / n
                }
            }
            Policy::EpsilonGreedy => {
                let eps = self.k.explore.epsilon.value;
                let mut top = vals[0];
                let mut tc = 0u32;
                for &v in &vals {
                    if v > top {
                        top = v;
                        tc = 1;
                    } else if v == top {
                        tc += 1;
                    }
                }
                let mut r = eps / n;
                if selv == top {
                    r += (1.0 - eps) / tc as f64;
                }
                r
            }
            Policy::Boltzmann => {
                let t = self.k.explore.temperature.value;
                let mut maxq = vals[0];
                for &v in &vals[1..] {
                    if maxq < v {
                        maxq = v;
                    }
                }
                let mut tot = 0.0;
                let mut es = 0.0;
                for (i, &v) in vals.iter().enumerate() {
                    let e = ((v - maxq) / t).exp();
                    tot += e;
                    if cl[i] == sel {
                        es = e;
                    }
                }
                es / tot
            }
        }
    }
}
