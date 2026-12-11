//! The `chunk` and `learn` commands (cli_chunk.cpp `DoChunk`, `DoLearn`; ebc_settings.cpp),
//! in the Soar-Rust build: the chunker's settings, summary and singleton patterns.

use super::Agent;
use crate::kernel::chunk::*;

fn onoff(b: bool) -> &'static str {
    if b {
        "on"
    } else {
        "off"
    }
}

fn cap_onoff(b: bool) -> &'static str {
    if b {
        "[ ON | off ]"
    } else {
        "[ on | OFF ]"
    }
}

/// `concatJustified`.
fn just(a: &str, b: &str, w: usize) -> String {
    let n = w.saturating_sub(a.len() + b.len()).max(1);
    format!("{}{}{}", a, " ".repeat(n), b)
}

const MODES: [&str; 4] = ["always", "never", "only", "except"];

fn mode_of(s: &str) -> Option<u8> {
    match s {
        "enabled" | "on" | "all" | "always" => Some(0),
        "disabled" | "off" | "none" | "never" => Some(1),
        "flagged" | "only" => Some(2),
        "unflagged" | "except" => Some(3),
        _ => None,
    }
}

fn sg_type(s: &str) -> Option<u8> {
    match s {
        "identifier" => Some(SG_IDENTIFIER),
        "state" => Some(SG_STATE),
        "operator" => Some(SG_OPERATOR),
        "constant" => Some(SG_CONSTANT),
        "any" => Some(SG_ANY),
        _ => None,
    }
}

const PARAMS: &[&str] = &[
    "learn", "naming-style", "always", "never", "only", "except", "stats", "help", "?", "singleton", "zxElementType", "max-chunks",
    "max-dupes", "bottom-only", "interrupt", "warning-interrupt", "explain-interrupt", "automatically-create-singletons", "add-osk",
    "add-ltm-links", "allow-local-negations", "allow-opaque", "merge-justifications",
];

impl Agent {
    fn chunk_set_mode(&mut self, m: u8) {
        let s = &mut self.k.ebc.s;
        s.mode = m;
        s.learning_on = m != 1;
    }

    fn chunk_param_value(&self, name: &str) -> String {
        let s = &self.k.ebc.s;
        match name {
            "learn" => MODES[s.mode as usize].into(),
            "naming-style" => (if s.numbered { "numbered" } else { "rule" }).into(),
            "max-chunks" => s.max_chunks.to_string(),
            "max-dupes" => self.k.max_dupes.to_string(),
            "bottom-only" => onoff(s.bottom_only).into(),
            "interrupt" => onoff(s.interrupt).into(),
            "warning-interrupt" => onoff(s.interrupt_warning).into(),
            "explain-interrupt" => onoff(s.interrupt_watched).into(),
            "automatically-create-singletons" => onoff(s.auto_singletons).into(),
            "add-osk" => onoff(self.k.add_osk).into(),
            "add-ltm-links" => onoff(s.add_ltm_links).into(),
            "allow-local-negations" => onoff(s.allow_local_negations).into(),
            "allow-opaque" => onoff(s.allow_opaque).into(),
            "merge-justifications" => onoff(s.merge_justifications).into(),
            "zxElementType" => "any".into(),
            _ => "on".into(),
        }
    }

