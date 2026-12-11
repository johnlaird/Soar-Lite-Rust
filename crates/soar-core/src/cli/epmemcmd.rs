//! The `epmem` command (cli_epmem.cpp `DoEpMem`, cli_Commands.h `EpMemCommand`), in the
//! Soar-Rust build: episodic memory's parameters, statistics, timers and episode printing.

use super::Agent;

fn onoff(b: bool) -> String {
    (if b { "on" } else { "off" }).to_string()
}

const TRIGGERS: &[&str] = &["output", "dc", "none"];
const FORCES: &[&str] = &["off", "remember", "ignore"];
const ORDERS: &[&str] = &["undefined", "dfs", "mcv"];
const PAGES: &[&str] = &["1k", "2k", "4k", "8k", "16k", "32k", "64k"];
const TIMERS: &[&str] = &["off", "one", "two", "three"];
const PARAMS: &[&str] = &[
    "learning", "phase", "trigger", "force", "exclusions", "database", "append", "path", "lazy-commit", "graph-match",
    "balance", "timers", "page-size", "cache-size", "optimization", "graph-match-ordering", "merge",
];
const TIMER_NAMES: &[&str] = &[
    "_total", "epmem_api", "epmem_hash", "epmem_init", "epmem_ncb_retrieval", "epmem_next", "epmem_prev", "epmem_query",
    "epmem_storage", "epmem_trigger", "epmem_wm_phase", "ncb_edge", "ncb_edge_rit", "ncb_node", "ncb_node_rit",
    "query_cleanup", "query_dnf", "query_graph_match", "query_result", "query_sql_edge", "query_sql_end_ep",
    "query_sql_end_now", "query_sql_end_point", "query_sql_start_ep", "query_sql_start_now", "query_sql_start_point",
    "query_walk", "query_walk_edge", "query_walk_interval",
];

/// `PrintCLIMessage_Justify`.
fn just(a: &str, b: &str, w: usize) -> String {
    let n = w.saturating_sub(a.len() + b.len()).max(1);
    format!("{}{}{}\n", a, " ".repeat(n), b)
}

/// `PrintCLIMessage_Header`.
fn header(h: &str, w: usize) -> String {
    let hw = h.len() + 2;
    let l = (w - hw) / 2;
    let r = w - l - hw;
    let sep = "=".repeat(w);
    format!("{}\n{} {} {}\n{}\n", sep, " ".repeat(l), h, " ".repeat(r), sep)
}

/// `PrintCLIMessage_Section`.
fn section(h: &str, w: usize) -> String {
    let hw = h.len() + 2;
    let l = (w - hw) / 2;
    let r = w - l - hw;
    format!("{} {} {}\n", "-".repeat(l), h, "-".repeat(r))
}

/// `decimal_param::get_string` (`std::to_string`-like: the shortest form C++ streams give).
fn dec(x: f64) -> String {
    crate::cli::smemcli::cxx_double(x, 6, false)
}

