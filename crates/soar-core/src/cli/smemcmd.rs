//! The `smem` command (Soar 9.6.6 `cli_smem.cpp`, `smem_settings.cpp`): settings, the summary
//! and settings screens, and the live `--add`, `--remove`, `--query`, `--clear`, `--init`,
//! `--history`, `--stats`, `--timers` and `--backup` operations on the agent's store.

use super::Agent;
use crate::parse::SMemOp;
use crate::sym::Sym;

/// How a parameter's values are checked (`soar_module` parameter kinds and predicates).
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Bool,
    Choice(&'static [&'static str]),
    /// An integer, and whether it must be greater than 1.
    Int(bool),
    Unsigned,
    /// A decimal that must be greater than 0.
    Pos,
    IntSet,
    Path,
}

/// The parameters in Soar's order: name, kind, default, protected while the database is open.
const PARAMS: &[(&str, Kind, &str, bool)] = &[
    ("learning", Kind::Bool, "off", false),
    ("spreading", Kind::Bool, "off", false),
    ("database", Kind::Choice(&["memory", "file"]), "memory", false),
    ("append", Kind::Bool, "on", false),
    ("path", Kind::Path, "", false),
    ("lazy-commit", Kind::Bool, "on", true),
    ("timers", Kind::Choice(&["off", "one", "two", "three"]), "off", false),
    ("page-size", Kind::Choice(&["1k", "2k", "4k", "8k", "16k", "32k", "64k"]), "8k", true),
    ("cache-size", Kind::Int(true), "10000", true),
    ("optimization", Kind::Choice(&["safety", "performance"]), "performance", true),
    ("thresh", Kind::Int(false), "100", true),
    ("activate-on-query", Kind::Bool, "on", false),
    ("activate-on-add", Kind::Bool, "off", false),
    ("activation-mode", Kind::Choice(&["recency", "frequency", "base-level"]), "recency", false),
    ("base-decay", Kind::Pos, "5e-1", false),
    ("base-update-policy", Kind::Choice(&["stable", "naive", "incremental"]), "stable", false),
    ("base-unused-age-offset", Kind::Int(false), "0", true),
    ("base-incremental-threshes", Kind::IntSet, "10", false),
    ("initial-variable-id", Kind::Unsigned, "1", true),
    ("spreading-baseline", Kind::Pos, "1e-4", false),
    ("spreading-continue-probability", Kind::Pos, "9e-1", false),
    ("spreading-limit", Kind::Int(false), "300", true),
    ("spreading-depth-limit", Kind::Int(false), "10", true),
    ("spreading-loop-avoidance", Kind::Bool, "off", false),
    ("base-inhibition", Kind::Bool, "off", false),
    ("spreading-edge-updating", Kind::Bool, "off", false),
    ("spreading-edge-update-factor", Kind::Pos, "9.9e-1", false),
    ("spreading-wma-source", Kind::Bool, "off", false),
];

/// The settings of the `smem` command, with whether the database is open.
#[derive(Clone, Debug)]
pub struct SMemParams {
    pub vals: Vec<(String, String)>,
    pub connected: bool,
}

impl Default for SMemParams {
    fn default() -> Self {
        SMemParams { vals: PARAMS.iter().map(|p| (p.0.to_string(), p.2.to_string())).collect(), connected: false }
    }
}

impl SMemParams {
    pub fn get(&self, k: &str) -> &str {
        self.vals.iter().find(|x| x.0 == k).map(|x| x.1.as_str()).unwrap_or("")
    }
    /// A value as `get_string` prints it (decimals through Soar's shared double formatter).
    pub fn show(&self, k: &str) -> String {
        let v = self.get(k);
        match PARAMS.iter().find(|p| p.0 == k) {
            Some((_, Kind::Pos, _, _)) => super::smemcli::cxx_double(v.parse::<f64>().unwrap_or(0.0), 16, false),
            _ => v.to_string(),
        }
    }
    fn put(&mut self, k: &str, v: String) {
        if let Some(x) = self.vals.iter_mut().find(|x| x.0 == k) {
            x.1 = v;
        }
    }
}

