//! `production` (Soar 9.6.6 `cli_production.cpp`): matches, firing counts, excise.

use super::Agent;
use crate::agent::decide::default_choose;
use crate::agent::matchglue::Pend;

/// Soar's production types, in the order of `all_productions_of_type`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PType {
    User,
    Default,
    Chunk,
    Just,
    Template,
}

/// A rule as the `production` command sees it: name, type, firing count, whether it is a
/// Soar-RL rule (`rl_valid_rule`).
#[derive(Clone, Debug)]
pub struct PInfo {
    pub name: String,
    pub ty: PType,
    pub fired: u64,
    pub rl: bool,
}

/// libstdc++'s `std::sort` (introsort, then insertion sort): unstable, and the order it leaves
/// equal elements in is part of what Soar prints.
pub fn std_sort<T: Clone>(v: &mut [T], lt: &dyn Fn(&T, &T) -> bool) {
    let n = v.len();
    if n < 2 {
        return;
    }
    let lg = (usize::BITS - 1 - n.leading_zeros()) as usize;
    introsort(v, 0, n, 2 * lg, lt);
    if n > 16 {
        insertion_sort(v, 0, 16, lt);
        for i in 16..n {
            unguarded_linear_insert(v, i, lt);
        }
    } else {
        insertion_sort(v, 0, n, lt);
    }
}

fn introsort<T: Clone>(v: &mut [T], first: usize, mut last: usize, mut depth: usize, lt: &dyn Fn(&T, &T) -> bool) {
    while last - first > 16 {
        if depth == 0 {
            heap_sort(&mut v[first..last], lt);
            return;
        }
        depth -= 1;
        let mid = first + (last - first) / 2;
        move_median_to_first(v, first, first + 1, mid, last - 1, lt);
        let cut = unguarded_partition(v, first + 1, last, first, lt);
        introsort(v, cut, last, depth, lt);
        last = cut;
    }
}

fn move_median_to_first<T>(v: &mut [T], r: usize, a: usize, b: usize, c: usize, lt: &dyn Fn(&T, &T) -> bool) {
    if lt(&v[a], &v[b]) {
        if lt(&v[b], &v[c]) {
            v.swap(r, b)
        } else if lt(&v[a], &v[c]) {
            v.swap(r, c)
        } else {
            v.swap(r, a)
        }
    } else if lt(&v[a], &v[c]) {
        v.swap(r, a)
    } else if lt(&v[b], &v[c]) {
        v.swap(r, c)
    } else {
        v.swap(r, b)
    }
}

fn unguarded_partition<T>(v: &mut [T], mut first: usize, mut last: usize, pivot: usize, lt: &dyn Fn(&T, &T) -> bool) -> usize {
    loop {
        while lt(&v[first], &v[pivot]) {
            first += 1;
        }
        last -= 1;
        while lt(&v[pivot], &v[last]) {
            last -= 1;
        }
        if first >= last {
            return first;
        }
        v.swap(first, last);
        first += 1;
    }
}

fn insertion_sort<T: Clone>(v: &mut [T], first: usize, last: usize, lt: &dyn Fn(&T, &T) -> bool) {
    for i in first + 1..last {
        if lt(&v[i], &v[first]) {
            let x = v[i].clone();
            for j in (first..i).rev() {
                v[j + 1] = v[j].clone();
            }
            v[first] = x;
        } else {
            unguarded_linear_insert(v, i, lt);
        }
    }
}

fn unguarded_linear_insert<T: Clone>(v: &mut [T], mut last: usize, lt: &dyn Fn(&T, &T) -> bool) {
    let x = v[last].clone();
    while lt(&x, &v[last - 1]) {
        v[last] = v[last - 1].clone();
        last -= 1;
    }
    v[last] = x;
}

/// `std::__make_heap` then `std::__sort_heap`.
fn heap_sort<T: Clone>(v: &mut [T], lt: &dyn Fn(&T, &T) -> bool) {
    let n = v.len();
    if n < 2 {
        return;
    }
    let mut parent = (n - 2) / 2;
    loop {
        let x = v[parent].clone();
        adjust_heap(v, parent, n, x, lt);
        if parent == 0 {
            break;
        }
        parent -= 1;
    }
    let mut last = n;
    while last > 1 {
        last -= 1;
        let x = v[last].clone();
        v[last] = v[0].clone();
        adjust_heap(v, 0, last, x, lt);
    }
}

