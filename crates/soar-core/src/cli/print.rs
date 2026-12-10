//! `print` (Soar 9.6.6 `cli_print.cpp`): identifiers to a depth, timetags, the goal stack.

use super::Agent;
use crate::sym::{Sym, Wme};
use std::collections::HashMap;

#[derive(Default)]
struct PrintOpts {
    depth: Option<i64>,
    internal: bool,
    tree: bool,
    stack: bool,
    states: bool,
    operators: bool,
    full: bool,
    name: bool,
    defaults: bool,
    user: bool,
    templates: bool,
    chunks: bool,
    justifications: bool,
    all: bool,
    other: Vec<String>,
}

/// `PrintCommand::Parse`'s options, through `cli::Options::ProcessOptions`.
fn parse_opts(argv: &[String]) -> Result<(PrintOpts, Vec<String>), String> {
    const OPTS: [super::opts::Opt; 19] = [
        ('a', "all", 0),
        ('c', "chunks", 0),
        ('d', "depth", 2),
        ('D', "defaults", 0),
        ('e', "exact", 0),
        ('f', "full", 0),
        ('F', "filename", 0),
        ('g', "gds", 0),
        ('i', "internal", 0),
        ('j', "justifications", 0),
        ('n', "name", 0),
        ('o', "operators", 0),
        ('r', "rl", 0),
        ('s', "stack", 0),
        ('S', "states", 0),
        ('t', "tree", 0),
        ('T', "templates", 0),
        ('u', "user", 0),
        ('v', "varprint", 0),
    ];
    let (opts, args) = super::opts::process_options(argv, &OPTS)?;
    let mut o = PrintOpts::default();
    for (c, a) in opts {
        match c {
            'a' => o.all = true,
            'c' => o.chunks = true,
            'd' => match a.parse::<i64>() {
                Ok(d) if d >= 0 => o.depth = Some(d),
                _ => return Err("Non-negative depth expected.".into()),
            },
            'D' => o.defaults = true,
            'f' => o.full = true,
            'i' => o.internal = true,
            'j' => o.justifications = true,
            'n' => o.name = true,
            'o' => o.operators = true,
            // (Soar-RL rules: none here)
            'r' => {}
            's' => o.stack = true,
            'S' => o.states = true,
            't' => o.tree = true,
            'T' => o.templates = true,
            'u' => o.user = true,
            x => {
                let name = OPTS.iter().find(|p| p.0 == x).map(|p| p.1).unwrap_or("");
                o.other.push(name.to_string());
            }
        }
    }
    Ok((o, args))
}