/// `concatJustified`: `a` and `b` with spaces between to fill `w` columns.
fn just(a: &str, b: &str, w: usize) -> String {
    let n = w.saturating_sub(a.len() + b.len()).max(1);
    format!("{}{}{}", a, " ".repeat(n), b)
}

/// A value as the parameter keeps it (`get_string`).
fn canon(kind: Kind, v: &str) -> Option<String> {
    match kind {
        Kind::Bool => (v == "on" || v == "off").then(|| v.to_string()),
        Kind::Choice(cs) => cs.contains(&v).then(|| v.to_string()),
        Kind::Int(gt1) => v.parse::<i64>().ok().filter(|x| !gt1 || *x > 1).map(|x| x.to_string()),
        Kind::Unsigned => v.parse::<u64>().ok().map(|x| x.to_string()),
        Kind::Pos => v.parse::<f64>().ok().filter(|x| *x > 0.0).map(|x| format!("{:e}", x)),
        Kind::IntSet => {
            let xs: Option<Vec<i64>> = v.split(',').map(|t| t.trim().parse::<i64>().ok()).collect();
            xs.filter(|xs| !xs.is_empty()).map(|mut xs| {
                xs.sort();
                xs.dedup();
                xs.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(", ")
            })
        }
        Kind::Path => Some(v.to_string()),
    }
}

impl Agent {
    /// Apply the activation and spreading settings to the store (as an agent built with them
    /// would have them).
    fn smem_apply_params(&mut self) {
        let p = &self.smem_params;
        // (`activation-mode` first: spreading needs base-level activation already set;
        // `spreading` last: the spreading parameters cannot change once it is on)
        let mut vals: Vec<&(String, String)> = p.vals.iter().collect();
        vals.sort_by_key(|(k, _)| match k.as_str() {
            "activation-mode" => 0,
            "spreading" => 2,
            _ => 1,
        });
        // (positive reals are kept as Soar prints them, `1e-2`; the file reader takes `0.01`)
        let plain = |v: &str| -> String {
            match v.parse::<f64>() {
                Ok(x) if v.contains('e') => format!("{}", x),
                _ => v.replace(", ", ","),
            }
        };
        let text: String = vals.iter().map(|(k, v)| format!("smem --set {} {}\n", k, plain(v))).collect();
        if let Ok(cfg) = crate::config::smem_config(&text) {
            let d = self.k.smem_mut();
            d.activate_on_query = cfg.activate_on_query;
            d.frequency = cfg.frequency;
            d.base_level = cfg.base_level;
            d.base_decay = cfg.base_decay;
            d.base_update = cfg.base_update;
            d.base_threshes = cfg.base_threshes.clone();
            d.base_offset = cfg.base_offset;
            d.base_inhibition = cfg.base_inhibition;
            d.thresh = cfg.thresh;
            d.activate_on_add = cfg.activate_on_add;
            d.spreading = cfg.spreading;
            d.sp_baseline = cfg.sp_baseline;
            d.sp_continue = cfg.sp_continue;
            d.sp_limit = cfg.sp_limit;
            d.sp_depth = cfg.sp_depth;
            d.sp_loop = cfg.sp_loop;
            d.sp_wma_source = cfg.sp_wma_source;
            d.sp_edge_upd = cfg.sp_edge_upd;
            d.sp_edge_factor = cfg.sp_edge_factor;
        }
        self.k.smem_on = self.smem_params.get("learning") == "on";
    }