fn adjust_heap<T: Clone>(v: &mut [T], mut hole: usize, len: usize, x: T, lt: &dyn Fn(&T, &T) -> bool) {
    let top = hole;
    let mut child = hole;
    while child < (len - 1) / 2 {
        child = 2 * (child + 1);
        if lt(&v[child], &v[child - 1]) {
            child -= 1;
        }
        v[hole] = v[child].clone();
        hole = child;
    }
    if len % 2 == 0 && child == (len - 2) / 2 {
        child = 2 * (child + 1);
        v[hole] = v[child - 1].clone();
        hole = child - 1;
    }
    // __push_heap
    let mut parent = if hole > 0 { (hole - 1) / 2 } else { 0 };
    while hole > top && lt(&v[parent], &x) {
        v[hole] = v[parent].clone();
        hole = parent;
        parent = if hole > 0 { (hole - 1) / 2 } else { 0 };
    }
    v[hole] = x;
}

const PROD_SYNTAX_USE: &str = "Use 'production ?' or 'help production' to learn more about the production command.";

impl Agent {
    pub fn cmd_production(&mut self, argv: &[String]) -> Result<String, String> {
        // Soar's `ProductionCommand::Parse` first checks every option against the union of the
        // sub-commands' tables; the sub-command is the first non-option argument.
        const TOP: &[super::opts::Opt] = &[
            ('a', "all", 0), ('b', "assertions", 0), ('c', "chunks", 0), ('z', "count", 0), ('e', "clear", 0),
            ('f', "fired", 0), ('d', "defaults", 0), ('j', "justifications", 0), ('l', "lhs", 0), ('n', "names", 0),
            ('o', "never-fired", 0), ('q', "nochunks", 0), ('p', "print", 0), ('r', "retractions", 0), ('v', "rhs", 0),
            ('r', "rl", 0), ('s', "set", 0), ('x', "show-bindings", 0), ('t', "task", 0), ('T', "templates", 0),
            ('y', "timetags", 0), ('u', "user", 0), ('w', "wmes", 0),
        ];
        let sub = match super::opts::process_options(argv, TOP) {
            Err(e) => return Err(format!("{}\n{}", e, PROD_SYNTAX_USE)),
            Ok((_, non)) => non.first().cloned(),
        };
        if sub.is_some() && argv.get(1) != sub.as_ref() {
            // (the sub-commands read argv[1] as their name)
            let mut a = argv.to_vec();
            let i = a.iter().skip(1).position(|x| Some(x) == sub.as_ref()).unwrap() + 1;
            let w = a.remove(i);
            a.insert(1, w);
            return self.cmd_production(&a);
        }
        let r = match sub.as_deref() {
            None => Ok(self.prod_summary()),
            Some("?") | Some("help") => Ok(format!("{}command failed (see return string for details)\n", PRODUCTION_HELP)),
            Some("matches") => self.prod_matches(argv),
            Some("firing-counts") => self.prod_firing_counts(argv),
            Some("excise") => self.prod_excise(argv),
            Some("memory-usage") => self.prod_memories(argv),
            Some("optimize-attribute") => self.prod_multi(argv),
            Some("break") => self.prod_break(argv),
            Some("find") => self.prod_find(argv),
            Some("watch") => self.prod_watch(argv),
            Some(_) => Err("Invalid production command.  Use 'production ?' to see a list of valid settings.".into()),
        };
        // (an option error names the command)
        r.map_err(|e| if e.starts_with("No such option") || e.starts_with("Missing option argument") { format!("{}\n{}", e, PROD_SYNTAX_USE) } else { e })
    }

    /// The rules in Soar's lists: by type, newest first in each.
    pub fn prod_lists(&self) -> Vec<PInfo> {
        let fired = |n: &str| self.st.stats.per_prod.get(n).copied().unwrap_or(0);
        let rl = |p: &crate::syntax::Production| p.acts.len() == 1 && matches!(p.acts[0], crate::syntax::Action::Pref(_, _, crate::syntax::PrefKind::NumericIndiff, _, _));
        let mut out = vec![];
        for ty in [PType::User, PType::Default, PType::Chunk, PType::Just, PType::Template] {
            if ty == PType::Just {
                let live: std::collections::HashSet<u64> = self.st.prefs.iter().map(|p| p.inst).collect();
                let mut js: Vec<&crate::agent::Inst> = self.st.insts.iter().filter(|i| i.kind == crate::agent::InstKind::Justification && live.contains(&i.iid) && !self.st.just_excised.contains(&i.name)).collect();
                js.sort_by_key(|i| std::cmp::Reverse(i.iid));
                for i in js {
                    let n = self.st.just_names.get(&i.name).cloned().unwrap_or(i.name.clone());
                    out.push(PInfo { name: n, ty, fired: 0, rl: false });
                }
                continue;
            }
            for p in self.pm.iter().rev() {
                let t = if p.template {
                    PType::Template
                } else if crate::parse::prod_meta(&p.name).default {
                    PType::Default
                } else {
                    PType::User
                };
                if t == ty {
                    out.push(PInfo { name: p.name.clone(), ty, fired: fired(&p.name), rl: !p.template && rl(p) });
                }
            }
        }
        out
    }

