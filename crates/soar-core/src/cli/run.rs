//! `run` (Soar 9.6.6 `cli_run.cpp`, `SoarDecider::get_run_result_string`) and the decision
//! trace (trace level 1).

use super::Agent;
use crate::agent::decide::default_choose;
use crate::agent::trace::TP;
use crate::agent::decide::PhaseRun;
use crate::agent::elab::Phase;
use crate::agent::Ev;

/// The top-level phase the agent does next (Soar's `current_phase`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunPos {
    Input,
    Propose,
    Decision,
    Apply,
    Output,
}

/// What the SML kernel is told while the agent runs (`RunScheduler`, `run_soar.cpp`'s
/// callbacks): the run starts (`smlEVENT_SYSTEM_START`), a step of the scheduler begins
/// (`smlEVENT_INTERRUPT_CHECK` every `interrupt_rate` steps), a top-level phase begins or ends
/// (`smlEVENT_BEFORE_*_PHASE`, `smlEVENT_AFTER_*_PHASE`, Soar's phase numbers), an output phase
/// is over (output, the XML trace, `smlEVENT_AFTER_ALL_OUTPUT_PHASES`), the run ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunEv {
    Start,
    Interrupt,
    BeforePhase(u8),
    AfterPhase(u8),
    AfterOutput,
    /// `init-soar` reinitialized the agent (its new top state's trace is pending).
    Reinit,
    /// A kernel setting changed (`smlEVENT_SYSTEM_PROPERTY_CHANGED`: the stop phase).
    PropertyChanged,
    /// `init-soar` is about to reinitialize the agent.
    BeforeReinit,
    /// The whole system stops (`smlEVENT_SYSTEM_STOP`), after `End`.
    Stop,
    End,
}

impl RunPos {
    /// `Output_Manager::phase_to_string`.
    pub fn name(self) -> &'static str {
        match self {
            RunPos::Input => "input",
            RunPos::Propose => "propose",
            RunPos::Decision => "decision",
            RunPos::Apply => "apply",
            RunPos::Output => "output",
        }
    }

    /// The `soar stop-phase` setting.
    pub fn of_stop_phase(s: &str) -> RunPos {
        match s {
            "input" => RunPos::Input,
            "proposal" | "propose" => RunPos::Propose,
            "decision" | "decide" => RunPos::Decision,
            "output" => RunPos::Output,
            _ => RunPos::Apply,
        }
    }
}

impl Agent {
    /// Soar's decision count (`d_cycle_count`): it starts at 1 and counts at the end of each
    /// output phase; the model counts at each input phase.
    pub fn soar_dc(&self) -> u64 {
        self.st.dc + if self.pos == RunPos::Input { 1 } else { 0 }
    }

