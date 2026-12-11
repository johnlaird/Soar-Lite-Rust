//! `soar` settings and screens (Soar 9.6.6 `cli_soar.cpp`, `decider_settings.cpp`).

use super::Agent;

/// The `soar` settings the decision cycle does not hold itself.
#[derive(Clone, Debug)]
pub struct SoarParams {
    pub max_nil_output_cycles: i64,
    pub max_dc_time: i64,
    pub max_memory_usage: i64,
    pub max_gp: i64,
    pub stop_phase: String,
    pub timers: bool,
}

impl Default for SoarParams {
    fn default() -> Self {
        SoarParams { max_nil_output_cycles: 15, max_dc_time: 0, max_memory_usage: 100000000, max_gp: 20000, stop_phase: "apply".into(), timers: true }
    }
}

const NAMES: [&str; 15] = [
    "stop-phase", "keep-all-top-oprefs", "max-gp", "max-dc-time", "max-elaborations", "max-goal-depth", "max-memory-usage",
    "max-nil-output-cycles", "tcl", "timers", "wait-snc", "init", "reset", "stop", "version",
];

fn onoff(b: bool) -> &'static str {
    if b { "on" } else { "off" }
}

impl Agent {
    fn soar_get(&self, k: &str) -> String {
        let p = &self.soar_params;
        match k {
            "stop-phase" => p.stop_phase.clone(),
            "keep-all-top-oprefs" => onoff(self.k.keep_top_oprefs).into(),
            "max-gp" => p.max_gp.to_string(),
            "max-dc-time" => p.max_dc_time.to_string(),
            "max-elaborations" => self.k.max_elaborations.to_string(),
            "max-goal-depth" => self.k.max_goal_depth.to_string(),
            "max-memory-usage" => p.max_memory_usage.to_string(),
            "max-nil-output-cycles" => p.max_nil_output_cycles.to_string(),
            "tcl" => "off".into(),
            "timers" => onoff(p.timers).into(),
            "wait-snc" => onoff(self.k.waitsnc).into(),
            _ => "on".into(),
        }
    }

    /// `soar` with no option, `soar ?`, `soar <setting>` and `soar <setting> <value>`.
    pub fn cmd_soar_settings(&mut self, argv: &[String]) -> Result<String, String> {
        let rest: Vec<&str> = argv[1..].iter().map(|s| s.as_str()).collect();
        match rest.as_slice() {
            [] => Ok(self.soar_summary()),
            [k] => {
                if *k == "?" || *k == "help" {
                    return Ok(self.soar_settings_screen());
                }
                if !NAMES.contains(k) {
                    return Err("Invalid soar sub-command.  Use 'soar ?' to see a list of valid sub-commands and settings.".into());
                }
                match *k {
                    "version" => Ok(format!("{}\nversion {}\nBuild date: {}\nMirrors Soar 9.6.6 (C version)", crate::PRODUCT, crate::VERSION, env!("SOAR_LITE_BUILD_DATE"))),
                    "stop-phase" => Ok(format!("Stop before {}", self.soar_params.stop_phase)),
                    "reset" => Ok(String::new()),
                    _ => Ok(format!("{} is {}\n", k, self.soar_get(k))),
                }
            }
            [k, v, ..] => {
                if !NAMES.contains(k) {
                    return Err("Invalid command.  Use 'soar ?' to see a list of valid settings.".into());
                }
                let v = if self.soar_valid(k, v) {
                    *v
                } else {
                    match rest.get(2) {
                        Some(w) if self.soar_valid(k, w) => *w,
                        _ => return Err("Invalid argument. Use 'soar ?' to see a list of valid settings.".into()),
                    }
                };
                self.soar_set(k, v)
            }
        }
    }

    fn soar_valid(&self, k: &str, v: &str) -> bool {
        // (Soar reads the number with `atoi`: "5x" is 5, "x" is 0; a negative count is 0)
        let int_ge = |lo: i64| lo == 0 || soar_atoi(v) >= lo;
        match k {
            "stop-phase" => ["apply", "decision", "input", "output", "propose"].contains(&v),
            "max-gp" | "max-goal-depth" | "max-memory-usage" | "max-nil-output-cycles" => int_ge(1),
            "max-dc-time" | "max-elaborations" => int_ge(0),
            _ => v == "on" || v == "off",
        }
    }