    /// `production` with no arguments (`print_summary`).
    fn prod_summary(&self) -> String {
        let ls = self.prod_lists();
        let n = |t: PType| ls.iter().filter(|p| p.ty == t).count();
        let line = |l: &str, k: usize| {
            let v = k.to_string();
            format!("{}{}{}   \n", l, " ".repeat(55usize.saturating_sub(l.len() + v.len())), v)
        };
        let bar = "=======================================================\n";
        let dash = "-------------------------------------------------------\n";
        let mut o = String::new();
        o.push_str(bar);
        o.push_str("-                     Productions                     -\n");
        o.push_str(bar);
        o.push_str(&line("User rules", n(PType::User)));
        o.push_str(&line("Default rules", n(PType::Default)));
        o.push_str(&line("Chunks", n(PType::Chunk)));
        o.push_str(&line("Justifications", n(PType::Just)));
        o.push_str(dash);
        o.push_str(&line("Total", ls.len() - n(PType::Template)));
        o.push_str(dash);
        o.push_str("\nUse 'production ?' for a command overview or 'help production' for the manual page.\n");
        o
    }

    /// Reset what Soar keeps on a production when a rule of this name is (re)loaded or
    /// excised, and take its `:interrupt` flag.
    pub fn prod_loaded(&mut self, name: &str, added: bool) {
        self.st.int_prods.remove(name);
        self.st.pwatch.remove(name);
        self.st.pbreak.remove(name);
        self.st.pmulti.remove(name);
        if added && crate::parse::prod_meta(name).interrupt {
            self.st.int_prods.insert(name.to_string(), 1);
        }
    }

    fn excise_named(&mut self, names: &[String], sharp: bool) {
        for n in names {
            if sharp {
                self.print("#");
            }
            if !self.pm.iter().any(|q| &q.name == n) {
                // (a justification: its instantiation retracts in the next cycle)
                let iname = self.st.just_names.iter().find(|(_, v)| *v == n).map(|(k, _)| k.clone()).unwrap_or(n.clone());
                self.st.just_excised.insert(iname);
                continue;
            }
            self.pm.retain(|q| &q.name != n);
            self.prod_loaded(n, false);
        }
    }

    /// `production excise` (`ParseExcise`, `DoExcise`).
    fn prod_excise(&mut self, argv: &[String]) -> Result<String, String> {
        const OPTS: &[super::opts::Opt] = &[('a', "all", 0), ('c', "chunks", 0), ('d', "defaults", 0), ('n', "never-fired", 0), ('r', "rl", 0), ('t', "task", 0), ('T', "templates", 0), ('u', "user", 0)];
        let (opts, rest) = super::opts::process_options(argv, OPTS)?;
        let has = |c: char| opts.iter().any(|o| o.0 == c);
        let mut count = 0usize;
        if !opts.is_empty() {
            if rest.len() != 1 {
                return Err("Invalid additional arguments.".into());
            }
            let of = |a: &Agent, t: &[PType]| -> Vec<String> { a.prod_lists().into_iter().filter(|p| t.contains(&p.ty)).map(|p| p.name).collect() };
            let mut kill = |a: &mut Agent, ns: Vec<String>, sharp: bool| {
                count += ns.len();
                a.excise_named(&ns, sharp);
            };
            if has('a') {
                let ns = of(self, &[PType::User, PType::Chunk, PType::Just, PType::Default]);
                kill(self, ns, false);
                let ns = of(self, &[PType::Template]);
                self.excise_named(&ns, false);
            }
            if has('c') {
                let ns = of(self, &[PType::Chunk, PType::Just]);
                kill(self, ns, false);
            }
            if has('d') {
                let ns = of(self, &[PType::Default]);
                kill(self, ns, false);
            }
            if has('r') {
                let ns: Vec<String> = self.prod_lists().into_iter().filter(|p| p.rl && matches!(p.ty, PType::Default | PType::User | PType::Chunk)).map(|p| p.name).collect();
                kill(self, ns, true);
            }
            if has('n') {
                let ns: Vec<String> = self.prod_lists().into_iter().filter(|p| p.fired == 0).map(|p| p.name).collect();
                kill(self, ns, true);
            }
            if has('t') {
                let ns = of(self, &[PType::User, PType::Default]);
                kill(self, ns, false);
            }
            if has('T') {
                let ns = of(self, &[PType::Template]);
                kill(self, ns, false);
            }
            if has('u') {
                let ns = of(self, &[PType::User]);
                kill(self, ns, false);
            }
        } else {
            if rest.len() < 2 {
                return Err("Production name is required.".into());
            }
            if rest.len() > 2 {
                return Err("Only one production name allowed, call excise multiple times to excise more than one specific production.".into());
            }
            let n = &rest[1];
            if !self.pm.iter().any(|q| &q.name == n) {
                return Err("Production not found.".into());
            }
            count += 1;
            self.excise_named(std::slice::from_ref(n), false);
        }
        Ok(format!("{} production{}excised.\n", count, if count == 1 { " " } else { "s " }))
    }

