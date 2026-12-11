//! Printing a production the way Soar 9.6.6 does (`print_production` in shared/print.cpp):
//! the conditions in the order the rete holds them (`p_node_to_conditions_and_rhs`), grouped
//! by identifier unless `--internal`, with the variables the parser invented (`<i*1>`) and the
//! actions grouped the same way.

use super::Agent;
use crate::matching;
use crate::parse::prod_meta;
use crate::sym::{IStr, Sym};
use crate::syntax::*;
use std::collections::{HashMap, HashSet};

/// The print stream for one production, keeping Soar's column (1-based, as
/// `get_printer_output_column` counts).
struct W {
    s: String,
    col0: usize,
}

impl W {
    fn put(&mut self, t: &str) {
        self.s.push_str(t);
        match t.rfind('\n') {
            Some(k) => self.col0 = t[k + 1..].chars().count(),
            None => self.col0 += t.chars().count(),
        }
    }
    fn spaces(&mut self, n: usize) {
        self.put(&" ".repeat(n));
    }
    /// Print an element, first breaking the line if it would reach column 80.
    fn wrapped(&mut self, t: &str, indent: usize) {
        if self.col0 + 1 + t.chars().count() >= 80 {
            self.put("\n");
            self.spaces(indent + 6);
        }
        self.put(t);
    }
}

/// `first_letter_from_symbol` on a constant.
fn first_letter_sym(s: &Sym) -> char {
    match s {
        Sym::Str(t) => t.chars().next().map(|c| c.to_ascii_lowercase()).unwrap_or('*'),
        Sym::Int(_) => 'i',
        Sym::Float(_) => 'f',
        Sym::Id(_) => '*',
    }
}

/// `first_letter_from_test`.
fn first_letter_test(t: &Test) -> char {
    match matching::eq_term(t) {
        Some(Term::Var(v)) => v.chars().next().unwrap_or('*'),
        Some(Term::Sym(s)) => first_letter_sym(&s),
        None => '*',
    }
}

/// Soar's `generate_new_variable`: per-letter counters that skip names already in use.
struct Gensym {
    count: HashMap<char, u64>,
    used: HashSet<String>,
}

impl Gensym {
    fn new(&mut self, letter: char) -> String {
        // `make_placeholder_var`: a letter that isn't one becomes 'v'
        let letter = if letter.is_ascii_alphabetic() { letter } else { 'v' };
        let (prefix, key) = (letter, letter.to_ascii_lowercase());
        loop {
            let c = self.count.entry(key).or_insert(1);
            let name = format!("{}*{}", prefix, c);
            *c += 1;
            if self.used.insert(name.clone()) {
                return name;
            }
        }
    }
}

fn is_gensym(v: &str) -> bool {
    v.starts_with("_p") || v.starts_with("_r")
}

fn test_vars(t: &Test, out: &mut Vec<String>) {
    for s in t {
        match s {
            STest::Var(v) | STest::Rel(_, Term::Var(v)) | STest::LtiRel(_, Term::Var(v)) => out.push(v.to_string()),
            _ => {}
        }
    }
}

fn rval_vars(r: &RVal, out: &mut Vec<String>) {
    match r {
        RVal::Var(v) => out.push(v.clone()),
        RVal::Call(_, args) => args.iter().for_each(|a| rval_vars(a, out)),
        RVal::Sym(_) => {}
    }
}

fn rename_test(t: &Test, m: &HashMap<String, String>) -> Test {
    let r = |v: &IStr| -> IStr { m.get(v.as_str()).map(IStr::from).unwrap_or_else(|| v.clone()) };
    t.iter()
        .map(|s| match s {
            STest::Var(v) => STest::Var(r(v)),
            STest::Rel(o, Term::Var(v)) => STest::Rel(*o, Term::Var(r(v))),
            STest::LtiRel(b, Term::Var(v)) => STest::LtiRel(*b, Term::Var(r(v))),
            x => x.clone(),
        })
        .collect()
}

fn rename_rval(x: &RVal, m: &HashMap<String, String>) -> RVal {
    match x {
        RVal::Var(v) => RVal::Var(m.get(v).cloned().unwrap_or_else(|| v.clone())),
        RVal::Call(f, a) => RVal::Call(f.clone(), a.iter().map(|y| rename_rval(y, m)).collect()),
        s => s.clone(),
    }
}

