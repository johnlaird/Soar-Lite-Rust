//! What `source` prints (Soar 9.6.6 `CommandLineInterface::DoSource` and the tokenizer): a
//! `*` for each production added (`#` first when it replaces one of the same name), the
//! parser's and reorderer's warnings, the messages of the file's other commands in order,
//! `echo " "` after a run of `sp`/`gp` commands, a newline after each file that added
//! productions, and the summary line.
//!
//! The agent itself is built from the whole file at once (`session::build`, as soar-lean
//! does); this walks the file again only for what it prints, applying the commands that
//! belong to the command line (trace level, aliases, echo).

use super::Agent;
use crate::loader;
use crate::parse;
use crate::parse::SrcInfo;

#[derive(Default)]
pub struct SrcCounts {
    pub sourced: u64,
    pub excised: Vec<String>,
    pub ignored: u64,
}

/// The commands of a source text: each starts on a line at brace depth 0 and runs until the
/// braces close; comment lines and blank lines are skipped.
pub fn commands(text: &str) -> Vec<(usize, String)> {
    let mut out = vec![];
    let mut cur: Option<(usize, String)> = None;
    let mut depth: i64 = 0;
    for (n, l) in text.split('\n').enumerate() {
        match cur.as_mut() {
            Some((_, c)) => {
                c.push('\n');
                c.push_str(l);
            }
            None => {
                let t = l.trim_start();
                if t.is_empty() || t.starts_with('#') {
                    continue;
                }
                cur = Some((n + 1, l.to_string()));
            }
        }
        depth += loader::brace_delta(l);
        if depth <= 0 {
            depth = 0;
            out.push(cur.take().unwrap());
        }
    }
    if let Some(c) = cur {
        out.push(c);
    }
    out
}

/// Soar's parser message for an error the specification's parser reports.
fn soar_parse_error(e: &str) -> String {
    if e.contains("found Soar.Parse.Tok.dot") {
        "Illegal value for RHS value\n".into()
    } else if e.contains("attribute-value test after the state/impasse test") {
        "Error: Expected attribute-value test after state/impasse test. Did you forget to add \"^type state\" or \"^superstate nil\"?\n".into()
    } else {
        format!("Error: {}\n", e)
    }
}

fn full_path(path: &str) -> String {
    if loader::is_abs_path(path) {
        path.to_string()
    } else {
        format!("{}/{}", std::env::current_dir().map(|d| d.display().to_string()).unwrap_or_default(), path)
    }
}

fn first_word(c: &str) -> &str {
    c.split_whitespace().next().unwrap_or("")
}

impl Agent {
    /// The output of sourcing `path` into an agent that held `before` (its productions).
    pub fn source_output(&mut self, path: &str, before: Vec<SrcInfo>) -> String {
        let mut out = String::new();
        let mut cur: Vec<SrcInfo> = before;
        self.index_bodies(&cur);
        let mut tot = SrcCounts::default();
        let dir = loader::path_parent(path).unwrap_or_else(|| ".".into());
        let mut dirs = (dir, vec![]);
        let ok = self.source_file(path, &mut dirs, &mut cur, &mut out, &mut tot);
        // (the progress marks and the summary are the command's result: the print stream's
        // column stays)
        out.push_str(&format!("Total: {} production{}sourced.", tot.sourced, if tot.sourced == 1 { " " } else { "s " }));
        if !tot.excised.is_empty() {
            let n = tot.excised.len();
            out.push_str(&format!(" {} production{}excised.", n, if n == 1 { " " } else { "s " }));
        }
        if tot.ignored > 0 {
            out.push_str(&format!(" {} production{}ignored.", tot.ignored, if tot.ignored == 1 { " " } else { "s " }));
        }
        out.push('\n');
        if !ok {
            out.push_str("Error while sourcing file\n");
        }
        out
    }