    /// `production firing-counts` (`ParseFC`, `DoFiringCounts`).
    fn prod_firing_counts(&mut self, argv: &[String]) -> Result<String, String> {
        const OPTS: &[super::opts::Opt] = &[('a', "all", 0), ('c', "chunks", 0), ('d', "defaults", 0), ('j', "justifications", 0), ('r', "rl", 0), ('T', "templates", 0), ('u', "user", 0), ('f', "fired", 0)];
        let (opts, rest) = super::opts::process_options(argv, OPTS)?;
        let has = |c: char| opts.iter().any(|o| o.0 == c);
        let mut n: i64 = -1;
        let mut name: Option<String> = None;
        if rest.len() > 2 {
            return Err("Too many parameters.".into());
        }
        if rest.len() == 2 {
            match rest[1].parse::<i64>() {
                Ok(k) if k < 0 => return Err("Expected non-negative integer (count).".into()),
                Ok(k) => n = k,
                Err(_) => name = Some(rest[1].clone()),
            }
        }
        let mut fs: Vec<(String, u64)> = match &name {
            Some(p) => {
                let ls = self.prod_lists();
                match ls.iter().find(|q| &q.name == p) {
                    Some(q) => vec![(p.clone(), q.fired)],
                    None => return Err("Production not found.".into()),
                }
            }
            None => {
                let all = has('a') || !(has('c') || has('d') || has('j') || has('u') || has('r') || has('T'));
                let on = |t: PType| {
                    all || match t {
                        PType::Chunk => has('c'),
                        PType::Default => has('d'),
                        PType::Just => has('j'),
                        PType::User => has('u'),
                        PType::Template => has('T'),
                    }
                };
                let print_rl = all || has('r');
                let ls = self.prod_lists();
                let mut v = vec![];
                for t in [PType::Chunk, PType::Default, PType::Just, PType::User, PType::Template] {
                    for q in ls.iter().filter(|q| q.ty == t) {
                        if n == 0 && q.fired > 0 {
                            continue;
                        }
                        if on(t) || (print_rl && q.rl) {
                            if !print_rl && q.rl {
                                continue;
                            }
                            v.push((q.name.clone(), q.fired));
                        }
                    }
                }
                if v.is_empty() {
                    return Err("No productions in memory of those type(s).".into());
                }
                v
            }
        };
        std_sort(&mut fs, &|a: &(String, u64), b: &(String, u64)| a.1 < b.1);
        let only_fired = has('f');
        let mut o = String::new();
        for (i, (p, c)) in fs.iter().rev().enumerate() {
            if n > 0 && i as i64 >= n {
                break;
            }
            if !only_fired || *c > 0 {
                o.push_str(&format!("{:>6}:  {}\n", c, p));
            }
        }
        Ok(o)
    }

