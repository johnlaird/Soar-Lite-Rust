//! The user command set (Soar 9.6.6 `Core/CLI`): an agent driven by command lines, with
//! Soar's command names, default aliases, partial matching of command names and output
//! formats. Commands for excluded features (chunking, RL, episodic memory, WMA, SVS) are
//! parsed and answer with a warning; commands about C++ internals report unsupported.

pub mod names;
pub mod print;
pub mod run;
pub mod trace;
pub mod opts;
pub mod loadsave;
pub mod excluded;
pub mod debugviz;
pub mod wm;
pub mod production;
pub mod pfind;
pub mod prefs;
pub mod prodprint;
pub mod smemcli;
pub mod smemcmd;
pub mod soarcmd;
pub mod gp;
pub mod output;
pub mod fs;
pub mod help_text;
pub mod source;
pub mod decide;

use crate::agent::St;
use crate::loader;
use crate::session::{self, Built, DbDir};
use crate::sym::Wme;
use crate::syntax::Production;
use names::Namer;

/// The commands Soar 9.6.6 registers (`cli_CommandLineInterface.cpp`), in its map's order.
pub const COMMANDS: [&str; 32] = [
    "alias", "cd", "chunk", "debug", "decide", "dirs", "echo", "epmem", "explain", "gp", "help", "learn", "load", "ls",
    "output", "popd", "preferences", "print", "production", "pushd", "pwd", "rl", "run", "save", "smem", "soar", "sp",
    "stats", "svs", "trace", "visualize", "wm",
];

/// The default aliases (`cli_Aliases.h`), in the order Soar defines them.
pub const DEFAULT_ALIASES: &[&str] = &[
    "? help", "a alias", "aw wm add", "chdir cd", "ctf output command-to-file", "d run -d", "dir ls", "e run -e",
    "ex production excise", "fc production firing-counts", "gds_print print --gds", "inds decide indifferent-selection",
    "init soar init", "interrupt soar stop", "is soar init", "man help", "p print", "pc print --chunks", "ps print --stack",
    "pw production watch", "quit exit", "r run", "rn load rete-network", "rw wm remove", "s run 1",
    "set-default-depth output print-depth", "ss soar stop", "st stats", "step run -d", "stop soar stop", "topd pwd",
    "un alias -r", "varprint print -v -d 100", "w trace", "wmes print -depth 0 -internal", "cs chunk stats",
    "c explain chunk", "ef explain formation", "ei explain identities", "es explain stats", "i explain instantiation",
    "wt explain wm-trace", "et explain explanation-trace", "unalias alias -r",
    "indifferent-selection decide indifferent-selection", "numeric-indifferent-mode decide numeric-indifferent-mode",
    "predict decide predict", "select decide select", "srand decide srand", "replay-input load percepts",
    "rete-net load rete-network", "load-library load library", "source load file", "capture-input save percepts",
    "pbreak production break", "excise production excise", "production-find production find",
    "firing-counts production firing-counts", "matches production matches", "memories production memory-usage",
    "multi-attributes production optimize-attribute", "pwatch production watch", "add-wme wm add", "wma wm activation",
    "remove-wme wm remove", "watch-wmes wm watch", "allocate debug allocate", "internal-symbols debug internal-symbols",
    "port debug port", "time debug time", "init-soar soar init", "stop-soar soar stop", "gp-max soar max-gp",
    "max-dc-time soar max-dc-time", "max-elaborations soar max-elaborations", "max-goal-depth soar max-goal-depth",
    "max-memory-usage soar max-memory-usage", "max-nil-output-cycles soar max-nil-output-cycles",
    "set-stop-phase soar stop-phase", "soarnews soar", "cli soar tcl", "tcl soar tcl", "timers soar timers",
    "version soar version", "waitsnc soar wait-snc", "chunk-name-format chunk naming-style", "max-chunks chunk max-chunks",
    "clog output log", "command-to-file output command-to-file", "default-wme-depth output print-depth",
    "echo-commands output echo-commands", "verbose trace -A", "warnings output warnings", "watch trace",
];

