//! The `rl` command (cli_rl.cpp), in the Soar-Rust build: Soar-RL's parameters (`--get`,
//! `--set`), statistics (`--stats`) and the summary screen.

use super::Agent;
use crate::cli::smemcli::cxx_double;
use crate::kernel::rl::*;

/// The kinds of `rl` parameters (soar_module's param classes and their predicates).
#[derive(Clone, Copy)]
enum K {
    Bool,
    /// A decimal in [0, 1].
    Unit,
    /// A decimal above 0.
    Pos,
    Choice(&'static [&'static str]),
    Str,
}

const POLICIES: &[&str] = &["sarsa", "q-learning", "on-policy-gq-lambda", "off-policy-gq-lambda"];
const DECAYS: &[&str] = &["normal", "exp", "log", "delta-bar-delta"];
const APOPTOSIS: &[&str] = &["none", "chunks", "rl-chunks"];

const PARAMS: &[(&str, K)] = &[
    ("learning", K::Bool),
    ("discount-rate", K::Unit),
    ("learning-rate", K::Unit),
    ("step-size-parameter", K::Unit),
    ("meta-learning-rate", K::Unit),
    ("learning-policy", K::Choice(POLICIES)),
    ("decay-mode", K::Choice(DECAYS)),
    ("eligibility-trace-decay-rate", K::Unit),
    ("eligibility-trace-tolerance", K::Pos),
    ("temporal-extension", K::Bool),
    ("hrl-discount", K::Bool),
    ("temporal-discount", K::Bool),
    ("chunk-stop", K::Bool),
    ("meta", K::Bool),
    ("update-log-path", K::Str),
    ("apoptosis", K::Choice(APOPTOSIS)),
    ("apoptosis-decay", K::Unit),
    ("apoptosis-thresh", K::Pos),
    ("trace", K::Bool),
];

fn onoff(b: bool) -> String {
    (if b { "on" } else { "off" }).to_string()
}

fn dec(x: f64) -> String {
    cxx_double(x, 16, false)
}

/// `from_string<double>`: the number at the start of the text (C++ `>>`), 0 if none.
fn from_string(s: &str) -> f64 {
    let s = s.trim_start();
    let mut best = 0.0;
    for (i, _) in s.char_indices().chain(std::iter::once((s.len(), ' '))) {
        if i == 0 {
            continue;
        }
        if let Ok(v) = s[..i].parse::<f64>() {
            best = v;
        }
    }
    best
}

fn choice_of(cs: &[&str], ix: u8) -> String {
    cs.get(ix as usize).unwrap_or(&"").to_string()
}

fn policy_ix(p: u8) -> u8 {
    match p {
        SARSA => 0,
        Q_LEARNING => 1,
        ON_POLICY_GQL => 2,
        _ => 3,
    }
}

impl Agent {
    /// A parameter's `get_string`.
    fn rl_get(&self, name: &str) -> Option<String> {
        let p = &self.k.rl.p;
        Some(match name {
            "learning" => onoff(p.learning),
            "discount-rate" => dec(p.discount_rate),
            "learning-rate" => dec(p.learning_rate),
            "step-size-parameter" => dec(p.step_size_parameter),
            "meta-learning-rate" => dec(p.meta_learning_rate),
            "learning-policy" => choice_of(POLICIES, policy_ix(p.learning_policy)),
            "decay-mode" => choice_of(DECAYS, p.decay_mode),
            "eligibility-trace-decay-rate" => dec(p.et_decay_rate),
            "eligibility-trace-tolerance" => dec(p.et_tolerance),
            "temporal-extension" => onoff(p.temporal_extension),
            "hrl-discount" => onoff(p.hrl_discount),
            "temporal-discount" => onoff(p.temporal_discount),
            "chunk-stop" => onoff(p.chunk_stop),
            "meta" => onoff(p.meta),
            "update-log-path" => p.update_log_path.clone(),
            "apoptosis" => choice_of(APOPTOSIS, p.apoptosis),
            "apoptosis-decay" => dec(p.apoptosis_decay),
            "apoptosis-thresh" => dec(p.apoptosis_thresh),
            "trace" => onoff(p.trace),
            _ => return None,
        })
    }