    fn soar_set(&mut self, k: &str, v: &str) -> Result<String, String> {
        let n = soar_atoi(v).max(0);
        let on = v == "on";
        Ok(match k {
            "stop-phase" => {
                self.soar_params.stop_phase = v.to_string();
                // (`KernelSML::SetStopBefore` tells the kernel's listeners)
                self.hook(super::run::RunEv::PropertyChanged);
                let ph = if v == "decision" { "decide" } else { v };
                format!("Soar will now stop before the {} phase.\n", ph)
            }
            "keep-all-top-oprefs" => {
                self.k.keep_top_oprefs = on;
                format!("Soar will now {} retain top level preferences for items that are already o-supported.\n", if on { "always" } else { "not" })
            }
            "wait-snc" => {
                self.k.waitsnc = on;
                format!("Soar will now {} when a state doesn't change.\n", if on { "wait instead of impassing" } else { "impasse" })
            }
            "timers" => {
                self.soar_params.timers = on;
                format!("Timers are now {}.\n", if on { "enabled" } else { "disabled" })
            }
            "tcl" => {
                if on {
                    return Err("Tcl mode is not available in Soar-Lite.".into());
                }
                "Tcl mode is already off.\n".into()
            }
            "max-gp" => {
                self.soar_params.max_gp = n;
                format!("The maximum number of rules gp can generate is now {}.\n", n)
            }
            "max-dc-time" => {
                self.soar_params.max_dc_time = n;
                if n > 0 {
                    format!("Soar will now interrupt decisions after {} seconds.\n", n)
                } else {
                    "Soar will no longer interrupt based on how how long a decision takes. (default)\n".into()
                }
            }
            "max-elaborations" => {
                self.k.max_elaborations = n as u64;
                format!("The maximum number of elaborations in a phase is now {}.\n", n)
            }
            "max-goal-depth" => {
                self.k.max_goal_depth = n as u64;
                format!("The maximum goal depth is now {}.\n", n)
            }
            "max-memory-usage" => {
                self.soar_params.max_memory_usage = n;
                format!("Soar will now interrupt execution if more than {} bytes of memory are used.  (This requires a special build of Soar.  See manual for more information.)\n", n)
            }
            "max-nil-output-cycles" => {
                self.soar_params.max_nil_output_cycles = n;
                format!("The maximum number of decision cycles without output before interrupting is now {}.  (used with run --output)\n", n)
            }
            _ => String::new(),
        })
    }