    /// Returns false when an error stopped the sourcing.
    fn source_file(&mut self, path: &str, dirs: &mut (String, Vec<String>), cur: &mut Vec<SrcInfo>, out: &mut String, tot: &mut SrcCounts) -> bool {
        let Ok(text) = loader::read_source(path) else {
            out.push_str(&format!("Failed to open file for reading: {}\n", path));
            return false;
        };
        let mut ok = true;
        let saved_dir = dirs.0.clone();
        dirs.0 = loader::path_parent(path).unwrap_or_else(|| dirs.0.clone());
        let mut here = SrcCounts::default();
        let mut last = String::new();
        for (line, c) in commands(&text) {
            let w = first_word(&c).to_string();
            if (last == "sp" && w != "sp") || (last == "gp" && w != "gp") {
                out.push_str(" \n");
            }
            match w.as_str() {
                "sp" | "gp" => {
                    let prods = match parse::parse_file_info(&c) {
                        Ok(ps) => ps,
                        Err(e) => {
                            let name = c.split('{').nth(1).and_then(|r| r.split_whitespace().next()).unwrap_or("").to_string();
                            // (the old production of the name is excised before the new one fails)
                            if let Some(k) = cur.iter().position(|q| q.name == name) {
                                cur.remove(k);
                                out.push('#');
                                here.excised.push(name.clone());
                            }
                            let e = e.split(": ").skip(1).collect::<Vec<_>>().join(": ");
                            out.push_str(&soar_parse_error(&e));
                            out.push_str(&format!("(Ignoring production {})\n\n", name));
                            out.push_str("Production addition failed.\n");
                            out.push_str(&format!("\t{}:{}\n\n", full_path(path), line));
                            ok = false;
                            break;
                        }
                    };
                    for p in prods {
                        self.add_sourced(p, cur, out, &mut here);
                    }
                }
                "source" => {
                    let argv = super::tokenize(&c);
                    if let Some(f) = argv.get(1) {
                        let f = loader::path_join(&dirs.0, f);
                        let mut sub = SrcCounts::default();
                        let r = self.source_file(&f, dirs, cur, out, &mut sub);
                        tot.sourced += sub.sourced;
                        tot.ignored += sub.ignored;
                        tot.excised.extend(sub.excised);
                        if !r {
                            ok = false;
                            break;
                        }
                    }
                }
                // (`excise NAME`: the rule leaves; the excise callback counts it for the summary)
                "excise" if super::tokenize(&c).len() == 2 && !super::tokenize(&c)[1].starts_with('-') => {
                    let name = super::tokenize(&c)[1].clone();
                    if let Some(k) = cur.iter().position(|q| q.name == name) {
                        cur.remove(k);
                        here.excised.push(name);
                        out.push_str("1 production excised.\n");
                    } else {
                        if !out.is_empty() && !out.ends_with('\n') {
                            out.push('\n');
                        }
                        out.push_str("Production not found.\n");
                        out.push_str(&format!("\t{}:{}\n\n", full_path(path), line));
                        ok = false;
                        break;
                    }
                }
                "pushd" => {
                    let argv = super::tokenize(&c);
                    if let Some(d) = argv.get(1) {
                        let nd = loader::path_join(&dirs.0, d);
                        dirs.1.insert(0, std::mem::replace(&mut dirs.0, nd));
                    }
                }
                "popd" => {
                    if !dirs.1.is_empty() {
                        dirs.0 = dirs.1.remove(0);
                    }
                }
                "cd" => {
                    let argv = super::tokenize(&c);
                    if let Some(d) = argv.get(1) {
                        dirs.0 = loader::path_join(&dirs.0, d);
                    }
                }
                _ => match self.replay(&c) {
                    Ok(m) => out.push_str(&m),
                    Err(e) => {
                        // `SetError`, then `Source`'s file and line
                        if !out.is_empty() && !out.ends_with('\n') {
                            out.push('\n');
                        }
                        out.push_str(&e);
                        out.push('\n');
                        out.push_str(&format!("\t{}:{}\n\n", full_path(path), line));
                        ok = false;
                        break;
                    }
                },
            }
            last = w;
        }
        if here.sourced + here.ignored > 0 {
            out.push('\n');
        }
        tot.sourced += here.sourced;
        tot.ignored += here.ignored;
        tot.excised.extend(here.excised);
        dirs.0 = saved_dir;
        ok
    }