    /// `production memory-usage` (`ParseMemories`, `DoMemories`): the Rete's tokens for each
    /// rule (`count_rete_tokens_for_production`).
    fn prod_memories(&mut self, argv: &[String]) -> Result<String, String> {
        const OPTS: &[super::opts::Opt] = &[('c', "chunks", 0), ('d', "defaults", 0), ('j', "justifications", 0), ('T', "templates", 0), ('u', "user", 0)];
        let (opts, rest) = super::opts::process_options(argv, OPTS)?;
        let has = |c: char| opts.iter().any(|o| o.0 == c);
        if rest.len() > 2 {
            return Err("Syntax: memories [options] [number]\nmemories production_name".into());
        }
        let mut n: i64 = 0;
        let mut single: Option<String> = None;
        if rest.len() == 2 {
            match rest[1].parse::<i64>() {
                Ok(k) if k <= 0 => return Err("Expected positive integer.".into()),
                Ok(k) => n = k,
                Err(_) => {
                    if !opts.is_empty() {
                        return Err("Do not specify production type when specifying a production name.".into());
                    }
                    single = Some(rest[1].clone());
                }
            }
        }
        let mut s = self.st.clone();
        s.retag();
        s.rete_sync(&self.pm);
        let ls = self.prod_lists();
        let tokens = |q: &PInfo| -> u64 {
            if q.ty == PType::Just {
                // (a justification's conditions are all positive: one token per condition
                // in the memory above each join)
                let iname = self.st.just_names.iter().find(|(_, v)| **v == q.name).map(|(k, _)| k.clone()).unwrap_or(q.name.clone());
                return self.st.insts.iter().find(|i| i.name == iname).map(|i| i.ws.len() as u64).unwrap_or(0);
            }
            s.rete.p_node_of(&q.name).map(|pn| s.rete.count_tokens(pn)).unwrap_or(0)
        };
        let mut ms: Vec<(String, u64)> = vec![];
        match &single {
            Some(p) => match ls.iter().find(|q| &q.name == p) {
                Some(q) => ms.push((p.clone(), tokens(q))),
                None => return Err("Production not found.".into()),
            },
            None => {
                let all = opts.is_empty();
                for t in [PType::User, PType::Default, PType::Chunk, PType::Just, PType::Template] {
                    let on = all
                        || match t {
                            PType::User => has('u'),
                            PType::Default => has('d'),
                            PType::Chunk => has('c'),
                            PType::Just => has('j'),
                            PType::Template => has('T'),
                        };
                    if !on {
                        continue;
                    }
                    for q in ls.iter().filter(|q| q.ty == t) {
                        ms.push((q.name.clone(), tokens(q)));
                    }
                }
                if ms.is_empty() {
                    return Err("Production not found.".into());
                }
            }
        }
        std_sort(&mut ms, &|a: &(String, u64), b: &(String, u64)| a.1 < b.1);
        let mut o = String::new();
        for (i, (p, c)) in ms.iter().rev().enumerate() {
            if n > 0 && i as i64 >= n {
                break;
            }
            o.push_str(&format!("{:>6}:  {}\n", c, p));
        }
        Ok(o)
    }

    /// `production optimize-attribute` (`DoMultiAttributes`). Only rules loaded later are
    /// reordered with it.
    fn prod_multi(&mut self, argv: &[String]) -> Result<String, String> {
        if argv.len() > 4 {
            return Err("Too many parameters".into());
        }
        let mut n: u64 = 0;
        if argv.len() > 3 {
            match argv[3].parse::<i64>() {
                Ok(k) if k > 0 => n = k as u64,
                _ => return Err("Expected non-negative integer.".into()),
            }
        }
        if argv.len() <= 2 {
            let mut o = String::new();
            if self.st.multi.is_empty() {
                o.push_str("No optimized attributes found.");
            }
            o.push_str("Value\tSymbol\n");
            for (a, v) in &self.st.multi {
                o.push_str(&format!("{}\t{}\n", v, crate::sym::Sym::Str(a.clone()).to_soar()));
            }
            return Ok(o);
        }
        if n == 0 {
            n = 10;
        }
        // (the rules already loaded keep the declarations they were ordered with)
        let old = self.st.multi.clone();
        for p in &self.pm {
            self.st.pmulti.entry(p.name.clone()).or_insert_with(|| old.clone());
        }
        let a = argv[2].clone();
        match self.st.multi.iter_mut().find(|x| x.0 == a) {
            Some(x) => x.1 = n,
            None => self.st.multi.insert(0, (a, n)),
        }
        Ok(String::new())
    }

    /// `production break` (`ParsePBreak`, `DoPbreak`).
    fn prod_break(&mut self, argv: &[String]) -> Result<String, String> {
        const OPTS: &[super::opts::Opt] = &[('c', "clear", 0), ('p', "print", 0), ('s', "set", 0)];
        let (opts, rest) = super::opts::process_options(argv, OPTS)?;
        if opts.len() > 1 {
            return Err("pbreak takes only one option at a time.".into());
        }
        let (mode, name) = match opts.first().map(|o| o.0) {
            Some(c @ ('c' | 's')) => {
                if argv.len() != 4 {
                    return Err("pbreak --set/--clear takes exactly one argument.".into());
                }
                (c, rest.get(1).cloned().unwrap_or_default())
            }
            Some(_) => {
                if argv.len() != 3 {
                    return Err("pbreak --print takes no arguments.".into());
                }
                ('p', String::new())
            }
            None => match argv.len() {
                2 => ('p', String::new()),
                3 => ('s', rest.get(1).cloned().unwrap_or_default()),
                _ => return Err("pbreak used incorrectly.".into()),
            },
        };
        if mode == 'p' {
            let mut o = String::new();
            for q in self.prod_lists() {
                if self.st.pbreak.contains(&q.name) {
                    o.push_str(&q.name);
                    o.push('\n');
                }
            }
            return Ok(o);
        }
        if !self.pm.iter().any(|q| q.name == name) {
            return Err(format!("Production not found: {}", name));
        }
        let on = self.st.int_prods.contains_key(&name);
        if mode == 's' && !on {
            self.st.int_prods.insert(name.clone(), 1);
            self.st.pbreak.insert(name);
        } else if mode == 'c' && on {
            self.st.int_prods.remove(&name);
            self.st.pbreak.remove(&name);
        }
        Ok(String::new())
    }