/// The number at the start of the text (C++ `>>`), or None.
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
    fn ep_get(&self, name: &str) -> Option<String> {
        let p = &self.k.ep.p;
        Some(match name {
            "learning" => onoff(p.learning),
            "phase" => (if p.phase_output { "output" } else { "selection" }).into(),
            "trigger" => TRIGGERS[p.trigger as usize].into(),
            "force" => FORCES[p.force as usize].into(),
            "exclusions" => p.exclusions.join(", "),
            "database" => (if p.database_file { "file" } else { "memory" }).into(),
            "append" => onoff(p.append),
            "path" => p.path.clone(),
            "lazy-commit" => onoff(p.lazy_commit),
            "graph-match" => onoff(p.graph_match),
            "balance" => dec(p.balance),
            "timers" => p.timers.clone(),
            "page-size" => p.page_size.clone(),
            "cache-size" => p.cache_size.to_string(),
            "optimization" => p.optimization.clone(),
            "graph-match-ordering" => ORDERS[p.gm_order as usize].into(),
            "merge" => (if p.merge_add { "add" } else { "none" }).into(),
            _ => return None,
        })
    }

    fn ep_stat(&self, name: &str) -> Option<String> {
        let s = &self.k.ep.st;
        Some(match name {
            "time" => self.k.ep.db.as_ref().map(|d| d.time).unwrap_or(0).to_string(),
            "db-lib-version" => "3.40.0".into(),
            "mem-usage" | "mem-high" => "0".into(),
            "retrievals" => s.retrievals.to_string(),
            "queries" => s.queries.to_string(),
            "nexts" => s.nexts.to_string(),
            "prevs" => s.prevs.to_string(),
            "ncb-wmes" => s.ncb_wmes.to_string(),
            "qry-pos" => s.qry_pos.to_string(),
            "qry-neg" => s.qry_neg.to_string(),
            "qry-ret" => s.qry_ret.to_string(),
            "qry-card" => s.qry_card.to_string(),
            "qry-lits" => s.qry_lits.to_string(),
            _ => return None,
        })
    }

    fn ep_summary(&self) -> String {
        let g = |n: &str| self.ep_get(n).unwrap_or_default();
        let mut o = header("Episodic Memory Settings", 40);
        o += &just("learning:", &g("learning"), 40);
        o += &section("Encoding", 40);
        for (l, n) in [("phase:", "phase"), ("trigger:", "trigger"), ("force:", "force"), ("exclusions:", "exclusions")] {
            o += &just(l, &g(n), 40);
        }
        o += &section("Storage", 40);
        for (l, n) in [("database:", "database"), ("append:", "append"), ("path:", "path"), ("lazy-commit:", "lazy-commit")] {
            o += &just(l, &g(n), 40);
        }
        o += &section("Retrieval", 40);
        for (l, n) in [("balance:", "balance"), ("graph-match:", "graph-match"), ("graph-match-ordering:", "graph-match-ordering")] {
            o += &just(l, &g(n), 40);
        }
        o += &section("Performance", 40);
        for (l, n) in [("page-size:", "page-size"), ("cache-size:", "cache-size"), ("optimization:", "optimization"), ("timers:", "timers")] {
            o += &just(l, &g(n), 40);
        }
        o += &section("Experimental", 40);
        o += &just("merge:", &g("merge"), 40);
        o += "\n";
        o
    }

    /// `epmem ...`.
    pub(crate) fn cmd_epmem(&mut self, argv: &[String]) -> Result<String, String> {
        const OPTS: &[super::opts::Opt] = &[
            ('b', "backup", 0),
            ('c', "close", 0),
            ('d', "disable", 0),
            ('d', "off", 0),
            ('e', "enable", 0),
            ('e', "on", 0),
            ('i', "init", 0),
            ('g', "get", 0),
            ('p', "print", 0),
            ('s', "set", 0),
            ('S', "stats", 0),
            ('t', "timers", 0),
            ('v', "viz", 0),
        ];
        let (opts, rest) = super::opts::process_options(argv, OPTS)?;
        if opts.len() > 1 {
            return Err("Invalid parameters.".into());
        }
        let nargs = |lo: usize, hi: usize| -> Result<(), String> {
            if rest.len() < lo {
                Err("Too few non-option arguments.".into())
            } else if rest.len() > hi {
                Err("Too many non-option arguments.".into())
            } else {
                Ok(())
            }
        };
        let Some(&(op, _)) = opts.first() else {
            if !rest.is_empty() {
                if rest.len() == 1 && rest[0].starts_with('?') {
                    return Ok(self.ep_summary());
                }
                return Err("Too many arguments, check syntax.".into());
            }
            return Ok(self.ep_summary());
        };
        let parse_t = |s: &str| -> Result<u64, String> { s.trim().parse::<u64>().map_err(|_| "Invalid epmem time tag.".to_string()) };
        match op {
            'i' | 'e' | 'd' | 'c' => nargs(0, 0)?,
            'b' | 'g' | 'p' | 'v' => nargs(1, 1)?,
            's' => nargs(2, 2)?,
            _ => nargs(0, 1)?,
        }
        match op {
            'b' => Err("Error while backing up database: episodic memory backups are not supported.".into()),
            'c' => {
                self.k.ep_close();
                Ok("Episodic memory database closed.\n".into())
            }
            'e' | 'd' => {
                self.k.ep_set_value("learning", if op == 'e' { "on" } else { "off" });
                Ok(if op == 'e' { "Episodic memory enabled.\n" } else { "Episodic memory disabled.\n" }.into())
            }
            'g' => {
                let v = self.ep_get(&rest[0]).ok_or_else(|| "Invalid epmem parameter.".to_string())?;
                Ok(just(&format!("{} is", rest[0]), &v, 0))
            }
            'i' => {
                self.k.ep_close();
                self.k.ep_attach();
                let mut m = String::from("Episodic memory system re-initialized.\n");
                if self.k.ep.p.database_file && self.k.ep.p.append {
                    m += "Note: There was no effective change to episodic memory contents \n      because Soar is storing episodic memory to a database file and append \n      mode is on.\n";
                }
                Ok(m)
            }
            'p' => {
                let t = parse_t(&rest[0])?;
                let viz = self.k.ep_print_episode(t);
                if viz.is_empty() {
                    return Err("Invalid episode.".into());
                }
                Ok(format!("{}{}\n", header(&format!("Episode {}", t), 40), viz))
            }
            'v' => {
                parse_t(&rest[0])?;
                Err("Invalid episode.".into())
            }
            's' => {
                let (name, val) = (rest[0].as_str(), rest[1].as_str());
                if !PARAMS.contains(&name) {
                    return Err("Invalid epmem parameter.".into());
                }
                if !crate::kernel::core::Kernel::ep_valid(name, val) {
                    return Err("Invalid setting for epmem parameter.".into());
                }
                let last_db = self.k.ep.p.database_file;
                if !self.k.ep_set_value(name, val) {
                    return Err("This parameter is protected while the episodic memory database is open.".into());
                }
                let mut m = format!("{} is now {}\n", name, val);
                if self.k.ep.db.is_some() && ((name == "database" && self.k.ep.p.database_file != last_db) || name == "path") {
                    m += "To finalize episodic memory database switch, issue an epmem --init command.\n\n";
                }
                if name == "append" && !self.k.ep.p.append {
                    m += "Warning: Since append mode is off, starting/reinitializing,\n         Soar will erase the episodic memory database.\n\n";
                }
                Ok(m)
            }
            'S' => {
                self.k.ep_attach();
                if let Some(n) = rest.first() {
                    return self.ep_stat(n).map(|v| just("", &v, 0)).ok_or_else(|| "Invalid statistic.".into());
                }
                let mut o = header("Episodic Memory Statistics", 40);
                for (l, n) in [
                    ("Time:", "time"),
                    ("SQLite Version:", "db-lib-version"),
                    ("Memory Usage:", "mem-usage"),
                    ("Memory Highwater:", "mem-high"),
                    ("Retrievals:", "retrievals"),
                    ("Queries:", "queries"),
                    ("Nexts:", "nexts"),
                    ("Prevs:", "prevs"),
                    ("Last Retrieval WMEs:", "ncb-wmes"),
                    ("Last Query Positive:", "qry-pos"),
                    ("Last Query Negative:", "qry-neg"),
                    ("Last Query Retrieved:", "qry-ret"),
                    ("Last Query Cardinality:", "qry-card"),
                    ("Last Query Literals:", "qry-lits"),
                ] {
                    o += &just(l, &self.ep_stat(n).unwrap(), 40);
                }
                Ok(o)
            }
            _ => {
                // (the timers are not kept: they read 0)
                if let Some(n) = rest.first() {
                    if !TIMER_NAMES.contains(&n.as_str()) {
                        return Err("Invalid timer.".into());
                    }
                    return Ok(just("", "0", 0));
                }
                let mut o = header("Episodic Memory Timers", 40);
                for n in TIMER_NAMES {
                    o += &just(&format!("{}:", n), "0", 40);
                }
                Ok(o)
            }
        }
    }
}

