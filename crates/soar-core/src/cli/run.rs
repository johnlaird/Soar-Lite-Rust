//! `run` (Soar 9.6.6 `cli_run.cpp`, `SoarDecider::get_run_result_string`) and the decision
//! trace (trace level 1).

use super::Agent;
use crate::agent::decide::default_choose;
use crate::agent::trace::TP;
use crate::agent::Ev;

impl Agent {
    pub fn cmd_run(&mut self, argv: &[String]) -> Result<String, String> {
        let mut count: Option<i64> = None;
        let mut unit = 'd';
        for a in &argv[1..] {
            if let Some(f) = a.strip_prefix('-') {
                if f.parse::<i64>().is_ok() {
                    return Err("Count must be positive.".into());
                }
                for c in f.chars() {
                    match c {
                        'd' | 'e' | 'p' | 'o' => unit = c,
                        's' | 'u' | 'n' | 'g' => {}
                        'f' => count = None,
                        _ => return Err(format!("Invalid option: {}", a)),
                    }
                }
            } else {
                count = Some(a.parse::<i64>().map_err(|_| "Integer count expected.".to_string())?);
            }
        }
        if unit != 'd' {
            return Err(format!("Warning: 'run -{}' is not yet implemented in Soar-Lite.\n", unit));
        }
        if self.pm.is_empty() && self.built.is_none() {
            // an empty agent still runs
        }
        // `SoarDecider::before_run`: Soar's decision count starts at 1, so a run that begins
        // after only one decision counts from 0
        let start_dc = if self.st.dc > 1 { self.st.dc } else { 0 };
        let start_fc = self.st.stats.firings;
        let n = match count {
            Some(c) if c >= 0 => c as u64,
            _ => u64::MAX,
        };
        let pm = self.pm.clone();
        let input = self.input();
        self.st.events.clear();
        let mut k = 0u64;
        let was_halted = self.st.halted;
        while k < n {
            if self.st.halted || self.st.stopped {
                break;
            }
            self.step_decision(&pm, &input);
            k += 1;
            self.emit_events();
        }
        // `do_one_top_level_phase`'s reason for stopping, then the SML run's notices
        // (`AgentSML::Step`): an interrupt, then a halt (a halt from too deep a goal stack is
        // reported as a second interrupt)
        let mut tail = "";
        if self.st.halted && !was_halted {
            // (too deep a goal stack halts, but the SML run turns that into an interrupt and
            // lets the agent run on)
            let deep = self.st.goals.len() as u64 > self.st.max_goal_depth;
            self.print("\nSystem halted.\n");
            self.print("Interrupt received.");
            if deep {
                self.print("Interrupt received.");
                self.st.halted = false;
                tail = "\nRun stopped (interrupted).";
            } else {
                self.print("This Agent halted.");
                tail = "\nAn agent halted during the run.";
            }
        } else if self.st.stopped {
            self.print("Interrupt received.");
            tail = "\nRun stopped (interrupted).";
        }
        self.st.stopped = false;
        // (Soar's fresh-line test reads a column it does not keep up to date here, so the
        // newline comes whatever was printed last)
        let nl = "\n";
        let dcs = self.st.dc - start_dc;
        let fcs = self.st.stats.firings - start_fc;
        let mut r = format!("{}\n--> {}{}", nl, dcs, if dcs > 1 { " decision cycles executed. " } else { " decision cycle executed. " });
        if fcs > 0 {
            r.push_str(&format!("{}{}", fcs, if fcs > 1 { " rules fired. " } else { " rule fired. " }));
        } else {
            r.push_str("No rules fired. ");
        }
        r.push_str(tail);
        self.last_dc = self.st.dc;
        self.last_fc = self.st.stats.firings;
        Ok(r)
    }