    pub fn cmd_run(&mut self, argv: &[String]) -> Result<String, String> {
        let mut count: Option<i64> = None;
        let mut unit = 'd';
        let mut unit_given = false;
        let mut it = argv[1..].iter();
        while let Some(a) = it.next() {
            // (the long forms of the options)
            let long = match a.as_str() {
                "--decision" => Some("-d"),
                "--elaboration" => Some("-e"),
                "--goal" => Some("-g"),
                "--noupdate" => Some("-n"),
                "--output" => Some("-o"),
                "--phase" => Some("-p"),
                "--self" => Some("-s"),
                "--update" => Some("-u"),
                "--interleave" => Some("-i"),
                _ => None,
            };
            let a = long.unwrap_or(a.as_str());
            if let Some(f) = a.strip_prefix('-') {
                if f.parse::<i64>().is_ok() {
                    return Err("Count must be positive.".into());
                }
                // (`--interleave` takes the step size each agent runs between the others)
                if f.contains('i') {
                    it.next();
                }
                for c in f.chars().filter(|c| *c != 'i') {
                    match c {
                        'd' | 'e' | 'p' | 'o' => {
                            unit = c;
                            unit_given = true;
                        }
                        's' | 'u' | 'n' | 'g' => {}
                        'f' => count = None,
                        _ => return Err(format!("Invalid option: {}", a)),
                    }
                }
            } else {
                count = Some(a.parse::<i64>().map_err(|_| "Integer count expected.".to_string())?);
            }
        }
        // (`DoRun`: a step size without a count runs one step; only a run without either
        // goes on forever)
        if count.is_none() && unit_given {
            count = Some(1);
        }
        // `SoarDecider::before_run`: Soar's decision count starts at 1, so a run that begins
        // after only one decision counts from 0
        let start_dc = if self.soar_dc() > 1 { self.soar_dc() } else { 0 };
        let start_fc = self.st.stats.firings;
        let n = match count {
            Some(c) if c >= 0 => c as u64,
            _ => u64::MAX,
        };
        let pm = self.pm.clone();
        let input = self.input();
        self.st.events.clear();
        let was_halted = self.st.halted;
        let stop_at = RunPos::of_stop_phase(&self.soar_params.stop_phase);
        // (`RunScheduledAgents`: a run by decisions that starts away from the stop phase counts
        // one decision less, and the run to the stop phase that ends it crosses into the next
        // cycle: from past the stop phase, a run of n reaches the stop phase n - 1 times, at
        // least once)
        let n = if unit == 'd' && count.is_some() && n > 1 && (self.pos as u8) > (stop_at as u8) { n - 1 } else { n };
        let mut k = 0u64;
        // (the run scheduler's steps: by decision, phase, elaboration or output; a run that
        // starts away from the stop phase reaches it in an extra pass without a check)
        let sched = if unit == 'd' && count.is_some() && n >= 1 && self.pos != stop_at && (self.pos as u8) < (stop_at as u8) { n - 1 } else { n };
        self.run_forever = count.is_none();
        self.sched_steps = 0;
        self.running = true;
        self.defer_out = unit != 'd' && !self.run_forever;
        // (`RunScheduler::InitializeRunCounters`: each run counts output phases without output
        // afresh)
        self.out_nil = 0;
        self.pending_out = false;
        self.hook(RunEv::Start);
        while k < n {
            if self.st.halted || self.st.stopped {
                break;
            }
            if !self.run_forever && k < sched {
                if k % self.interrupt_rate.max(1) == 0 {
                    self.hook(RunEv::Interrupt);
                }
                if self.st.stopped {
                    break;
                }
            }
            match unit {
                // (the SML scheduler runs each decision on to the stop phase)
                'd' => loop {
                    self.step_phase(&pm, &input, false);
                    if self.pos == stop_at || self.st.halted || self.st.stopped {
                        break;
                    }
                },
                'p' => self.step_phase(&pm, &input, false),
                'e' => self.step_phase(&pm, &input, true),
                _ => {
                    // (`run_generated_output_count`: output phases that changed the output link,
                    // or that reached max-nil-output-cycles without a change)
                    let target = self.out_gen + 1;
                    while self.out_gen < target && !self.st.halted && !self.st.stopped {
                        self.step_phase(&pm, &input, false);
                    }
                }
            }
            k += 1;
            self.emit_events();
            // (`TestForFiringUpdateWorldEvents` after each step; a run by phases, elaborations
            // or outputs has its agent's run end first when this was its last step)
            if self.pending_out && k < n && !self.st.halted && !self.st.stopped {
                self.pending_out = false;
                self.hook(RunEv::AfterOutput);
            }
        }
        self.emit_events();
        // `do_one_top_level_phase`'s reason for stopping, then the SML run's notices
        // (`AgentSML::Step`): an interrupt, then a halt (a halt from too deep a goal stack is
        // reported as a second interrupt)
        let mut tail = "";
        if self.st.halted && !was_halted {
            // (too deep a goal stack halts, but the SML run turns that into an interrupt and
            // lets the agent run on)
            let deep = self.st.goals.len() as u64 > self.st.max_goal_depth;
            self.print("\nSystem halted.\n");
            self.simple_xml("Interrupt received.");
            if deep {
                self.simple_xml("Interrupt received.");
                self.st.halted = false;
                tail = "\nRun stopped (interrupted).";
            } else {
                self.simple_xml("This Agent halted.");
                tail = "\nAn agent halted during the run.";
            }
        } else if self.st.halted {
            // (every later run reports the halt again)
            tail = "\nAn agent halted during the run.";
        } else if self.st.stopped {
            self.simple_xml("Interrupt received.");
            tail = "\nRun stopped (interrupted).";
        }
        self.st.stopped = false;
        self.st.stop_reason = None;
        // (`AgentSML::FireRunEvent(smlEVENT_AFTER_RUN_ENDS)` sends the XML trace)
        self.xml_flush();
        self.running = false;
        self.hook(RunEv::End);
        if self.pending_out {
            self.pending_out = false;
            self.hook(RunEv::AfterOutput);
        }
        self.defer_out = false;
        self.hook(RunEv::Stop);
        // (Soar's fresh-line test reads a column it does not keep up to date here, so the
        // newline comes whatever was printed last)
        let nl = "\n";
        let dcs = self.soar_dc() - start_dc;
        let fcs = self.st.stats.firings - start_fc;
        let mut r = format!("{}\n--> {}{}", nl, dcs, if dcs > 1 { " decision cycles executed. " } else { " decision cycle executed. " });
        if fcs > 0 {
            r.push_str(&format!("{}{}", fcs, if fcs > 1 { " rules fired. " } else { " rule fired. " }));
        } else {
            r.push_str("No rules fired. ");
        }
        r.push_str(tail);
        self.last_dc = self.soar_dc();
        self.last_fc = self.st.stats.firings;
        Ok(r)
    }