/// The parser's placeholder variables, named as Soar names them: an equality test for every
/// value (and attribute) test that has none, and `<x*N>` for the variables of dot paths.
fn with_soar_vars(p: &Production) -> Production {
    let mut all = vec![];
    for c in &p.conds {
        for q in c.pats() {
            test_vars(&q.id, &mut all);
            test_vars(&q.attr, &mut all);
            test_vars(&q.val, &mut all);
        }
    }
    for a in &p.acts {
        for r in action_rvals(a) {
            rval_vars(r, &mut all);
        }
        if let Some(i) = action_id(a) {
            all.push(i.to_string());
        }
    }
    let mut g = Gensym { count: HashMap::new(), used: all.iter().filter(|v| !is_gensym(v)).cloned().collect() };
    let mut m: HashMap<String, String> = HashMap::new();
    let fix = |q: &Pat, g: &mut Gensym, m: &mut HashMap<String, String>| -> Pat {
        let mut q = q.clone();
        // a dot path's variable is named after the attribute it is the value of
        let walk = |t: &Test, letter: char, g: &mut Gensym, m: &mut HashMap<String, String>| {
            let mut vs = vec![];
            test_vars(t, &mut vs);
            for v in vs {
                if v.starts_with("_p") && !m.contains_key(&v) {
                    let n = g.new(letter);
                    m.insert(v, n);
                }
            }
        };
        walk(&q.id.clone(), 's', g, m);
        walk(&q.attr.clone(), 'a', g, m);
        let l = if matching::eq_term(&q.attr).is_none() {
            q.attr.push(STest::Var(g.new('a').into()));
            'v'
        } else {
            first_letter_test(&q.attr)
        };
        walk(&q.val.clone(), l, g, m);
        if matching::eq_term(&q.val).is_none() {
            q.val.push(STest::Var(g.new(l).into()));
        }
        q
    };
    let conds: Vec<Cond> = p
        .conds
        .iter()
        .map(|c| match c {
            Cond::Pos(q) => Cond::Pos(fix(q, &mut g, &mut m)),
            Cond::Neg(qs) => Cond::Neg(qs.iter().map(|q| fix(q, &mut g, &mut m)).collect()),
            Cond::Ncc(qs, ns) => Cond::Ncc(
                qs.iter().map(|q| fix(q, &mut g, &mut m)).collect(),
                ns.iter().map(|n| n.iter().map(|q| fix(q, &mut g, &mut m)).collect()).collect(),
            ),
            Cond::Nccg(ns) => Cond::Nccg(ns.iter().map(|(d, qs)| (*d, qs.iter().map(|q| fix(q, &mut g, &mut m)).collect())).collect()),
        })
        .collect();
    // right-hand-side dot paths
    let op = RVal::Sym(Sym::str("operator"));
    for a in &p.acts {
        let (at, v) = match a {
            Action::Make(_, at, RVal::Var(v)) => (at, v),
            Action::Pref(_, RVal::Var(v), PrefKind::Acceptable, None, None) => (&op, v),
            _ => continue,
        };
        {
            if v.starts_with("_r") && !m.contains_key(v) {
                let l = match at {
                    RVal::Sym(s) => first_letter_sym(s),
                    RVal::Var(x) => x.chars().next().unwrap_or('*'),
                    _ => '*',
                };
                let n = g.new(l);
                m.insert(v.clone(), n);
            }
        }
    }
    let rn = |q: &Pat| Pat { id: rename_test(&q.id, &m), attr: rename_test(&q.attr, &m), val: rename_test(&q.val, &m), ..q.clone() };
    let conds = conds
        .iter()
        .map(|c| match c {
            Cond::Pos(q) => Cond::Pos(rn(q)),
            Cond::Neg(qs) => Cond::Neg(qs.iter().map(rn).collect()),
            Cond::Ncc(qs, ns) => Cond::Ncc(qs.iter().map(rn).collect(), ns.iter().map(|n| n.iter().map(rn).collect()).collect()),
            Cond::Nccg(ns) => Cond::Nccg(ns.iter().map(|(d, qs)| (*d, qs.iter().map(rn).collect())).collect()),
        })
        .collect();
    let rv = |x: &RVal| rename_rval(x, &m);
    let ri = |i: &String| m.get(i).cloned().unwrap_or_else(|| i.clone());
    let acts = p
        .acts
        .iter()
        .map(|a| match a {
            Action::Make(i, at, v) => Action::Make(ri(i), rv(at), rv(v)),
            Action::Remove(i, at, v) => Action::Remove(ri(i), rv(at), rv(v)),
            Action::Pref(s, o, k, r, n) => Action::Pref(ri(s), rv(o), *k, r.as_ref().map(rv), n.clone()),
            Action::Write(vs) => Action::Write(vs.iter().map(rv).collect()),
            x => x.clone(),
        })
        .collect();
    Production { conds, acts, ..p.clone() }
}

fn action_rvals(a: &Action) -> Vec<&RVal> {
    match a {
        Action::Make(_, x, y) | Action::Remove(_, x, y) => vec![x, y],
        Action::Pref(_, o, _, r, _) => std::iter::once(o).chain(r.iter()).collect(),
        Action::Write(vs) => vs.iter().collect(),
        _ => vec![],
    }
}

fn action_id(a: &Action) -> Option<&str> {
    match a {
        Action::Make(i, ..) | Action::Remove(i, ..) | Action::Pref(i, ..) => Some(i),
        _ => None,
    }
}

const RAW: &str = "\u{0}raw";

thread_local! {
    /// The chunk variables gensymmed where first met (see `chunk_gensym_names`).
    static GENSYM_FIRST: std::cell::RefCell<HashSet<String>> = std::cell::RefCell::new(HashSet::new());
    /// The chunk variables gensymmed at a relational test naming them on their own field.
    static GENSYM_SELF: std::cell::RefCell<HashSet<String>> = std::cell::RefCell::new(HashSet::new());
}