/// An agent driven by commands.
pub struct Agent {
    pub st: St,
    pub pm: Vec<Production>,
    pub built: Option<Built>,
    pub db: DbDir,
    pub names: Namer,
    /// Soar's trace level (`trace N`, 0–5); 1 by default.
    pub trace: u32,
    /// The individual trace settings.
    pub tset: trace::TraceSet,
    /// The default print depth (`output print-depth`).
    pub print_depth: i64,
    /// The column of the print stream (Soar wraps printed augmentations at 80 columns, counting
    /// from where the previous output ended).
    pub col: usize,
    /// `preferences`' source detail for this call (`print_preference_and_source`).
    pub pref_src: Option<u8>,
    /// The structured result of the last command (`print`'s identifiers), for SML clients
    /// that ask for XML output.
    pub print_xml: Vec<crate::xml::XEl>,
    /// A run by phases, elaborations or outputs: the after-output update waits for the end of
    /// its scheduler step (`pending_out`).
    pub defer_out: bool,
    pub pending_out: bool,
    /// Aliases, kept sorted by name (a `std::map`).
    pub aliases: Vec<(String, Vec<String>)>,
    /// The decision count when the last run ended (`SoarDecider::last_dc`) and the firing count.
    pub last_dc: u64,
    pub last_fc: u64,
    /// Output to the print stream not yet returned.
    pub out: String,
    pub settings: Vec<String>,
    /// Whether the agent stopped after a decision phase (before applying its operator).
    pub pos: run::RunPos,
    /// A proposal or application phase stopped between elaboration cycles (`run -e`).
    pub phase_run: Option<crate::agent::decide::PhaseRun>,
    pub last_out: Vec<Wme>,
    pub out_nil: u64,
    /// Decision phases run since the agent was made or reinitialized.
    pub dec_phases: u64,
    pub out_gen: u64,
    /// `stats --max`: the most working-memory changes and firings in one decision cycle,
    /// with the cycle, and the counts where the current cycle began.
    pub maxs: run::MaxStats,
    /// Elements added with `wm add` (they take timetags but are not counted as additions).
    pub cli_adds: u64,
    /// Elements added with `wm add`, kept as input until removed.
    pub cli_wmes: Vec<Wme>,
    /// The host's shared state when the agent is embedded (`crate::embed`).
    pub io: Option<std::rc::Rc<std::cell::RefCell<crate::embed::Io>>>,
    /// The host's handler for the update event (after every output phase).
    pub update_hook: Option<Box<dyn FnMut()>>,
    /// The XML trace being built (`xml_trace`), whether anyone listens to it, and the messages
    /// flushed for the listeners.
    pub xml: crate::xml::XmlTrace,
    pub xml_on: bool,
    pub xml_msgs: Vec<String>,
    /// The SML kernel's run events (`crate::cli::run::RunEv`), given the agent; `None` when
    /// nothing listens.
    pub run_hook: Option<Box<dyn FnMut(&mut Agent, run::RunEv)>>,
    /// `set_interrupt_check_rate`: steps of the run scheduler between interrupt checks.
    pub interrupt_rate: u64,
    /// Whether a run is going on (`is_running`, and a `run` inside a run is refused).
    pub running: bool,
    pub run_forever: bool,
    pub sched_steps: u64,
    /// `decide select`: the identifier named (Soar keeps the text until a decision uses it).
    /// While sourcing: a copy of the semantic store that follows the file's `smem`
    /// commands, and the agent's symbols (for their messages).
    pub shadow: Option<(crate::smem::SMemDB, std::collections::HashSet<crate::sym::Sym>)>,
    /// The `smem` command's settings.
    pub smem_params: smemcmd::SMemParams,
    pub soar_params: soarcmd::SoarParams,
    pub output_params: output::OutputParams,
    /// `pushd`'s directory stack, most recent first.
    pub dir_stack: Vec<String>,
    pub forced_name: Option<String>,
}

impl Default for Agent {
    fn default() -> Self {
        Agent::new()
    }
}