    /// One top-level phase from where the agent is (`do_one_top_level_phase`), or with
    /// `elab` one elaboration cycle of a proposal or application phase (`run -e`). The phases
    /// are those of `St.cycle`.
    fn step_phase(&mut self, pm: &[crate::syntax::Production], input: &dyn Fn(u64, &[crate::sym::Wme]) -> Vec<crate::sym::Wme>, elab: bool) {
        self.st.sample_off = true;
        let prev = self.pos;
        // (a run forever steps the scheduler phase by phase)
        if self.run_forever && self.run_hook.is_some() {
            if self.sched_steps % self.interrupt_rate.max(1) == 0 {
                self.hook(RunEv::Interrupt);
            }
            self.sched_steps += 1;
            if self.st.stopped {
                return;
            }
        }
        let starting = self.phase_run.is_none();
        if starting && self.run_hook.is_some() {
            self.hook(RunEv::BeforePhase(prev as u8));
        }
        self.step_phase_in(pm, input, elab);
        if prev == RunPos::Apply && self.pos == RunPos::Output {
            self.after_apply_phase();
        }
        // (`do_one_top_level_phase` ends by printing why the agent stopped)
        if self.st.stopped {
            if let Some(r) = self.st.stop_reason.clone() {
                self.st.events.push(crate::agent::Ev::Always(format!("\n{}\n", r)));
            }
        }
        // (`do_one_top_level_phase` ends with a sample of working memory's size)
        let nw = self.st.wm_size();
        self.st.stats.sample(nw);
        // (name what this phase made while its states are still there)
        self.names.sync(&self.st);
        if prev == RunPos::Output && self.pos == RunPos::Input {
            self.after_output_phase();
            if self.defer_out {
                self.pending_out = true;
            } else {
                self.hook(RunEv::AfterOutput);
            }
        }
        if self.pos != prev && self.run_hook.is_some() {
            self.hook(RunEv::AfterPhase(prev as u8));
        }
    }