/// A test as the rete gives it back: the other tests in order, then the equality test.
fn test_str(t: &Test) -> String {
    let eq: Vec<&STest> = t.iter().filter(|s| matches!(s, STest::Var(_) | STest::Const(_))).collect();
    // the reorderer gives the saved tests back last first
    // (a justification is not reordered: its tests come back as built)
    let rest: Vec<&STest> = if AS_BUILT.with(|a| *a.borrow()) {
        t.iter().filter(|s| !matches!(s, STest::Var(_) | STest::Const(_))).collect()
    } else {
        t.iter().rev().filter(|s| !matches!(s, STest::Var(_) | STest::Const(_))).collect()
    };
    // (`{ x $$ x }` prints as `$ x`)
    if let ([STest::Rel(RelOp::ConstMatch, r)], [e]) = (rest.as_slice(), eq.as_slice()) {
        let same = match (r, e) {
            (Term::Var(a), STest::Var(b)) => a == b,
            (Term::Sym(a), STest::Const(b)) => a == b,
            _ => false,
        };
        if same {
            return format!("$ {}", e.to_soar());
        }
    }
    // (a chunk's gensymmed equality test is added last, so it prints first)
    let eq_first = GENSYM_FIRST.with(|g| eq.iter().any(|e| matches!(e, STest::Var(v) if g.borrow().contains(v.as_str()))));
    // (one named while Soar rebuilds a relational test on its own field: the equality test
    // is added just before that test, so it prints right after it)
    let self_var = GENSYM_SELF.with(|g| {
        eq.iter().find_map(|e| match e {
            STest::Var(v) if g.borrow().contains(v.as_str()) => Some(v.to_string()),
            _ => None,
        })
    });
    if let Some(v) = self_var {
        if let Some(k) = rest.iter().rposition(|x| matches!(x, STest::Rel(_, Term::Var(r)) if *r == v)) {
            let mut parts: Vec<String> = Vec::new();
            for (i, x) in rest.iter().enumerate() {
                parts.push(x.to_soar());
                if i == k {
                    parts.extend(eq.iter().map(|s| s.to_soar()));
                }
            }
            return format!("{{ {} }}", parts.join(" "));
        }
    }
    let parts: Vec<String> =
        if eq_first { eq.iter().chain(rest.iter()).map(|s| s.to_soar()).collect() } else { rest.iter().chain(eq.iter()).map(|s| s.to_soar()).collect() };
    if parts.len() == 1 {
        parts[0].clone()
    } else {
        format!("{{ {} }}", parts.join(" "))
    }
}

thread_local! {
    /// `production_text` prints the conditions in the given order (a justification).
    pub(crate) static AS_BUILT: std::cell::RefCell<bool> = const { std::cell::RefCell::new(false) };
}

/// A condition of a printed list.
pub(crate) enum PC {
    Pat(Pat, bool),
    Ncc(Vec<PC>),
}

fn id_key(q: &Pat) -> Option<Term> {
    matching::eq_term(&q.id)
}

fn print_conds(w: &mut W, cs: &[PC], indent: usize, internal: bool) {
    let mut left: Vec<Option<&PC>> = cs.iter().map(Some).collect();
    let mut first = true;
    for i in 0..left.len() {
        let Some(c) = left[i].take() else { continue };
        if !first {
            w.put("\n");
            w.spaces(indent);
        }
        first = false;
        match c {
            PC::Ncc(inner) => {
                w.put("-{");
                print_conds(w, inner, indent + 2, internal);
                w.put("}");
            }
            PC::Pat(q, _) => {
                let mut group = vec![c];
                if !internal {
                    let k = id_key(q);
                    for j in i + 1..left.len() {
                        if let Some(PC::Pat(q2, _)) = left[j] {
                            if id_key(q2) == k {
                                group.push(left[j].take().unwrap());
                            }
                        }
                    }
                }
                w.put(" (");
                if q.goal {
                    w.put("state ");
                }
                let ids: Test = q.id.clone();
                w.put(&test_str(&ids));
                for g in group {
                    if let PC::Pat(q, neg) = g {
                        let mut t = String::from(" ");
                        if *neg {
                            t.push('-');
                        }
                        t.push('^');
                        t.push_str(&test_str(&q.attr));
                        t.push(' ');
                        t.push_str(&test_str(&q.val));
                        if q.acc {
                            t.push_str(" +");
                        }
                        w.wrapped(&t, indent);
                    }
                }
                w.put(")");
            }
        }
    }
}

/// `print_current_built_rule`'s body: `print_condition_list` (indent 2) of the conditions in
/// the given order, then `print_action_list` (indent 3).
pub(crate) fn built_rule_text(conds: &[Cond], acts: &[Action]) -> String {
    let pcs: Vec<PC> = conds.iter().map(pc_of_cond).collect();
    let mut w = W { s: String::new(), col0: 3 };
    print_conds(&mut w, &pcs, 2, false);
    w.put("\n  -->\n   ");
    print_actions(&mut w, acts, 3, false);
    w.s
}

fn pcs_of_pats(qs: &[Pat]) -> Vec<PC> {
    qs.iter().map(|q| PC::Pat(q.clone(), false)).collect()
}

pub(crate) fn pc_of_cond(c: &Cond) -> PC {
    match c {
        Cond::Pos(q) => PC::Pat(q.clone(), false),
        Cond::Neg(qs) if qs.len() == 1 => PC::Pat(qs[0].clone(), true),
        Cond::Neg(qs) => PC::Ncc(pcs_of_pats(qs)),
        Cond::Ncc(qs, ns) => {
            let mut v = pcs_of_pats(qs);
            v.extend(ns.iter().map(|n| if n.len() == 1 { PC::Pat(Pat { goal: false, ..n[0].clone() }, true) } else { PC::Ncc(pcs_of_pats(n)) }));
            PC::Ncc(v)
        }
        Cond::Nccg(ns) => {
            // preorder nodes with depths: rebuild the nesting
            fn build(ns: &[(usize, Vec<Pat>)], i: &mut usize, d: usize) -> Vec<PC> {
                let mut out = vec![];
                while *i < ns.len() && ns[*i].0 == d {
                    let ps = ns[*i].1.clone();
                    let mut v = pcs_of_pats(&ps);
                    *i += 1;
                    let sub = build(ns, i, d + 1);
                    if d > 0 && ps.len() == 1 && sub.is_empty() {
                        out.push(PC::Pat(Pat { goal: false, ..ps[0].clone() }, true));
                        continue;
                    }
                    v.extend(sub);
                    out.push(PC::Ncc(v));
                }
                out
            }
            let mut i = 0;
            let d0 = ns.first().map(|x| x.0).unwrap_or(0);
            let mut v = build(ns, &mut i, d0);
            if v.len() == 1 {
                v.pop().unwrap()
            } else {
                PC::Ncc(v)
            }
        }
    }
}