impl Agent {
    pub fn cmd_print(&mut self, argv: &[String]) -> Result<String, String> {
        let (o, args) = parse_opts(argv)?;
        self.names.sync(&self.st);
        if o.stack {
            let (s, ops) = if !o.states && !o.operators { (true, true) } else { (o.states, o.operators) };
            self.print_stack(s, ops);
            return Ok(String::new());
        }
        if !o.other.is_empty() {
            return Err(format!("Warning: print option '{}' is not yet implemented in Soar-Lite.\n", o.other.join(", ")));
        }
        let depth = o.depth.unwrap_or(self.print_depth);
        let Some(arg) = args.first() else {
            // productions by type (default, user, template), each list newest first
            let full = o.full || o.internal;
            let none = !(o.chunks || o.defaults || o.justifications || o.user || o.templates);
            let (d, u, t) = if o.all || none { (true, true, true) } else { (o.defaults, o.user, o.templates) };
            let ty = |p: &crate::syntax::Production| {
                if crate::parse::prod_meta(&p.name).default {
                    0
                } else if p.template {
                    2
                } else {
                    1
                }
            };
            for (want, k) in [(d, 0), (u, 1), (t, 2)] {
                if !want {
                    continue;
                }
                let ps: Vec<crate::syntax::Production> = self.pm.iter().rev().filter(|p| ty(p) == k).cloned().collect();
                for p in ps {
                    self.print_one_production(&p, full, o.internal);
                }
            }
            return Ok(String::new());
        };
        if let Ok(t) = arg.parse::<u64>() {
            let tm = self.st.tt_map();
            let wm = self.st.wm();
            match wm.iter().find(|w| tm.get(*w).map(|x| self.soar_tt(w, *x)) == Some(t)) {
                Some(w) => {
                    if o.internal && depth == 0 {
                        let s = self.wme_internal(w);
                        self.print(&s);
                        self.print("\n");
                    } else {
                        self.print_id(w.id, depth, o.internal, o.tree);
                    }
                }
                None => self.print(&format!("No wme {} in working memory.", t)),
            }
            return Ok(String::new());
        }
        if arg.starts_with('<') && arg.ends_with('>') && arg.len() > 2 {
            self.names.sync(&self.st);
            match self.read_context_id(arg) {
                Ok(n) => self.print_id(n, depth, o.internal, o.tree),
                Err(m) => self.print(&m),
            }
            return Ok(String::new());
        }
        match self.names.lookup(arg) {
            Some(n) => {
                self.print_id(n, depth, o.internal, o.tree);
                Ok(String::new())
            }
            // (`read_identifier_or_context_variable`)
            None if is_id_token(arg) => {
                self.print(&format!("There is no identifier {}.\n", arg.to_uppercase()));
                Ok(String::new())
            }
            None => {
                if let Some(t) = arg.strip_prefix('@') {
                    // semantic memory: all of it, or one LTI (by number or alias)
                    let d = &self.st.smem;
                    let n = if t.is_empty() {
                        None
                    } else {
                        let k = t.chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse::<u64>().unwrap_or(0);
                        let n = if k != 0 { Some(k).filter(|k| d.ltis.contains(k)) } else { d.cli_lti(&crate::parse::CliVal::Alias(t.to_string())) };
                        if n.is_none() {
                            self.print(&format!("LTI {} not found in semantic memory.", arg));
                            return Ok(String::new());
                        }
                        n
                    };
                    self.smem_params.connected = true;
                    let s = match n {
                        None => self.st.smem.print_store(),
                        Some(n) => self.st.smem.print_object(n, depth.max(0) as u64),
                    };
                    self.print(&s);
                    return Ok(String::new());
                }
                match self.pm.iter().find(|p| p.name == *arg).cloned() {
                    Some(p) => self.print_one_production(&p, !o.name, o.internal),
                    None => self.print(&format!("No production named {}\n", arg)),
                }
                Ok(String::new())
            }
        }
    }

    /// `do_print_for_production`.
    fn print_one_production(&mut self, p: &crate::syntax::Production, full: bool, internal: bool) {
        if full || internal {
            let t = self.production_text(p, internal);
            self.print(&t);
        } else {
            let t = format!("{} ", crate::sym::Sym::Str(p.name.clone()).to_soar());
            self.print(&t);
        }
        self.print("\n");
    }

    /// `print_stack_trace`.
    fn print_stack(&mut self, states: bool, ops: bool) {
        let mut goals = self.st.goals.clone();
        goals.sort_by_key(|g| g.level);
        let dc = self.soar_dc().to_string();
        for g in goals {
            let ind = 3 * (g.level as usize - 1);
            let level = (g.level as i64 - 1).to_string();
            if states {
                let what = match &g.impasse {
                    Some((k, _, _)) => format!("({})", crate::agent::decide::impasse_trace(*k)),
                    None => String::new(),
                };
                // (`print_stack_trace_xml`: the command's structured result)
                let mut e = crate::xml::XEl::new("state").att("stack_level", &level).att("decision_cycle_count", &dc).att("current_state_id", &self.names.name(g.id));
                if let Some((k, _, _)) = &g.impasse {
                    if let Some((o, t)) = crate::agent::decide::impasse_trace(*k).split_once(' ') {
                        e = e.att("impasse_object", o).att("impasse_type", t);
                    }
                }
                self.print_xml.push(e);
                let s = format!("      : {}==>S: {} {}\n", " ".repeat(ind), self.names.name(g.id), what);
                self.print(&s);
            }
            if ops {
                if let Some(op) = self.st.selected(g.id) {
                    let name = self.st.name_of(&op);
                    self.print_xml.push(crate::xml::XEl::new("operator").att("stack_level", &level).att("decision_cycle_count", &dc).att("current_operator_id", &self.names.sym(&op)).att("name", &name));
                    let s = format!("      : {}   O: {} ({})\n", " ".repeat(ind), self.names.sym(&op), name);
                    self.print(&s);
                }
            }
        }
    }