    /// `production watch` (`ParsePWatch`, `DoPWatch`).
    fn prod_watch(&mut self, argv: &[String]) -> Result<String, String> {
        // (Soar's table also lists `off` and `on`, but its option parser never reaches them)
        const OPTS: &[super::opts::Opt] = &[('d', "disable", 0), ('e', "enable", 0)];
        let (opts, rest) = super::opts::process_options(argv, OPTS)?;
        let mut setting = true;
        let mut query = true;
        for (c, _) in &opts {
            if *c == 'd' {
                setting = false;
                query = false;
            } else {
                setting = true;
            }
        }
        if rest.len() > 2 {
            return Err("Too many parameters".into());
        }
        if rest.len() == 2 {
            let n = &rest[1];
            if !self.prod_lists().iter().any(|q| &q.name == n) {
                return Err("Production not found.".into());
            }
            if setting {
                self.st.pwatch.insert(n.clone());
            } else {
                self.st.pwatch.remove(n);
            }
            return Ok(String::new());
        }
        if !query {
            self.st.pwatch.clear();
            return Ok(String::new());
        }
        let mut o = String::new();
        for q in self.prod_lists() {
            if self.st.pwatch.contains(&q.name) {
                o.push('\n');
                o.push_str(&q.name);
            }
        }
        if o.is_empty() {
            o.push_str("No watched productions found.");
        }
        Ok(o)
    }

    /// The current match set (Soar's `ms_o_assertions`, `ms_i_assertions`, `ms_retractions`),
    /// computed on a copy of the state as the next elaboration cycle would see it.
    pub fn match_set(&self) -> Pend {
        let mut s = self.st.clone();
        s.retag();
        s.rete_sync(&self.pm);
        let pd = s.pending(&self.pm);
        s.rete_note(&pd);
        let _ = default_choose;
        s.rete_order(pd)
    }

