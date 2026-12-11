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
pub mod rlcmd;
pub mod wmacmd;
pub mod epmemcmd;
pub mod chunkcmd;
pub mod svscmd;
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
use crate::kernel::Kernel;
use crate::loader;
use crate::session::{self, Built, DbDir};
use crate::sym::Wme;
use crate::syntax::Production;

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

/// An agent ending closes its episodic store (a file database is written then).
impl Drop for Agent {
    fn drop(&mut self) {
        self.k.ep_close();
    }
}

/// An agent driven by commands.
pub struct Agent {
    /// The Soar kernel the commands drive.
    pub k: Kernel,
    /// What orders a rule's conditions (`St::rete_order_of`: symbol ranks, multi-attribute
    /// declarations) and the rules' command-line flags (`production watch`/`break`,
    /// `:interrupt`), kept as the specification port keeps them.
    pub ord: St,
    /// A spare ordering state, swapped in while the kernel borrows `ord` (Soar-RL templates).
    pub ord_spare: Option<Box<St>>,
    pub pm: Vec<PmRule>,
    pub built: Option<Built>,
    pub db: DbDir,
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
    /// `timers_kernel` and `timers_cpu` (seconds, wall clock): the kernel's phases, and the
    /// run commands.
    pub timer_kernel: f64,
    pub timer_total: f64,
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
    /// A proposal or application phase stopped between elaboration cycles (`run -e`).
    pub in_phase: bool,
    pub last_out: Vec<Wme>,
    /// While sourcing: the hash of each loaded rule's body (conditions and actions) to the
    /// names of rules with that hash (some may be stale), for the duplicate check.
    pub src_body_ix: std::collections::HashMap<u128, Vec<String>>,
    /// A file is being sourced command by command and a part of it has loaded.
    pub src_seq: bool,
    /// The agent a sourced file's settings commands are tried on first (`src_executes`).
    pub src_scratch: Option<Box<Agent>>,
    /// `production optimize-attribute --whole-file`: a sourced file's multi-attribute
    /// declarations apply to all of its rules (Soar: only to the rules after them).
    pub ma_first: bool,
    /// The rules the file being sourced added.
    pub src_added: std::collections::HashSet<String>,
    /// Rules sourced since a file of the `source` last ended (`m_NumProductionsSourced`).
    pub src_pending: u64,
    /// The result an `init-soar` in a sourced file is writing over.
    pub src_over: Option<String>,
    /// The file being sourced is not the agent's first: its settings commands run as typed.
    pub src_live: bool,
    /// While sourcing: names that may be among the rules (a superset).
    pub src_names: std::collections::HashSet<String>,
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
    pub io: Option<crate::embed::IoRef>,
    /// The host's handler for the update event (after every output phase).
    pub update_hook: Option<Box<dyn FnMut()>>,
    pub input_hook: Option<Box<dyn FnMut()>>,
    /// The host's agent events around `init-soar` (true before, false after).
    pub reinit_hook: Option<Box<dyn FnMut(bool)>>,
    /// The host asked the run to stop (`StopSelf`): it stops after the run's current step
    /// (SML's scheduler checks for interrupts between steps).
    pub stop_pending: bool,
    /// Whether the last command line (`execute_parts`) failed (`GetLastCommandLineResult`).
    pub last_err: bool,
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
    /// Timetags of working memory as last read (for printing).
    pub tt_cache: std::cell::RefCell<Option<((u64, u64, u64, u64), std::collections::HashMap<Wme, u64>)>>,
}

impl Default for Agent {
    fn default() -> Self {
        Agent::new()
    }
}

