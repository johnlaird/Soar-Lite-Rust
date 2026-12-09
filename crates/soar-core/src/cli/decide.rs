//! `decide` (Soar 9.6.6 `cli_decide.cpp`): the exploration policy and its parameters, the
//! numeric-indifferent mode, the random seed.

use super::Agent;
use crate::config::{self, ExploreCfg, Policy, Reducible, Reduction};

/// C++ `operator<<` on a double (6 significant digits, `%g`).
pub fn g6(x: f64) -> String {
    if x == 0.0 {
        return "0".into();
    }
    let e = x.abs().log10().floor() as i32;
    let s = if !(-5..6).contains(&e) {
        let sci = format!("{:.5e}", x);
        let (m, ex) = sci.split_once('e').unwrap();
        let m = if m.contains('.') { m.trim_end_matches('0').trim_end_matches('.').to_string() } else { m.to_string() };
        let ex: i32 = ex.parse().unwrap();
        format!("{}e{}{:02}", m, if ex < 0 { '-' } else { '+' }, ex.abs())
    } else {
        let t = format!("{:.*}", (5 - e).max(0) as usize, x);
        if t.contains('.') { t.trim_end_matches('0').trim_end_matches('.').to_string() } else { t }
    };
    s
}

fn policy_name(p: Policy) -> &'static str {
    match p {
        Policy::First => "first",
        Policy::Last => "last",
        Policy::Softmax => "softmax",
        Policy::EpsilonGreedy => "epsilon-greedy",
        Policy::Boltzmann => "boltzmann",
    }
}

fn red_name(r: Reduction) -> &'static str {
    match r {
        Reduction::Exponential => "exponential",
        Reduction::Linear => "linear",
    }
}

const INVALID: &str = "Invalid parameter value.";