    /// `print_wme`: `(timetag: id ^attr value [+])`.
    fn wme_internal(&self, w: &Wme) -> String {
        format!(
            "({}: {} ^{} {}{})",
            self.disp_tt(w),
            self.names.name(w.id),
            self.names.sym(&w.attr),
            self.names.sym(&w.val),
            if w.acc { " +" } else { "" }
        )
    }

    /// An identifier's augmentations as Soar lists them: each list (impasse and input
    /// elements, a slot's elements, its acceptable-preference elements) holds the newest first,
    /// and the list is sorted stably by the printed attribute (`compare_attr`).
    fn augs_sorted(&self, wm: &[Wme], n: u64) -> Vec<Wme> {
        let mut res: Vec<Wme> = wm.iter().filter(|w| w.id == n).cloned().collect();
        res.sort_by(|a, b| {
            self.names
                .sym(&a.attr)
                .cmp(&self.names.sym(&b.attr))
                .then(a.acc.cmp(&b.acc))
                .then(self.disp_tt(b).cmp(&self.disp_tt(a)))
        });
        res
    }

    /// `do_print_for_identifier`: mark depths, then print.
    pub fn print_id(&mut self, n: u64, depth: i64, intern: bool, tree: bool) {
        let wm = self.st.wm();
        let mut marks: HashMap<u64, i64> = HashMap::new();
        self.mark_depths(&wm, n, depth, &mut marks);
        let mut printed: HashMap<u64, ()> = HashMap::new();
        self.print_augs(&wm, n, depth, depth, intern, tree, &marks, &mut printed);
    }