/// A new kernel with its top state (`create_soar_agent` ends with `init_agent_memory`).
pub fn new_kernel() -> Kernel {
    let mut k = Kernel::new();
    k.rete_only = false;
    k.tflags = crate::kernel::trace::TR_DECISIONS;
    k.init_agent_memory();
    k.events.clear();
    k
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
        // (a word starting with `#` begins a comment that runs to the end of the line)
        if c == '#' {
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
            // (`read_normal_word`: `#` ends the word and the line)
            if cs[i] == '#' && !bar {
                if !w.is_empty() {
                    out.push(w);
                }
                return out;
            }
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
            k: new_kernel(),
            ord: St::init(),
            ord_spare: None,
            pm: vec![],
            built: None,
            db: DbDir::default(),
            trace: 1,
            tset: trace::TraceSet::default(),
            print_depth: 1,
            // (a new Soar 9.6.6 agent's print column is 18, counting from 1; measured through
            // SML, as the first wrapped print of a fresh agent shows)
            col: 17,
            pref_src: None,
            timer_kernel: 0.0,
            timer_total: 0.0,
            print_xml: vec![],
            defer_out: false,
            pending_out: false,
            tt_cache: Default::default(),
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
            in_phase: false,
            last_out: vec![],
            src_body_ix: Default::default(),
            src_seq: false,
            src_scratch: None,
            ma_first: std::env::var("KMAFIRST").map_or(true, |v| v != "0"),
            src_added: Default::default(),
            src_pending: 0,
            src_over: None,
            src_live: false,
            src_names: Default::default(),
            out_nil: 0,
            dec_phases: 0,
            out_gen: 0,
            maxs: run::MaxStats::default(),
            cli_adds: 0,
            cli_wmes: vec![],
            io: None,
            update_hook: None,
            input_hook: None,
            reinit_hook: None,
            stop_pending: false,
            last_err: false,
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
        self.xml.off = !self.xml_on;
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
        // (the XML trace is built only for a listener)
        self.xml.off = !self.xml_on;
        // (the tokenizer's own error: `Source` reports it alone)
        if crate::loader::brace_delta(line) > 0 {
            return (String::new(), "unexpected eof, unmatched opening brace\n".into());
        }
        let mut argv = tokenize(line);
        if argv.is_empty() {
            return (String::new(), String::new());
        }
        self.expand_alias(&mut argv);
        self.last_err = false;
        let res = match partial_match(&argv[0]) {
            // (an unknown command fails before the command runs, without the source error)
            Err(e) => {
                self.last_err = true;
                return (std::mem::take(&mut self.out), format!("{}\n", e));
            }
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
                    self.last_err = true;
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
        self.print_xml.clear();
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

    /// `soar stop` (`Interrupt(sml_STOP_AFTER_DECISION_CYCLE)`): a running agent stops when
    /// the run's current step ends.
    fn request_stop(&mut self) {
        if self.running {
            self.stop_pending = true;
        } else {
            self.k.stop_soar = true;
        }
    }

    pub(crate) fn dispatch(&mut self, cmd: &str, argv: &[String]) -> Result<String, String> {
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
            "stats" if std::env::var("KMEM").is_ok() => Ok(self.k.mem_report()),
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
            "rl" if cfg!(feature = "rl") => self.cmd_rl(argv),
            "epmem" if cfg!(feature = "epmem") => self.cmd_epmem(argv),
            "chunk" if cfg!(feature = "chunking") => self.cmd_chunk(argv),
            "learn" if cfg!(feature = "chunking") => self.cmd_learn(argv),
            "svs" if cfg!(feature = "svs") => self.cmd_svs(argv),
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
        let r = crate::sym::with_interning(|| crate::parse::with_parse_cache(|| self.cmd_load_file_inner(argv)));
        if env_flag("LOADPROF") {
            eprintln!("LOADPROF {} MB done", Self::heap_mb());
            if std::env::var("LOADPROF").as_deref() == Ok("3") {
                std::process::exit(0);
            }
            if std::env::var("LOADPROF").as_deref() == Ok("2") {
                let pm = std::mem::take(&mut self.pm);
                drop(pm);
                eprintln!("LOADPROF {} MB without pm", Self::heap_mb());
                let k = std::mem::replace(&mut self.k, crate::kernel::core::Kernel::new());
                drop(k);
                eprintln!("LOADPROF {} MB without kernel", Self::heap_mb());
                std::process::exit(0);
            }
        }
        r
    }

    fn cmd_load_file_inner(&mut self, argv: &[String]) -> Result<String, String> {
        if argv.len() < 3 {
            return Err("Syntax: load file [--all | --disable | --verbose] <filename>".into());
        }
        let file = &argv[argv.len() - 1];
        let mut out = String::new();
        let mut tot = source::SrcCounts::default();
        self.src_pending = 0;
        self.src_scratch = None;
        // (a file with commands that act on the agent, such as `run` or `print`, is sourced
        // command by command, as Soar does; otherwise the whole file loads at once)
        let ok = if self.src_has_exec(file, 0) {
            let dir = loader::path_parent(file).unwrap_or_else(|| ".".into());
            let mut dirs = (dir, vec![]);
            let r = self.seq_file(file, &mut dirs, &mut out, &mut tot);
            self.src_seq = false;
            r?
        } else {
            self.load_part(file, false, &mut out, &mut tot)?
        };
        self.src_scratch = None;
        // (no spare room left in the tables a load filled)
        self.pm.shrink_to_fit();
        self.k.shrink_tables();
        Self::source_total(&mut out, &tot, ok);
        Ok(source::src_overwrite(out, self.src_over.take()))
    }

    /// Load `file` (or the part of it that `loader::with_override` gives) and add what
    /// sourcing it prints to `out`. Returns false when an error stopped the sourcing.
    pub(crate) fn load_part(&mut self, file: &str, seg: bool, out: &mut String, tot: &mut source::SrcCounts) -> Result<bool, String> {
        let t0 = std::time::Instant::now();
        let lp = env_flag("LOADPROF");
        let mut ld = loader::load(file)?;
        if lp { eprintln!("LOADPROF {} MB load {:?}", Self::heap_mb(), t0.elapsed()); }
        let b = session::build_with(&ld.src, &self.settings, &self.db, ld.prods.take())?;
        if lp { eprintln!("LOADPROF {} MB build {:?}", Self::heap_mb(), t0.elapsed()); }
        let before: Vec<crate::parse::SrcInfo> = self.pm.iter().map(|q| q.info()).collect();
        // (a rule whose conditions and actions match a rule the agent already holds under
        // another name is ignored, as `add_production_to_rete` does; a file's own duplicates
        // are gone already)
        let mut dups: std::collections::HashSet<String> = Default::default();
        if !before.is_empty() {
            let newn: std::collections::HashSet<&str> = b.pm.iter().map(|p| p.name.as_str()).collect();
            let mut have: std::collections::HashMap<u128, &str> = Default::default();
            for q in &before {
                if !newn.contains(q.name.as_str()) {
                    have.entry(q.body).or_insert(q.name.as_str());
                }
            }
            for p in &b.pm {
                match have.get(&crate::parse::body_key_of(p)) {
                    Some(n) if *n != p.name => {
                        dups.insert(p.name.clone());
                    }
                    _ => {}
                }
            }
        }
        let mut b = b;
        if !dups.is_empty() {
            b.pm.retain(|p| !dups.contains(&p.name));
        }
        let added: Vec<String> = b.pm.iter().map(|p| p.name.clone()).collect();
        let first = self.pm.is_empty() && !self.src_seq;
        self.src_live = !first;
        if first {
            // (soar-lean's whole-file model: the file's settings apply to the agent)
            self.ord = b.st.clone();
            self.configure_kernel(&b.st);
        }
        for n in &added {
            self.prod_loaded(n, true);
        }
        // (Soar orders each rule with the multi-attribute declarations made before it)
        let init = if first { vec![] } else { self.ord.multi.clone() };
        let (byp, fin) = crate::config::multi_attributes_by_prod(&ld.src, &init);
        for p in &b.pm {
            // (`multi-attributes --whole-file on`: every rule of the file is ordered with all
            // of the file's declarations)
            if self.ma_first {
                self.ord.pmulti.remove(&p.name);
                continue;
            }
            if let Some(m) = byp.get(&p.name) {
                if **m != fin {
                    self.ord.pmulti.insert(p.name.clone(), m.clone());
                } else {
                    self.ord.pmulti.remove(&p.name);
                }
            }
        }
        self.ord.multi = fin;
        let names: std::collections::HashSet<&str> = added.iter().map(|n| n.as_str()).collect();
        self.pm.retain(|q| !names.contains(q.name.as_str()));
        self.src_added = added.iter().cloned().collect();
        // (the built agent itself is not kept: its rules move to `pm`, its settings went into
        // `ord` and the kernel)
        if lp { eprintln!("LOADPROF {} MB multi {:?}", Self::heap_mb(), t0.elapsed()); }
        // (the smem commands of a first load look at the rules' symbols: those rules are kept
        // whole until the store starts; production memory is just the file's rules then)
        let cfg = if before.is_empty() { crate::config::smem_config(&ld.src).ok() } else { None };
        let keep = cfg.as_ref().is_some_and(|c| !c.ops.is_empty());
        let mut added = vec![];
        for mut p in b.pm {
            // (a rule that `pm` keeps as text gives its conditions to the kernel)
            if !keep && p.src.0.is_some() && !env_flag("KPMFULL") && !env_flag("KPMCHK") {
                if p.src.1 == 0 {
                    p.src.1 = crate::parse::body_key_of(&p);
                }
                let conds = std::mem::take(&mut p.conds);
                self.kadd_with(&p, conds);
            } else {
                self.kadd(&p);
            }
            if keep {
                added.push(p);
            } else {
                self.pm.push(PmRule::new(p));
            }
        }
        if lp { eprintln!("LOADPROF {} MB kadd {:?}", Self::heap_mb(), t0.elapsed()); }
        self.shadow = None;
        if let Some(cfg) = cfg {
            self.shadow = session::smem_start(&cfg, &added, &self.db).ok();
        }
        self.pm.extend(added.into_iter().map(PmRule::new));
        let ok = self.source_body(file, before, seg, out, tot);
        if lp { eprintln!("LOADPROF {} MB output {:?}", Self::heap_mb(), t0.elapsed()); }
        self.shadow = None;
        self.src_live = false;
        self.src_added.clear();
        Ok(ok)
    }

    /// Live heap bytes in MB (glibc's malloc only; LOADPROF diagnostics).
#[allow(dead_code)]
fn heap_mb() -> usize {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        #[repr(C)]
        struct Mi([usize; 10]);
        extern "C" {
            fn mallinfo2() -> Mi;
        }
        // (uordblks + hblkhd: bytes in use, small and mmapped)
        let m = unsafe { mallinfo2() };
        (m.0[7] + m.0[4]) >> 20
    }
    #[cfg(not(all(target_os = "linux", target_env = "gnu")))]
    0
}

/// The settings a loaded file gives the agent (`session::build`'s).
    fn configure_kernel(&mut self, st: &St) {
        let k = &mut self.k;
        k.max_elaborations = st.max_elab;
        k.max_goal_depth = st.max_goal_depth;
        k.waitsnc = st.wait_snc;
        k.keep_top_oprefs = st.keep_top_oprefs;
        k.explore = st.explore;
        k.rstate = crate::rhs::RState::new(st.rng.clone());
        k.smem_on = st.smem_on;
        k.smem_db = Some(Box::new(st.smem.clone()));
    }

    /// Add a rule to the kernel (`add_production_to_rete`), replacing one of the same name.
    pub(crate) fn kadd(&mut self, p: &Production) {
        self.kadd_with(p, p.conds.clone())
    }

    /// `kadd` with the rule's conditions given apart (`p.conds` is not read).
    pub(crate) fn kadd_with(&mut self, p: &Production, conds: Vec<crate::syntax::Cond>) {
        if let Some(i) = self.kprod(&p.name) {
            self.k.excise_production(i);
        }
        use crate::kernel::core::ProdType;
        let o = crate::agent::matchglue::place_goals(if env_flag("KSPECORD") {
            self.ord.rete_order_of(&Production { conds, ..p.clone() })
        } else {
            crate::cli::prodprint::OrdView { ord: &self.ord }.soar_net_order_owned(&p.name, conds)
        });
        static KORD: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
        if KORD.get_or_init(|| std::env::var("KORD").ok()).as_deref() == Some(p.name.as_str()) {
            for c in &o {
                eprintln!("KORD {:?}", c);
            }
        }
        let ty = if crate::parse::prod_meta(&p.name).default {
            ProdType::Default
        } else if p.template && cfg!(feature = "rl") {
            ProdType::Template
        } else if p.chunk {
            ProdType::Chunk
        } else {
            ProdType::User
        };
        let i = self.k.add_production(p, o, ty);
        self.sync_prod_flags(i);
    }

    /// The kernel's rule of a name.
    pub fn kprod(&self, name: &str) -> Option<u32> {
        let r = self.kprod_fast(name);
        if env_flag("KPRODCHK") {
            let slow = self.k.prods.iter().rposition(|q| q.name == name && !q.excised && q.ty != crate::kernel::core::ProdType::Justification).map(|i| i as u32);
            assert_eq!(r, slow, "kprod {}", name);
        }
        r
    }

    /// The live rule of a name, through the Rete's name index.
    fn kprod_fast(&self, name: &str) -> Option<u32> {
        let &pi = self.k.prod_ix.get(name)?;
        let i = self.k.pinfo[pi as usize].prod;
        if i == crate::kernel::list::NIL {
            return None;
        }
        let q = &self.k.prods[i as usize];
        (q.name == name && !q.excised && q.ty != crate::kernel::core::ProdType::Justification).then_some(i)
    }

    /// Give a kernel rule its command-line flags (`production watch`, `:interrupt`/`break`).
    pub(crate) fn sync_prod_flags(&mut self, i: u32) {
        let name = self.k.prods[i as usize].name.clone();
        let q = &mut self.k.prods[i as usize];
        q.trace_firings = self.ord.pwatch.contains(&name);
        let on = self.ord.int_prods.contains_key(&name);
        if !on {
            q.interrupt = 0;
        } else if q.interrupt == 0 {
            q.interrupt = 1;
        }
    }

    /// `soar init` / `soar stop` (the others come later).
    fn cmd_soar(&mut self, argv: &[String]) -> Result<String, String> {
        // (a negative number is a value, not an option: the option parser passes it through)
        if argv[1..].iter().any(|a| a.starts_with('-') && !(a.len() > 1 && a[1..].parse::<f64>().is_ok())) {
            // (`SoarCommand::Parse`: the old set-stop-phase / waitsnc options name the value)
            const OPTS: [opts::Opt; 12] = [
                ('e', "enable", 0),
                ('e', "on", 0),
                ('d', "disable", 0),
                ('d', "off", 0),
                ('A', "AfterPhaseIgnored", 0),
                ('B', "BeforePhaseIgnored", 0),
                ('a', "apply", 0),
                ('d', "decide", 0),
                ('i', "input", 0),
                ('o', "output", 0),
                ('p', "propose", 0),
                ('s', "self", 0),
            ];
            let (os, non) = opts::process_options(argv, &OPTS).map_err(|e| format!("{}\nUse 'soar ?' and 'help soar' to learn more about the soar command.", e))?;
            let mut val: Option<(&str, &str)> = None;
            for (c, _) in &os {
                match c {
                    'e' => val = Some(("on", "")),
                    'a' => val = Some(("apply", "")),
                    'd' => val = Some(("decide", "off")),
                    'i' => val = Some(("input", "")),
                    'o' => val = Some(("output", "")),
                    'p' => val = Some(("propose", "")),
                    's' => {
                        self.request_stop();
                        return Ok(String::new());
                    }
                    _ => {}
                }
            }
            let mut a: Vec<String> = vec![argv[0].clone()];
            a.extend(non.iter().cloned());
            if let Some((v, alt)) = val {
                a.truncate(2);
                if a.len() < 2 {
                    a.push(String::new());
                }
                a.push(v.to_string());
                a.push(alt.to_string());
            }
            return self.cmd_soar(&a);
        }
        match argv.get(1).map(|s| s.as_str()) {
            Some("init") => {
                self.hook(run::RunEv::BeforeReinit);
                self.reinit_event(true);
                // (a `wm watch` filter keeps the old identifier, which no new one matches)
                for f in self.k.wme_filters.iter_mut() {
                    for y in [&mut f.0, &mut f.1, &mut f.2] {
                        if matches!(y, crate::sym::Sym::Id(_)) {
                            *y = crate::sym::Sym::Id(u64::MAX);
                        }
                    }
                }
                self.emit_events();
                // `AgentSML::Reinitialize`; `reset_hash_table(MP_identifier)` reports the
                // identifiers a refcount leak kept (here the `smem --remove` instances)
                let leaked = std::mem::take(&mut self.k.smem_leaked).len();
                if leaked > 0 && self.output_params.warnings {
                    self.print(&format!("{} identifiers still exist.  Forcing deletion.\n", leaked));
                }
                self.k.reinitialize_soar();
                self.k.events.clear();
                self.k.init_agent_memory();
                self.last_dc = 0;
                self.last_fc = 0;
                self.in_phase = false;
                self.last_out = vec![];
                self.out_nil = 0;
                self.dec_phases = 0;
                // (`reset_statistics` resets the timers)
                self.timer_kernel = 0.0;
                self.timer_total = 0.0;
                self.out_gen = 0;
                self.maxs = run::MaxStats::default();
                self.cli_wmes.clear();
                // (the trace of the new top state goes out through the print and XML events,
                // not in the command's result)
                self.emit_events();
                if let Some(io) = self.io.clone() {
                    io.borrow_mut().reinit();
                    // (a host sees the new top state's trace through the print event)
                    if self.run_hook.is_none() && !self.out.is_empty() {
                        let t = std::mem::take(&mut self.out);
                        io.borrow_mut().prints.push(t);
                    }
                }
                self.hook(run::RunEv::Reinit);
                self.reinit_event(false);
                self.xml_flush();
                Ok("\nAgent reinitialized.\n".into())
            }
            Some("stop") => {
                self.request_stop();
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
            return Ok(format!("{}\n", self.k.decision_phases_count));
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
        use crate::kernel::core::ProdType;
        let k = &self.k;
        let count = |t: ProdType| k.prods.iter().filter(|p| p.ty == t && !p.excised).count();
        let (nd, nu, nj, nc) = (count(ProdType::Default), count(ProdType::User), count(ProdType::Justification), count(ProdType::Chunk));
        let dcs = k.decision_phases_count;
        let ec = k.e_cycle_count;
        let f3 = |x: f64| format!("{:.3}", x);
        let mut o = String::new();
        o.push_str(&format!("{} on {} at {}\n\n", crate::product_version(), crate::host_name(), crate::now_ctime_utc()));
        o.push_str(&format!("{} productions ({} default, {} user, {} chunks)\n", nd + nu + nc, nd, nu, nc));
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
        o.push_str(&format!("Values from single timers:\n Kernel CPU Time: {:>11.3} sec. \n Total  CPU Time: {:>11.3} sec.\n\n", self.timer_kernel, self.timer_total));
        let kms = self.timer_kernel * 1000.0;
        let per = |n: u64| f3(if n > 0 { kms / n as f64 } else { 0.0 });
        o.push_str(&format!("{} decisions ({} msec/decision)\n", dcs, per(dcs)));
        o.push_str(&format!("{} elaboration cycles ({} ec's per dc, {} msec/ec)\n", ec, f3(if dcs > 0 { ec as f64 / dcs as f64 } else { 0.0 }), per(ec)));
        o.push_str(&format!("{} inner elaboration cycles\n", k.inner_e_cycle_count));
        o.push_str(&format!(
            "{} p-elaboration cycles ({} pe's per dc, {} msec/pe)\n",
            k.pe_cycle_count,
            f3(if dcs > 0 { k.pe_cycle_count as f64 / dcs as f64 } else { 0.0 }),
            per(k.pe_cycle_count)
        ));
        o.push_str(&format!(
            "{} production firings ({} pf's per ec, {} msec/pf)\n",
            k.production_firing_count,
            f3(if ec > 0 { k.production_firing_count as f64 / ec as f64 } else { 0.0 }),
            per(k.production_firing_count)
        ));
        let (adds, rems) = (k.wme_addition_count, k.wme_removal_count);
        o.push_str(&format!("{} wme changes ({} additions, {} removals)\n", adds + rems, adds, rems));
        let mean = if k.num_wm_sizes_accumulated > 0 { k.cumulative_wm_size / k.num_wm_sizes_accumulated as f64 } else { 0.0 };
        o.push_str(&format!("WM size: {} current, {} mean, {} maximum\n\n", k.num_wmes_in_rete, f3(mean), k.max_wm_size));
        o
    }

    /// Working-memory changes so far (additions and removals).
    pub(crate) fn wm_changes(&self) -> u64 {
        self.k.wme_addition_count + self.k.wme_removal_count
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
    fn var(t: &crate::syntax::Test) -> Option<&str> {
        t.iter().find_map(|s| match s {
            STest::Var(v) => Some(v.as_str()),
            _ => None,
        })
    }
    let has = |l: &[&str], v: &str| l.iter().any(|x| crate::sym::str_eq(x, v));
    let pos: Vec<&crate::syntax::Pat> = p.conds.iter().filter_map(|c| if let Cond::Pos(q) = c { Some(q) } else { None }).collect();
    let vals: Vec<&str> = pos.iter().filter_map(|q| var(&q.val)).collect();
    let mut roots: Vec<&str> = vec![];
    for q in &pos {
        if let Some(v) = var(&q.id) {
            if !has(&vals, v) && !has(&roots, v) {
                roots.push(v);
            }
        }
    }
    roots
        .into_iter()
        .filter(|r| !pos.iter().any(|q| q.goal && var(&q.id).is_some_and(|v| crate::sym::str_eq(v, r))))
        .map(|r| r.to_string())
        .collect()
}

/// The reorderer's warnings for unconnected roots. (Soar appends each to the same string and
/// prints the whole string each time, so the k-th root repeats the ones before it.)
pub(crate) fn connect_warnings(p: &crate::syntax::Production) -> String {
    let mut acc = String::new();
    let mut out = String::new();
    for v in unconnected_roots(p) {
        acc.push_str(&format!("\nWarning: On the LHS of production {}, identifier <{}> is not connected to any goal or impasse.\n", p.name, v));
        out.push_str(&acc);
    }
    out
}

/// A debugging switch from the environment, read once.
fn env_flag(name: &'static str) -> bool {
    thread_local! {
        static FLAGS: std::cell::RefCell<Vec<(&'static str, bool)>> = const { std::cell::RefCell::new(Vec::new()) };
    }
    FLAGS.with(|m| {
        let mut m = m.borrow_mut();
        if let Some(x) = m.iter().find(|x| crate::sym::str_eq(x.0, name)) {
            return x.1;
        }
        let b = std::env::var_os(name).is_some();
        m.push((name, b));
        b
    })
}


/// A rule of production memory. A rule parsed from source text keeps only its header (name,
/// flags) and that text, and `full` parses the text again when the conditions or actions are
/// needed (printing, `production-find` and the like): the kernel holds the rule as it matches.
#[derive(Clone, Debug)]
pub struct PmRule {
    pub name: String,
    pub template: bool,
    pub chunk: bool,
    /// The rule (without its name, kept above); its conditions, actions and literals are
    /// empty while `lazy`.
    head: Production,
    lazy: bool,
    /// `parse::body_key` of the rule.
    pub body: u128,
    /// A Soar-RL rule: one numeric-indifferent preference action.
    pub rl: bool,
}

impl PmRule {
    pub fn new(mut p: Production) -> PmRule {
        let body = crate::parse::body_key_of(&p);
        let rl = p.acts.len() == 1 && matches!(p.acts[0], crate::syntax::Action::Pref(_, _, crate::syntax::PrefKind::NumericIndiff, _, _));
        let lazy = p.src.0.is_some() && !env_flag("KPMFULL");
        if lazy {
            if env_flag("KPMCHK") {
                let q = crate::parse::reparse(p.src.0.as_deref().unwrap_or("")).expect("reparse");
                assert!(q.conds == p.conds && q.acts == p.acts && q.lits == p.lits && q.name == p.name && q.support == p.support && q.template == p.template && q.chunk == p.chunk, "reparse of {}", p.name);
            }
            p.conds = Vec::new();
            p.acts = Vec::new();
            p.lits = Vec::new();
        }
        let name = std::mem::take(&mut p.name);
        PmRule { name, template: p.template, chunk: p.chunk, head: p, lazy, body, rl }
    }
    /// What the duplicate check of sourcing needs of it.
    pub fn info(&self) -> crate::parse::SrcInfo {
        crate::parse::SrcInfo { name: self.name.clone(), body: self.body, warn: String::new() }
    }
    /// The whole rule.
    pub fn full(&self) -> Production {
        if self.lazy {
            if let Ok(mut p) = crate::parse::reparse(self.head.src.0.as_deref().unwrap_or("")) {
                // (the text, without the parser's body key: the caller may change the rule)
                p.src = crate::syntax::SrcText(self.head.src.0.clone(), 0);
                return p;
            }
        }
        Production { name: self.name.clone(), ..self.head.clone() }
    }
}