    fn soar_summary(&mut self) -> String {
        let j = |a: &str, b: &str| format!("{}{}{}\n", a, " ".repeat(55usize.saturating_sub(a.len() + b.len()).max(1)), b);
        // (`SoarDecider::get_enabled_module_strings`)
        let mut enabled = String::from("Core");
        let mut disabled = String::new();
        for (on, name) in [(false, "EBC"), (self.k.smem_on, "SMem"), (self.k.ep_on(), "EpMem"), (false, "SVS"), (self.k.rl_on(), "RL"), (self.k.wma_on(), "WMA"), (false, "SSA")] {
            if on {
                enabled.push_str(", ");
                enabled.push_str(name);
            } else {
                if !disabled.is_empty() {
                    disabled.push_str(", ");
                }
                disabled.push_str(name);
            }
        }
        let (enabled, disabled) = (enabled.as_str(), disabled.as_str());
        let gs: Vec<String> = self.k.goal_stack().into_iter().map(|g| self.k.sname(&self.k.ssym(g))).collect();
        let stack = if gs.len() < 4 {
            gs.join(", ")
        } else {
            let mid = if gs.len() > 4 { " ... " } else { ", " };
            format!("{}, {}{}{}, {}", gs[0], gs[1], mid, gs[gs.len() - 2], gs[gs.len() - 1])
        };
        let mut o = String::new();
        o.push_str("=======================================================\n");
        {
            // (centred in the 55-column frame, as Soar's "Soar 9.6.50 Summary")
            let title = format!("{} Summary", crate::product_version());
            let inner = 53usize.saturating_sub(title.len());
            o.push_str(&format!("-{}{}{}-\n", " ".repeat(inner - inner / 2), title, " ".repeat(inner / 2)));
        }
        o.push_str("=======================================================\n");
        o.push_str(&j("Enabled:", enabled));
        o.push_str(&j("Disabled:", disabled));
        o.push_str("-------------------------------------------------------\n");
        let nrules = self.k.prods.iter().filter(|p| !p.excised && p.ty != crate::kernel::core::ProdType::Justification).count();
        o.push_str(&j("Number of rules:", &nrules.to_string()));
        o.push_str(&j("Number of chunks:", "0"));
        o.push_str(&j("Decisions", &self.soar_dc().to_string()));
        o.push_str(&j("Elaborations", &self.k.e_cycle_count.to_string()));
        o.push_str("-------------------------------------------------------\n");
        o.push_str(&j("State stack", &stack));
        o.push_str(&j("Current number of states", &gs.len().to_string()));
        o.push_str(&j("Next phase", self.pos().name()));
        o.push_str("-------------------------------------------------------\n");
        o.push_str("\nUse 'soar ?' for a command overview or 'help soar' for the manual page.");
        o
    }

    fn soar_settings_screen(&self) -> String {
        let l = |a: &str, b: &str, c: &str| format!("{}{}{}    {}\n", a, " ".repeat(47usize.saturating_sub(a.len() + b.len()).max(1)), b, c);
        let mut o = String::new();
        o.push_str("====== Soar General Commands and Settings =====\n");
        o.push_str(&format!("{:<51}{}\n", "soar ?", "Print this help listing"));
        o.push_str(&format!("{:<51}{}\n", "soar init", "Re-initializes current state of Soar"));
        o.push_str(&format!("{:<51}{}\n", "soar stop [--self]", "Stop Soar execution"));
        o.push_str(&format!("{:<51}{}\n", "soar version", "Print version number of Soar"));
        o.push_str("----------------- Settings --------------------\n");
        let rows = [
            ("keep-all-top-oprefs", "Keep all preferences for o-supported WMEs on top state"),
            ("max-elaborations", "Maximum elaboration in a decision cycle"),
            ("max-goal-depth", "Halt if goal stack reaches this depth"),
            ("max-nil-output-cycles", "Impasse after this many nil outputs (run --out)"),
            ("max-dc-time", "Interrupt decision after this much time"),
            ("max-memory-usage", "Threshold for memory warning (see help)"),
            ("max-gp", "Maximum rules gp can generate"),
            ("stop-phase", "Phase before which Soar will stop"),
            ("tcl", "Allow Tcl code in commands"),
            ("timers", "Profile where Soar spends its time"),
            ("wait-snc", "Wait instead of impasse after state-no-change"),
        ];
        for (k, d) in rows {
            o.push_str(&l(k, &self.soar_get(k), d));
        }
        o.push_str("-----------------------------------------------\n");
        o.push_str(&format!("\n{:<51}{}\n", "To change a setting:", "soar <setting> [<value>]"));
        o.push_str(&format!("{:<51}{}\n", "For a detailed explanation of these settings:", "help soar"));
        o
    }
}

/// C's `atoi`: an optional sign and the digits that follow (0 when there are none).
pub(crate) fn soar_atoi(v: &str) -> i64 {
    let t = v.trim_start();
    let (neg, d) = match t.as_bytes().first() {
        Some(b'-') => (true, &t[1..]),
        Some(b'+') => (false, &t[1..]),
        _ => (false, t),
    };
    let n = d.bytes().take_while(|c| c.is_ascii_digit()).fold(0i64, |a, c| a.saturating_mul(10).saturating_add((c - b'0') as i64));
    if neg { -n } else { n }
}