    /// `print_chunking_summary`.
    fn chunk_summary(&self) -> String {
        let k = &self.k;
        let s = &k.ebc.s;
        let yn = |b: bool| if b { "Yes" } else { "No" };
        let mut o = String::new();
        o.push_str("=======================================================\n");
        o.push_str("           Explanation-Based Chunking Summary\n");
        o.push_str("=======================================================\n");
        o.push_str(&format!("{}\n", just("When Soar will learn rules", MODES[s.mode as usize], 55)));
        o.push_str(&format!("{}\n", just("Incorporate operator selection knowledge", yn(k.add_osk), 55)));
        o.push_str(&format!("{}\n", just("Interrupt after learning any rule", yn(s.interrupt), 55)));
        o.push_str(&format!("{}\n", just("Interrupt after learning from watched rule", yn(s.interrupt_watched), 55)));
        o.push_str(&format!("{}\n\n", just("Interrupt after learning failure", yn(s.interrupt_warning), 55)));
        o.push_str(&format!("{}\n", just("Chunks learned", &k.ebc.stat_chunks.to_string(), 55)));
        o.push_str(&format!("{}\n", just("Justifications learned", &k.stat_justifications.to_string(), 55)));
        o.push_str(&format!("{}\n", just("Substates analyzed", &k.stat_chunks_attempted.to_string(), 55)));
        if s.mode == 2 {
            o.push_str("Only Learning In States\n");
            if k.ebc.chunky.is_empty() {
                o.push_str("No current learning states.\n");
            } else {
                for &g in &k.ebc.chunky {
                    o.push_str(&format!("{}\n", k.ssym(g).to_soar()));
                }
            }
        } else if s.mode == 3 {
            o.push_str("Learning in All States Except\n");
            if k.ebc.chunky.is_empty() {
                o.push_str("Currently learning in all states.\n");
            } else {
                for &g in &k.ebc.chunk_free {
                    o.push_str(&format!("{}\n", k.ssym(g).to_soar()));
                }
            }
        }
        o.push_str("-------------------------------------------------------\n");
        o.push_str("\nTry 'chunk ?' to learn more about chunking's sub-commands and settings.\nFor a detailed article about the chunk command, use 'help chunk'.\n");
        o
    }

    /// `print_chunking_settings`.
    fn chunk_settings(&self) -> String {
        let k = &self.k;
        let s = &k.ebc.s;
        // (`%-` pads to the next column indent: 40, then 55)
        let col = |line: &str, parts: &[&str]| -> String {
            let mut out = line.to_string();
            // (the printer's column is 1 at a line's start; `%-` pads to the first stop past it)
            let stops = [40usize, 55];
            for p in parts.iter() {
                let pos = out.len() + 1; // (Soar counts the whole string, a leading newline too)
                if let Some(stop) = stops.iter().find(|&&st| pos < st) {
                    out.push_str(&" ".repeat(stop - pos));
                }
                out.push_str(p);
            }
            out
        };
        let mut o = String::new();
        o.push_str("===================================================\n");
        o.push_str("           Chunk Commands and Settings\n");
        o.push_str("===================================================\n");
        o.push_str(&format!("{}\n", col("chunk ? | help ", &["", "Print all EBC settings"])));
        o.push_str(&format!("{}\n", col("chunk stats ", &["", "Print statistics on learning that has occurred"])));
        o.push_str("------------------- Settings ----------------------\n");
        let m = s.mode;
        let up = |i: u8, n: &str| if m == i { n.to_uppercase() } else { n.to_string() };
        let l = format!("{} | {} | {} | {}                   ", up(0, "always"), up(1, "never"), up(2, "only"), up(3, "except"));
        o.push_str(&format!("{}\n", col(&l, &["When Soar will learn new rules"])));
        o.push_str(&format!("{}\n", col("bottom-only                ", &[cap_onoff(s.bottom_only), "Learn only from bottom sub-state"])));
        let ns = if !s.numbered { "[ numbered | RULE]" } else { "[ NUMBERED | rule]" };
        o.push_str(&format!("{}\n", col(&format!("{} ", just("naming-style", ns, 51)), &["Simple numeric chunk names or informational rule-based name"])));
        o.push_str(&format!("{}\n", col(&format!("{}   ", just("max-chunks", &s.max_chunks.to_string(), 45)), &["Maximum chunks that can be learned (per phase)"])));
        o.push_str(&format!("{}\n", col(&format!("{}   ", just("max-dupes", &k.max_dupes.to_string(), 45)), &["Maximum duplicate chunks (per rule, per phase)"])));
        o.push_str("------------------- Debugging ---------------------\n");
        o.push_str(&format!("{}\n", col("interrupt                  ", &[cap_onoff(s.interrupt), "Stop Soar after learning from any rule"])));
        o.push_str(&format!("{}\n", col("explain-interrupt          ", &[cap_onoff(s.interrupt_watched), "Stop Soar after learning rule watched by explainer"])));
        o.push_str(&format!("{}\n", col("warning-interrupt          ", &[cap_onoff(s.interrupt_warning), "Stop Soar after detecting learning issue"])));
        o.push_str("------------------- Fine Tune ---------------------\n");
        o.push_str(&format!("{}\n", col("singleton ", &["", "Print all WME singletons"])));
        o.push_str(&format!("{}\n", col(&format!("{}   ", just("singleton", "<type> <attribute> <type>", 50)), &["Add a WME singleton pattern"])));
        o.push_str(&format!("{}\n", col(&format!("{}   ", just("singleton -r", "<type> <attribute> <type>", 50)), &["Remove a WME singleton pattern"])));
        o.push_str(&format!("{}\n", col("automatically-create-singletons  ", &[cap_onoff(s.auto_singletons), "Attempt creating singletons for every string attribute"])));
        o.push_str("----------------- EBC Mechanisms ------------------\n");
        o.push_str(&format!("{}\n", col("add-ltm-links              ", &[cap_onoff(s.add_ltm_links), "Recreate LTM links in original results"])));
        o.push_str(&format!("{}\n", col("add-osk                    ", &[cap_onoff(k.add_osk), "Incorporate operator selection knowledge"])));
        if cfg!(feature = "chunking") {
            // Soar-Rust setting (not in Soar 9.6.6)
            o.push_str(&format!("{}\n", col("merge-justifications       ", &[cap_onoff(s.merge_justifications), "Drop repeated conditions from justifications"])));
        }
        o.push_str(&format!("{}\n", col("---------- Correctness Guarantee Filters ----------", &["Allow rules to form that..."])));
        o.push_str(&format!("{}\n", col("allow-local-negations          ", &[cap_onoff(s.allow_local_negations), "...used local negative reasoning"])));
        o.push_str(&format!("{}\n", col("allow-opaque                   ", &[cap_onoff(s.allow_opaque), "...used knowledge from a LTM recall"])));
        o.push_str("---------------------------------------------------\n");
        o.push_str(&format!("{}\n", col("\nTo change a setting: ", &["", " chunk <setting> [<value>]"])));
        o.push_str(&format!("{}\n", col("For a detailed explanation of these settings:  ", &["", "help chunk"])));
        o
    }