impl Agent {
    pub fn cmd_decide(&mut self, argv: &[String]) -> Result<String, String> {
        let a: Vec<&str> = argv.iter().map(|s| s.as_str()).collect();
        let x = self.st.explore;
        match a.get(1).copied() {
            None => Ok(self.decide_summary()),
            Some("srand" | "set-random-seed") => {
                let seed: u32 = match a.get(2) {
                    Some(s) => s.parse().unwrap_or(0),
                    None => return Ok("Random number generator seed set to new random value.\n".into()),
                };
                if a.len() > 3 {
                    return Err("Syntax: decide set-random-seed [seed]".into());
                }
                self.st.rng = crate::rand::Mt::seed(seed);
                self.settings.push(format!("srand {}", seed));
                Ok(format!("Random number generator seed set to {}\n", seed))
            }
            Some("indifferent-selection") => {
                let opts = &a[2..];
                let name = |o: &str| -> Option<char> {
                    Some(match o {
                        "-b" | "--boltzmann" => 'b',
                        "-g" | "--epsilon-greedy" => 'g',
                        "-f" | "--first" => 'f',
                        "-l" | "--last" => 'l',
                        "-x" | "--softmax" => 'x',
                        "-e" | "--epsilon" => 'e',
                        "-t" | "--temperature" => 't',
                        "-a" | "--auto-reduce" => 'a',
                        "-p" | "--reduction-policy" => 'p',
                        "-r" | "--reduction-rate" => 'r',
                        "-s" | "--stats" => 's',
                        _ => return None,
                    })
                };
                let flags: Vec<char> = opts.iter().filter(|o| o.starts_with('-')).filter_map(|o| name(o)).collect();
                if let Some(bad) = opts.iter().find(|o| o.starts_with('-') && name(o).is_none()) {
                    return Err(format!("Invalid option: {}", bad.trim_start_matches('-')));
                }
                if flags.len() > 1 {
                    return Err("indifferent-selection takes only one option at a time.".into());
                }
                let args: Vec<&str> = opts.iter().filter(|o| !o.starts_with('-')).copied().collect();
                let Some(op) = flags.first().copied() else {
                    if !args.is_empty() {
                        return Err("Too many args.".into());
                    }
                    return Ok(policy_name(x.policy).into());
                };
                let param = |w: &str| -> Option<(&Reducible, &str)> {
                    match w {
                        "epsilon" => Some((&x.epsilon, "epsilon")),
                        "temperature" => Some((&x.temperature, "temperature")),
                        _ => None,
                    }
                };
                let set = |this: &mut Agent, line: String| -> Result<String, String> {
                    this.apply_explore(&line);
                    Ok(String::new())
                };
                let line = argv.join(" ");
                match op {
                    'b' | 'g' | 'f' | 'l' | 'x' => {
                        if !args.is_empty() {
                            return Err("Too many arguments.".into());
                        }
                        let pol = match op {
                            'b' => "--boltzmann",
                            'g' => "--epsilon-greedy",
                            'f' => "--first",
                            'l' => "--last",
                            _ => "--softmax",
                        };
                        set(self, format!("decide indifferent-selection {}", pol))
                    }
                    'e' | 't' => {
                        let r = if op == 'e' { &x.epsilon } else { &x.temperature };
                        match args.first() {
                            None => Ok(g6(r.value)),
                            Some(v) => {
                                let v: f64 = v.parse().map_err(|_| INVALID.to_string())?;
                                let ok = if op == 'e' { (0.0..=1.0).contains(&v) } else { v > 0.0 };
                                if !ok {
                                    return Err(INVALID.into());
                                }
                                set(self, format!("decide indifferent-selection --{} {}", if op == 'e' { "epsilon" } else { "temperature" }, args[0]))
                            }
                        }
                    }
                    'a' => match args.first() {
                        None => Ok((if x.auto_reduce { "on" } else { "off" }).into()),
                        Some(&"on") | Some(&"off") => set(self, format!("decide indifferent-selection --auto-reduce {}", args[0])),
                        _ => Err(INVALID.into()),
                    },
                    'p' => {
                        let Some((r, pn)) = args.first().and_then(|w| param(w)) else {
                            return Err(INVALID.into());
                        };
                        match args.get(1) {
                            None => Ok(red_name(r.policy).into()),
                            Some(&"linear") | Some(&"exponential") => {
                                set(self, format!("decide indifferent-selection --reduction-policy {} {}", pn, args[1]))
                            }
                            _ => Err(INVALID.into()),
                        }
                    }
                    'r' => {
                        let Some((r, pn)) = args.first().and_then(|w| param(w)) else {
                            return Err(INVALID.into());
                        };
                        let lin = match args.get(1) {
                            Some(&"linear") => true,
                            Some(&"exponential") => false,
                            _ => return Err(INVALID.into()),
                        };
                        match args.get(2) {
                            None => Ok(g6(if lin { r.lin_rate } else { r.exp_rate })),
                            Some(v) => {
                                let v: f64 = v.parse().map_err(|_| INVALID.to_string())?;
                                let ok = if lin { v >= 0.0 } else { (0.0..=1.0).contains(&v) };
                                if !ok {
                                    return Err(INVALID.into());
                                }
                                set(self, format!("decide indifferent-selection --reduction-rate {} {} {}", pn, args[1], args[2]))
                            }
                        }
                    }
                    's' => {
                        let mut o = format!(
                            "Exploration Policy: {}\nAutomatic Policy Parameter Reduction: {}\n\n",
                            policy_name(x.policy),
                            if x.auto_reduce { "on" } else { "off" }
                        );
                        for (n, r) in [("epsilon", &x.epsilon), ("temperature", &x.temperature)] {
                            o.push_str(&format!(
                                "{}: {}\n{} Reduction Policy: {}\n{} Reduction Rate (exponential/linear): {}/{}\n\n",
                                n,
                                g6(r.value),
                                n,
                                red_name(r.policy),
                                n,
                                g6(r.exp_rate),
                                g6(r.lin_rate)
                            ));
                        }
                        let _ = line;
                        Ok(o)
                    }
                    _ => unreachable!(),
                }
            }
            Some("numeric-indifferent-mode") => {
                let opts = &a[2..];
                let mut mode: Option<bool> = None;
                for o in opts {
                    match *o {
                        "-a" | "--average" | "--avg" => mode = Some(true),
                        "-s" | "--sum" => mode = Some(false),
                        o if o.starts_with('-') => return Err(format!("Invalid option: {}", o.trim_start_matches('-'))),
                        _ => return Err("Too many arguments.".into()),
                    }
                }
                match mode {
                    None => Ok(format!(
                        "Current numeric indifferent mode: Soar will use the {} of numeric preferences.\n",
                        if x.avg { "average" } else { "sum" }
                    )),
                    Some(avg) => {
                        self.apply_explore(&format!("decide numeric-indifferent-mode {}", if avg { "--avg" } else { "--sum" }));
                        Ok(String::new())
                    }
                }
            }
            Some("predict") => {
                if a.len() != 2 {
                    return Err("predict takes no arguments.".into());
                }
                Ok(self.predict())
            }
            Some("select") => match a.len() {
                2 => Ok(match &self.forced_name {
                    Some(o) => o.clone(),
                    None => "No operator selected.".into(),
                }),
                3 => {
                    let mut t = a[2].to_string();
                    if let Some(c) = t.get(..1) {
                        t = c.to_uppercase() + &t[1..];
                    }
                    self.forced_name = Some(t);
                    Ok(format!("Operator {} will be selected.", a[2]))
                }
                _ => Err("Syntax: decide select <id>".into()),
            },
            Some("?" | "help") => Ok(self.decide_summary()),
            Some(_) => Err("Invalid decide command.  Use 'decide ?' to see a list of valid settings.".into()),
        }
    }