fn rval_str(r: &RVal) -> String {
    match r {
        RVal::Var(v) => format!("<{}>", v),
        RVal::Sym(s) => s.to_soar(),
        RVal::Call(f, args) => {
            let name = if f == "+" || f == "-" { f.clone() } else { Sym::Str(f.into()).to_soar() };
            let mut parts = vec![name];
            parts.extend(args.iter().map(rval_str));
            format!("({})", parts.join(" "))
        }
    }
}

fn pref_char(k: PrefKind) -> char {
    match k {
        PrefKind::Acceptable => '+',
        PrefKind::Reject => '-',
        PrefKind::Require => '!',
        PrefKind::Prohibit => '~',
        PrefKind::Best | PrefKind::Better => '>',
        PrefKind::Worst | PrefKind::Worse => '<',
        PrefKind::UnaryIndiff | PrefKind::BinaryIndiff | PrefKind::NumericIndiff => '=',
    }
}

fn print_actions(w: &mut W, acts: &[Action], indent: usize, internal: bool) {
    let mut left: Vec<Option<&Action>> = acts.iter().map(Some).collect();
    let mut first = true;
    for i in 0..left.len() {
        let Some(a) = left[i].take() else { continue };
        if !first {
            w.put("\n");
            w.spaces(indent);
        }
        first = false;
        let Some(id) = action_id(a) else {
            let t = match a {
                Action::Halt => "(halt)".to_string(),
                Action::Write(vs) => {
                    let mut parts = vec!["write".to_string()];
                    parts.extend(vs.iter().map(rval_str));
                    format!("({})", parts.join(" "))
                }
                Action::Cmd(ws) if ws.len() == 2 && ws[0] == RAW => ws[1].clone(),
                Action::Cmd(ws) if ws.is_empty() => "(cmd)".to_string(),
                Action::Cmd(ws) => format!("({})", ws.join(" ")),
                _ => String::new(),
            };
            w.put(&t);
            continue;
        };
        let mut group = vec![a];
        if !internal {
            for j in i + 1..left.len() {
                if let Some(b) = left[j] {
                    if action_id(b) == Some(id) {
                        group.push(left[j].take().unwrap());
                    }
                }
            }
        }
        match id.strip_prefix('\u{1}') {
            Some(n) => w.put(&format!("({}", n)),
            None => w.put(&format!("(<{}>", id)),
        }
        for a in group {
            let t = match a {
                Action::Make(_, at, v) => format!(" ^{} {}", rval_str(at), rval_str(v)),
                Action::Remove(_, at, v) => format!(" ^{} {} -", rval_str(at), rval_str(v)),
                Action::Pref(_, o, k, r, n) => {
                    let mut t = format!(" ^operator {} {}", rval_str(o), pref_char(*k));
                    match (r, n) {
                        (Some(r), _) => t.push_str(&format!(" {}", rval_str(r))),
                        (None, Some(n)) => t.push_str(&format!(" {}", n.to_soar())),
                        _ => {}
                    }
                    t
                }
                _ => String::new(),
            };
            w.wrapped(&t, indent);
        }
        w.put(")");
    }
}

impl Agent {
    /// `print_production`.
    pub fn production_text(&self, p: &Production, internal: bool) -> String {
        let meta = prod_meta(&p.name);
        let mut w = W { s: String::new(), col0: self.col };
        w.put(&format!("sp {{{}\n", Sym::Str(p.name.as_str().into()).to_soar()));
        if let Some(d) = &meta.doc {
            w.put(&format!("    \"{}\"\n", d.replace('\\', "\\\\").replace('"', "\\\"")));
        }
        if meta.default {
            w.put("    :default\n");
        }
        if p.chunk {
            w.put("    :chunk\n");
        }
        if p.template {
            w.put("   :template\n");
        }
        match p.support {
            Some(true) => w.put("    :o-support\n"),
            Some(false) => w.put("    :i-support\n"),
            None => {}
        }
        if meta.interrupt {
            w.put("    :interrupt\n");
        }
        let mut q = with_soar_vars(p);
        let is_call = |a: &Action| matches!(a, Action::Halt | Action::Write(_) | Action::Cmd(_));
        // (a chunk's actions are printed from the Rete with its renamed variables)
        if !p.chunk && q.acts.iter().filter(|a| is_call(a)).count() == meta.calls.len() {
            let mut k = 0;
            for a in q.acts.iter_mut() {
                if matches!(a, Action::Halt) {
                    // (`succeeded`, `failed` are Soar's `halt` too)
                    k += 1;
                } else if is_call(a) {
                    *a = Action::Cmd(vec![RAW.into(), rval_str(&meta.calls[k])]);
                    k += 1;
                }
            }
        }
        // (a justification's Rete keeps its conditions in the order they were built: Soar
        // reorders only chunks)
        let (mut pcs, bound) = if AS_BUILT.with(|a| *a.borrow()) {
            (q.conds.iter().map(pc_of_cond).collect(), vec![])
        } else {
            self.soar_pcs_of(p, &q)
        };
        let mut acts = reorder_actions(&q.acts, bound.iter().map(|v| v.to_string()).collect());
        if p.chunk {
            let (first, selfs) = chunk_gensym_names(&mut pcs, &mut acts);
            GENSYM_FIRST.with(|g| *g.borrow_mut() = first);
            GENSYM_SELF.with(|g| *g.borrow_mut() = selfs);
        }
        w.put("   ");
        print_conds(&mut w, &pcs, 3, internal);
        GENSYM_FIRST.with(|g| g.borrow_mut().clear());
        GENSYM_SELF.with(|g| g.borrow_mut().clear());
        w.put("\n    -->\n  ");
        w.put("  ");
        print_actions(&mut w, &acts, 4, internal);
        w.put("\n}\n");
        w.s
    }