    /// `print_singleton_summary`.
    fn singleton_summary(&self) -> String {
        let k = &self.k;
        let mut o = String::new();
        o.push_str("==== Singleton WME Unification Patterns ====\n");
        o.push_str("----------------- Local --------------------\n");
        o.push_str("   (<state> ^superstate <state>)\n");
        o.push_str("\n-------------- Super-state -----------------\n");
        o.push_str("   (<state> ^superstate <any>)\n");
        let l = "   (<state> ^operator   <operator>)             ";
        o.push_str(&format!("{}{}(unless condition only tests operator proposal)\n", l, " ".repeat(55usize.saturating_sub(l.len()))));
        o.push_str("   (<state> ^type       <constant>)\n");
        o.push_str("   (<state> ^impasse    <constant>)\n");
        o.push_str("   (<state> ^smem       <identifier>)\n");
        o.push_str("   (<state> ^epmem      <identifier>)\n");
        o.push_str("   ---------- user-defined ----------\n");
        if k.ebc.singletons.is_empty() {
            o.push_str("   None.\n");
        } else {
            for &a in &k.ebc.singleton_order {
                if let Some(&(i, v)) = k.ebc.singletons.get(&a) {
                    o.push_str(&format!("   ({} ^{} {})\n", sg_name(i), k.ssym(a).to_soar(), sg_name(v)));
                }
            }
        }
        o.push_str("\n\nTo add a new pattern:    chunk singleton    <type> attribute <type>\nTo remove a pattern:     chunk singleton -r <type> attribute <type>\n\n   Valid types:          [ any | constant | identifier | operator | state ]  \n");
        o
    }

