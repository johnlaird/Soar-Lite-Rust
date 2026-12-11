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
    if e == parse::BAD_NAME {
        format!("{}\n", e)
    } else if e.contains("found Soar.Parse.Tok.dot") {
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

/// A result written over an earlier one from its start (an `ostringstream` after `str(old)`).
pub fn src_overwrite(new: String, old: Option<String>) -> String {
    match old {
        Some(o) if o.len() > new.len() => {
            let mut b = new.into_bytes();
            b.extend_from_slice(&o.as_bytes()[b.len()..]);
            String::from_utf8_lossy(&b).into_owned()
        }
        _ => new,
    }
}

/// `pushd`/`popd`/`cd` in a sourced file: the directory its `source`s are read from.
fn dir_cmd(dirs: &mut (String, Vec<String>), c: &str) {
    let argv = super::tokenize(c);
    match argv.first().map(|s| s.as_str()) {
        Some("pushd") => {
            if let Some(d) = argv.get(1) {
                let nd = loader::path_join(&dirs.0, d);
                dirs.1.insert(0, std::mem::replace(&mut dirs.0, nd));
            }
        }
        Some("popd") => {
            if !dirs.1.is_empty() {
                dirs.0 = dirs.1.remove(0);
            }
        }
        Some("cd") => {
            if let Some(d) = argv.get(1) {
                dirs.0 = loader::path_join(&dirs.0, d);
            }
        }
        _ => {}
    }
}

fn first_word(c: &str) -> &str {
    c.split_whitespace().next().unwrap_or("")
}

impl Agent {
    /// What sourcing `path` (or a part of it) into an agent that held `before` (its
    /// productions) prints, without the summary line; `seg` marks a part of a file (no newline
    /// after it; its own productions are counted there). Returns false on an error.
    pub fn source_body(&mut self, path: &str, before: Vec<SrcInfo>, seg: bool, out: &mut String, tot: &mut SrcCounts) -> bool {
        let mut cur: Vec<SrcInfo> = before;
        self.index_bodies(&cur);
        let dir = loader::path_parent(path).unwrap_or_else(|| ".".into());
        let mut dirs = (dir, vec![]);
        let ok = self.source_file(path, &mut dirs, &mut cur, out, tot, seg);
        // (the duplicate index serves only this pass)
        self.src_body_ix = Default::default();
        self.src_names = Default::default();
        ok
    }

    /// The end of a sourced file: a newline if rules were sourced since a file last ended.
    fn src_file_end(out: &mut String, pending: &mut u64) {
        if *pending > 0 {
            out.push('\n');
        }
        *pending = 0;
    }

    /// The summary line of `source`.
    pub fn source_total(out: &mut String, tot: &SrcCounts, ok: bool) {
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
    }

    /// Returns false when an error stopped the sourcing.
    fn source_file(&mut self, path: &str, dirs: &mut (String, Vec<String>), cur: &mut Vec<SrcInfo>, out: &mut String, tot: &mut SrcCounts, seg: bool) -> bool {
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
                            // (a name the lexer does not read as a symbol has no rule to ignore)
                            if e != parse::BAD_NAME {
                                out.push_str(&format!("(Ignoring production {})\n\n", name));
                            }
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
                        self.src_pending += here.sourced + here.ignored;
                        tot.sourced += std::mem::take(&mut here.sourced);
                        tot.ignored += std::mem::take(&mut here.ignored);
                        let mut sub = SrcCounts::default();
                        let r = self.source_file(&f, dirs, cur, out, &mut sub, false);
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
                        // (a rule an earlier `source` or part loaded leaves the agent now)
                        if !self.src_added.contains(&name) {
                            self.excise_named(std::slice::from_ref(&name), false);
                        }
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
        // (one count for the whole `source`, cleared as each file ends: a file's newline also
        // covers the rules its parent added before sourcing it)
        self.src_pending += here.sourced + here.ignored;
        if !seg {
            Self::src_file_end(out, &mut self.src_pending);
        }
        tot.sourced += here.sourced;
        tot.ignored += here.ignored;
        tot.excised.extend(here.excised);
        dirs.0 = saved_dir;
        ok
    }

    /// Whether a command of a sourced file acts on the agent when Soar sources it (runs it,
    /// prints from it), or fails there (an unknown command, a bad option or value): such
    /// commands make `source` go command by command (a failing one stops it where it stands).
    pub(crate) fn src_executes(&mut self, c: &str) -> bool {
        let w = first_word(c);
        if matches!(w, "" | "sp" | "gp" | "source" | "excise" | "pushd" | "popd" | "cd") || w.starts_with('#') {
            return false;
        }
        let mut argv = super::tokenize(c);
        if argv.is_empty() {
            return false;
        }
        self.expand_alias(&mut argv);
        let Ok(cmd) = super::partial_match(&argv[0]) else {
            return true;
        };
        let a1 = argv.get(1).map(|s| s.as_str());
        let acts = match (cmd, a1) {
            ("run" | "print" | "stats" | "preferences" | "version" | "help" | "pwd" | "dirs" | "ls", _) => true,
            // (`soar` with a setting and no value prints it)
            ("soar", None | Some("init" | "stop")) => true,
            ("soar", Some(_)) if argv.len() == 2 => true,
            ("production", Some("matches" | "firing-counts" | "memory-usage" | "find")) => true,
            // (the listing, and Soar-Lite's `--whole-file` switch, which acts where it stands)
            ("production", Some("optimize-attribute")) if argv.len() == 2 || argv.get(2).is_some_and(|a| a == "--whole-file" || a == "-w") => true,
            ("wm", Some("add" | "remove")) => true,
            ("smem", Some("--print" | "-p" | "--history" | "--stats" | "-S")) => true,
            _ => false,
        };
        if acts {
            return true;
        }
        // (a settings command is tried on a scratch agent: an error there is an error here)
        let check = match (cmd, a1) {
            ("decide" | "soar", _) => true,
            ("smem", Some(o)) => !matches!(o, "--add" | "-a" | "--remove" | "-r" | "--query" | "-q" | "--clear" | "-c"),
            ("production", Some("optimize-attribute")) => true,
            ("chunk" | "learn", _) => cfg!(feature = "chunking"),
            ("epmem", _) => cfg!(feature = "epmem"),
            ("rl", _) => cfg!(feature = "rl"),
            ("wm", Some("activation")) => cfg!(feature = "wma"),
            _ => false,
        };
        if !check {
            return false;
        }
        let sc = self.src_scratch.get_or_insert_with(|| Box::new(Agent::new()));
        let bad = sc.dispatch(cmd, &argv).is_err();
        sc.out.clear();
        bad
    }

    /// Whether `path`, or a file it sources, holds a command that `src_executes`.
    pub(crate) fn src_has_exec(&mut self, path: &str, depth: usize) -> bool {
        if depth > 64 {
            return false;
        }
        let Ok(text) = loader::read_source(path) else {
            return false;
        };
        let mut dirs = (loader::path_parent(path).unwrap_or_else(|| ".".into()), vec![]);
        // (rules are skipped by their braces without copying them; other commands are short)
        let mut bd: i64 = 0;
        let mut cmd = String::new();
        let mut rule = false;
        for l in text.split('\n') {
            if bd == 0 {
                let t = l.trim_start();
                if t.is_empty() || t.starts_with('#') {
                    continue;
                }
                rule = matches!(first_word(t), "sp" | "gp");
                cmd.clear();
            }
            if !rule {
                if !cmd.is_empty() {
                    cmd.push('\n');
                }
                cmd.push_str(l);
            }
            bd += loader::brace_delta(l);
            if bd > 0 {
                continue;
            }
            bd = 0;
            if rule {
                continue;
            }
            let c = std::mem::take(&mut cmd);
            match first_word(&c) {
                "source" => {
                    if let Some(f) = super::tokenize(&c).get(1) {
                        if self.src_has_exec(&loader::path_join(&dirs.0, f), depth + 1) {
                            return true;
                        }
                    }
                }
                "pushd" | "popd" | "cd" => dir_cmd(&mut dirs, &c),
                _ => {
                    if self.src_executes(&c) {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// Source `path` command by command, as Soar does: the rules and settings between two
    /// commands that act on the agent load as one part, then the command runs (its trace goes
    /// to the print stream, its result after the marks so far). Returns false when an error
    /// stopped the sourcing.
    pub(crate) fn seq_file(&mut self, path: &str, dirs: &mut (String, Vec<String>), out: &mut String, tot: &mut SrcCounts) -> Result<bool, String> {
        let Ok(text) = loader::read_source(path) else {
            out.push_str(&format!("Failed to open file for reading: {}\n", path));
            return Ok(false);
        };
        let saved_dir = dirs.0.clone();
        dirs.0 = loader::path_parent(path).unwrap_or_else(|| dirs.0.clone());
        let lines: Vec<&str> = text.split('\n').collect();
        // (the directory commands before a part are kept in it: they place its `source`s)
        let mut keep: Vec<usize> = vec![];
        let mut from = 0;
        let mut last = String::new();
        let mut ok = true;
        for (line, c) in commands(&text) {
            let w = first_word(&c).to_string();
            let start = line - 1;
            let end = start + c.matches('\n').count() + 1;
            let sub = if w == "source" { super::tokenize(&c).get(1).map(|f| loader::path_join(&dirs.0, f)) } else { None };
            let sub_exec = sub.as_ref().is_some_and(|f| self.src_has_exec(f, 0));
            if sub_exec || (sub.is_none() && self.src_executes(&c)) {
                if !self.load_lines(path, &lines, from, start, &keep, out, tot)? {
                    ok = false;
                    break;
                }
                if (last == "sp" && w != "sp") || (last == "gp" && w != "gp") {
                    out.push_str(" \n");
                }
                if let Some(f) = sub {
                    if !self.seq_file(&f, dirs, out, tot)? {
                        ok = false;
                        break;
                    }
                } else {
                    // (`init-soar` puts back the result so far with `str()`, so its message and
                    // what follows overwrite that result from the start: Soar 9.6.6's
                    // `CommandLineInterface::DoSoar`)
                    if self.src_is_init(&c) {
                        let old = src_overwrite(std::mem::take(out), self.src_over.take());
                        self.src_over = Some(old);
                    }
                    match self.exec_in_source(&c) {
                        Ok(m) => out.push_str(&m),
                        Err(e) => {
                            if !out.is_empty() && !out.ends_with('\n') {
                                out.push('\n');
                            }
                            out.push_str(&e);
                            // (Soar's message for an unknown command has no newline of its own)
                            if !e.starts_with("No such command") && !e.ends_with('\n') {
                                out.push('\n');
                            }
                            out.push_str(&format!("\t{}:{}\n\n", full_path(path), line));
                            ok = false;
                            break;
                        }
                    }
                }
                from = end;
            } else if matches!(w.as_str(), "pushd" | "popd" | "cd") {
                keep.push(start);
                dir_cmd(dirs, &c);
            }
            last = w;
        }
        if ok {
            ok = self.load_lines(path, &lines, from, lines.len(), &keep, out, tot)?;
        }
        Self::src_file_end(out, &mut self.src_pending);
        dirs.0 = saved_dir;
        Ok(ok)
    }

    /// Load lines `from..to` of the file `path` (with the directory commands `keep` before
    /// them), keeping line numbers for the messages.
    #[allow(clippy::too_many_arguments)]
    fn load_lines(&mut self, path: &str, lines: &[&str], from: usize, to: usize, keep: &[usize], out: &mut String, tot: &mut SrcCounts) -> Result<bool, String> {
        let to = to.min(lines.len());
        if (from..to).all(|i| {
            let t = lines[i].trim_start();
            t.is_empty() || t.starts_with('#')
        }) {
            return Ok(true);
        }
        let text = lines
            .iter()
            .enumerate()
            .map(|(i, l)| if (i >= from && i < to) || (i < from && keep.contains(&i)) { *l } else { "" })
            .collect::<Vec<_>>()
            .join("\n");
        let r = loader::with_override(path, text, || self.load_part(path, true, out, tot));
        self.src_seq = true;
        r
    }

    fn src_is_init(&self, c: &str) -> bool {
        let mut argv = super::tokenize(c);
        if argv.is_empty() {
            return false;
        }
        self.expand_alias(&mut argv);
        super::partial_match(&argv[0]) == Ok("soar") && argv.get(1).map(|s| s.as_str()) == Some("init")
    }

    /// Run a command of a sourced file: what it prints stays in the print stream for a run
    /// (its trace) and joins the result otherwise.
    pub(crate) fn exec_in_source(&mut self, c: &str) -> Result<String, String> {
        let mut argv = super::tokenize(c);
        if argv.is_empty() {
            return Ok(String::new());
        }
        self.expand_alias(&mut argv);
        let cmd = super::partial_match(&argv[0])?;
        // (a run's trace and the new top state of `init-soar` go to the print stream)
        if cmd == "run" || (cmd == "soar" && argv.get(1).map(|s| s.as_str()) == Some("init")) {
            return self.dispatch(cmd, &argv);
        }
        let saved = std::mem::take(&mut self.out);
        let r = self.dispatch(cmd, &argv);
        let o = std::mem::replace(&mut self.out, saved);
        r.map(|r| o + &r)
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
                if e != parse::BAD_NAME {
                    self.print(&format!("(Ignoring production {})\n\n", name));
                }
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
        // (settings act as typed: a later file's, since the agent was built from the first
        // file's; and the `soar` limits, whose values Soar reads with `atoi`)
        {
            let set = match a.as_slice() {
                ["decide", _, ..] => self.src_live,
                ["soar", x, _, ..] if !self.src_live => ["max-goal-depth", "max-elaborations", "max-nil-output-cycles"].contains(x),
                ["soar", x, _, ..] => ["wait-snc", "max-goal-depth", "max-elaborations", "keep-all-top-oprefs", "max-nil-output-cycles", "stop-phase"].contains(x),
                _ => false,
            };
            if set {
                return self.exec_in_source(c);
            }
        }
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
            ["decide", "srand", n, ..] | ["srand", n, ..] => format!("Random number generator seed set to {}\n", crate::lean::to_nat_bang_u32(n)),
            ["soar", "wait-snc", v, ..] | ["waitsnc", v, ..] => {
                if ["on", "-e", "--on", "--enable"].contains(v) {
                    "Soar will now wait instead of impassing when a state doesn't change.\n".into()
                } else {
                    "Soar will now impasse when a state doesn't change.\n".into()
                }
            }
            ["soar", "timers", ..] => return self.exec_in_source(c),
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
                // (what the command prints joins the result; a run's trace so far stays)
                let saved = std::mem::take(&mut self.out);
                let mut m = self.execute(c);
                self.out = saved;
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

