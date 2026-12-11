//! The `wm activation` command (`wma`; cli_wm.cpp `ParseWMA`/`DoWMA`), in the Soar-Rust build:
//! working-memory activation's parameters, statistics, timers and element histories.

use super::Agent;
use crate::cli::smemcli::cxx_double;
use crate::kernel::wma::*;

const FORGETTING: &[&str] = &["off", "naive", "bsearch", "on"];

fn onoff(b: bool) -> String {
    (if b { "on" } else { "off" }).to_string()
}

fn dec(x: f64) -> String {
    cxx_double(x, 16, false)
}

/// `from_string`: the number at the start of the text (C++ `>>`), or None.
fn num_prefix(s: &str) -> Option<f64> {
    let s = s.trim_start();
    let mut best = None;
    for (i, _) in s.char_indices().chain(std::iter::once((s.len(), ' '))) {
        if i == 0 {
            continue;
        }
        if let Ok(v) = s[..i].parse::<f64>() {
            best = Some(v);
        }
    }
    best
}

fn int_prefix(s: &str) -> Option<i64> {
    let s = s.trim_start();
    let mut best = None;
    for (i, _) in s.char_indices().chain(std::iter::once((s.len(), ' '))) {
        if i == 0 {
            continue;
        }
        if let Ok(v) = s[..i].parse::<i64>() {
            best = Some(v);
        }
    }
    best
}

impl Agent {
    /// A parameter's `get_string`.
    fn wma_get(&self, name: &str) -> Option<String> {
        let p = &self.k.wma.p;
        Some(match name {
            "activation" => onoff(p.activation),
            "decay-rate" => dec(p.decay_rate),
            "decay-thresh" => dec(p.decay_thresh),
            "petrov-approx" => onoff(p.petrov_approx),
            "forgetting" => FORGETTING[p.forgetting as usize].to_string(),
            "forget-wme" => (if p.forget_wme_lti { "lti" } else { "all" }).to_string(),
            "fake-forgetting" => onoff(p.fake_forgetting),
            "timers" => (if p.timers { "one" } else { "off" }).to_string(),
            "max-pow-cache" => p.max_pow_cache.to_string(),
            _ => return None,
        })
    }

    /// `wm activation --set NAME VALUE`: validate, then set unless protected (every setting
    /// but `activation` and `timers` is protected while activation is on).
    fn wma_set(&mut self, name: &str, val: &str) -> Result<(), String> {
        if self.wma_get(name).is_none() {
            return Err("Invalid activation setting.".into());
        }
        let bad = || Err("Invalid value for activation setting.".to_string());
        let ok = match name {
            "activation" | "petrov-approx" | "fake-forgetting" => val == "on" || val == "off",
            "decay-rate" => num_prefix(val).map(|x| (0.0..=1.0).contains(&x)).unwrap_or(false),
            "decay-thresh" => num_prefix(val).map(|x| x > 0.0).unwrap_or(false),
            "forgetting" => FORGETTING.contains(&val),
            "forget-wme" => val == "all" || val == "lti",
            "timers" => val == "off" || val == "one",
            "max-pow-cache" => int_prefix(val).map(|x| x > 0).unwrap_or(false),
            _ => false,
        };
        if !ok {
            return bad();
        }
        if self.k.wma.p.activation && !matches!(name, "activation" | "timers") {
            return Err("ERROR: this parameter is protected while WMA is on.".into());
        }
        let on = val == "on";
        match name {
            "activation" => self.k.wma_set_activation(on),
            "decay-rate" => self.k.wma.p.decay_rate = -num_prefix(val).unwrap(),
            "decay-thresh" => self.k.wma.p.decay_thresh = -num_prefix(val).unwrap(),
            "petrov-approx" => self.k.wma.p.petrov_approx = on,
            "forgetting" => self.k.wma.p.forgetting = FORGETTING.iter().position(|c| *c == val).unwrap() as u8,
            "forget-wme" => self.k.wma.p.forget_wme_lti = val == "lti",
            "fake-forgetting" => self.k.wma.p.fake_forgetting = on,
            "timers" => self.k.wma.p.timers = val == "one",
            "max-pow-cache" => self.k.wma.p.max_pow_cache = int_prefix(val).unwrap(),
            _ => {}
        }
        Ok(())
    }