    /// `chunk` (`ChunkCommand::Parse`, `DoChunk`). `sourcing`: run from a sourced file.
    pub(crate) fn cmd_chunk_src(&mut self, argv: &[String], sourcing: bool) -> Result<String, String> {
        const OPTS: [super::opts::Opt; 2] = [('r', "remove", 0), ('c', "clear", 0)];
        let (os, args) = super::opts::process_options(argv, &OPTS)?;
        let remove = os.iter().any(|o| o.0 == 'r');
        let clear = os.iter().any(|o| o.0 == 'c');
        if args.len() == 3 || args.len() > 4 {
            return Err("Wrong number of arguments for the chunk command.".into());
        }
        if args.is_empty() {
            let s = self.chunk_summary();
            return Ok(s);
        }
        // (`param_container::get`: an unknown name that starts exactly one parameter's name means
        // that parameter, `findClosestObject`)
        let mut a1 = args[0].as_str();
        let mut amb = String::new();
        if !PARAMS.contains(&a1) {
            let mut m: Vec<&str> = PARAMS.iter().copied().filter(|p| p.starts_with(a1)).collect();
            if m.len() == 1 {
                a1 = m[0];
            } else if m.len() > 1 {
                // (`print_ambiguous_commands`, names in the container's map order)
                m.sort();
                amb.push_str("%?  Did you mean");
                for (i, n) in m.iter().enumerate() {
                    if i + 1 == m.len() {
                        amb.push_str(&format!(", or {}?\n", n));
                    } else {
                        amb.push_str(&format!(" {}", n));
                    }
                }
            }
        }
        if !PARAMS.contains(&a1) {
            if let Some(m) = mode_of(a1) {
                self.chunk_set_mode(m);
                return Ok(format!("{}Learns rules in states: {}\n\n", amb, a1));
            }
            return Err(format!("{}Invalid chunking command.  Use 'chunk ?' to see a list of valid settings.", amb));
        }
        match a1 {
            "stats" => Ok(String::new()),
            "always" | "never" | "only" | "except" => {
                let m = mode_of(a1).unwrap();
                self.chunk_set_mode(m);
                Ok(format!("Learns rules in states: {}\n", MODES[m as usize]))
            }
            "singleton" => {
                if args.len() < 2 {
                    if clear {
                        let k = &mut self.k;
                        k.ebc.singletons.clear();
                        k.ebc.singleton_order.clear();
                        return Ok("User-defined singleton WME patterns cleared.\n".into());
                    }
                    return Ok(self.singleton_summary());
                }
                let attr = self.k.syms.intern(&crate::sym::Sym::Str(crate::sym::IStr::from(args[2].clone())));
                let it = sg_type(&args[1]).ok_or("Invalid pattern type for identifier element of singleton.  Must be any, constant, identifier, operator, or state.")?;
                let vt = sg_type(&args[3]).ok_or("Invalid pattern type for value element of singleton.  Must be any, constant, identifier, operator, or state.")?;
                let r = if remove { self.k.remove_singleton(it, attr, vt) } else { self.k.add_new_singleton(it, attr, vt) };
                if sourcing {
                    return Ok(String::new());
                }
                Ok(format!("{}\n", r))
            }
            "help" | "?" => Ok(self.chunk_settings()),
            name => {
                if args.len() < 2 {
                    return Ok(format!("{} is {}\n", name, self.chunk_param_value(name)));
                }
                let v = args[1].as_str();
                let bad = || Err("Invalid argument for chunking command. Use 'chunk ?' to see a list of valid settings.".to_string());
                let b = match v {
                    "on" => Some(true),
                    "off" => Some(false),
                    _ => None,
                };
                {
                    let k = &mut self.k;
                    let s = &mut k.ebc.s;
                    match name {
                        "learn" => match mode_of(v) {
                            Some(m) => {
                                s.mode = m;
                                s.learning_on = m != 1;
                            }
                            None => return bad(),
                        },
                        "naming-style" => match v {
                            "rule" => s.numbered = false,
                            "numbered" => s.numbered = true,
                            _ => return bad(),
                        },
                        "max-chunks" | "max-dupes" => {
                            let n: i64 = match v.parse() {
                                Ok(n) if n >= 1 => n,
                                _ => return bad(),
                            };
                            if name == "max-chunks" {
                                s.max_chunks = n as u64;
                            } else {
                                k.max_dupes = n as u64;
                            }
                        }
                        "zxElementType" => {
                            if sg_type(v).is_none() {
                                return bad();
                            }
                        }
                        _ => {
                            let Some(b) = b else { return bad() };
                            match name {
                                "bottom-only" => s.bottom_only = b,
                                "interrupt" => s.interrupt = b,
                                "warning-interrupt" => s.interrupt_warning = b,
                                "explain-interrupt" => s.interrupt_watched = b,
                                "automatically-create-singletons" => s.auto_singletons = b,
                                "add-osk" => k.add_osk = b,
                                "add-ltm-links" => s.add_ltm_links = b,
                                "allow-local-negations" => s.allow_local_negations = b,
                                "allow-opaque" => s.allow_opaque = b,
                                "merge-justifications" => s.merge_justifications = b,
                                _ => {}
                            }
                        }
                    }
                }
                Ok(format!("{} is now {}\n", name, v))
            }
        }
    }