    /// The conditions as Soar's Rete gives them back (`p_node_to_conditions_and_rhs`), with
    /// the variables Soar names, one entry per Rete node.
    pub(crate) fn soar_pcs(&self, p: &Production) -> Vec<PC> {
        self.soar_pcs_of(p, &with_soar_vars(p)).0
    }
    /// The order Soar's Rete is built in (see `OrdView::soar_net_order`).
    pub(crate) fn soar_net_order(&self, p: &Production) -> Vec<(Option<usize>, Cond)> {
        OrdView { ord: &self.ord }.soar_net_order(p)
    }

    fn soar_pcs_of(&self, p: &Production, q: &Production) -> (Vec<PC>, Vec<IStr>) {
        let rc = merge_state(&q.conds);
        let ord = matching::soar_cond_order(&|y| self.print_rank(y), self.ord.multi_of(&p.name), &rc);
        let goal_at = goal_places(&rc, &ord.iter().map(|x| x.1.clone()).collect::<Vec<_>>());
        let mut pcs: Vec<PC> = vec![];
        let mut bound: Vec<IStr> = vec![];
        for (k, (_, c)) in ord.iter().enumerate() {
            let mut pc = pc_of_cond(c);
            match &mut pc {
                PC::Pat(q, false) => {
                    q.goal = goal_at.contains(&k);
                    for v in matching::eq_vars(q) {
                        if !bound.contains(&v) {
                            bound.push(v);
                        }
                    }
                }
                PC::Ncc(inner) => *inner = self.order_level(std::mem::take(inner), &bound, self.ord.multi_of(&p.name)),
                _ => {}
            }
            pcs.push(pc);
        }
        (pcs, bound)
    }

    /// `print_condition`: one condition as Soar prints it on its own.
    pub(crate) fn cond_text(&self, c: &PC, col: usize) -> String {
        let mut w = W { s: String::new(), col0: col };
        print_conds(&mut w, std::slice::from_ref(c), 0, true);
        w.s
    }
}

impl Agent {
    pub fn print_rank(&self, y: &Sym) -> u64 {
        OrdView { ord: &self.ord }.print_rank(y)
    }

    fn order_level(&self, pcs: Vec<PC>, outer: &[IStr], multi: &[(String, u64)]) -> Vec<PC> {
        OrdView { ord: &self.ord }.order_level(pcs, outer, multi)
    }
}

fn clone_pcs(v: &[PC]) -> Vec<PC> {
    v.iter()
        .map(|c| match c {
            PC::Pat(q, n) => PC::Pat(q.clone(), *n),
            PC::Ncc(i) => PC::Ncc(clone_pcs(i)),
        })
        .collect()
}

fn pc_pats(c: &PC, out: &mut Vec<Pat>) {
    match c {
        PC::Pat(q, _) => out.push(q.clone()),
        PC::Ncc(i) => i.iter().for_each(|x| pc_pats(x, out)),
    }
}

fn is_type_state(q: &Pat) -> bool {
    q.goal && q.attr[..] == [STest::Const(Sym::str("type"))] && q.val[..] == [STest::Const(Sym::str("state"))]
}

/// The `state` keyword is a goal test on the identifier, not a condition: put it on the next
/// positive condition on that identifier (`reteConds` does this only when it is the very next).
pub(crate) fn merge_state(cs: &[Cond]) -> Vec<Cond> {
    let kw: Vec<bool> = cs.iter().map(|c| matches!(c, Cond::Pos(q) if is_type_state(q))).collect();
    let mut cs: Vec<Option<Cond>> = cs.iter().cloned().map(Some).collect();
    for i in 0..cs.len() {
        if !kw[i] {
            continue;
        }
        let Some(Cond::Pos(q)) = &cs[i] else { continue };
        let k = id_key(q);
        if let Some(j) = (i + 1..cs.len()).find(|&j| matches!(&cs[j], Some(Cond::Pos(q2)) if id_key(q2) == k)) {
            if let Some(Cond::Pos(q2)) = &mut cs[j] {
                q2.goal = true;
            }
            cs[i] = None;
        }
    }
    cs.into_iter().flatten().collect()
}