    /// Apply one exploration setting: to the settings a later `source` builds with, and to the
    /// agent's current exploration parameters (only the field the setting names).
    fn apply_explore(&mut self, line: &str) {
        let before = config::explore_config(&self.settings.join("\n")).0;
        self.settings.push(line.to_string());
        let after = config::explore_config(&self.settings.join("\n")).0;
        let e: &mut ExploreCfg = &mut self.st.explore;
        if before.policy != after.policy {
            e.policy = after.policy;
        }
        if before.auto_reduce != after.auto_reduce {
            e.auto_reduce = after.auto_reduce;
        }
        if before.avg != after.avg {
            e.avg = after.avg;
        }
        for (b, a, r) in [(before.epsilon, after.epsilon, &mut e.epsilon), (before.temperature, after.temperature, &mut e.temperature)] {
            if b.value != a.value {
                r.value = a.value;
            }
            if b.policy != a.policy {
                r.policy = a.policy;
            }
            if b.exp_rate != a.exp_rate {
                r.exp_rate = a.exp_rate;
            }
            if b.lin_rate != a.lin_rate {
                r.lin_rate = a.lin_rate;
            }
        }
    }

    fn decide_summary(&self) -> String {
        let x = self.st.explore;
        let line = |k: &str, v: &str| format!("{}{}{}\n", k, " ".repeat(55usize.saturating_sub(k.len() + v.len())), v);
        let mut o = String::new();
        o.push_str("=======================================================\n");
        o.push_str("                     Decide Summary\n");
        o.push_str("=======================================================\n");
        o.push_str(&line("Numeric indifference mode:", if x.avg { "avg" } else { "sum" }));
        o.push_str("-------------------------------------------------------\n");
        o.push_str(&line("Exploration Policy:", policy_name(x.policy)));
        o.push_str(&line("Automatic Policy Parameter Reduction:", if x.auto_reduce { "on" } else { "off" }));
        o.push_str(&line("Epsilon:", &format!("{:.6}", x.epsilon.value)));
        o.push_str(&line("Epsilon Reduction Policy:", red_name(x.epsilon.policy)));
        o.push_str(&line("Temperature:", &format!("{:.6}", x.temperature.value)));
        o.push_str(&line("Temperature Reduction Policy:", red_name(x.temperature.policy)));
        o.push_str("-------------------------------------------------------\n\n");
        o.push_str("Use 'decide ?' for a command overview or 'help decide' for the manual page.\n");
        o
    }
}

impl Agent {
    /// `predict_get`: what the next decision phase would choose at the first slot it decides,
    /// on a copy of the agent (so the random generator is left as it was).
    fn predict(&mut self) -> String {
        use crate::agent::decide::default_choose;
        use crate::agent::Ev;
        let mut c = self.st.clone();
        if let Some(t) = &self.forced_name {
            self.names.sync(&self.st);
            c.forced = self.names.lookup(t).map(crate::sym::Sym::Id);
        }
        let n0 = c.events.len();
        c.decide(&default_choose);
        match c.events.get(n0) {
            Some(Ev::Op { op, .. }) => {
                self.names.sync(&self.st);
                self.names.sym(op)
            }
            Some(Ev::State { what, .. }) => match what.as_str() {
                "operator tie" => "tie".into(),
                "operator conflict" => "conflict".into(),
                "operator constraint-failure" => "constraint".into(),
                _ => "none".into(),
            },
            None => "none".into(),
        }
    }
}