    /// `sp {…}` typed at the command line: the parser's messages, `#` and `*` (printed), or
    /// the failure.
    pub fn cmd_sp(&mut self, argv: &[String]) -> Result<String, String> {
        let Some(body) = argv.get(1) else { return Err("Production addition failed.".into()) };
        // (a name that lexes as an identifier, such as `m1`, is not a symbol to Soar)
        let first = body.split_whitespace().next().unwrap_or("");
        let mut ch = first.chars();
        if ch.next().is_some_and(|c| c.is_ascii_alphabetic()) && first.len() > 1 && ch.all(|c| c.is_ascii_digit()) {
            self.print("Expected symbol for production name\n");
            return Err("Production addition failed.".into());
        }
        let text = format!("sp {{{}}}", body);
        let prods = match parse::parse_file(&text) {
            Ok(ps) => ps,
            Err(e) => {
                let name = body.split_whitespace().next().unwrap_or("").to_string();
                if let Some(k) = self.pm.iter().position(|q| q.name == name) {
                    self.pm.remove(k);
                    if let Some(i) = self.kprod(&name) {
                        self.k.excise_production(i);
                    }
                    self.print("#");
                }
                let e = e.split(": ").skip(1).collect::<Vec<_>>().join(": ");
                self.print(&soar_parse_error(&e));
                self.print(&format!("(Ignoring production {})\n\n", name));
                return Err("Production addition failed.".into());
            }
        };
        let mut cur: Vec<SrcInfo> = self.pm.iter().map(|q| q.info()).collect();
        self.index_bodies(&cur);
        let mut out = String::new();
        let mut here = SrcCounts::default();
        let names: Vec<String> = prods.iter().map(|p| p.name.clone()).collect();
        for p in prods {
            let (removed, added) = self.add_sourced(SrcInfo::of(&p), &mut cur, &mut out, &mut here);
            if removed {
                if let Some(k) = self.pm.iter().position(|q| q.name == p.name) {
                    self.pm.remove(k);
                }
            }
            if added {
                self.pm.push(super::PmRule::new(p));
            }
        }
        for n in &names {
            let added = cur.iter().any(|q| &q.name == n);
            self.prod_loaded(n, added);
        }
        // (`*` is the command's result; the rest goes to the print stream)
        let star = out.ends_with('*');
        if star {
            out.pop();
        }
        self.print(&out);
        for n in &names {
            match self.pm.iter().find(|q| &q.name == n).map(|q| q.full()) {
                Some(p) => self.kadd(&p),
                None => {
                    if let Some(i) = self.kprod(n) {
                        self.k.excise_production(i);
                    }
                }
            }
        }
        Ok(if star { "*".into() } else { String::new() })
    }

    /// One production of the file: its warnings, then `#` if it replaces one of its name,
    /// then `*`, or the duplicate notice (`add_production_to_rete`).
    /// Index the rules' bodies for `add_sourced`'s duplicate check.
    fn index_bodies(&mut self, cur: &[SrcInfo]) {
        self.src_body_ix.clear();
        self.src_names = cur.iter().map(|q| q.name.clone()).collect();
        for q in cur {
            self.src_body_ix.entry(q.body).or_default().push(q.name.clone());
        }
    }