    /// `production matches` (`ParseMatches`, `DoMatches`): the match set, or a rule's partial
    /// matches.
    fn prod_matches(&mut self, argv: &[String]) -> Result<String, String> {
        const OPTS: &[super::opts::Opt] = &[('a', "assertions", 0), ('c', "count", 0), ('n', "names", 0), ('r', "retractions", 0), ('t', "timetags", 0), ('w', "wmes", 0)];
        let (opts, rest) = super::opts::process_options(argv, OPTS)?;
        let mut wtt = 0u8;
        let mut mode = 'b';
        for (c, _) in &opts {
            match c {
                'n' | 'c' => wtt = 0,
                't' => wtt = 1,
                'w' => wtt = 2,
                m => mode = *m,
            }
        }
        if rest.len() > 2 {
            return Err("Error.".into());
        }
        if rest.len() == 2 {
            if mode != 'b' {
                return Err("Error.".into());
            }
            return self.partial_matches(&rest[1], wtt);
        }
        let (asserts, retracts) = (mode != 'r', mode != 'a');
        self.names.sync(&self.st);
        let mut s = self.st.clone();
        s.retag();
        s.rete_sync(&self.pm);
        let pd = s.pending(&self.pm);
        s.rete_note(&pd);
        let pd = s.rete_order(pd);
        let goal_at = |l: u64| self.st.goals.iter().find(|g| g.level == l).map(|g| g.id).unwrap_or(0);
        // `print_match_set` with no WME detail: entries are pushed on the front of a list,
        // one per (rule, goal), counting repeats
        let group = |items: Vec<(String, u64)>| -> Vec<(String, u64, u64)> {
            let mut tr: Vec<(String, u64, u64)> = vec![];
            for (n, g) in items {
                match tr.iter_mut().find(|e| e.0 == n && e.1 == g) {
                    Some(e) => e.2 += 1,
                    None => tr.insert(0, (n, g, 1)),
                }
            }
            tr
        };
        let pname = |n: &str| crate::sym::Sym::Str(n.to_string()).to_soar();
        let line = |a: &Agent, (n, g, c): &(String, u64, u64)| -> String {
            format!("  {}  [{}] {}\n", pname(n), a.names.name(*g), if *c > 1 { format!("({})", c) } else { String::new() })
        };
        let tm = s.tt_map();
        // (the elements of a match, in the order of the rule's conditions in the Rete)
        let elems = |p: &crate::syntax::Production, key: &[u64]| -> Vec<u64> {
            s.rete_order_of(p).iter().filter_map(|(i, _)| i.and_then(|i| key.get(i).copied())).filter(|t| *t != 0).collect()
        };
        let mut o = String::new();
        // (`print_match_set`'s XML: the command's structured result)
        let mut xs = vec![crate::xml::XEl::new("matches")];
        let xprod = |a: &Agent, n: &str, g: u64| crate::xml::XEl::new("production").att("goal", &a.names.name(g)).att("name", n);
        if asserts {
            for (title, ms, tag) in [("O Assertions:\n", &pd.o_ass, "O-assertions"), ("I Assertions:\n", &pd.i_ass, "I-assertions")] {
                o.push_str(title);
                let mut x = crate::xml::XEl::new(tag);
                for m in ms.iter() {
                    x = x.kid(xprod(self, &m.prod.name, goal_at(m.level)));
                }
                xs.push(x);
                if wtt == 0 {
                    for e in group(ms.iter().map(|m| (m.prod.name.clone(), goal_at(m.level))).collect()) {
                        o.push_str(&line(self, &e));
                    }
                } else {
                    for m in ms.iter() {
                        o.push_str(&format!("  {}  [{}] ", pname(&m.prod.name), self.names.name(goal_at(m.level))));
                        let key = s.rete_key(&tm, &m.prod, &m.ws).1;
                        let ts = if s.rete_on { elems(&m.prod, &key) } else { m.tts.clone() };
                        o.push_str(&self.token_text(&s, &ts, wtt));
                        o.push('\n');
                    }
                }
            }
        }
        if retracts {
            let mut x = crate::xml::XEl::new("retractions");
            for i in pd.retr.iter().filter(|i| !i.just()) {
                x = x.kid(xprod(self, &i.name, i.goal));
            }
            xs.push(x);
            o.push_str("Retractions:\n");
            if wtt == 0 {
                for e in group(pd.retr.iter().filter(|i| !i.just()).map(|i| (i.name.clone(), i.goal)).collect()) {
                    o.push_str(&line(self, &e));
                }
            } else {
                for i in pd.retr.iter() {
                    let n = self.st.just_names.get(&i.name).cloned().unwrap_or(i.name.clone());
                    o.push_str(&format!("  {}\n", pname(&n)));
                    let ts = match self.pm.iter().find(|p| p.name == i.name) {
                        Some(p) if !i.rkey.is_empty() => elems(p, &i.rkey),
                        _ => i.tts.clone(),
                    };
                    for t in ts {
                        let w = s.rete.elem(t).cloned().or_else(|| i.ws.iter().zip(i.tts.iter()).find(|(_, x)| **x == t).map(|(w, _)| w.clone()));
                        let st = w.as_ref().map(|w| s.soar_tt(w, t)).unwrap_or(t);
                        if wtt == 1 {
                            o.push_str(&format!(" {}", st));
                        } else {
                            match w {
                                Some(w) if s.id_level(w.id) > 1 => {
                                    o.push(' ');
                                    o.push_str(&self.wme_text(&w, st));
                                }
                                _ => o.push_str(&format!("WME with time tag {}\n", st)),
                            }
                        }
                    }
                    o.push('\n');
                }
            }
        }
        self.print_xml.extend(xs);
        self.print(&o);
        Ok(String::new())
    }

    /// `print_wme`.
    pub(crate) fn wme_text(&self, w: &crate::sym::Wme, tt: u64) -> String {
        format!("({}: {} ^{} {}{})\n", tt, self.names.name(w.id), self.names.sym(&w.attr), self.names.sym(&w.val), if w.acc { " +" } else { "" })
    }

    /// `print_whole_token`: each element's timetag or the element, then a space.
    fn token_text(&self, s: &crate::agent::St, ts: &[u64], wtt: u8) -> String {
        let mut o = String::new();
        for &t in ts {
            let Some(w) = s.rete.elem(t) else { continue };
            let st = s.soar_tt(w, t);
            if wtt == 1 {
                o.push_str(&st.to_string());
            } else {
                o.push_str(&self.wme_text(w, st));
            }
            o.push(' ');
        }
        o
    }