    /// Tell the SML kernel (`run_hook`), with the trace so far printed.
    pub(crate) fn hook(&mut self, e: RunEv) {
        if let Some(mut h) = self.run_hook.take() {
            self.emit_events();
            h(self, e);
            if self.run_hook.is_none() {
                self.run_hook = Some(h);
            }
        }
    }

    fn step_phase_in(&mut self, pm: &[crate::syntax::Production], input: &dyn Fn(u64, &[crate::sym::Wme]) -> Vec<crate::sym::Wme>, elab: bool) {
        let me = self.st.max_elab;
        match self.pos {
            RunPos::Input => {
                let mut io_tr = (vec![], vec![]);
                let inp = if self.io.is_some() {
                    io_tr = self.apply_embedded_input();
                    self.cli_wmes.clone()
                } else {
                    let out = self.st.output();
                    input(self.st.dc, &out)
                };
                self.st.tr_phase("\n--- Input Phase --- \n", "input", false);
                if !io_tr.0.is_empty() || !io_tr.1.is_empty() {
                    let pre: std::collections::HashMap<crate::sym::Wme, u64> = io_tr.1.iter().cloned().collect();
                    let rems: Vec<crate::sym::Wme> = io_tr.1.into_iter().map(|x| x.0).collect();
                    self.st.tr_wm(&io_tr.0, &rems, &pre);
                }
                self.st.tr_phase("\n--- END Input Phase --- \n", "input", true);
                self.st.input_phase(inp);
                self.check_interrupts(0);
                self.pos = RunPos::Propose;
            }
            RunPos::Propose | RunPos::Apply => {
                let ph = if self.pos == RunPos::Propose { Phase::Propose } else { Phase::Apply };
                let mut pr = match self.phase_run.take() {
                    Some(mut pr) => {
                        self.st.phase_fire(pm, &mut pr, &default_choose, me);
                        pr
                    }
                    None => {
                        if ph == Phase::Propose {
                            self.st.tr_phase("\n--- Propose Phase ---\n", "propose", false);
                        } else {
                            self.st.tr_phase("\n--- Application Phase ---\n", "apply", false);
                            if self.st.halted {
                                self.pos = RunPos::Input;
                                return;
                            }
                        }
                        let mut pr: PhaseRun = self.st.phase_begin(ph);
                        self.st.phase_advance(pm, &mut pr, &default_choose, me);
                        if !pr.done {
                            self.st.phase_fire(pm, &mut pr, &default_choose, me);
                        }
                        pr
                    }
                };
                while !elab && !pr.done {
                    self.st.phase_fire(pm, &mut pr, &default_choose, me);
                }
                if !pr.done {
                    self.phase_run = Some(pr);
                    return;
                }
                self.st.phase_sample();
                if pr.cut {
                    return;
                }
                if ph == Phase::Propose {
                    self.st.tr_phase("\n--- END Propose Phase ---\n", "propose", true);
                    self.pos = RunPos::Decision;
                } else {
                    self.st.tr_phase("\n--- END Application Phase ---\n", "apply", true);
                    // (a halt or an interrupt in application skips the output phase)
                    // (after a halt or an interrupt Soar's phase is output, so its decision
                    // count does not move, and the next run starts with the output phase)
                    self.pos = RunPos::Output;
                }
            }
            RunPos::Decision => {
                self.st.tr_phase("\n--- Decision Phase ---\n", "decision", false);
                let ev0 = self.st.events.len();
                // `decide select`: the operator named, if it is in memory now
                if let Some(t) = &self.forced_name {
                    self.names.sync(&self.st);
                    self.st.forced = self.names.lookup(t).map(crate::sym::Sym::Id);
                }
                let had = self.st.forced.is_some();
                self.st.cycle_dec(&default_choose);
                self.dec_phases += 1;
                // (the decision's working-memory changes print before its trace line)
                let tail = self.st.events.split_off(ev0);
                let (tr, rest): (Vec<Ev>, Vec<Ev>) = tail.into_iter().partition(|e| matches!(e, Ev::Tr(_)));
                self.st.events.extend(tr);
                self.st.events.extend(rest);
                self.st.tr_phase("\n--- END Decision Phase ---\n", "decision", true);
                if had && self.st.forced.is_none() {
                    self.forced_name = None;
                }
                self.st.forced = None;
                self.st.wm_ev0 = self.st.events.len();
                self.check_interrupts(2);
                self.pos = RunPos::Apply;
            }
            RunPos::Output => {
                self.st.output_phase();
                // (the cycle's working-memory changes and firings, for `stats --max`)
                let (wc, fc, dc) = (self.wm_changes(), self.st.stats.firings, self.soar_dc());
                let m = &mut self.maxs;
                if wc - m.start_wm > m.wm.0 {
                    m.wm = (wc - m.start_wm, dc);
                }
                if fc - m.start_fire > m.fire.0 {
                    m.fire = (fc - m.start_fire, dc);
                }
                m.start_wm = wc;
                m.start_fire = fc;
                // (`output_link_changed`: the output link differs from the last output phase)
                // (`output_link_changed`: an element added on the output link since the last
                // output phase)
                let out = self.st.output();
                let changed = out.iter().any(|w| !self.last_out.contains(w));
                self.last_out = out;
                if changed || {
                    self.out_nil += 1;
                    self.out_nil as i64 >= self.soar_params.max_nil_output_cycles
                } {
                    self.out_nil = 0;
                    self.out_gen += 1;
                }
                self.check_interrupts(4);
                self.pos = RunPos::Input;
            }
        }
    }