    /// Returns whether a rule of the name was removed, and whether this one was added.
    fn add_sourced(&mut self, p: SrcInfo, cur: &mut Vec<SrcInfo>, out: &mut String, here: &mut SrcCounts) -> (bool, bool) {
        let meta = parse::prod_meta(&p.name);
        for w in &meta.warnings {
            out.push_str(w);
        }
        if self.output_params.warnings {
            out.push_str(&p.warn);
        }
        let mut removed = false;
        if let Some(k) = if self.src_names.contains(&p.name) { cur.iter().position(|q| q.name == p.name) } else { None } {
            cur.remove(k);
            out.push('#');
            here.excised.push(p.name.clone());
            removed = true;
        }
        let h = p.body;
        let dup = self.src_body_ix.get(&h).and_then(|ns| {
            // (the first such rule in load order, as a scan of the rules would find)
            cur.iter().find(|q| ns.contains(&q.name) && q.body == p.body).map(|q| q.name.clone())
        });
        if let Some(d) = dup {
            out.push_str(&format!("\nIgnoring {} because it is a duplicate of {} ", p.name, d));
            here.ignored += 1;
            return (removed, false);
        }
        out.push('*');
        here.sourced += 1;
        self.src_body_ix.entry(h).or_default().push(p.name.clone());
        self.src_names.insert(p.name.clone());
        cur.push(p);
        (removed, true)
    }

    /// What a file's command prints when sourced. The agent already holds its effect, except
    /// for the command line's own settings, which are applied here.
    fn replay(&mut self, c: &str) -> Result<String, String> {
        let mut argv = super::tokenize(c);
        if argv.is_empty() {
            return Ok(String::new());
        }
        self.expand_alias(&mut argv);
        if let Ok(full) = super::partial_match(&argv[0]) {
            argv[0] = full.to_string();
        }
        let a: Vec<&str> = argv.iter().map(|s| s.as_str()).collect();
        Ok(match a.as_slice() {
            ["epmem", ..] if cfg!(feature = "epmem") => return self.cmd_epmem(&argv),
            ["svs", ..] if cfg!(feature = "svs") => return self.cmd_svs(&argv),
            ["epmem", "--set" | "-s", k, v, ..] => format!("{} is now {}\n", k, v),
            ["rl", ..] if cfg!(feature = "rl") => return self.cmd_rl(&argv),
            ["wm", "activation", ..] if cfg!(feature = "wma") => return self.cmd_wma(&argv),
            ["smem", "--enable" | "-e" | "--on", ..] | ["smem", "--disable" | "-d" | "--off", ..] | ["smem", "--set" | "-s", ..] => {
                return self.cmd_smem(&argv);
            }
            ["smem", "--add" | "-a" | "--remove" | "-r" | "--query" | "-q", ..] => return self.replay_smem(&a),
            ["chunk", ..] if cfg!(feature = "chunking") => return self.cmd_chunk_src(&argv, true),
            ["learn", ..] if cfg!(feature = "chunking") => return self.cmd_learn(&argv),
            ["learn", "-d" | "--disable" | "--off"] => "learn is now never\nWarning:  'learn' has been deprecated.  New corresponding command is: chunk never\n".into(),
            ["chunk", "never" | "always" | "only" | "all-except", ..] => format!("Learns rules in states: {}\n", a[1]),
            ["chunk", x, ..] if ["on", "off", "all", "none", "flagged", "unflagged", "enabled", "disabled"].contains(x) => {
                format!("Learns rules in states: {}\n\n", x)
            }
            ["decide", "srand", n, ..] | ["srand", n, ..] => format!("Random number generator seed set to {}\n", n),
            ["soar", "wait-snc", v, ..] | ["waitsnc", v, ..] => {
                if ["on", "-e", "--on", "--enable"].contains(v) {
                    "Soar will now wait instead of impassing when a state doesn't change.\n".into()
                } else {
                    "Soar will now impasse when a state doesn't change.\n".into()
                }
            }
            ["soar", "timers", ..] => self.execute(c),
            ["soar", "max-goal-depth", n, ..] => format!("The maximum goal depth is now {}.\n", n),
            ["soar", "max-elaborations", n, ..] => format!("The maximum number of elaborations in a phase is now {}.\n", n),
            ["soar", "keep-all-top-oprefs", v, ..] => {
                if *v == "on" {
                    "Soar will now always retain top level preferences for items that are already o-supported.\n".into()
                } else {
                    "Soar will now remove top level preferences for items that are already o-supported.\n".into()
                }
            }
            ["smem", "--clear" | "-c", ..] => {
                if let Some(sh) = self.shadow.as_mut() {
                    sh.0.clear_store();
                }
                "Semantic memory system cleared.\n".into()
            }
            ["trace" | "watch" | "echo" | "alias", ..] | ["output", "warnings", ..] | ["production", "break" | "watch", ..] | ["wm", "watch", ..] => {
                let mut m = self.execute(c);
                if !m.is_empty() && !m.ends_with('\n') {
                    m.push('\n');
                }
                m
            }
            _ => String::new(),
        })
    }