    /// One decision: from where the last run stopped (before the apply phase, Soar's default
    /// stop phase, or at the input phase of a new agent) through the next decision phase. The
    /// phases are those of `St.cycle`, split before application.
    fn step_decision(&mut self, pm: &[crate::syntax::Production], input: &dyn Fn(u64, &[crate::sym::Wme]) -> Vec<crate::sym::Wme>) {
        use crate::agent::trace::TR_PHASES;
        let me = self.st.max_elab;
        if self.before_apply {
            self.st.tr_text(TR_PHASES, "\n--- Application Phase ---\n");
            self.st.cycle_apply(pm, &default_choose, me);
            self.before_apply = false;
            if self.st.halted || self.st.stopped {
                return;
            }
        }
        let out = self.st.output();
        let inp = input(self.st.dc, &out);
        self.st.tr_text(TR_PHASES, "\n--- Input Phase --- \n");
        self.st.tr_text(TR_PHASES, "\n--- END Input Phase --- \n");
        self.st.tr_text(TR_PHASES, "\n--- Propose Phase ---\n");
        self.st.cycle_elab(inp, pm, &default_choose, me);
        self.st.tr_text(TR_PHASES, "\n--- END Propose Phase ---\n");
        if self.st.halted || self.st.stopped {
            return;
        }
        self.st.tr_text(TR_PHASES, "\n--- Decision Phase ---\n");
        let ev0 = self.st.events.len();
        // `decide select`: the operator named, if it is in memory now
        if let Some(t) = &self.forced_name {
            self.names.sync(&self.st);
            self.st.forced = self.names.lookup(t).map(crate::sym::Sym::Id);
        }
        let had = self.st.forced.is_some();
        self.st.cycle_dec(&default_choose);
        // (the decision's working-memory changes print before its trace line)
        let tail = self.st.events.split_off(ev0);
        let (tr, rest): (Vec<Ev>, Vec<Ev>) = tail.into_iter().partition(|e| matches!(e, Ev::Tr(_)));
        self.st.events.extend(tr);
        self.st.events.extend(rest);
        self.st.tr_text(TR_PHASES, "\n--- END Decision Phase ---\n");
        if had && self.st.forced.is_none() {
            self.forced_name = None;
        }
        self.st.forced = None;
        self.before_apply = true;
    }

    /// The trace of the decisions just made (trace level 1 and up).
    fn emit_events(&mut self) {
        let evs = std::mem::take(&mut self.st.events);
        if self.trace == 0 && self.st.tflags == 0 {
            return;
        }
        self.names.sync(&self.st);
        for e in evs {
            let line = match e {
                Ev::Tr(parts) => {
                    let mut s = String::new();
                    for p in parts {
                        match p {
                            TP::L(t) => s.push_str(&t),
                            TP::S(y) => s.push_str(&self.names.sym(&y)),
                            TP::Fresh => {
                                let at0 = if s.is_empty() { self.col == 0 } else { s.ends_with('\n') };
                                if !at0 {
                                    s.push('\n');
                                }
                            }
                            TP::Prod(n) => {
                                let n = self.st.just_names.get(&n).cloned().unwrap_or(n);
                                s.push_str(&crate::sym::Sym::Str(n).to_soar());
                            }
                        }
                    }
                    self.print(&s);
                    continue;
                }
                Ev::Op { .. } | Ev::State { .. } if self.trace == 0 => continue,
                Ev::Text(t) => {
                    // (`output warnings off` silences the kernel's warnings)
                    if self.output_params.warnings || !t.starts_with("\nWarning:") {
                        self.print(&t);
                    }
                    continue;
                }
                Ev::Write(vs) => {
                    // (`output agent-writes off` silences `write`, not the functions' messages)
                    let is_msg = matches!(vs.first(), Some(crate::sym::Sym::Str(t)) if t.starts_with('\u{1}'));
                    if !self.output_params.agent_writes && !is_msg {
                        continue;
                    }
                    let mut s = String::new();
                    for v in &vs {
                        if let crate::sym::Sym::Str(t) = v {
                            if let Some(c) = t.strip_prefix('\u{2}') {
                                // (the command's printing goes to the print stream first)
                                let saved = std::mem::take(&mut self.out);
                                let r = self.execute(c);
                                self.out = saved;
                                s.push_str(&r);
                                continue;
                            }
                            if let Some(r) = t.strip_prefix('\u{1}') {
                                if self.col != 0 && s.is_empty() {
                                    s.push('\n');
                                }
                                s.push_str(r);
                                continue;
                            }
                        }
                        match v {
                            crate::sym::Sym::Str(t) => s.push_str(t),
                            crate::sym::Sym::Id(n) => s.push_str(&self.names.name(*n)),
                            x => s.push_str(&x.to_soar()),
                        }
                    }
                    self.print(&s);
                    continue;
                }
                Ev::Op { dc, level, op, name } => {
                    // (the trace format `%o %ifdef[(%v[name])]`: nothing for a nameless one)
                    let nameless = matches!(&op, crate::sym::Sym::Id(n) if name == format!("#{}", n));
                    let tail = if nameless { String::new() } else { format!("({})", name) };
                    format!("{:>6}: {}O: {} {}", dc, " ".repeat(3 * level as usize), self.names.sym(&op), tail)
                }
                Ev::State { dc, level, id, what } => {
                    format!("{:>6}: {}==>S: {} ({})", dc, " ".repeat(3 * (level as usize).saturating_sub(1)), self.names.name(id), what)
                }
            };
            self.print("\n");
            self.print(&line);
        }
    }
}