    /// The `:interrupt` test for the matches a phase without rule firings made.
    fn check_interrupts(&mut self, phase: u8) {
        if self.st.int_prods.is_empty() {
            return;
        }
        let pd = self.match_set();
        self.st.cur_phase = phase;
        self.st.note_interrupts(&pd);
    }

    /// The trace of the decisions just made (trace level 1 and up).
    pub(crate) fn emit_events(&mut self) {
        let evs = std::mem::take(&mut self.st.events);
        let mut snaps: std::collections::VecDeque<crate::agent::St> = std::mem::take(&mut self.st.cmd_snaps).into();
        // (at trace 0 the kernel's warnings, markers and `write` output still print)
        let quiet = self.trace == 0 && self.st.tflags == 0;
        self.names.sync(&self.st);
        for e in evs {
            let line = match e {
                Ev::Tr(p) if quiet && !matches!(p.first(), Some(TP::XB("warning"))) => continue,
                Ev::XFlush => {
                    self.xml_flush();
                    continue;
                }
                Ev::Xml(parts) => {
                    self.xml_parts(&parts);
                    continue;
                }
                Ev::Tr(parts) => {
                    self.xml_parts(&parts);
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
                            _ => {}
                        }
                    }
                    self.print(&s);
                    continue;
                }
                Ev::Op { .. } | Ev::State { .. } if self.trace == 0 => continue,
                Ev::Always(t) => {
                    self.print(&t);
                    continue;
                }
                Ev::Text(t) => {
                    // (`output warnings off` silences the kernel's warnings)
                    if self.output_params.warnings || !t.starts_with("\nWarning:") {
                        self.print(&t);
                        if let Some(w) = t.strip_prefix("\nWarning: reached max-elaborations") {
                            self.xml.object("warning", "string", &format!("Warning: reached max-elaborations{}", w));
                        }
                    }
                    continue;
                }
                Ev::Write(vs) => {
                    let mut snap = if vs.iter().any(|v| matches!(v, crate::sym::Sym::Str(t) if t.starts_with('\u{2}'))) {
                        snaps.pop_front()
                    } else {
                        None
                    };
                    // (`output agent-writes off` silences `write`, not the functions' messages)
                    let is_msg = matches!(vs.first(), Some(crate::sym::Sym::Str(t)) if t.starts_with('\u{1}') || t.starts_with('\u{5}'));
                    if !self.output_params.agent_writes && !is_msg {
                        continue;
                    }
                    if let Some(crate::sym::Sym::Str(t)) = vs.first() {
                        if let Some(f) = t.strip_prefix('\u{4}') {
                            self.log_trace_fn(f, &vs[1..]);
                            continue;
                        }
                    }
                    let mut s = String::new();
                    for v in &vs {
                        if let crate::sym::Sym::Str(t) = v {
                            if let Some(r) = t.strip_prefix('\u{5}') {
                                s.push_str(r);
                                continue;
                            }
                            if t == "\u{3}" {
                                continue;
                            }
                            if let Some(c) = t.strip_prefix('\u{2}') {
                                // (the command's printing goes to the print stream first)
                                let saved = std::mem::take(&mut self.out);
                                // (an identifier argument is passed by its Soar name)
                                let c: String = c
                                    .split(' ')
                                    .map(|w| match w.strip_prefix("#ID").and_then(|d| d.parse::<u64>().ok()) {
                                        Some(n) => self.names.name(n),
                                        None => w.to_string(),
                                    })
                                    .collect::<Vec<_>>()
                                    .join(" ");
                                // (Soar runs it during the firing: a `print` sees working memory as
                                // it was then; other commands act on the agent as it is)
                                let mut argv: Vec<String> = c.split_whitespace().map(String::from).collect();
                                if !argv.is_empty() {
                                    self.expand_alias(&mut argv);
                                }
                                let r = match snap.as_mut() {
                                    Some(sn) if argv.first().map(String::as_str) == Some("print") => {
                                        std::mem::swap(&mut self.st, sn);
                                        let r = self.execute(&c);
                                        std::mem::swap(&mut self.st, sn);
                                        r
                                    }
                                    _ => self.execute(&c),
                                };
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
                    let skipped = matches!(vs.first(), Some(crate::sym::Sym::Str(t)) if t == "\u{3}");
                    if !is_msg && !skipped {
                        self.xml.object("rhs_write", "string", &s);
                    }
                    continue;
                }
                Ev::Op { dc, level, op, name } => {
                    // (the trace format `%o %ifdef[(%v[name])]`: nothing for a nameless one)
                    let nameless = matches!(&op, crate::sym::Sym::Id(n) if name == format!("#{}", n));
                    // (`print_stack_trace_xml`)
                    self.xml.begin("operator");
                    self.xml.att("stack_level", &(level as i64 - 1).to_string());
                    self.xml.att("decision_cycle_count", &dc.to_string());
                    self.xml.att("current_operator_id", &self.names.sym(&op));
                    if !nameless {
                        self.xml.att("name", &name);
                    }
                    self.xml.end();
                    let tail = if nameless { String::new() } else { format!("({})", name) };
                    format!("{:>6}: {}O: {} {}", dc, " ".repeat(3 * level as usize), self.names.sym(&op), tail)
                }
                Ev::State { dc, level, id, what } => {
                    self.xml.begin("state");
                    self.xml.att("stack_level", &(level as i64 - 1).to_string());
                    self.xml.att("decision_cycle_count", &dc.to_string());
                    self.xml.att("current_state_id", &self.names.name(id));
                    if let Some((o, t)) = what.split_once(' ') {
                        self.xml.att("impasse_object", o);
                        self.xml.att("impasse_type", t);
                    }
                    self.xml.end();
                    let tail = if what.is_empty() { String::new() } else { format!("({})", what) };
                    format!("{:>6}: {}==>S: {} {}", dc, " ".repeat(3 * (level as usize).saturating_sub(1)), self.names.name(id), tail)
                }
            };
            self.print("\n");
            self.print(&line);
        }
    }
}

impl Agent {
    /// The `log` and `trace` right-hand-side functions (`log_rhs_function_code`,
    /// `trace_rhs_function_code`): the arguments after the channel, printed as `write` prints
    /// them, if the channel (log) or trace setting (trace) is on.
    fn log_trace_fn(&mut self, f: &str, vs: &[crate::sym::Sym]) {
        use crate::agent::trace::*;
        use crate::sym::Sym;
        let ch = match &vs[0] {
            Sym::Int(i) => Some(*i),
            _ => None,
        };
        let (lo, hi) = if f == "log" { (1, 100) } else { (0, 5) };
        let Some(ch) = ch.filter(|c| (lo..=hi).contains(c)) else {
            let y = match &vs[0] {
                Sym::Id(n) => self.names.name(*n),
                x => x.to_soar(),
            };
            let m = if f == "log" {
                format!("Error: First argument of agent's (log) rhs-function must be an integer channel number between 1 and 100.  {} is invalid.\n", y)
            } else {
                format!("Error: First argument of agent's (trace) rhs-function must be an integer trace level between 0 and 5.  {} is invalid.\n", y)
            };
            if self.col != 0 {
                self.print("\n");
            }
            self.print(&m);
            return;
        };
        let on = if f == "log" {
            !self.output_params.logs_off.contains(&(ch as usize))
        } else {
            // (`trace_settings[ch]`: 1 decisions, 2 phases, 3–5 firings of user rules,
            // default rules and chunks)
            match ch {
                1 => self.trace >= 1,
                2 => self.st.tr_on(TR_PHASES),
                3 => self.st.tr_on(TR_FIRINGS),
                4 => self.st.tr_on(TR_FIRE_DEFAULT),
                5 => self.st.tr_on(TR_FIRE_JUST),
                _ => false,
            }
        };
        if !on {
            return;
        }
        let mut s = String::new();
        for v in &vs[1..] {
            match v {
                Sym::Str(t) => s.push_str(t),
                Sym::Id(n) => s.push_str(&self.names.name(*n)),
                x => s.push_str(&x.to_soar()),
            }
        }
        self.print(&s);
        self.xml.object("rhs_write", "string", &s);
    }