/// Split a command line into words (Soar's `soar::tokenizer`: whitespace separates words;
/// `"…"` and `{…}` group, `|…|` stays one word with its bars; `#` starts a comment).
pub fn tokenize(line: &str) -> Vec<String> {
    let cs: Vec<char> = line.chars().collect();
    let mut out = vec![];
    let mut i = 0;
    while i < cs.len() {
        let c = cs[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        if c == '#' && out.is_empty() {
            break;
        }
        let mut w = String::new();
        if c == '"' {
            i += 1;
            while i < cs.len() && cs[i] != '"' {
                if cs[i] == '\\' && i + 1 < cs.len() {
                    i += 1;
                }
                w.push(cs[i]);
                i += 1;
            }
            i += 1;
            out.push(w);
            continue;
        }
        if c == '{' {
            let mut depth = 0;
            i += 1;
            while i < cs.len() {
                if cs[i] == '{' {
                    depth += 1;
                } else if cs[i] == '}' {
                    if depth == 0 {
                        break;
                    }
                    depth -= 1;
                }
                w.push(cs[i]);
                i += 1;
            }
            i += 1;
            out.push(w);
            continue;
        }
        let mut bar = false;
        while i < cs.len() && (bar || !cs[i].is_whitespace()) {
            if cs[i] == '|' {
                bar = !bar;
            }
            w.push(cs[i]);
            i += 1;
        }
        out.push(w);
    }
    out
}

impl Agent {
    pub fn new() -> Agent {
        let mut aliases: Vec<(String, Vec<String>)> = vec![];
        for a in DEFAULT_ALIASES.iter() {
            let ws: Vec<String> = a.split(' ').map(|x| x.to_string()).collect();
            set_alias(&mut aliases, &ws);
        }
        Agent {
            st: St::init(),
            pm: vec![],
            built: None,
            db: DbDir::default(),
            names: Namer::default(),
            trace: 1,
            tset: trace::TraceSet::default(),
            print_depth: 1,
            // (a new Soar 9.6.6 agent's print column is 18, counting from 1; measured through
            // SML, as the first wrapped print of a fresh agent shows)
            col: 17,
            pref_src: None,
            print_xml: vec![],
            defer_out: false,
            pending_out: false,
            forced_name: None,
            shadow: None,
            smem_params: Default::default(),
            soar_params: Default::default(),
            output_params: Default::default(),
            dir_stack: vec![],
            aliases,
            last_dc: 0,
            last_fc: 0,
            out: String::new(),
            settings: vec![],
            pos: run::RunPos::Input,
            phase_run: None,
            last_out: vec![],
            out_nil: 0,
            dec_phases: 0,
            out_gen: 0,
            maxs: run::MaxStats::default(),
            cli_adds: 0,
            cli_wmes: vec![],
            io: None,
            update_hook: None,
            xml: Default::default(),
            xml_on: false,
            xml_msgs: vec![],
            run_hook: None,
            interrupt_rate: 10,
            running: false,
            run_forever: false,
            sched_steps: 0,
        }
    }

    /// Write to the print stream, keeping track of the column.
    pub fn print(&mut self, s: &str) {
        if s.is_empty() {
            return;
        }
        self.out.push_str(s);
        match s.rfind('\n') {
            Some(k) => self.col = s[k + 1..].chars().count(),
            None => self.col += s.chars().count(),
        }
    }

    /// `start_fresh_line`.
    pub fn fresh_line(&mut self) {
        if self.col != 0 {
            self.print("\n");
        }
    }

    /// Run one command line; returns what it printed and its result text.
    /// A command line as SML's `ExecuteCommandLine` gives it: what it printed (the print
    /// events), and its result.
    /// A command line for the SML kernel (`HandleCommandLine`): what a run printed (the print
    /// event's), the result, and whether the command failed (`<error>`). Unlike a sourced line,
    /// a failure adds no "Error while sourcing file".
    pub fn execute_sml(&mut self, line: &str) -> (String, String, bool) {
        self.print_xml.clear();
        if crate::loader::brace_delta(line) > 0 {
            return (String::new(), "unexpected eof, unmatched opening brace\n".into(), true);
        }
        let mut argv = tokenize(line);
        if argv.is_empty() {
            return (String::new(), String::new(), false);
        }
        self.expand_alias(&mut argv);
        let (cmd, res) = match partial_match(&argv[0]) {
            Err(e) => return (std::mem::take(&mut self.out), format!("{}\n", e), true),
            Ok(cmd) => (cmd, self.dispatch(cmd, &argv)),
        };
        let mut o = std::mem::take(&mut self.out);
        let (r, err) = match res {
            Ok(r) => (r, false),
            Err(e) => {
                let mut r = e.clone();
                if !e.ends_with('\n') {
                    r.push('\n');
                }
                (r, !e.starts_with("Warning: "))
            }
        };
        if cmd == "run" {
            (o, r, err)
        } else {
            o.push_str(&r);
            (String::new(), o, err)
        }
    }

    pub fn execute_parts(&mut self, line: &str) -> (String, String) {
        // (the tokenizer's own error: `Source` reports it alone)
        if crate::loader::brace_delta(line) > 0 {
            return (String::new(), "unexpected eof, unmatched opening brace\n".into());
        }
        let mut argv = tokenize(line);
        if argv.is_empty() {
            return (String::new(), String::new());
        }
        self.expand_alias(&mut argv);
        let res = match partial_match(&argv[0]) {
            // (an unknown command fails before the command runs, without the source error)
            Err(e) => return (std::mem::take(&mut self.out), format!("{}\n", e)),
            Ok(cmd) => (cmd, self.dispatch(cmd, &argv)),
        };
        let (cmd, res) = res;
        let mut o = std::mem::take(&mut self.out);
        let r = match res {
            // a command's result is returned, not printed: the print stream's column stays
            Ok(r) => r,
            // (an error goes through `CommandLineInterface::Source`, which adds its own line)
            Err(e) => {
                let mut r = e.clone();
                if !e.ends_with('\n') {
                    r.push('\n');
                }
                if !e.starts_with("Warning: ") {
                    r.push_str("Error while sourcing file\n");
                }
                r
            }
        };
        // (Soar's commands return what they print as their result; only a run prints, through
        // the print event, what the agent does)
        let r = if cmd == "run" {
            r
        } else {
            o.push_str(&r);
            std::mem::take(&mut o)
        };
        (o, r)
    }

    pub fn execute(&mut self, line: &str) -> String {
        let (mut o, r) = self.execute_parts(line);
        o.push_str(&r);
        o
    }

    /// `Aliases::Expand`.
    pub(crate) fn expand_alias(&self, argv: &mut Vec<String>) {
        if let Some((_, cmd)) = self.aliases.iter().find(|(n, _)| *n == argv[0]) {
            let mut v = cmd.clone();
            v.extend(argv.drain(1..));
            *argv = v;
        }
    }

    fn dispatch(&mut self, cmd: &str, argv: &[String]) -> Result<String, String> {
        match cmd {
            "alias" => self.cmd_alias(argv),
            "echo" => Ok(self.cmd_echo(argv)),
            "load" => self.cmd_load(argv),
            "save" => self.cmd_save(argv),
            "debug" => self.cmd_debug(argv),
            "visualize" => self.cmd_visualize(argv),
            "print" => self.cmd_print(argv),
            "run" => self.cmd_run(argv),
            "trace" => self.cmd_trace(argv),
            "soar" => self.cmd_soar(argv),
            "stats" => self.cmd_stats(argv),
            "wm" => self.cmd_wm(argv),
            "production" => self.cmd_production(argv),
            "preferences" => self.cmd_preferences(argv),
            "decide" => self.cmd_decide(argv),
            "sp" => self.cmd_sp(argv),
            "gp" => self.cmd_gp(argv),
            "output" => self.cmd_output(argv),
            "help" => self.cmd_help(argv),
            "cd" | "pwd" | "dirs" | "pushd" | "popd" | "ls" => self.cmd_fs(argv),
            "smem" => self.cmd_smem(argv),
            "chunk" | "learn" | "rl" | "epmem" | "svs" | "explain" => self.cmd_excluded(cmd, argv),
            _ => Err(format!("Warning: '{}' is not yet implemented in Soar-Lite.\n", cmd)),
        }
    }

    /// `alias` (`-r` removes).
    fn cmd_alias(&mut self, argv: &[String]) -> Result<String, String> {
        let args: Vec<String> = argv[1..].to_vec();
        if args.is_empty() {
            if self.aliases.is_empty() {
                return Ok("No aliases found.".into());
            }
            let mut o = format!("{}\n{:^43}\n{}\n", "=".repeat(43), " Soar Aliases ", "=".repeat(43));
            for (n, c) in &self.aliases {
                o.push_str(&format!("{} = {}\n", n, c.join(" ")));
            }
            return Ok(o);
        }
        if args[0] == "-r" || args[0] == "--remove" {
            if args.len() != 2 {
                return Err("Expected alias to remove.".into());
            }
            if !self.aliases.iter().any(|(n, _)| *n == args[1]) {
                return Err(format!("Alias not found: {}", args[1]));
            }
            set_alias(&mut self.aliases, &args[1..2]);
            return Ok(String::new());
        }
        if args.len() == 1 {
            return match self.aliases.iter().find(|(n, _)| *n == args[0]) {
                Some((n, c)) => Ok(format!("{} = \"{}\"\n", n, c.join(" "))),
                None => Err(format!("Alias not found: {}", args[0])),
            };
        }
        set_alias(&mut self.aliases, &args);
        Ok(String::new())
    }

    /// `echo [--nonewline] words…`.
    fn cmd_echo(&mut self, argv: &[String]) -> String {
        let mut nl = true;
        let mut ws = vec![];
        for a in &argv[1..] {
            if a == "-n" || a == "--nonewline" {
                nl = false;
            } else {
                ws.push(a.clone());
            }
        }
        let mut s = ws.join(" ");
        if nl {
            s.push('\n');
        }
        s
    }

    /// `load file F` (`source`): load a program into a fresh agent, as soar-lean does with its
    /// whole file (rules, settings and load-time commands). A second `source` adds its rules.
    pub(crate) fn cmd_load_file(&mut self, argv: &[String]) -> Result<String, String> {
        if argv.len() < 3 {
            return Err("Syntax: load file [--all | --disable | --verbose] <filename>".into());
        }
        let file = &argv[argv.len() - 1];
        let ld = loader::load(file)?;
        let mut text = String::new();
        let b = session::build(&ld.src, &self.settings, &self.db)?;
        let before = self.pm.clone();
        let added: Vec<String> = b.pm.iter().map(|p| p.name.clone()).collect();
        if self.pm.is_empty() {
            self.st = b.st.clone();
            self.pm = b.pm.clone();
            self.built = Some(b);
        } else {
            for p in b.pm {
                self.pm.retain(|q| q.name != p.name);
                self.pm.push(p);
            }
        }
        for n in &added {
            self.prod_loaded(n, true);
        }
        self.shadow = None;
        if before.is_empty() {
            if let Ok(cfg) = crate::config::smem_config(&ld.src) {
                self.shadow = session::smem_start(&cfg, &self.pm, &self.db).ok();
            }
        }
        text.push_str(&self.source_output(file, &before));
        self.shadow = None;
        Ok(text)
    }

    /// `soar init` / `soar stop` (the others come later).
    fn cmd_soar(&mut self, argv: &[String]) -> Result<String, String> {
        match argv.get(1).map(|s| s.as_str()) {
            Some("init") => {
                self.hook(run::RunEv::BeforeReinit);
                let mut st = match &self.built {
                    Some(b) => b.st.clone(),
                    None => St::init(),
                };
                // the semantic store, the settings and the random generator survive `init-soar`
                st.smem = self.st.smem.clone();
                st.explore = self.st.explore;
                st.rng = self.st.rng.clone();
                st.max_elab = self.st.max_elab;
                st.max_goal_depth = self.st.max_goal_depth;
                st.wait_snc = self.st.wait_snc;
                st.keep_top_oprefs = self.st.keep_top_oprefs;
                st.smem_on = self.st.smem_on;
                st.tflags = self.st.tflags;
                // (and what Soar keeps on each production)
                st.multi = self.st.multi.clone();
                st.pmulti = self.st.pmulti.clone();
                st.int_prods = self.st.int_prods.clone();
                st.pwatch = self.st.pwatch.clone();
                st.pbreak = self.st.pbreak.clone();
                let twme = self.st.twme;
                let dead = |x: &crate::sym::Sym| if matches!(x, crate::sym::Sym::Id(_)) { crate::sym::Sym::Id(u64::MAX) } else { x.clone() };
                st.wme_filters = self.st.wme_filters.iter().map(|(i, a, v, ad, rm, t)| (dead(i), dead(a), dead(v), *ad, *rm, t.clone())).collect();
                let fnames: Vec<[Option<String>; 3]> = st
                    .wme_filters
                    .iter()
                    .filter(|f| f.3)
                    .map(|(i, a, v, ..)| [i, a, v].map(|x| if matches!(x, crate::sym::Sym::Id(_)) { None } else { Some(self.names.sym(x)) }))
                    .collect();
                // the productions are in the Rete before the new top state's elements are
                // added (at load, the elements came first), so matches arrive in the Rete's
                // own order
                if st.rete_on {
                    st.fill_ord(&self.pm);
                    let mut net = crate::rete::Net::default();
                    for p in &self.pm {
                        net.add_prod(&p.name, &crate::agent::matchglue::place_goals(st.rete_order_of(p)));
                    }
                    net.inited = true;
                    st.rete = net;
                }
                self.st = st;
                self.names = Namer::default();
                self.last_dc = 0;
                self.last_fc = 0;
                self.pos = run::RunPos::Input;
                self.phase_run = None;
                self.last_out = vec![];
                self.out_nil = 0;
                self.dec_phases = 0;
                self.out_gen = 0;
                self.maxs = run::MaxStats::default();
                self.cli_wmes.clear();
                self.forced_name = None;
                self.st.twme = twme;
                // (with working-memory changes traced, Soar lists the new top state's elements:
                // the state's, then the goal line, then the input-output link's)
                let wmes = self.st.tr_on(crate::agent::trace::TR_WMES);
                if wmes {
                    self.init_wm_trace(&fnames, &["10: L1 ^result R3", "9: L1 ^command C2", "8: S1 ^smem L1", "7: E1 ^present-id 1", "6: E1 ^result R2", "5: E1 ^command C1", "4: S1 ^epmem E1", "3: S1 ^reward-link R1", "2: S1 ^superstate nil", "1: S1 ^type state"]);
                }
                if self.trace >= 1 {
                    self.print("\n     0: ==>S: S1 ");
                    self.xml.begin("state");
                    self.xml.att("current_state_id", "S1");
                    self.xml.att("decision_cycle_count", "0");
                    self.xml.att("stack_level", "0");
                    self.xml.end();
                }
                if wmes {
                    self.init_wm_trace(&fnames, &["13: I1 ^output-link I3", "12: I1 ^input-link I2", "11: S1 ^io I1"]);
                }
                // (`AgentSML::Reinitialize`, then the trace of the new top state goes out
                // through the XML and print events, not in the command's result)
                self.hook(run::RunEv::Reinit);
                self.xml_flush();
                Ok("\nAgent reinitialized.\n".into())
            }
            Some("stop") => {
                self.st.stopped = true;
                Ok(String::new())
            }
            _ => self.cmd_soar_settings(argv),
        }
    }

    /// `trace N` / `watch N` (levels only, so far).
    /// `stats` (`GetSystemStats`; the timers are not kept, so they read 0.000).
    fn cmd_stats(&mut self, argv: &[String]) -> Result<String, String> {
        const OPTS: [opts::Opt; 13] = [
            ('d', "decision", 0),
            ('l', "learning", 0),
            ('m', "memory", 0),
            ('M', "max", 0),
            ('r', "rete", 0),
            ('s', "system", 0),
            ('R', "reset", 0),
            ('t', "track", 0),
            ('T', "stop-track", 0),
            ('c', "cycle", 0),
            ('C', "cycle-csv", 0),
            ('S', "sort", 2),
            ('a', "agent", 0),
        ];
        let (os, non) = opts::process_options(argv, &OPTS)?;
        let has = |c: char| os.iter().any(|o| o.0 == c);
        for (c, a) in &os {
            if *c == 'S' && a.parse::<i64>().is_err() {
                return Err("Integer expected".into());
            }
        }
        if !non.is_empty() {
            return Err("Syntax: stats [options]".into());
        }
        if has('a') {
            // (no `dc` counters: Soar-Lite has none of the features that keep them)
            return Ok("Agent counters:\nCounter          Value\n---------------- -----------\n".into());
        }
        if has('l') {
            return Ok("Warning: chunking statistics are not supported in Soar-Lite (the feature is excluded).\n".into());
        }
        if has('d') {
            return Ok(format!("{}\n", self.dec_phases));
        }
        // (`--cycle-csv` and `--cycle` read the per-cycle tracking database, which is never
        // connected here: Soar then stops with what it has printed)
        if has('C') {
            return Ok(String::new());
        }
        if has('m') || has('r') {
            return Err("Warning: memory and Rete statistics are Soar kernel internals, not supported in Soar-Lite.".into());
        }
        let mut o = String::new();
        if has('M') {
            let m = &self.maxs;
            o.push_str("Single decision cycle maximums:\nStat             Value       Cycle\n---------------- ----------- -----------\n");
            o.push_str(&format!("{:>16}{:>11.6} {:>11}\n", "Time (sec)", 0.0, 0));
            o.push_str(&format!("{:>16}{:>11.6} {:>11}\n", "EpMem Time (sec)", 0.0, 0));
            o.push_str(&format!("{:>16}{:>11.6} {:>11}\n", "SMem Time (sec)", 0.0, 0));
            o.push_str(&format!("{:>16}{:>11} {:>11}\n", "WM changes", m.wm.0, m.wm.1));
            o.push_str(&format!("{:>16}{:>11} {:>11}\n", "Firing count", m.fire.0, m.fire.1));
        }
        if has('c') || has('S') {
            return Ok(o);
        }
        if has('t') {
            return Err("Warning: per-cycle statistics tracking is not supported in Soar-Lite.".into());
        }
        if has('s') || !(has('T') || has('M') || has('R')) {
            o.push_str(&self.system_stats());
        }
        if has('R') {
            let st = (self.maxs.start_wm, self.maxs.start_fire);
            self.maxs = run::MaxStats { start_wm: st.0, start_fire: st.1, ..Default::default() };
        }
        Ok(o)
    }


    fn system_stats(&self) -> String {
        let n = self.pm.len();
        let s = &self.st.stats;
        // (`decision_phases_count`)
        let dcs = self.dec_phases;
        let ec = s.elab_cycles;
        let f3 = |x: f64| format!("{:.3}", x);
        let mut o = String::new();
        o.push_str("Soar 9.6.50 on soar-lite at (no clock)\n\n");
        o.push_str(&format!("{} productions (0 default, {} user, 0 chunks)\n", n, n));
        // (a justification lasts while its instantiation holds preferences)
        let live: std::collections::HashSet<u64> = self.st.prefs.iter().map(|p| p.inst).collect();
        let nj = self.st.insts.iter().filter(|i| i.kind == crate::agent::InstKind::Justification && live.contains(&i.iid)).count();
        o.push_str(&format!("   + {} justifications\n", nj));
        o.push_str("                                                        |   Computed\n");
        o.push_str("Phases:      Input   Propose   Decide   Apply    Output |     Totals\n");
        o.push_str("========================================================|===========\n");
        o.push_str("Kernel:      0.000    0.000    0.000    0.000    0.000  |      0.000\n");
        o.push_str("========================================================|===========\n");
        o.push_str("Input fn:    0.000                                      |      0.000\n");
        o.push_str("========================================================|===========\n");
        o.push_str("Outpt fn:                                        0.000  |      0.000\n");
        o.push_str("========================================================|===========\n");
        o.push_str("Callbcks:    0.000    0.000    0.000    0.000    0.000  |      0.000\n");
        o.push_str("========================================================|===========\n");
        o.push_str("Computed------------------------------------------------+-----------\n");
        o.push_str("Totals:      0.000    0.000    0.000    0.000    0.000  |      0.000\n\n");
        o.push_str("Values from single timers:\n Kernel CPU Time:       0.000 sec. \n Total  CPU Time:       0.000 sec.\n\n");
        o.push_str(&format!("{} decisions (0.000 msec/decision)\n", dcs));
        o.push_str(&format!("{} elaboration cycles ({} ec's per dc, 0.000 msec/ec)\n", ec, f3(if dcs > 0 { ec as f64 / dcs as f64 } else { 0.0 })));
        o.push_str(&format!("{} inner elaboration cycles\n", s.inner_cycles));
        o.push_str(&format!(
            "{} p-elaboration cycles ({} pe's per dc, 0.000 msec/pe)\n",
            s.pe_cycles,
            f3(if dcs > 0 { s.pe_cycles as f64 / dcs as f64 } else { 0.0 })
        ));
        o.push_str(&format!(
            "{} production firings ({} pf's per ec, 0.000 msec/pf)\n",
            s.firings,
            f3(if ec > 0 { s.firings as f64 / ec as f64 } else { 0.0 })
        ));
        let now = self.st.wm_size();
        // (before the first run the model has not numbered the top state's elements yet; Soar
        // counts them as added when the agent is made)
        let adds = self.st.t_next.saturating_sub(1 + self.st.tt_skipped).max(now as u64);
        let rems = adds.saturating_sub(now);
        o.push_str(&format!("{} wme changes ({} additions, {} removals)\n", adds + rems, adds, rems));
        let (mean, max) = if s.wm_samples > 0 { (s.wm_sum as f64 / s.wm_samples as f64, s.wm_max) } else { (0.0, 0) };
        o.push_str(&format!("WM size: {} current, {} mean, {} maximum\n\n", now, f3(mean), max));
        o
    }

    /// Working-memory changes so far (additions and removals).
    pub(crate) fn wm_changes(&self) -> u64 {
        let adds = self.st.t_next.saturating_sub(1 + self.st.tt_skipped);
        let rems = adds.saturating_sub(self.st.wm_size());
        adds + rems
    }

    /// The input the agent sees each cycle: the elements added with `wm add`.
    pub fn input(&self) -> impl Fn(u64, &[Wme]) -> Vec<Wme> {
        let ws = self.cli_wmes.clone();
        move |_, _| ws.clone()
    }
}

/// `Aliases::SetAlias` on a sorted list.
pub fn set_alias(aliases: &mut Vec<(String, Vec<String>)>, argv: &[String]) {
    if argv.is_empty() {
        return;
    }
    let name = argv[0].clone();
    match aliases.binary_search_by(|(n, _)| n.as_str().cmp(name.as_str())) {
        Ok(k) => {
            if argv.len() == 1 {
                aliases.remove(k);
            } else {
                aliases[k].1 = argv[1..].to_vec();
            }
        }
        Err(k) => {
            if argv.len() > 1 {
                aliases.insert(k, (name, argv[1..].to_vec()));
            }
        }
    }
}

/// `Parser::PartialMatch`: a command by a unique prefix (an exact match wins once a second
/// letter has been compared).
pub fn partial_match(w: &str) -> Result<&'static str, String> {
    let wb = w.as_bytes();
    let mut poss: Vec<&'static str> = vec![];
    for index in 0..wb.len() {
        if index == 0 {
            poss = COMMANDS.iter().copied().filter(|c| c.as_bytes().first() == Some(&wb[0])).collect();
        } else {
            let mut keep = vec![];
            for c in poss {
                if c.as_bytes().get(index) != Some(&wb[index]) {
                    continue;
                }
                if w == c {
                    return Ok(c);
                }
                keep.push(c);
            }
            poss = keep;
        }
        if poss.is_empty() {
            return Err(format!("No such command: {}", w));
        }
    }
    if poss.len() != 1 {
        let mut e = String::from("Ambiguous command, possibilities: ");
        for c in &poss {
            e.push_str(&format!("'{}' ", c));
        }
        return Err(e);
    }
    Ok(poss[0])
}