    /// `smem --set K V` (also `--enable`/`--disable`): the message, or the error.
    pub fn smem_set(&mut self, k: &str, v: &str) -> Result<String, String> {
        let Some(&(name, kind, _, prot)) = PARAMS.iter().find(|p| p.0 == k) else {
            return Err("Invalid SMem parameter.".into());
        };
        let Some(val) = canon(kind, v) else {
            return Err("Invalid setting for SMem parameter.".into());
        };
        let p = &self.smem_params;
        if name == "spreading" && p.get("activation-mode") != "base-level" {
            return Err("Spreading activation cannot be turned on until the 'activation-mode' is also set to base-level.\nRun 'smem --set activation-mode base-level' first if you intend to use spreading.".into());
        }
        if name == "activation-mode" && p.get("activation-mode") == "base-level" && p.get("spreading") == "on" {
            return Err("activation-mode cannot be changed while spreading activation is on.".into());
        }
        if p.get("spreading") == "on"
            && ["spreading-baseline", "spreading-depth-limit", "spreading-limit", "spreading-loop-avoidance", "spreading-continue-probability", "spreading-wma-source"]
                .contains(&name)
        {
            return Err("Some spreading activation settings cannot be changed once spreading activation has been turned on.".into());
        }
        if name == "initial-variable-id" && val == "0" {
            return Err("The id counter must be at least 1.\n".into());
        }
        if prot && p.connected && name != "initial-variable-id" {
            return Err("This parameter is protected while the semantic memory database is open.".into());
        }
        let last_db = p.get("database").to_string();
        let connected = p.connected;
        self.smem_params.put(name, val);
        self.smem_apply_params();
        let mut m = format!("{} is now {}\n", name, v);
        if connected && ((name == "database" && self.smem_params.get("database") != last_db) || name == "path") {
            m.push_str("To finalize database switch, issue an smem --init command.\n\n");
        }
        if name == "append" && self.smem_params.get("append") == "off" {
            m.push_str("Warning: Since append mode is off, starting/reinitializing,\n         Soar will erase the semantic memory database.\n\n");
        }
        Ok(m)
    }

    /// The agent's symbols, for `smem --remove` and `--query` (`SMemDB.cliRemove`).
    fn agent_symbols(&self) -> std::collections::HashSet<Sym> {
        let text: String = self.pm.iter().map(|p| p.full().to_soar()).collect::<Vec<_>>().join("\n");
        let mut s: std::collections::HashSet<Sym> = crate::config::symbol_order(&text).into_iter().collect();
        for (w, _, _) in self.k.wm_view() {
            s.insert(w.attr.clone());
            s.insert(w.val.clone());
        }
        s
    }