fn merge_state_pcs(cs: Vec<PC>) -> Vec<PC> {
    let kw: Vec<bool> = cs.iter().map(|c| matches!(c, PC::Pat(q, false) if is_type_state(q))).collect();
    let mut cs: Vec<Option<PC>> = cs.into_iter().map(Some).collect();
    for i in 0..cs.len() {
        if !kw[i] {
            continue;
        }
        let Some(PC::Pat(q, false)) = &cs[i] else { continue };
        let k = id_key(q);
        if let Some(j) = (i + 1..cs.len()).find(|&j| matches!(&cs[j], Some(PC::Pat(q2, false)) if id_key(q2) == k)) {
            if let Some(PC::Pat(q2, false)) = &mut cs[j] {
                q2.goal = true;
            }
            cs[i] = None;
        }
    }
    cs.into_iter().flatten().collect()
}

/// Where the goal tests of `cs` are restored in `ord`: the first field whose equality test is
/// the goal's variable (only on an identifier field does it print, as `state`).
fn goal_places(cs: &[Cond], ord: &[Cond]) -> Vec<usize> {
    let goals: Vec<Option<Term>> = cs.iter().filter_map(|c| if let Cond::Pos(q) = c { if q.goal { Some(id_key(q)) } else { None } } else { None }).collect();
    let mut at = vec![];
    for g in goals {
        for (k, c) in ord.iter().enumerate() {
            if let Cond::Pos(q) = c {
                if id_key(q) == g {
                    at.push(k);
                    break;
                }
                if matching::eq_term(&q.attr) == g || matching::eq_term(&q.val) == g {
                    break;
                }
            }
        }
    }
    at
}

fn rval_bound(r: &RVal, bound: &[String]) -> bool {
    let mut vs = vec![];
    rval_vars(r, &mut vs);
    vs.iter().all(|v| bound.contains(v))
}

/// `reorder_action_list`: repeatedly take the first action that can run with the variables
/// bound so far (its identifier bound, and any function call's arguments).
fn reorder_actions(acts: &[Action], mut bound: Vec<String>) -> Vec<Action> {
    let is_call = |r: &RVal| matches!(r, RVal::Call(..));
    let legal = |a: &Action, bound: &[String]| -> bool {
        match a {
            Action::Make(i, at, v) | Action::Remove(i, at, v) => {
                (i.starts_with('\u{1}') || bound.contains(i)) && (!is_call(at) || rval_bound(at, bound)) && (!is_call(v) || rval_bound(v, bound))
            }
            Action::Pref(i, o, _, r, _) => {
                (i.starts_with('\u{1}') || bound.contains(i)) && (!is_call(o) || rval_bound(o, bound)) && r.as_ref().map(|r| !is_call(r) || rval_bound(r, bound)).unwrap_or(true)
            }
            Action::Write(vs) => vs.iter().all(|v| rval_bound(v, bound)),
            _ => true,
        }
    };
    let mut rest: Vec<Action> = acts.to_vec();
    let mut out = vec![];
    while let Some(k) = rest.iter().position(|a| legal(a, &bound)) {
        let a = rest.remove(k);
        if let Some(i) = action_id(&a) {
            bound.push(i.to_string());
        }
        for r in action_rvals(&a) {
            rval_vars(r, &mut bound);
        }
        out.push(a);
    }
    out.extend(rest);
    out
}


/// The rule-ordering code over the agent's symbol ranks and multi-attribute declarations
/// alone, so that the kernel can order a rule it makes (Soar-RL templates) with them.
pub(crate) struct OrdView<'a> {
    pub ord: &'a crate::agent::St,
}

impl<'a> OrdView<'a> {

    /// The order Soar's Rete is built in: `reorder_lhs` with Soar's symbol ranks, and the
    /// inside of each conjunctive negation reordered as Soar does (`reorder_condition_list`
    /// on the subconditions, given the variables bound outside).
    pub(crate) fn soar_net_order(&self, p: &Production) -> Vec<(Option<usize>, Cond)> {
        let multi = self.ord.multi_of(&p.name);
        let ord = matching::soar_cond_order_owned(&|y| self.print_rank(y), multi, matching::rete_conds_owned(p.conds.clone()));
        let mut bound: Vec<IStr> = vec![];
        let mut out = Vec::with_capacity(ord.len());
        for (i, c) in ord {
            let c = match c {
                Cond::Pos(q) => {
                    for v in matching::eq_vars(&q) {
                        if !bound.contains(&v) {
                            bound.push(v);
                        }
                    }
                    Cond::Pos(q)
                }
                Cond::Neg(qs) if qs.len() > 1 => {
                    let inner = self.order_level(pcs_of_pats(&qs), &bound, multi);
                    let back: Option<Vec<Pat>> = inner.into_iter().map(|c| if let PC::Pat(q, false) = c { Some(q) } else { None }).collect();
                    match back {
                        // (a `(state <s> ...)` test is merged into a goal test, as Soar does)
                        Some(v) if !v.is_empty() => Cond::Neg(v),
                        _ => Cond::Neg(qs),
                    }
                }
                c => c,
            };
            out.push((i, c));
        }
        out
    }

