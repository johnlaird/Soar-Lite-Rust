//! `production` (Soar 9.6.6 `cli_production.cpp`): matches, firing counts, excise.

use super::Agent;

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
        // (Soar-Lite's `optimize-attribute --whole-file` is not in Soar's option tables)
        if argv.get(1).is_some_and(|a| a == "optimize-attribute") && argv.get(2).is_some_and(|a| a == "--whole-file" || a == "-w") {
            return self.prod_multi(argv);
        }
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
        self.sync_all_flags();
        // (an option error names the command)
        r.map_err(|e| if e.starts_with("No such option") || e.starts_with("Missing option argument") { format!("{}\n{}", e, PROD_SYNTAX_USE) } else { e })
    }

    /// The rules in Soar's lists: by type, newest first in each.
    pub fn prod_lists(&self) -> Vec<PInfo> {
        use crate::kernel::core::ProdType;
        let rl = |p: &super::PmRule| p.rl;
        let mut out = vec![];
        let by_name: std::collections::HashMap<&str, &super::PmRule> = self.pm.iter().map(|p| (p.name.as_str(), p)).collect();
        for ty in [PType::User, PType::Default, PType::Chunk, PType::Just, PType::Template] {
            if ty == PType::Template {
                for p in self.pm.iter().rev().filter(|p| p.template) {
                    out.push(PInfo { name: p.name.clone(), ty, fired: 0, rl: false });
                }
                continue;
            }
            let kt = match ty {
                PType::User => ProdType::User,
                PType::Default => ProdType::Default,
                PType::Just => ProdType::Justification,
                PType::Chunk => ProdType::Chunk,
                _ => continue,
            };
            let mut qs: Vec<&crate::kernel::core::Prod> = self.k.prods.iter().rev().filter(|q| q.ty == kt && !q.excised).collect();
            if kt == ProdType::Justification {
                // (justification slots are reused: newest first by name number)
                let num = |n: &str| n.trim_start_matches(|c: char| !c.is_ascii_digit()).parse::<u64>().unwrap_or(0);
                qs.sort_by(|a, b| num(&b.name).cmp(&num(&a.name)));
            }
            for q in qs {
                out.push(PInfo { name: q.name.clone(), ty, fired: q.firing_count, rl: q.ty != ProdType::Justification && by_name.get(q.name.as_str()).map_or(false, |p| rl(p)) });
            }
        }
        out
    }

    /// Give every kernel rule its command-line flags.
    pub(crate) fn sync_all_flags(&mut self) {
        for i in 0..self.k.prods.len() as u32 {
            if !self.k.prods[i as usize].excised {
                self.sync_prod_flags(i);
            }
        }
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
        self.ord.int_prods.remove(name);
        self.ord.pwatch.remove(name);
        self.ord.pbreak.remove(name);
        self.ord.pmulti.remove(name);
        if added && crate::parse::prod_meta(name).interrupt {
            self.ord.int_prods.insert(name.to_string(), 1);
        }
    }

    pub(crate) fn excise_named(&mut self, names: &[String], sharp: bool) {
        for n in names {
            if sharp {
                self.print("#");
            }
            let i = self.k.prods.iter().rposition(|q| &q.name == n && !q.excised);
            if let Some(i) = i {
                self.k.excise_production(i as u32);
            }
            if self.pm.iter().any(|q| &q.name == n) {
                self.pm.retain(|q| &q.name != n);
                self.prod_loaded(n, false);
            }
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
        let ls = self.prod_lists();
        let tokens = |q: &PInfo| -> u64 {
            match self.k.prods.iter().rposition(|x| x.name == q.name && !x.excised) {
                Some(i) => self.k.count_rete_tokens(self.k.prods[i].p_node),
                None => 0,
            }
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
        // (Soar-Lite's own option: a sourced file's declarations apply to all of its rules, not
        // only to the rules after them; on by default, KMAFIRST=0 for comparisons with Soar)
        if argv.get(2).is_some_and(|a| a == "--whole-file" || a == "-w") {
            match argv.get(3).map(|s| s.as_str()) {
                None => return Ok(format!("whole-file is {}\n", if self.ma_first { "on" } else { "off" })),
                Some("on") => self.ma_first = true,
                Some("off") => self.ma_first = false,
                Some(_) => return Err("Expected on or off.".into()),
            }
            return Ok(String::new());
        }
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
            if self.ord.multi.is_empty() {
                o.push_str("No optimized attributes found.");
            }
            o.push_str("Value\tSymbol\n");
            for (a, v) in &self.ord.multi {
                o.push_str(&format!("{}\t{}\n", v, crate::sym::Sym::Str(crate::sym::IStr::from(a.clone())).to_soar()));
            }
            return Ok(o);
        }
        if n == 0 {
            n = 10;
        }
        // (the rules already loaded keep the declarations they were ordered with)
        let old = std::sync::Arc::new(self.ord.multi.clone());
        for p in &self.pm {
            self.ord.pmulti.entry(p.name.clone()).or_insert_with(|| old.clone());
        }
        let a = argv[2].clone();
        match self.ord.multi.iter_mut().find(|x| x.0 == a) {
            Some(x) => x.1 = n,
            None => self.ord.multi.insert(0, (a, n)),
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
                if self.ord.pbreak.contains(&q.name) {
                    o.push_str(&q.name);
                    o.push('\n');
                }
            }
            return Ok(o);
        }
        if !self.pm.iter().any(|q| q.name == name) {
            return Err(format!("Production not found: {}", name));
        }
        let on = self.ord.int_prods.contains_key(&name);
        if mode == 's' && !on {
            self.ord.int_prods.insert(name.clone(), 1);
            self.ord.pbreak.insert(name);
        } else if mode == 'c' && on {
            self.ord.int_prods.remove(&name);
            self.ord.pbreak.remove(&name);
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
                self.ord.pwatch.insert(n.clone());
            } else {
                self.ord.pwatch.remove(n);
            }
            return Ok(String::new());
        }
        if !query {
            self.ord.pwatch.clear();
            return Ok(String::new());
        }
        let mut o = String::new();
        for q in self.prod_lists() {
            if self.ord.pwatch.contains(&q.name) {
                o.push('\n');
                o.push_str(&q.name);
            }
        }
        if o.is_empty() {
            o.push_str("No watched productions found.");
        }
        Ok(o)
    }

    /// `production matches` (`ParseMatches`, `DoMatches`): the match set (`print_match_set`),
    /// or a rule's partial matches.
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
        let k = &self.k;
        let gname = |g: crate::kernel::sym::Sym| if g == crate::kernel::list::NIL { "NIL".to_string() } else { k.gname(k.idd(g).gnum) };
        // (entries are pushed on the front of a list, one per (rule, goal), counting repeats)
        let group = |items: Vec<(String, crate::kernel::sym::Sym)>| -> Vec<(String, crate::kernel::sym::Sym, u64)> {
            let mut tr: Vec<(String, crate::kernel::sym::Sym, u64)> = vec![];
            for (n, g) in items {
                match tr.iter_mut().find(|e| e.0 == n && e.1 == g) {
                    Some(e) => e.2 += 1,
                    None => tr.insert(0, (n, g, 1)),
                }
            }
            tr
        };
        let pname = |n: &str| crate::sym::Sym::Str(crate::sym::IStr::from(n.to_string())).to_soar();
        let line = |(n, g, c): &(String, crate::kernel::sym::Sym, u64)| -> String { format!("  {}  [{}] {}\n", pname(n), gname(*g), if *c > 1 { format!("({})", c) } else { String::new() }) };
        let mut o = String::new();
        // (`print_match_set`'s XML: the command's structured result)
        let mut xs = vec![crate::xml::XEl::new("matches")];
        let xprod = |n: &str, g: crate::kernel::sym::Sym| crate::xml::XEl::new("production").att("goal", &gname(g)).att("name", n);
        if asserts {
            for (title, h, tag) in [("O Assertions:\n", k.ms_o_assertions, "O-assertions"), ("I Assertions:\n", k.ms_i_assertions, "I-assertions")] {
                o.push_str(title);
                let ms: Vec<(String, crate::kernel::sym::Sym, u32, u32)> = k
                    .ms_list(h)
                    .into_iter()
                    .map(|m| {
                        let x = k.mscs.get(m);
                        (k.prods[x.prod as usize].name.clone(), x.goal, x.tok, x.w)
                    })
                    .collect();
                let mut x = crate::xml::XEl::new(tag);
                for m in &ms {
                    x = x.kid(xprod(&m.0, m.1));
                }
                xs.push(x);
                if wtt == 0 {
                    for e in group(ms.iter().map(|m| (m.0.clone(), m.1)).collect()) {
                        o.push_str(&line(&e));
                    }
                } else {
                    for m in &ms {
                        o.push_str(&format!("  {}  [{}] ", pname(&m.0), gname(m.1)));
                        let mut ts = k.tok_wmes(m.2);
                        if m.3 != crate::kernel::list::NIL {
                            ts.push(m.3);
                        }
                        o.push_str(&self.token_text(&ts, wtt));
                        o.push('\n');
                    }
                }
            }
        }
        if retracts {
            let rs: Vec<(u32, crate::kernel::sym::Sym)> = k.ms_list(k.ms_retractions).into_iter().map(|m| (k.mscs.get(m).inst, k.mscs.get(m).goal)).collect();
            let named: Vec<(String, crate::kernel::sym::Sym)> = rs
                .iter()
                .filter_map(|&(i, g)| {
                    let p = k.insts.get(i).prod;
                    (p != crate::kernel::list::NIL).then(|| (k.prods[p as usize].name.clone(), g))
                })
                .collect();
            let mut x = crate::xml::XEl::new("retractions");
            for (n, g) in &named {
                x = x.kid(xprod(n, *g));
            }
            xs.push(x);
            o.push_str("Retractions:\n");
            if wtt == 0 {
                for e in group(named) {
                    o.push_str(&line(&e));
                }
            } else {
                for (i, _) in rs {
                    o.push_str("  ");
                    o.push_str(&self.inst_text(i, wtt));
                    o.push('\n');
                }
            }
        }
        self.print_xml.extend(xs);
        self.print(&o);
        Ok(String::new())
    }

    /// `print_instantiation_with_wmes` (no action): the rule's name, then each condition's
    /// element as `print_whole_token` would print it.
    pub(crate) fn inst_text(&self, i: u32, wtt: u8) -> String {
        let k = &self.k;
        let x = k.insts.get(i);
        let mut o = String::new();
        let name = if x.prod != crate::kernel::list::NIL { k.prods[x.prod as usize].name.clone() } else { "Memory System Recall".into() };
        o.push_str(&crate::sym::Sym::Str(crate::sym::IStr::from(name)).to_soar());
        o.push('\n');
        if wtt == 0 {
            // (`NONE_WME_TRACE`: the name only)
            return o;
        }
        for c in &x.conds {
            if c.kind != 0 {
                continue;
            }
            let tt = k.wmes.get(c.w).tt;
            if wtt == 1 {
                o.push_str(&format!(" {}", tt));
            } else if c.level > 1 {
                o.push(' ');
                o.push_str(&self.wme_text(&k.view_wme(c.w), tt));
            } else {
                o.push_str(&format!("WME with time tag {}\n", tt));
            }
        }
        o
    }

    /// `print_wme`.
    pub(crate) fn wme_text(&self, w: &crate::sym::Wme, tt: u64) -> String {
        format!("({}: {} ^{} {}{})\n", tt, self.k.gname(w.id), self.k.sname(&w.attr), self.k.sname(&w.val), if w.acc { " +" } else { "" })
    }

    /// `print_whole_token`: each element's timetag or the element, then a space.
    fn token_text(&self, ws: &[u32], wtt: u8) -> String {
        let mut o = String::new();
        for &w in ws {
            let tt = self.k.wmes.get(w).tt;
            if wtt == 1 {
                o.push_str(&tt.to_string());
            } else {
                o.push_str(&self.wme_text(&self.k.view_wme(w), tt));
            }
            o.push(' ');
        }
        o
    }

    /// `print_partial_match_information`: each condition with the number of matches up to it.
    fn partial_matches(&mut self, name: &str, wtt: u8) -> Result<String, String> {
        let Some(i) = self.kprod(name) else {
            return Err(format!("Production not found: {}", name));
        };
        let Some(p) = self.pm.iter().rev().find(|q| q.name == name).map(|q| q.full()) else {
            return Err(format!("Production not found: {}", name));
        };
        let pn = self.k.prods[i as usize].p_node;
        let mut o = String::new();
        if pn != crate::kernel::list::NIL {
            let pcs = self.soar_pcs(&p);
            let top = self.k.nodes[pn as usize].parent;
            let n = self.ppmi(top, 0, &pcs, pcs.len() as isize - 1, wtt, 0, &mut o);
            o.push_str(&format!("\n{} complete matches.\n", n));
            if n > 0 && wtt > 0 {
                o.push_str("*** Complete Matches ***\n");
                for (t, w) in self.k.emerging(top) {
                    let mut ts = self.k.tok_wmes(t);
                    if w != crate::kernel::list::NIL {
                        ts.push(w);
                    }
                    o.push_str(&self.token_text(&ts, wtt));
                    o.push('\n');
                }
            }
        } else {
            o.push_str("\n0 complete matches.\n");
        }
        self.print(&o);
        Ok(String::new())
    }

    /// `ppmi_aux`: print the conditions down to `node` (not at or above `cutoff`), returning
    /// the number of matches at `node`.
    #[allow(clippy::too_many_arguments)]
    fn ppmi(&mut self, node: u32, cutoff: u32, conds: &[super::prodprint::PC], k: isize, wtt: u8, indent: usize, o: &mut String) -> usize {
        use super::prodprint::PC;
        let here = self.k.emerging(node).len();
        if node == cutoff || k < 0 {
            return here;
        }
        let parent = self.k.real_parent(node);
        let up = self.ppmi(parent, cutoff, conds, k - 1, wtt, indent, o);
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
                let partner = self.k.nodes[node as usize].partner;
                let rp = self.k.real_parent(partner);
                self.ppmi(rp, parent, inner, inner.len() as isize - 1, wtt, indent + 5, o);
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
                    for (t, w) in self.k.emerging(parent) {
                        o.push_str(&" ".repeat(indent));
                        let mut ts = self.k.tok_wmes(t);
                        if w != crate::kernel::list::NIL {
                            ts.push(w);
                        }
                        o.push_str(&self.token_text(&ts, wtt));
                        o.push('\n');
                    }
                    o.push_str(&" ".repeat(indent));
                    o.push_str("*** Matches for Right ***\n");
                    o.push_str(&" ".repeat(indent));
                    let am = self.k.nodes[node as usize].am;
                    for w in self.k.am_wmes(am) {
                        o.push_str(&self.token_text(&[w], wtt));
                    }
                    o.push('\n');
                }
            }
        }
        here
    }
}