/// Soar's reorderer check: the identifiers that are only ever in the id slot (roots) must
/// each have a condition testing for a state.
pub(super) fn unconnected_roots(p: &crate::syntax::Production) -> Vec<String> {
    use crate::syntax::{Cond, STest};
    let var = |t: &crate::syntax::Test| {
        t.iter().find_map(|s| match s {
            STest::Var(v) => Some(v.clone()),
            _ => None,
        })
    };
    let pos: Vec<&crate::syntax::Pat> = p.conds.iter().filter_map(|c| if let Cond::Pos(q) = c { Some(q) } else { None }).collect();
    let vals: Vec<String> = pos.iter().filter_map(|q| var(&q.val)).collect();
    let mut roots: Vec<String> = vec![];
    for q in &pos {
        if let Some(v) = var(&q.id) {
            if !vals.contains(&v) && !roots.contains(&v) {
                roots.push(v);
            }
        }
    }
    roots.into_iter().filter(|r| !pos.iter().any(|q| q.goal && var(&q.id).as_ref() == Some(r))).collect()
}

/// The reorderer's warnings for unconnected roots. (Soar appends each to the same string and
/// prints the whole string each time, so the k-th root repeats the ones before it.)
pub(super) fn connect_warnings(p: &crate::syntax::Production) -> String {
    let mut acc = String::new();
    let mut out = String::new();
    for v in unconnected_roots(p) {
        acc.push_str(&format!("\nWarning: On the LHS of production {}, identifier <{}> is not connected to any goal or impasse.\n", p.name, v));
        out.push_str(&acc);
    }
    out
}