    /// `smem --add/--remove/--query` while sourcing: the message, worked out on a copy of
    /// the store that follows the file's commands.
    fn replay_smem(&mut self, a: &[&str]) -> Result<String, String> {
        self.smem_params.connected = true;
        let body = a.get(2).copied().unwrap_or("");
        let op = match crate::config::smem_config(&format!("{} {} {{{}}}", a[0], a[1], body)) {
            Ok(cfg) => cfg.ops.into_iter().next(),
            Err(_) => None,
        };
        let Some(op) = op else { return Ok(String::new()) };
        let Some((db, syms)) = self.shadow.as_mut() else {
            return Ok(match op {
                parse::SMemOp::Add(cls) => crate::parse::add_marks(&cls),
                parse::SMemOp::Remove(..) => "@\n\nSMem| Removal complete.\n".into(),
                _ => String::new(),
            });
        };
        let known = |y: &crate::sym::Sym| syms.contains(y);
        let mut vals = vec![];
        let msg = match &op {
            // `SMem_Manager::CLI_add` stores each clause's identifier (and each dot-path
            // intermediate) once per clause: one `@` each
            parse::SMemOp::Add(cls) => Ok(crate::parse::add_marks(cls)),
            parse::SMemOp::Remove(r, at) => db.remove_message(r, at, &known, &mut vals),
            _ => Ok(String::new()),
        };
        let ids = match &op {
            parse::SMemOp::Remove(r, at) => db.remove_leaks(r, at, &vals, &mut self.k.smem_leaked),
            _ => 0,
        };
        if msg.is_ok() {
            db.run_op(&known, &op);
        }
        if ids > 0 {
            self.k.letter_counts[(b'L' - b'A') as usize] += ids;
        }
        if let parse::SMemOp::Query(els) = &op {
            let n = a.get(3).and_then(|x| x.parse::<usize>().ok()).unwrap_or(1);
            let m = db.query_message(els, n);
            self.query_effects(body, els);
            return m;
        }
        msg
    }

    /// What a command-line query leaves in the agent (`SMem_Manager::parse_cues`): a
    /// timetag for each cue element and the identifiers of the cue (two for its root, one for
    /// each other variable, lettered `I`, and one for each long-term identifier, lettered `L`).
    pub(crate) fn query_effects(&mut self, text: &str, els: &[(crate::sym::Sym, parse::CliVal, bool)]) {
        // (each cue element takes a timetag)
        self.k.current_timetag += els.len() as u64;
        let mut vars: Vec<String> = vec![];
        let b = text.as_bytes();
        let mut i = 0;
        while i < b.len() {
            if b[i] == b'<' {
                if let Some(j) = text[i..].find('>') {
                    let v = text[i..i + j + 1].to_string();
                    if !vars.contains(&v) {
                        vars.push(v);
                    }
                    i += j + 1;
                    continue;
                }
            }
            i += 1;
        }
        let letter = |c: char| -> char {
            if c.is_ascii_alphabetic() {
                let u = c.to_ascii_uppercase();
                if u == 'S' { 'I' } else { u }
            } else {
                'I'
            }
        };
        if let Some(root) = vars.first() {
            let c = letter(root.chars().nth(1).unwrap_or('I'));
            self.k.letter_counts[(c as u8 - b'A') as usize] += 2;
        }
        self.k.letter_counts[(b'I' - b'A') as usize] += vars.len().saturating_sub(1) as u64;
        let ltis = els.iter().filter(|e| matches!(e.1, parse::CliVal::Lti(_))).count() as u64;
        self.k.letter_counts[(b'L' - b'A') as usize] += ltis;
    }

}