    /// The order Soar created constants in (`hash_id`, the reorderer's tie-break): the
    /// specification's `St.rank`, except that Soar 9.6.6 also makes the integers 0..100 right
    /// after its predefined symbols (`create_common_variables_and_numbers`), which `St.rank`
    /// leaves out. (Only production printing uses this; matching keeps `St.rank`.)
    pub fn print_rank(&self, y: &Sym) -> u64 {
        static NP: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
        let p = *NP.get_or_init(|| crate::config::predefined_syms().len() as u64);
        // (then the SVS module's interface makes its common symbols, `soar_interface`:
        // svs command spatial-scene child result id status; the new ones are these four)
        const SVS: [&str; 4] = ["svs", "spatial-scene", "child", "id"];
        match y {
            Sym::Int(n) if (0..=100).contains(&n.get()) => p + 1 + n.get() as u64,
            Sym::Str(t) if SVS.contains(&t.as_str()) => p + 102 + SVS.iter().position(|x| *x == t.as_str()).unwrap() as u64,
            _ => {
                let r = self.ord.rank(y);
                if r <= p { r } else { r + 101 + SVS.len() as u64 }
            }
        }
    }

    /// `reorder_condition_list` on a conjunctive negation, with the variables bound outside it
    /// (`collect_root_variables`, `simplify_condition_list`, `reorder_simplified_conditions`,
    /// `restore_and_deallocate_saved_tests`), then each nested negation in turn.
    fn order_level(&self, pcs: Vec<PC>, outer: &[IStr], multi: &[(String, u64)]) -> Vec<PC> {
        use matching::reorder::*;
        // as conditions, for the type-state merge and the goal tests
        let pcs = merge_state_pcs(pcs);
        let pos: Vec<(usize, Pat)> = pcs.iter().filter_map(|c| if let PC::Pat(q, false) = c { Some(q.clone()) } else { None }).enumerate().collect();
        let goals: Vec<Option<Term>> = pos.iter().filter(|(_, q)| q.goal).map(|(_, q)| id_key(q)).collect();
        let pos: Vec<(usize, Pat)> = pos.into_iter().map(|(i, q)| (i, Pat { goal: false, ..q })).collect();
        let (saved, simp) = strip_pats(pos);
        let var_of = |t: &Test| match matching::eq_term(t) {
            Some(Term::Var(v)) => Some(v),
            _ => None,
        };
        let vals: Vec<IStr> = simp.iter().filter_map(|(_, p)| var_of(&p.val)).collect();
        let mut roots: Vec<IStr> = vec![];
        for (_, p) in &simp {
            if let Some(v) = var_of(&p.id) {
                if !vals.contains(&v) && !outer.contains(&v) && !roots.contains(&v) {
                    roots.push(v);
                }
            }
        }
        let mut known: Vec<IStr> = outer.to_vec();
        for (_, p) in &simp {
            known.extend(matching::eq_vars(p));
        }
        let mut items: Vec<Item> = vec![];
        let mut k = 0;
        for (idx, c) in pcs.iter().enumerate() {
            match c {
                PC::Pat(_, false) => {
                    items.push(Item::Pos(simp[k].0, simp[k].1.clone()));
                    k += 1;
                }
                c => {
                    let mut ps = vec![];
                    pc_pats(c, &mut ps);
                    let vs: Vec<IStr> = ps
                        .iter()
                        .flat_map(|q| {
                            let mut v = matching::eq_vars(q);
                            v.extend(matching::use_vars(q));
                            v
                        })
                        .filter(|v| known.contains(v))
                        .collect();
                    items.push(Item::Neg(crate::lean::erase_dups(&vs), idx));
                }
            }
        }
        let ordered = order(&|y| self.print_rank(y), multi, roots, outer.to_vec(), items, vec![]);
        // restore the saved tests, with the outer variables bound
        let mut bound: Vec<IStr> = outer.to_vec();
        let mut saved = saved;
        let mut restored: Vec<(usize, Pat)> = vec![];
        for it in &ordered {
            if let Item::Pos(i, p) = it {
                let mut fields = vec![];
                for t in [&p.id, &p.attr, &p.val] {
                    let (x, s) = place_field(&bound, &saved, t);
                    saved = s;
                    if let Some(Term::Var(v)) = matching::eq_term(&x) {
                        bound.push(v);
                    }
                    fields.push(x);
                }
                let val = fields.pop().unwrap();
                let attr = fields.pop().unwrap();
                let id = fields.pop().unwrap();
                restored.push((*i, Pat { id, attr, val, ..p.clone() }));
            }
        }
        let restored = drop_dummies(restored);
        let mut out: Vec<PC> = vec![];
        let mut bound: Vec<IStr> = outer.to_vec();
        let mut goals = goals;
        for it in ordered {
            match it {
                Item::Pos(i, _) => {
                    let mut q = restored.iter().find(|x| x.0 == i).map(|x| x.1.clone()).unwrap();
                    // a goal test is restored at the first field holding its variable
                    let mut j = 0;
                    while j < goals.len() {
                        let g = &goals[j];
                        if id_key(&q) == *g {
                            q.goal = true;
                            goals.remove(j);
                        } else if matching::eq_term(&q.attr) == *g || matching::eq_term(&q.val) == *g {
                            goals.remove(j);
                        } else {
                            j += 1;
                        }
                    }
                    bound.extend(matching::eq_vars(&q));
                    out.push(PC::Pat(q, false));
                }
                Item::Neg(_, idx) => match &pcs[idx] {
                    PC::Ncc(inner) => out.push(PC::Ncc(self.order_level(clone_pcs(inner), &bound, multi))),
                    PC::Pat(q, n) => out.push(PC::Pat(q.clone(), *n)),
                },
            }
        }
        out
    }
}
/// A chunk's Rete keeps no variable names (`discard_chunk_varnames`), so
/// `p_node_to_conditions_and_rhs` gensyms them as it rebuilds the conditions: each variable
/// where it is first met, named `<s..>` in an identifier field, `<a..>` in an attribute field
/// and after the attribute's first letter in a value field; the gensymmed equality test is
/// added last, so it prints first. Unbound right-hand-side variables follow the same way
/// (`create_RHS_action_list`).
fn chunk_gensym_names(pcs: &mut [PC], acts: &mut [Action]) -> (HashSet<String>, HashSet<String>) {
    struct G {
        n: [u64; 26],
        m: HashMap<String, String>,
        first: HashSet<String>,
        selfs: HashSet<String>,
    }
    impl G {
        fn new_var(&mut self, prefix: char) -> String {
            let first = if prefix.is_ascii_alphabetic() { prefix.to_ascii_lowercase() } else { 'v' };
            let i = (first as u8 - b'a') as usize;
            let v = format!("{}{}", prefix, self.n[i]);
            self.n[i] += 1;
            v
        }
        fn term(&self, t: &mut Term) {
            if let Term::Var(v) = t {
                if let Some(n) = self.m.get(v.as_str()) {
                    *v = n.as_str().into();
                }
            }
        }
        fn field(&mut self, t: &mut Test, prefix: char) {
            if let Some(k) = t.iter().position(|x| matches!(x, STest::Var(_))) {
                let STest::Var(v) = &t[k] else { unreachable!() };
                if let Some(n) = self.m.get(v.as_str()) {
                    t[k] = STest::Var(n.as_str().into());
                } else {
                    // (a relational test on the same field naming this variable makes Soar
                    // name it while it rebuilds the Rete tests: the equality then prints last)
                    let self_ref = t.iter().any(|x| matches!(x, STest::Rel(_, Term::Var(r)) if r == v));
                    let n = self.new_var(prefix);
                    self.m.insert(v.to_string(), n.clone());
                    if t.len() > 1 && !self_ref {
                        self.first.insert(n.clone());
                    }
                    if self_ref {
                        self.selfs.insert(n.clone());
                    }
                    t[k] = STest::Var(n.into());
                }
            }
            for x in t.iter_mut() {
                match x {
                    STest::Rel(_, r) | STest::LtiRel(_, r) => self.term(r),
                    _ => {}
                }
            }
        }
        fn pat(&mut self, q: &mut Pat) {
            self.field(&mut q.id, 's');
            self.field(&mut q.attr, 'a');
            let l = match matching::eq_term(&q.attr) {
                Some(Term::Var(v)) => v.chars().next().unwrap_or('*'),
                Some(Term::Sym(s)) => first_letter_sym(&s),
                None => '*',
            };
            self.field(&mut q.val, l);
        }
        fn pcs(&mut self, pcs: &mut [PC]) {
            for c in pcs.iter_mut() {
                // (a variable met first inside a negation is local to it: another
                // negation naming it gets a new name)
                let local = !matches!(c, PC::Pat(_, false));
                let before: Option<HashSet<String>> = if local { Some(self.m.keys().cloned().collect()) } else { None };
                match c {
                    PC::Pat(q, _) => self.pat(q),
                    PC::Ncc(inner) => self.pcs(inner),
                }
                if let Some(b) = before {
                    self.m.retain(|k, _| b.contains(k));
                }
            }
        }
        fn rval(&mut self, r: &mut RVal, prefix: char) {
            match r {
                RVal::Var(v) => {
                    if let Some(n) = self.m.get(v.as_str()) {
                        *v = n.clone();
                    } else {
                        let n = self.new_var(prefix);
                        self.m.insert(v.clone(), n.clone());
                        *v = n;
                    }
                }
                RVal::Call(_, args) => args.iter_mut().for_each(|a| self.rval(a, prefix)),
                RVal::Sym(_) => {}
            }
        }
        fn id(&mut self, i: &mut String) {
            let mut r = RVal::Var(std::mem::take(i));
            self.rval(&mut r, 's');
            let RVal::Var(v) = r else { unreachable!() };
            *i = v;
        }
    }
    let first_rv = |r: &RVal| match r {
        RVal::Sym(s) => first_letter_sym(s),
        RVal::Var(v) => v.chars().next().unwrap_or('*'),
        RVal::Call(..) => '*',
    };
    let mut g = G { n: [1; 26], m: HashMap::new(), first: HashSet::new(), selfs: HashSet::new() };
    g.pcs(pcs);
    for a in acts.iter_mut() {
        match a {
            Action::Make(i, at, v) | Action::Remove(i, at, v) => {
                g.id(i);
                g.rval(at, 'a');
                let l = first_rv(at);
                g.rval(v, l);
            }
            Action::Pref(i, o, _, r, _) => {
                g.id(i);
                g.rval(o, 'o');
                if let Some(r) = r {
                    g.rval(r, 'o');
                }
            }
            Action::Write(vs) => vs.iter_mut().for_each(|x| g.rval(x, 'v')),
            // (the `link-stm-to-ltm` action `add-ltm-links` adds names a variable)
            Action::Cmd(ws) if ws.len() == 3 && ws[0] == "link-stm-to-ltm" => {
                let mut r = RVal::Var(ws[1].clone());
                g.rval(&mut r, 'v');
                if let RVal::Var(n) = r {
                    ws[1] = format!("<{}>", n);
                }
            }
            _ => {}
        }
    }
    (g.first, g.selfs)
}