    pub(crate) fn cmd_chunk(&mut self, argv: &[String]) -> Result<String, String> {
        self.cmd_chunk_src(argv, false)
    }

    /// `learn` (deprecated): the old options mapped onto `chunk`.
    pub(crate) fn cmd_learn(&mut self, argv: &[String]) -> Result<String, String> {
        const OPTS: [super::opts::Opt; 11] = [
            ('a', "all-levels", 0),
            ('b', "bottom-up", 0),
            ('d', "disable", 0),
            ('d', "off", 0),
            ('e', "enable", 0),
            ('e', "on", 0),
            ('E', "except", 0),
            ('l', "list", 0),
            ('o', "only", 0),
            ('n', "local-negations", 0),
            ('N', "no-local-negations", 0),
        ];
        let (os, _) = super::opts::process_options(argv, &OPTS)?;
        let has = |c: char| os.iter().any(|o| o.0 == c);
        let s = |x: &str| x.to_string();
        if os.is_empty() || has('l') {
            let mut o = self.chunk_summary();
            o.push_str("Warning:  'learn' has been deprecated.  New corresponding command is: chunk\n");
            return Ok(o);
        }
        let mut o = String::new();
        let mut run = |me: &mut Agent, a: &str, b: &str, msg: String| {
            if let Ok(t) = me.cmd_chunk(&[s("chunk"), s(a), s(b)]) {
                o.push_str(&t);
            }
            o.push_str(&msg);
        };
        if has('o') {
            run(self, "learn", "only", "Warning:  'learn' has been deprecated.  New corresponding command is: chunk only\n".into());
        }
        if has('E') {
            run(self, "learn", "except", "Warning:  'learn' has been deprecated.  New corresponding command is: chunk all-except\n".into());
        }
        if has('e') {
            run(self, "learn", "always", "Warning:  'learn' has been deprecated.  New corresponding command is: chunk always\n".into());
        }
        if has('d') {
            run(self, "learn", "never", "Warning:  'learn' has been deprecated.  New corresponding command is: chunk never\n".into());
        }
        if has('a') {
            run(self, "bottom-only", "off", "Warning:  'learn' has been deprecated.  New corresponding command is: chunk bottom-only off\n".into());
        }
        if has('b') {
            run(self, "bottom-only", "on", "Warning:  'learn' has been deprecated.  New corresponding command is: chunk bottom-only on\n".into());
        }
        if has('n') {
            run(self, "allow-local-negations", "on", "Warning:  'learn' has been deprecated.  New corresponding command is: chunk allow-local-negations on\n".into());
        }
        if has('N') {
            o.push_str("Warning:  'learn' has been deprecated.  New corresponding command is: chunk allow-local-negations off\n");
        }
        Ok(o)
    }
}