    /// `rl --set NAME VALUE`.
    fn rl_set(&mut self, name: &str, val: &str) -> Result<(), String> {
        let Some(&(_, kind)) = PARAMS.iter().find(|p| p.0 == name) else {
            return Err("Invalid setting.".into());
        };
        let bad = || Err("Invalid value for setting.".to_string());
        let x = from_string(val);
        match kind {
            K::Bool if val != "on" && val != "off" => return bad(),
            K::Unit if !(0.0..=1.0).contains(&x) => return bad(),
            K::Pos if x <= 0.0 => return bad(),
            K::Choice(cs) if !cs.contains(&val) => return bad(),
            _ => {}
        }
        // (the apoptosis settings are protected while apoptosis is on)
        if matches!(name, "apoptosis-decay" | "apoptosis-thresh") && self.k.rl.p.apoptosis != 0 {
            return Err("Failed to set value.".into());
        }
        let on = val == "on";
        let ix = |cs: &[&str]| cs.iter().position(|c| *c == val).unwrap_or(0) as u8;
        let p = &mut self.k.rl.p;
        match name {
            "learning" => {
                if on != p.learning {
                    if !on {
                        self.k.rl_reset_data();
                    }
                    self.k.rl.p.learning = on;
                }
            }
            "discount-rate" => p.discount_rate = x,
            "learning-rate" => p.learning_rate = x,
            "step-size-parameter" => p.step_size_parameter = x,
            "meta-learning-rate" => p.meta_learning_rate = x,
            "learning-policy" => p.learning_policy = [SARSA, Q_LEARNING, ON_POLICY_GQL, OFF_POLICY_GQL][ix(POLICIES) as usize],
            "decay-mode" => p.decay_mode = ix(DECAYS),
            "eligibility-trace-decay-rate" => p.et_decay_rate = x,
            "eligibility-trace-tolerance" => p.et_tolerance = x,
            "temporal-extension" => p.temporal_extension = on,
            "hrl-discount" => p.hrl_discount = on,
            "temporal-discount" => p.temporal_discount = on,
            "chunk-stop" => p.chunk_stop = on,
            "meta" => p.meta = on,
            "update-log-path" => p.update_log_path = val.to_string(),
            "apoptosis" => p.apoptosis = ix(APOPTOSIS),
            "apoptosis-decay" => p.apoptosis_decay = x,
            // (`rl_apoptosis_thresh_param::set_value` keeps the negated value)
            "apoptosis-thresh" => p.apoptosis_thresh = -x,
            "trace" => p.trace = on,
            _ => {}
        }
        Ok(())
    }

    fn rl_summary(&self) -> String {
        let g = |n: &str| self.rl_get(n).unwrap_or_default();
        let mut o = String::from("\n");
        let mut l = |s: String| {
            o.push_str(&s);
            o.push('\n');
        };
        l(format!("Soar-RL learning: {}", g("learning")));
        l(format!("temporal-extension: {}", g("temporal-extension")));
        l(String::new());
        l("Discount".into());
        l("--------".into());
        l(format!("discount-rate: {}", g("discount-rate")));
        l(String::new());
        l("Learning".into());
        l("--------".into());
        for n in ["learning-policy", "learning-rate", "hrl-discount", "step-size-parameter"] {
            l(format!("{}: {}", n, g(n)));
        }
        l(String::new());
        l("Eligibility Traces".into());
        l("------------------".into());
        for n in ["eligibility-trace-decay-rate", "eligibility-trace-tolerance"] {
            l(format!("{}: {}", n, g(n)));
        }
        l(String::new());
        l("Experimental".into());
        l("------------".into());
        for n in ["chunk-stop", "decay-mode", "meta", "meta-learning-rate", "update-log-path"] {
            l(format!("{}: {}", n, g(n)));
        }
        l(String::new());
        for n in ["apoptosis", "apoptosis-decay", "apoptosis-thresh"] {
            l(format!("{}: {}", n, g(n)));
        }
        l(String::new());
        l(format!("trace: {}", g("trace")));
        l(String::new());
        o
    }

    pub(crate) fn cmd_rl(&mut self, argv: &[String]) -> Result<String, String> {
        const OPTS: &[super::opts::Opt] = &[('g', "get", 0), ('s', "set", 0), ('t', "trace", 0), ('S', "stats", 0)];
        let (opts, rest) = super::opts::process_options(argv, OPTS)?;
        if opts.len() > 1 {
            return Err("rl takes only one option at a time.".into());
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
            return Ok(self.rl_summary());
        };
        match op {
            'g' => {
                nargs(1, 1)?;
                self.rl_get(&rest[0]).ok_or_else(|| "Invalid setting.".to_string())
            }
            's' => {
                nargs(2, 2)?;
                self.rl_set(&rest[0], &rest[1])?;
                Ok(String::new())
            }
            'S' => {
                nargs(0, 1)?;
                let st = &self.k.rl.stats;
                match rest.first().map(|s| s.as_str()) {
                    None => Ok(format!(
                        "Error from last update: {}\nTotal reward in last cycle: {}\nGlobal reward since init: {}\n",
                        dec(st.update_error),
                        dec(st.total_reward),
                        dec(st.global_reward)
                    )),
                    Some("update-error") => Ok(dec(st.update_error)),
                    Some("total-reward") => Ok(dec(st.total_reward)),
                    Some("global-reward") => Ok(dec(st.global_reward)),
                    Some(_) => Err("Invalid statistic.".into()),
                }
            }
            // (`rl --trace`: the trace graphs are not kept; an empty trace prints)
            _ => {
                nargs(0, 2)?;
                match rest.first().map(|s| s.as_str()) {
                    Some("clear") | Some("init") => Ok(String::new()),
                    a => {
                        let lvl = match (a, rest.get(1)) {
                            (Some("print"), Some(v)) => v.parse::<i64>().unwrap_or(0),
                            (Some("print"), None) | (None, _) => 1,
                            (Some(_), Some(_)) => return Err("Invalid arguments to rl -t.".into()),
                            (Some(x), None) => x.parse::<i64>().unwrap_or(0),
                        };
                        if lvl < 1 {
                            return Err("Invalid RL goal level for rl -t.".into());
                        }
                        Ok(format!("# RL Trace, Goal Level {}:\n", lvl))
                    }
                }
            }
        }
    }
}