impl crate::kernel::core::Kernel {
    /// `validate_string`.
    pub fn ep_valid(name: &str, v: &str) -> bool {
        match name {
            "learning" | "append" | "lazy-commit" | "graph-match" => v == "on" || v == "off",
            "phase" => v == "output" || v == "selection",
            "trigger" => TRIGGERS.contains(&v),
            "force" => FORCES.contains(&v),
            "exclusions" | "path" => true,
            "database" => v == "memory" || v == "file",
            "balance" => num_prefix(v).map(|x| (0.0..=1.0).contains(&x)).unwrap_or(false),
            "timers" => TIMERS.contains(&v),
            "page-size" => PAGES.contains(&v),
            "cache-size" => int_prefix(v).map(|x| x >= 1).unwrap_or(false),
            "optimization" => v == "safety" || v == "performance",
            "graph-match-ordering" => ORDERS.contains(&v),
            "merge" => v == "none" || v == "add",
            _ => false,
        }
    }

    /// `set_string` (false: protected while the store is open).
    pub fn ep_set_value(&mut self, name: &str, v: &str) -> bool {
        let connected = self.ep.db.is_some();
        if connected && matches!(name, "lazy-commit" | "page-size" | "cache-size" | "optimization") {
            return false;
        }
        let p = &mut self.ep.p;
        let on = v == "on";
        match name {
            "learning" => p.learning = on,
            "phase" => p.phase_output = v == "output",
            "trigger" => p.trigger = TRIGGERS.iter().position(|c| *c == v).unwrap() as u8,
            "force" => p.force = FORCES.iter().position(|c| *c == v).unwrap() as u8,
            "exclusions" => {
                if let Some(i) = p.exclusions.iter().position(|x| x == v) {
                    p.exclusions.remove(i);
                } else {
                    p.exclusions.push(v.to_string());
                }
                self.ep_set_exclusions();
            }
            "database" => p.database_file = v == "file",
            "append" => p.append = on,
            "path" => p.path = v.to_string(),
            "lazy-commit" => p.lazy_commit = on,
            "graph-match" => p.graph_match = on,
            "balance" => p.balance = num_prefix(v).unwrap(),
            "timers" => p.timers = v.to_string(),
            "page-size" => p.page_size = v.to_string(),
            "cache-size" => p.cache_size = int_prefix(v).unwrap(),
            "optimization" => p.optimization = v.to_string(),
            "graph-match-ordering" => p.gm_order = ORDERS.iter().position(|c| *c == v).unwrap() as u8,
            "merge" => p.merge_add = v == "add",
            _ => {}
        }
        true
    }