    fn wma_summary(&self) -> String {
        let g = |n: &str| self.wma_get(n).unwrap_or_default();
        let mut o = String::from("\n");
        let mut l = |s: String| {
            o.push_str(&s);
            o.push('\n');
        };
        l(format!("WMA activation: {}", g("activation")));
        l(String::new());
        l("Activation".into());
        l("----------".into());
        l(format!("decay-rate: {}", g("decay-rate")));
        l(format!("petrov-approx: {}", g("petrov-approx")));
        l(String::new());
        l("Forgetting".into());
        l("----------".into());
        for n in ["decay-thresh", "forgetting", "forget-wme", "fake-forgetting"] {
            l(format!("{}: {}", n, g(n)));
        }
        l(String::new());
        l("Performance".into());
        l("-----------".into());
        l(format!("timers: {}", g("timers")));
        l(format!("max-pow-cache: {}", g("max-pow-cache")));
        l(String::new());
        o
    }

    /// `wm activation ...` (argv starts with `wm activation`).
    pub(crate) fn cmd_wma(&mut self, argv: &[String]) -> Result<String, String> {
        const OPTS: &[super::opts::Opt] = &[('g', "get", 0), ('h', "history", 0), ('s', "set", 0), ('S', "stats", 0), ('t', "timers", 0)];
        let (opts, rest) = super::opts::process_options(&argv[1..], OPTS)?;
        if opts.len() > 1 {
            return Err("wm activation takes only one option at a time.".into());
        }
        let nargs = |lo: usize, hi: usize| -> Result<(), String> {
            if rest.len() < lo {
                Err("Too few arguments.".into())
            } else if rest.len() > hi {
                Err("Too many arguments.".into())
            } else {
                Ok(())
            }
        };
        let Some(&(op, _)) = opts.first() else {
            if !rest.is_empty() {
                return Err("Too many args.".into());
            }
            return Ok(self.wma_summary());
        };
        match op {
            'g' => {
                nargs(1, 1)?;
                self.wma_get(&rest[0]).ok_or_else(|| "Invalid activation setting.".to_string())
            }
            'h' => {
                nargs(1, 1)?;
                let tt = match rest[0].trim().parse::<u64>() {
                    Ok(t) if t != 0 => t,
                    _ => return Err("Invalid timetag.".into()),
                };
                Ok(self.k.wma_history_by_tt(tt).unwrap_or_default())
            }
            's' => {
                nargs(2, 2)?;
                self.wma_set(&rest[0], &rest[1])?;
                Ok(String::new())
            }
            'S' => {
                nargs(0, 1)?;
                match rest.first().map(|s| s.as_str()) {
                    None => Ok(format!("Forgotten WMEs: {}\n", self.k.wma.forgotten_wmes)),
                    Some("forgotten-wmes") => Ok(self.k.wma.forgotten_wmes.to_string()),
                    Some(_) => Err("Invalid statistic.".into()),
                }
            }
            _ => {
                nargs(0, 1)?;
                // (the timers are not kept: they read 0)
                match rest.first().map(|s| s.as_str()) {
                    None => Ok("wma_history: 0\nwma_forgetting: 0\n".into()),
                    Some("wma_history") | Some("wma_forgetting") => Ok("0".into()),
                    Some(_) => Err("Invalid timer.".into()),
                }
            }
        }
    }
}

impl crate::kernel::core::Kernel {
    /// `wm activation --history TIMETAG`: the history of the element in working memory with
    /// that timetag, if any.
    pub fn wma_history_by_tt(&self, tt: u64) -> Option<String> {
        let w = self.wme_by_tt(tt)?;
        Some(self.wma_history(w))
    }

    /// The `[activation]` `print_wme` adds for the element with this timetag.
    pub fn wma_suffix_by_tt(&self, tt: u64) -> Option<String> {
        if !self.wma_on() {
            return None;
        }
        let w = self.wme_by_tt(tt)?;
        self.wma_wme_suffix(w)
    }
}

#[allow(dead_code)]
const _: u8 = FORGET_OFF;