    fn mark_depths(&self, wm: &[Wme], n: u64, depth: i64, marks: &mut HashMap<u64, i64>) {
        if let Some(d) = marks.get(&n) {
            if *d >= depth {
                return;
            }
        }
        marks.insert(n, depth);
        if depth <= 1 {
            return;
        }
        for w in wm.iter().filter(|w| w.id == n) {
            for y in [&w.attr, &w.val] {
                if let Sym::Id(m) = y {
                    self.mark_depths(wm, *m, depth - 1, marks);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn print_augs(
        &mut self,
        wm: &[Wme],
        n: u64,
        depth: i64,
        maxdepth: i64,
        intern: bool,
        tree: bool,
        marks: &HashMap<u64, i64>,
        printed: &mut HashMap<u64, ()>,
    ) {
        if printed.contains_key(&n) {
            return;
        }
        let md = marks.get(&n).copied().unwrap_or(depth);
        if md > depth {
            return;
        }
        let depth = md;
        let indent = ((maxdepth - depth) * 2).max(0) as usize;
        printed.insert(n, ());
        let list = self.augs_sorted(wm, n);
        let ids = |w: &Wme| -> Vec<u64> {
            let mut v = vec![];
            if let Sym::Id(m) = w.attr {
                v.push(m);
            }
            if let Sym::Id(m) = w.val {
                v.push(m);
            }
            v
        };
        if tree {
            for w in &list {
                self.print(&" ".repeat(indent));
                let s = if intern {
                    self.wme_internal(w)
                } else {
                    format!("({} ^{} {}{})", self.names.name(w.id), self.names.sym(&w.attr), self.names.sym(&w.val), if w.acc { " +" } else { "" })
                };
                self.print(&s);
                self.print("\n");
                if depth > 1 {
                    for m in ids(w) {
                        self.print_augs(wm, m, depth - 1, maxdepth, intern, tree, marks, printed);
                    }
                }
            }
        } else {
            if intern {
                for w in &list {
                    self.print(&" ".repeat(indent));
                    let s = self.wme_internal(w);
                    self.print(&s);
                    self.print("\n");
                }
            } else if !list.is_empty() {
                // (`xml_object` for each element: the command's structured result)
                let tm = self.st.tt_map();
                let mut obj = crate::xml::XEl::new("id").att("id", &self.names.name(n));
                for w in &list {
                    let mut e = crate::xml::XEl::new("wme").att("id", &self.names.name(w.id)).att("attr", &self.names.sym(&w.attr)).att("value", &self.names.sym(&w.val));
                    e = e.att("valtype", crate::agent::trace::valtype(&w.val));
                    e = e.att("tag", &self.soar_tt(w, tm.get(w).copied().unwrap_or(0)).to_string());
                    if w.acc {
                        e = e.att("preference", "+");
                    }
                    obj = obj.kid(e);
                }
                self.print_xml.push(obj);
                self.print(&" ".repeat(indent));
                let head = format!("({}", self.names.name(n));
                self.print(&head);
                for w in &list {
                    // (`to_string(true, true)`: an identifier linked to long-term memory shows its link)
                    let lti = |y: &Sym| -> String {
                        let t = self.names.sym(y);
                        match y {
                            Sym::Id(n) => match self.st.lti_of.iter().find(|e| e.0 == *n) {
                                Some((_, k)) => format!("{} (@{})", t, k),
                                None => t,
                            },
                            _ => t,
                        }
                    };
                    let buf = format!(" ^{} {}{}", lti(&w.attr), lti(&w.val), if w.acc { " +" } else { "" });
                    // Soar counts columns from 1
                    if self.col + 1 + buf.chars().count() >= 80 {
                        self.fresh_line();
                        self.print(&" ".repeat(indent + 6));
                    }
                    self.print(&buf);
                }
                self.print(")\n");
            }
            if depth > 1 {
                for w in &list {
                    for m in ids(w) {
                        self.print_augs(wm, m, depth - 1, maxdepth, intern, tree, marks, printed);
                    }
                }
            }
        }
    }
}

fn is_id_token(t: &str) -> bool {
    let mut cs = t.chars();
    matches!(cs.next(), Some(c) if c.is_ascii_alphabetic()) && t.len() > 1 && t[1..].chars().all(|c| c.is_ascii_digit())
}


impl Agent {
    /// `get_context_var_info`: `None` when `v` is not a context variable,
    /// else the current value of the slot it names (if any).
    pub fn context_var(&self, v: &str) -> Option<Option<Sym>> {
        let bottom = self.st.goals.iter().map(|g| g.level).max().unwrap_or(1);
        let top = self.st.goals.iter().map(|g| g.level).min().unwrap_or(1);
        let (up, op) = match v {
            "<s>" => (0, false),
            "<o>" => (0, true),
            "<ss>" => (1, false),
            "<so>" => (1, true),
            "<sss>" => (2, false),
            "<sso>" => (2, true),
            "<ts>" => (bottom - top, false),
            "<to>" => (bottom - top, true),
            _ => return None,
        };
        let g = match bottom.checked_sub(up).and_then(|l| self.st.goals.iter().find(|g| g.level == l)) {
            Some(g) => g.id,
            None => return Some(None),
        };
        Some(if op { self.st.selected(g) } else { Some(Sym::Id(g)) })
    }

    /// `read_identifier_or_context_variable` for a variable token: the id,
    /// or the message Soar prints.
    pub fn read_context_id(&self, v: &str) -> Result<u64, String> {
        match self.context_var(v) {
            None => Err("Expected identifier (or context variable)\n".into()),
            Some(None) => Err(format!("There is no current {}.\n", v)),
            Some(Some(Sym::Id(n))) => Ok(n),
            Some(Some(y)) => Err(format!("The current {} ({}) is not an identifier.\n", v, self.names.sym(&y))),
        }
    }

    /// A timetag as Soar numbers it.
    pub fn soar_tt(&self, w: &Wme, t: u64) -> u64 {
        self.st.soar_tt(w, t)
    }

    pub fn disp_tt(&self, w: &Wme) -> u64 {
        self.soar_tt(w, self.st.tt_of(w))
    }
}