    /// Run the XML parts of a trace line into the XML trace.
    pub(crate) fn xml_parts(&mut self, parts: &[TP]) {
        for p in parts {
            match p {
                TP::XB(t) => self.xml.begin(t),
                TP::XE => self.xml.end(),
                TP::XA(k, v) => self.xml.att(k, v),
                TP::XS(k, y) => {
                    let v = self.names.sym(y);
                    self.xml.att(k, &v);
                }
                TP::XP(k, n) => {
                    let n = self.st.just_names.get(n).cloned().unwrap_or(n.clone());
                    self.xml.att(k, &crate::sym::Sym::Str(n).to_soar());
                }
                TP::XT(k, ps) => {
                    let mut s = String::new();
                    for q in ps {
                        match q {
                            TP::L(t) => s.push_str(t),
                            TP::S(y) => s.push_str(&self.names.sym(y)),
                            TP::Prod(n) => s.push_str(&crate::sym::Sym::Str(n.clone()).to_soar()),
                            _ => {}
                        }
                    }
                    self.xml.att(k, &s);
                }
                _ => {}
            }
        }
    }

    /// `AgentSML::FireSimpleXML`: a line printed and sent as `<message>`.
    pub(crate) fn simple_xml(&mut self, m: &str) {
        self.print(m);
        self.xml.object("message", "string", m);
    }

    /// `xml_invoke_callback`: the XML trace so far, as a message for its listeners.
    pub fn xml_flush(&mut self) {
        if !self.xml.is_empty() {
            let e = self.xml.take();
            if self.xml_on {
                self.xml_msgs.push(e.to_xml());
            }
        }
    }
}

/// `stats --max`: the most working-memory changes and firings in one decision cycle (value,
/// cycle), and the counts where the current cycle began.
#[derive(Clone, Debug, Default)]
pub struct MaxStats {
    pub wm: (u64, u64),
    pub fire: (u64, u64),
    pub start_wm: u64,
    pub start_fire: u64,
}