    /// `(cmd epmem ...)` on a rule's right-hand side: Soar runs it during the firing, so a
    /// setting (`--set force ignore`) takes effect before this cycle's episode. Returns the
    /// command's message.
    pub fn ep_rhs_cmd(&mut self, argv: &[String]) -> String {
        match argv.get(1).map(|s| s.as_str()) {
            Some("-s" | "--set") if argv.len() == 4 => {
                let (n, v) = (argv[2].as_str(), argv[3].as_str());
                if !PARAMS.contains(&n) {
                    return "Invalid epmem parameter.".into();
                }
                if !Self::ep_valid(n, v) {
                    return "Invalid setting for epmem parameter.".into();
                }
                if !self.ep_set_value(n, v) {
                    return "This parameter is protected while the episodic memory database is open.".into();
                }
                format!("{} is now {}\n", n, v)
            }
            Some("-e" | "--enable" | "--on") if argv.len() == 2 => {
                self.ep_set_value("learning", "on");
                "Episodic memory enabled.\n".into()
            }
            Some("-d" | "--disable" | "--off") if argv.len() == 2 => {
                self.ep_set_value("learning", "off");
                "Episodic memory disabled.\n".into()
            }
            _ => String::new(),
        }
    }
    /// `epmem_print_episode`.
    pub fn ep_print_episode(&mut self, t: u64) -> String {
        self.ep_attach();
        let Some(db) = self.ep.db.as_ref() else { return String::new() };
        if t == 0 || !db.valid_ep(t as i64) {
            return String::new();
        }
        use std::collections::BTreeMap;
        let (ies, cs) = db.episode_edges(t);
        let mut ltis: BTreeMap<u64, String> = BTreeMap::new();
        let mut ep: BTreeMap<u64, BTreeMap<String, Vec<String>>> = BTreeMap::new();
        let txt = |h: u32| -> String {
            match db.rhash(h) {
                crate::sym::Sym::Str(s) => s.clone().to_string(),
                x => x.to_soar(),
            }
        };
        for (p, a, c, lti) in ies {
            let v = if lti == 0 {
                format!("<id{}>", c)
            } else {
                let v = format!("@{}", lti);
                ltis.insert(c, v.clone());
                v
            };
            ep.entry(p).or_default().entry(txt(a)).or_default().push(v);
        }
        for (p, a, v) in cs {
            ep.entry(p).or_default().entry(txt(a)).or_default().push(txt(v));
        }
        let mut buf = String::new();
        for (n, slots) in ep {
            buf.push('(');
            buf.push_str(&ltis.get(&n).cloned().unwrap_or_else(|| format!("<id{}>", n)));
            for (a, vs) in slots {
                buf.push_str(" ^");
                buf.push_str(&a);
                for v in vs {
                    buf.push(' ');
                    buf.push_str(&v);
                }
            }
            buf.push_str(")\n");
        }
        buf
    }
}