pub(crate) const PRODUCTION_HELP: &str = "==================================================================\n-               Production Sub-Commands and Options              -\n==================================================================\nproduction                    [? | help]\n------------------------------------------------------------------\nproduction break              [--clear --print]\nproduction break              --set <prod-name>\n------------------------------------------------------------------\nproduction excise             <production-name>\nproduction excise             [--all --chunks --default ]\n                              [--never-fired --rl       ]\n                              [--task --templates --user]\n------------------------------------------------------------------\nproduction find               [--lhs --rhs         ] <pattern>\n                              [--show-bindings     ]\n                              [--chunks --nochunks ]\n------------------------------------------------------------------\nproduction firing-counts      [--all --chunks --default --rl]  [n]\n                              [--task --templates --user --fired]\nproduction firing-counts      <prod-name>\n------------------------------------------------------------------\nproduction matches            [--names --count  ]  <prod-name>\n                              [--timetags --wmes]\nproduction matches            [--names --count  ] [--assertions ]\n                              [--timetags --wmes] [--retractions]\n------------------------------------------------------------------\nproduction memory-usage       [options] [max]                        \nproduction memory-usage       <production_name>                      \n------------------------------------------------------------------\nproduction optimize-attribute [symbol [n]]\n------------------------------------------------------------------\nproduction watch              [--disable --enable] <prod-name>\n------------------------------------------------------------------\n\nFor a detailed explanation of sub-commands:    help production\n";
