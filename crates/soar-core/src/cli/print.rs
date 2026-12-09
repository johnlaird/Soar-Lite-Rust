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

/// Parse options the way `cli::Options` does: `-abc` short flags, `--long` and `-long`.
fn parse_opts(argv: &[String]) -> Result<(PrintOpts, Vec<String>), String> {
    let mut o = PrintOpts::default();
    let mut args = vec![];
    let mut i = 1;
    let long = |o: &mut PrintOpts, name: &str| -> Result<bool, String> {
        match name {
            "depth" => Ok(true),
            "internal" => {
                o.internal = true;
                Ok(false)
            }
            "tree" => {
                o.tree = true;
                Ok(false)
            }
            "stack" => {
                o.stack = true;
                Ok(false)
            }
            "states" => {
                o.states = true;
                Ok(false)
            }
            "operators" => {
                o.operators = true;
                Ok(false)
            }
            "full" => {
                o.full = true;
                Ok(false)
            }
            "name" => {
                o.name = true;
                Ok(false)
            }
            "defaults" => {
                o.defaults = true;
                Ok(false)
            }
            "user" => {
                o.user = true;
                Ok(false)
            }
            "templates" => {
                o.templates = true;
                Ok(false)
            }
            "chunks" => {
                o.chunks = true;
                Ok(false)
            }
            "justifications" => {
                o.justifications = true;
                Ok(false)
            }
            "all" => {
                o.all = true;
                Ok(false)
            }
            "rl" => Ok(false),
            _ => {
                o.other.push(name.to_string());
                Ok(false)
            }
        }
    };
    while i < argv.len() {
        let a = &argv[i];
        if let Some(name) = a.strip_prefix("--").or_else(|| if a.len() > 2 && a.starts_with('-') && !a[1..].starts_with(|c: char| c.is_ascii_digit()) { Some(&a[1..]) } else { None }) {
            if long(&mut o, name)? {
                i += 1;
                let v = argv.get(i).ok_or("Option 'depth' requires an argument.")?;
                o.depth = Some(v.parse::<i64>().map_err(|_| "Integer argument expected.".to_string())?);
            }
        } else if a.len() == 2 && a.starts_with('-') {
            match &a[1..] {
                "d" => {
                    i += 1;
                    let v = argv.get(i).ok_or("Option 'd' requires an argument.")?;
                    o.depth = Some(v.parse::<i64>().map_err(|_| "Integer argument expected.".to_string())?);
                }
                "i" => o.internal = true,
                "t" => o.tree = true,
                "s" => o.stack = true,
                "S" => o.states = true,
                "o" => o.operators = true,
                "f" => o.full = true,
                "n" => o.name = true,
                "D" => o.defaults = true,
                "u" => o.user = true,
                "T" => o.templates = true,
                "c" => o.chunks = true,
                "j" => o.justifications = true,
                "a" => o.all = true,
                "r" => {}
                x => o.other.push(x.to_string()),
            }
        } else {
            args.push(a.clone());
        }
        i += 1;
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
        match self.names.lookup(arg) {
            Some(n) => {
                self.print_id(n, depth, o.internal, o.tree);
                Ok(String::new())
            }
            None if is_id_token(arg) => Err(format!("Could not find identifier {}", arg.to_uppercase())),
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
        for g in goals {
            let ind = 3 * (g.level as usize - 1);
            if states {
                let what = match &g.impasse {
                    Some((k, _, _)) => format!("({})", crate::agent::decide::impasse_trace(*k)),
                    None => String::new(),
                };
                let s = format!("      : {}==>S: {} {}\n", " ".repeat(ind), self.names.name(g.id), what);
                self.print(&s);
            }
            if ops {
                if let Some(op) = self.st.selected(g.id) {
                    let name = self.st.name_of(&op);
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
                self.print(&" ".repeat(indent));
                let head = format!("({}", self.names.name(n));
                self.print(&head);
                for w in &list {
                    let buf = format!(" ^{} {}{}", self.names.sym(&w.attr), self.names.sym(&w.val), if w.acc { " +" } else { "" });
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

/// Soar 9.6.6 makes the top state's elements in another order than the model: `^type`,
/// `^superstate`, `^reward-link`, the `^epmem` and `^smem` structures, then `^io`. The model's
/// first thirteen timetags, as Soar numbers them.
const TOP_TT: [u64; 13] = [1, 2, 11, 12, 13, 4, 5, 6, 7, 8, 9, 10, 3];

impl Agent {
    /// A timetag as Soar numbers it.
    pub fn soar_tt(&self, w: &Wme, t: u64) -> u64 {
        if (1..=13).contains(&t) && self.st.arch.contains(w) && matches!(w.id, 1 | 2 | 5 | 8) {
            TOP_TT[t as usize - 1]
        } else {
            t
        }
    }

    pub fn disp_tt(&self, w: &Wme) -> u64 {
        self.soar_tt(w, self.st.tt_of(w))
    }
}