    pub fn cmd_smem(&mut self, argv: &[String]) -> Result<String, String> {
        let a: Vec<&str> = argv.iter().map(|s| s.as_str()).collect();
        let opt = |o: &str| -> Option<char> {
            Some(match o {
                "-a" | "--add" => 'a',
                "-b" | "--backup" => 'b',
                "-c" | "--clear" => 'c',
                "-d" | "--disable" | "--off" => 'd',
                "-e" | "--enable" | "--on" => 'e',
                "-g" | "--get" => 'g',
                "-h" | "--history" => 'h',
                "-i" | "--init" => 'i',
                "-P" | "--precalculate" => 'P',
                "-q" | "--query" => 'q',
                "-r" | "--remove" => 'r',
                "-s" | "--set" => 's',
                "-S" | "--stats" => 'S',
                "-t" | "--timers" => 't',
                "-x" | "--export" => 'x',
                _ => return None,
            })
        };
        let mut op: Option<char> = None;
        let mut rest: Vec<&str> = vec![];
        for w in &a[1..] {
            if w.starts_with('-') && w.len() > 1 && w.parse::<f64>().is_err() {
                let Some(c) = opt(w) else {
                    return Err(format!("No such option: {}", w.trim_start_matches('-')));
                };
                if op.is_some() {
                    return Err("smem takes only one option at a time.".into());
                }
                op = Some(c);
            } else {
                rest.push(w);
            }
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
        let Some(op) = op else {
            if rest.is_empty() {
                return Ok(self.smem_summary());
            }
            if rest.len() == 1 && rest[0].starts_with('?') {
                return Ok(self.smem_settings_screen());
            }
            return Err("Too many arguments.".into());
        };
        match op {
            'e' | 'd' => {
                nargs(0, 0)?;
                self.smem_params.put("learning", if op == 'e' { "on".into() } else { "off".into() });
                self.smem_apply_params();
                Ok(if op == 'e' { "Semantic memory enabled.\n".into() } else { "Semantic memory disabled.\n".into() })
            }
            'g' => {
                nargs(1, 1)?;
                match PARAMS.iter().find(|p| p.0 == rest[0]) {
                    Some(p) => Ok(format!("{} is {}\n", p.0, self.smem_params.show(p.0))),
                    None => Err("Invalid semantic memory parameter.  Use 'help smem' to see list of valid settings.".into()),
                }
            }
            's' => {
                nargs(2, 2)?;
                self.smem_set(rest[0], rest[1])
            }
            'a' => {
                nargs(1, 1)?;
                self.smem_params.connected = true;
                match crate::config::smem_config(&format!("smem --add {{{}}}", rest[0])) {
                    Ok(cfg) => {
                        for o in &cfg.ops {
                            if let SMemOp::Add(cls) = o {
                                self.print(&crate::parse::add_marks(cls));
                                self.k.smem_mut().add_clauses(cls);
                            }
                        }
                        Ok(String::new())
                    }
                    Err(_) => Err("Error parsing clause #0".into()),
                }
            }
            'r' | 'q' => {
                nargs(1, 2)?;
                self.smem_params.connected = true;
                let word = if op == 'r' { "--remove" } else { "--query" };
                let Ok(cfg) = crate::config::smem_config(&format!("smem {} {{{}}}", word, rest[0])) else {
                    return Err(if op == 'r' { "Error while attempting removal.\n".into() } else { "Error while parsing query\nError parsing clause #0.".into() });
                };
                let Some(o) = cfg.ops.into_iter().next() else { return Ok(String::new()) };
                let syms = self.agent_symbols();
                let known = |y: &Sym| syms.contains(y);
                match &o {
                    SMemOp::Remove(r, at) => {
                        let mut vals = vec![];
                        let mm = self.k.smem().remove_message(r, at, &known, &mut vals);
                        let mut leaked = std::mem::take(&mut self.k.smem_leaked);
                        let ids = self.k.smem().remove_leaks(r, at, &vals, &mut leaked);
                        self.k.smem_leaked = leaked;
                        let m = mm?;
                        self.k.smem_mut().run_op(&known, &o);
                        self.k.letter_counts[(b'L' - b'A') as usize] += ids;
                        // (the `@` goes to the print stream; the rest is the command's result)
                        self.print("@");
                        Ok(m[1..].to_string())
                    }
                    SMemOp::Query(els) => {
                        self.k.smem_mut().run_op(&known, &o);
                        let n = rest.get(1).and_then(|x| x.parse::<usize>().ok()).unwrap_or(1);
                        let m = self.k.smem().query_message(els, n);
                        let text = rest[0].to_string();
                        self.query_effects(&text, els);
                        m
                    }
                    _ => Ok(String::new()),
                }
            }
            'c' => {
                nargs(0, 0)?;
                if self.smem_params.connected {
                    self.k.smem_mut().clear_store();
                    Ok("Semantic memory system cleared.\n".into())
                } else {
                    // (the command fails without an error message; SML reports the failure)
                    Ok("Semantic memory is not enabled. Could not clear.\ncommand failed (see return string for details)\n".into())
                }
            }
            'i' => {
                nargs(0, 0)?;
                self.smem_params.connected = true;
                let mut m = String::from("Semantic memory system re-initialized.\n");
                if self.smem_params.get("append") == "on" {
                    m.push_str("Note: Since append mode is on, smem --init does not clear the database.\n      Use smem --clear to clear the contents.\n");
                }
                Ok(m)
            }
            'h' => {
                nargs(0, 1)?;
                self.smem_params.connected = true;
                let Some(t) = rest.first() else { return Err("No history found.".into()) };
                let t = t.trim_start_matches('@');
                let n = match t.parse::<u64>() {
                    Ok(n) => Some(n).filter(|n| self.k.smem().ltis.contains(n)),
                    Err(_) => self.k.smem().cli_lti(&crate::parse::CliVal::Alias(t.to_string())),
                };
                let Some(n) = n else { return Err("LTI not found.".into()) };
                Ok(format!("{}\n", self.smem_history(n)))
            }
            'S' => {
                nargs(0, 1)?;
                self.smem_params.connected = true;
                let d = self.k.smem();
                let stats: Vec<(&str, String)> = vec![
                    ("SQLite Version:", "3.0".into()),
                    ("Memory Usage:", "0 bytes".into()),
                    ("Memory Highwater:", "0 bytes".into()),
                    ("Retrieves:", "0".into()),
                    ("Queries:", "0".into()),
                    ("Stores:", "0".into()),
                    ("Activation Updates:", "0".into()),
                    ("Nodes:", d.ltis.len().to_string()),
                    ("Edges:", d.edges.len().to_string()),
                    ("Spread Size:", "0".into()),
                ];
                if let Some(s) = rest.first() {
                    let key = s.to_lowercase();
                    return match stats.iter().find(|x| x.0.trim_end_matches(':').to_lowercase().replace(' ', "-") == key) {
                        Some(x) => Ok(format!(" {}\n", x.1)),
                        None => Err("Invalid statistic.".into()),
                    };
                }
                let mut o = header("Semantic Memory Statistics", 40);
                for (k, v) in stats {
                    o.push_str(&just(k, &v, 40));
                    o.push('\n');
                }
                Ok(o)
            }
            't' => {
                nargs(0, 1)?;
                let names = ["_total", "smem_api", "smem_hash", "smem_init", "smem_query", "smem_ncb_retrieval", "smem_storage", "three_activation"];
                if let Some(s) = rest.first() {
                    return if names.contains(s) { Ok(" 0\n".into()) } else { Err("Invalid timer.".into()) };
                }
                let mut o = header("Semantic Memory Timers", 40);
                for n in names {
                    o.push_str(&just(&format!("{}:", n), "0", 40));
                    o.push('\n');
                }
                Ok(o)
            }
            'b' => {
                nargs(1, 1)?;
                std::fs::write(self.db.path(rest[0]), crate::store::render(&crate::store::put_smem(self.k.smem())))
                    .map_err(|e| format!("Error while backing up database: {}", e))?;
                Ok(format!("Semantic memory database backed up to {}\n", rest[0]))
            }
            'P' => {
                nargs(0, 0)?;
                Ok(String::new())
            }
            'x' => {
                nargs(1, 2)?;
                if !self.smem_params.connected {
                    return Err("Cannot export smem: smem database not connected.".into());
                }
                let root = match rest.get(1) {
                    None => None,
                    Some(a) => {
                        let t = a.strip_prefix('@').unwrap_or(a);
                        let d = self.k.smem();
                        let n = match t.parse::<u64>() {
                            Ok(n) => d.ltis.contains(&n).then_some(n),
                            Err(_) => d.aliases.iter().find(|x| x.0 == t).map(|x| x.1),
                        };
                        match n {
                            Some(n) => Some(n),
                            None => return Err("LTI not found.".into()),
                        }
                    }
                };
                let text = self.smem_export(root) + "\n";
                std::fs::write(rest[0], text).map_err(|_| "Error opening file.".to_string())?;
                Ok(format!("Exported semantic memory to file '{}'.\n", rest[0]))
            }
            _ => Err("Unknown option.".into()),
        }
    }

    /// `print_smem_object` with the access history.
    fn smem_history(&self, n: u64) -> String {
        let d = self.k.smem();
        let act = d.lti_act.iter().find(|x| x.0 == n).map(|x| x.1).unwrap_or(0.0);
        let mut s = d.print_ltm(n, act);
        if let Some(h) = d.hist_of(n) {
            let hs: Vec<String> = h.iter().filter(|t| **t != 0).map(|t| format!("-{}", d.clock as i64 - *t as i64)).collect();
            if !hs.is_empty() {
                s.push_str("SMem Access Cycle History\n[");
                s.push_str(&hs.join(", "));
                s.push_str("]\n");
            }
        }
        s
    }

    fn smem_summary(&self) -> String {
        let p = &self.smem_params;
        let mut o = String::new();
        o.push_str("====================================================\n");
        o.push_str("              Semantic Memory Summary\n");
        o.push_str("====================================================\n");
        o.push_str(&format!("{}   \n", just("Enabled", p.get("learning"), 52)));
        let storage = if p.get("database") == "memory" { "Memory" } else { "File" };
        let app = if p.get("append") == "on" { "(append after init)" } else { "(overwrite after init)" };
        o.push_str(&format!("{}   {}\n", just("Storage", storage, 52), app));
        if !p.get("path").is_empty() {
            o.push_str(&format!("{}   \n", just("path", p.get("path"), 52)));
        }
        o.push_str("----------------------------------------------------\n");
        let d = self.k.smem();
        let (nodes, edges) = if p.connected { (d.ltis.len(), d.edges.len()) } else { (0, 0) };
        o.push_str(&format!("{}   \n", just("Nodes", &nodes.to_string(), 52)));
        o.push_str(&format!("{}   \n", just("Edges", &edges.to_string(), 52)));
        // (SQLite's memory use; Soar 9.6.6's in-memory database reports this figure)
        o.push_str(&format!("{}   bytes\n", just("Memory Usage", if p.connected { "1001560" } else { "0" }, 52)));
        o.push_str("----------------------------------------------------\n");
        o.push_str("For a full list of smem's sub-commands and settings:  smem ?");
        o
    }

    fn smem_settings_screen(&self) -> String {
        let p = &self.smem_params;
        let l = |a: &str, b: &str, c: &str| format!("{}   {}\n", just(a, b, 55), c);
        let mut o = String::new();
        o.push_str("=======================================================\n");
        o.push_str("-      Semantic Memory Sub-Commands and Options       -\n");
        o.push_str("=======================================================\n");
        o.push_str(&l("enabled", p.get("learning"), ""));
        o.push_str(&l("database", p.get("database"), "Store database in memory or file"));
        o.push_str(&l("append", p.get("append"), "Append or overwrite after init"));
        o.push_str(&l("path", p.get("path"), "Path to database on disk"));
        o.push_str("-------------------------------------------------------\n");
        o.push_str(&l("smem [? | help]", "", "Print this help screen"));
        o.push_str(&l("smem [--enable | --disable ]", "", "Enable/disable semantic memory"));
        o.push_str(&l("smem [--get | --set] ", "<option> [<value>]", "Print or set value of an SMem parameter"));
        o.push_str(&l("smem --add", "{ (id ^attr value)* }", "Add concepts to semantic memory"));
        o.push_str(&l("smem --backup", "<filename>", "Saves a copy of database"));
        o.push_str(&l("smem --clear", "", "Deletes all semantic knowledge"));
        o.push_str(&l("smem --export", "<filename> [<LTI>]", "Export database to text file"));
        o.push_str(&l("smem --init ", "", "Reinitialize semantic memory store"));
        o.push_str(&l("smem --query ", "{(cue)* [<num>]}", "Query for concepts in semantic store matching cue"));
        o.push_str(&l("smem --remove", "{ (id [^attr [value]])* }", "Remove semantic memory structures"));
        o.push_str("------------------------ Printing ---------------------\n");
        o.push_str(&l("print", "@", "Print all of semantic memory"));
        o.push_str(&l("print", "<LTI>", "Print specific semantic memory"));
        o.push_str(&l("smem --history", "<LTI>", "Print activation history for some LTM"));
        o.push_str("---------------------- Activation --------------------\n");
        o.push_str(&l("activation-mode", p.get("activation-mode"), "recency, frequency, base-level"));
        o.push_str(&l("activate-on-query", p.get("activate-on-query"), "on, off"));
        o.push_str(&l("base-decay", &p.show("base-decay"), "Decay parameter for base-level activation computation"));
        o.push_str(&l("base-update-policy", p.get("base-update-policy"), "stable, naive, incremental"));
        o.push_str(&l("base-incremental-threshes", p.get("base-incremental-threshes"), "integer > 0"));
        o.push_str(&l("thresh", p.get("thresh"), "integer >= 0"));
        o.push_str(&l("base-inhibition", p.get("base-inhibition"), "on, off"));
        o.push_str("------------ Experimental Spreading Activation --------\n");
        o.push_str(&l("spreading", p.get("spreading"), "on, off"));
        o.push_str(&l("spreading-limit", p.get("spreading-limit"), "integer > 0"));
        o.push_str(&l("spreading-depth-limit", p.get("spreading-depth-limit"), "integer > 0"));
        o.push_str(&l("spreading-baseline", &p.show("spreading-baseline"), "1 > decimal > 0"));
        o.push_str(&l("spreading-continue-probability", &p.show("spreading-continue-probability"), "1 > decimal > 0"));
        o.push_str(&l("spreading-loop-avoidance", p.get("spreading-loop-avoidance"), "on, off"));
        o.push_str(&l("spreading-edge-updating", p.get("spreading-edge-updating"), "on, off"));
        o.push_str(&l("spreading-wma-source", p.get("spreading-wma-source"), "on, off"));
        o.push_str(&l("spreading-edge-update-factor", &p.show("spreading-edge-update-factor"), "1 > decimal > 0"));
        o.push_str("------------- Database Optimization Settings ----------\n");
        o.push_str(&l("lazy-commit", p.get("lazy-commit"), "Delay writing semantic store until exit"));
        o.push_str(&l("optimization", p.get("optimization"), "safety, performance"));
        o.push_str(&l("cache-size", p.get("cache-size"), "Number of memory pages used for SQLite cache"));
        o.push_str(&l("page-size", p.get("page-size"), "Size of each memory page used"));
        o.push_str("----------------- Timers and Statistics ---------------\n");
        o.push_str(&l("timers <detail>", p.get("timers"), "How detailed timers should be (use --set)"));
        o.push_str(&l("smem --timers ", "[<timer>]", "Print timer summary or specific statistic"));
        o.push_str(&l("smem --stats", "[<stat>]", "Print statistic summary or specific statistic"));
        o.push_str("                  ---------------------\n");
        o.push_str("Detail: off, one, two, three\n");
        o.push_str("Timers: smem_api, smem_hash, smem_init, smem_query,\n");
        o.push_str("        smem_ncb_retrieval, three_activation\n");
        o.push_str("        smem_storage, _total\n");
        o.push_str("Stats:  act_updates, db-lib-version, edges, mem-usage,\n");
        o.push_str("        mem-high, nodes, queries, retrieves, stores\n");
        o.push_str("-------------------------------------------------------\n\n");
        o.push_str(&format!("{:<58}help smem\n", "For a detailed explanation of these settings:  "));
        o
    }
}

/// `PrintCLIMessage_Header`.
fn header(h: &str, w: usize) -> String {
    let hw = h.len() + 2;
    let l = (w - hw) / 2;
    let r = w - l - hw;
    let sep = "=".repeat(w);
    format!("{}\n{} {} {}\n{}\n", sep, " ".repeat(l), h, " ".repeat(r), sep)
}