    /// `print_partial_match_information`: each condition with the number of matches up to it.
    fn partial_matches(&mut self, name: &str, wtt: u8) -> Result<String, String> {
        let Some(p) = self.pm.iter().find(|q| q.name == name).cloned() else {
            return Err(format!("Production not found: {}", name));
        };
        self.names.sync(&self.st);
        let mut s = self.st.clone();
        s.retag();
        s.rete_sync(&self.pm);
        let mut o = String::new();
        let n = match s.rete.p_node_of(name) {
            Some(pn) => {
                let pcs = self.soar_pcs(&p);
                let top = s.rete.nodes[pn].parent;
                let n = self.ppmi(&s, top, 0, &pcs, pcs.len() as isize - 1, wtt, 0, &mut o);
                o.push_str(&format!("\n{} complete matches.\n", n));
                if n > 0 && wtt > 0 {
                    o.push_str("*** Complete Matches ***\n");
                    for (t, w) in s.rete.emerging(top) {
                        let mut ts = s.rete.tok_wmes(t);
                        ts.extend(w);
                        o.push_str(&self.token_text(&s, &ts, wtt));
                        o.push('\n');
                    }
                }
                n
            }
            None => {
                o.push_str("\n0 complete matches.\n");
                0
            }
        };
        let _ = n;
        self.print(&o);
        Ok(String::new())
    }

    /// `ppmi_aux`: print the conditions down to `node` (not at or above `cutoff`), returning
    /// the number of matches at `node`.
    #[allow(clippy::too_many_arguments)]
    fn ppmi(&self, s: &crate::agent::St, node: usize, cutoff: usize, conds: &[super::prodprint::PC], k: isize, wtt: u8, indent: usize, o: &mut String) -> usize {
        use super::prodprint::PC;
        let net = &s.rete;
        let here = net.emerging(node).len();
        if node == cutoff || k < 0 {
            return here;
        }
        let parent = net.real_parent_of(node);
        let up = self.ppmi(s, parent, cutoff, conds, k - 1, wtt, indent, o);
        let mcs = if up == 0 {
            "    ".to_string()
        } else if here == 0 {
            ">>>>".to_string()
        } else {
            format!("{:>4}", here)
        };
        o.push_str(&" ".repeat(indent));
        match &conds[k as usize] {
            PC::Ncc(inner) => {
                o.push_str("    -{\n");
                let partner = net.nodes[node].partner;
                self.ppmi(s, net.real_parent_of(partner), parent, inner, inner.len() as isize - 1, wtt, indent + 5, o);
                o.push_str(&" ".repeat(indent));
                o.push_str(&format!("{} }}\n", mcs));
            }
            c => {
                o.push_str(&mcs);
                o.push_str(&self.cond_text(c, indent + 4));
                o.push('\n');
                if up > 0 && here == 0 && wtt > 0 {
                    o.push_str(&" ".repeat(indent));
                    o.push_str("*** Matches For Left ***\n");
                    for (t, w) in net.emerging(parent) {
                        o.push_str(&" ".repeat(indent));
                        let mut ts = net.tok_wmes(t);
                        ts.extend(w);
                        o.push_str(&self.token_text(s, &ts, wtt));
                        o.push('\n');
                    }
                    o.push_str(&" ".repeat(indent));
                    o.push_str("*** Matches for Right ***\n");
                    o.push_str(&" ".repeat(indent));
                    for t in net.am_wmes(net.nodes[node].am) {
                        o.push_str(&self.token_text(s, &[t], wtt));
                    }
                    o.push('\n');
                }
            }
        }
        here
    }
}

pub(crate) const PRODUCTION_HELP: &str = "==================================================================\n-               Production Sub-Commands and Options              -\n==================================================================\nproduction                    [? | help]\n------------------------------------------------------------------\nproduction break              [--clear --print]\nproduction break              --set <prod-name>\n------------------------------------------------------------------\nproduction excise             <production-name>\nproduction excise             [--all --chunks --default ]\n                              [--never-fired --rl       ]\n                              [--task --templates --user]\n------------------------------------------------------------------\nproduction find               [--lhs --rhs         ] <pattern>\n                              [--show-bindings     ]\n                              [--chunks --nochunks ]\n------------------------------------------------------------------\nproduction firing-counts      [--all --chunks --default --rl]  [n]\n                              [--task --templates --user --fired]\nproduction firing-counts      <prod-name>\n------------------------------------------------------------------\nproduction matches            [--names --count  ]  <prod-name>\n                              [--timetags --wmes]\nproduction matches            [--names --count  ] [--assertions ]\n                              [--timetags --wmes] [--retractions]\n------------------------------------------------------------------\nproduction memory-usage       [options] [max]                        \nproduction memory-usage       <production_name>                      \n------------------------------------------------------------------\nproduction optimize-attribute [symbol [n]]\n------------------------------------------------------------------\nproduction watch              [--disable --enable] <prod-name>\n------------------------------------------------------------------\n\nFor a detailed explanation of sub-commands:    help production\n";
