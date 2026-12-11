//! `production find` (Soar 9.6.6 `cli_production.cpp`: `read_pattern_and_get_matching_productions`):
//! rules whose conditions include a pattern's, variables matched by consistent renaming and
//! `*` matching anything.

use super::prodprint::{merge_state, pc_of_cond, PC};
use super::production::PType;
use super::Agent;
use crate::sym::Sym;
use crate::syntax::*;

/// A Soar test as `tests_are_equal_with_bindings` sees it.
#[derive(Clone, Debug)]
enum T {
    Eq(Term),
    Goal,
    Disj(Vec<Sym>),
    Conj(Vec<T>),
    Rel(RelOp, Term),
    Lti(bool),
    LtiRel(bool, Term),
}

fn simple(s: &STest) -> T {
    match s {
        STest::Var(v) => T::Eq(Term::Var(v.clone())),
        STest::Const(c) => T::Eq(Term::Sym(c.clone())),
        STest::Rel(o, t) => T::Rel(*o, t.clone()),
        STest::Disj(v) => T::Disj(v.clone()),
        STest::Lti(b) => T::Lti(*b),
        STest::LtiRel(b, t) => T::LtiRel(*b, t.clone()),
    }
}

fn mk(v: Vec<T>) -> Option<T> {
    match v.len() {
        0 => None,
        1 => v.into_iter().next(),
        _ => Some(T::Conj(v)),
    }
}

fn is_eq(s: &STest) -> bool {
    matches!(s, STest::Var(_) | STest::Const(_))
}

/// A test as the parser builds it: the conjuncts as written, a `state` test first.
fn pat_test(t: &Test, goal: bool) -> Option<T> {
    let mut v = vec![];
    if goal {
        v.push(T::Goal);
    }
    v.extend(t.iter().map(simple));
    mk(v)
}

/// A test as the Rete gives it back: the goal test, the other tests last first, the equality
/// test last.
fn prod_test(t: &Test, goal: bool) -> Option<T> {
    let mut v = vec![];
    if goal {
        v.push(T::Goal);
    }
    v.extend(t.iter().rev().filter(|s| !is_eq(s)).map(simple));
    v.extend(t.iter().filter(|s| is_eq(s)).map(simple));
    mk(v)
}

fn has_goal(t: &T) -> bool {
    match t {
        T::Goal => true,
        T::Conj(v) => v.iter().any(has_goal),
        _ => false,
    }
}

/// `copy_test` with `remove_state_impasse` (the conjuncts come back last first).
fn strip_goal(t: &T) -> Option<T> {
    match t {
        T::Goal => None,
        T::Conj(v) => {
            let mut out: Vec<T> = vec![];
            for x in v {
                if let Some(y) = strip_goal(x) {
                    out.insert(0, y);
                }
            }
            mk(out)
        }
        x => Some(x.clone()),
    }
}

type Bindings = Vec<(String, String)>;

/// `symbols_are_equal_with_bindings` (the pattern's symbol first).
fn sym_eq(a: &Term, b: &Term, bs: &mut Bindings) -> bool {
    if let (Term::Sym(x), Term::Sym(y)) = (a, b) {
        if x == y {
            return true;
        }
    }
    let star = |t: &Term| matches!(t, Term::Sym(Sym::Str(s)) if s == "*");
    if star(a) || star(b) {
        return true;
    }
    match (a, b) {
        (Term::Var(x), Term::Var(y)) => match bs.iter().find(|(f, _)| f == x) {
            Some((_, t)) => t == y,
            None => {
                bs.insert(0, (x.clone().to_string(), y.clone().to_string()));
                true
            }
        },
        _ => false,
    }
}

/// `tests_are_equal_with_bindings`.
fn t_eq(t1: Option<&T>, t2: Option<&T>, bs: &mut Bindings) -> bool {
    let Some(t1) = t1 else { return t2.is_some() };
    let t2 = match t2 {
        Some(t2) if !has_goal(t1) && has_goal(t2) => strip_goal(t2),
        t2 => t2.cloned(),
    };
    if let T::Eq(a) = t1 {
        return match &t2 {
            Some(T::Eq(b)) => sym_eq(a, b, bs),
            _ => false,
        };
    }
    let Some(t2) = t2 else { return false };
    match (t1, &t2) {
        (T::Goal, T::Goal) => true,
        (T::Lti(a), T::Lti(b)) => a == b,
        (T::Disj(a), T::Disj(b)) => a == b,
        (T::Conj(a), T::Conj(b)) => a.len() == b.len() && a.iter().zip(b.iter()).all(|(x, y)| t_eq(Some(x), Some(y), bs)),
        (T::Rel(o1, a), T::Rel(o2, b)) => o1 == o2 && sym_eq(a, b, bs),
        (T::LtiRel(p1, a), T::LtiRel(p2, b)) => p1 == p2 && sym_eq(a, b, bs),
        _ => false,
    }
}

/// `conditions_are_equal_with_bindings` (the pattern's condition first).
fn c_eq(c1: &PC, c2: &PC, bs: &mut Bindings) -> bool {
    match (c1, c2) {
        (PC::Pat(a, n1), PC::Pat(b, n2)) => {
            n1 == n2
                && t_eq(pat_test(&a.id, a.goal).as_ref(), prod_test(&b.id, b.goal).as_ref(), bs)
                && t_eq(pat_test(&a.attr, false).as_ref(), prod_test(&b.attr, false).as_ref(), bs)
                && t_eq(pat_test(&a.val, false).as_ref(), prod_test(&b.val, false).as_ref(), bs)
                && a.acc == b.acc
        }
        (PC::Ncc(x), PC::Ncc(y)) => x.len() == y.len() && x.iter().zip(y.iter()).all(|(p, q)| c_eq(p, q, bs)),
        _ => false,
    }
}

impl Agent {
    /// `production find` (`ParsePFind`, `DoProductionFind`).
    pub(crate) fn prod_find(&mut self, argv: &[String]) -> Result<String, String> {
        const OPTS: &[super::opts::Opt] = &[('c', "chunks", 0), ('l', "lhs", 0), ('n', "nochunks", 0), ('r', "rhs", 0), ('s', "show-bindings", 0)];
        let (opts, rest) = super::opts::process_options(argv, OPTS)?;
        if rest.len() == 1 {
            return Err("No pattern specified.".into());
        }
        let (mut only_chunks, mut no_chunks, mut lhs, mut rhs, mut show) = (false, false, false, false, false);
        for (c, _) in &opts {
            match c {
                'c' => {
                    only_chunks = true;
                    no_chunks = false
                }
                'n' => {
                    no_chunks = true;
                    only_chunks = false
                }
                'l' => lhs = true,
                'r' => rhs = true,
                _ => show = true,
            }
        }
        if opts.is_empty() {
            lhs = true;
        }
        let pattern = rest[1..].join(" ");
        let mut found = false;
        // (Soar searches the conditions for --rhs too: its right-hand-side search is disabled)
        for on in [lhs, rhs] {
            if on {
                found |= self.find_lhs(&pattern, show, only_chunks, no_chunks);
            }
        }
        if !found {
            self.print("No matches.\n");
        }
        Ok(String::new())
    }

    fn find_lhs(&mut self, pattern: &str, show: bool, only_chunks: bool, no_chunks: bool) -> bool {
        let pat = match crate::parse::parse_lhs_text(pattern) {
            Ok(cs) => merge_state(&cs).iter().map(pc_of_cond).collect::<Vec<PC>>(),
            Err(e) => {
                // (the parser's message where it is one Soar gives)
                if !pattern.trim_start().starts_with(['(', '-', '{']) {
                    self.print("Expected ( to begin condition element\n");
                } else if e.starts_with("expected a variable or constant") {
                    self.print("Expected variable or constant for test\n");
                }
                self.print("Error: not a valid condition list.\n");
                return false;
            }
        };
        let mut found = false;
        let mut o = String::new();
        for q in self.prod_lists() {
            let chunk = q.ty == PType::Chunk;
            if (chunk && no_chunks) || (!chunk && only_chunks) || q.ty == PType::Just {
                continue;
            }
            let Some(p) = self.pm.iter().find(|p| p.name == q.name).map(|p| p.full()) else { continue };
            let conds = self.soar_pcs(&p);
            let mut bs: Bindings = vec![];
            let mut ok = true;
            for c in &pat {
                let mut hit = false;
                for pc in &conds {
                    let save = bs.len();
                    if c_eq(c, pc, &mut bs) {
                        hit = true;
                        break;
                    }
                    let extra = bs.len() - save;
                    bs.drain(0..extra);
                }
                if !hit {
                    ok = false;
                    break;
                }
            }
            if ok {
                found = true;
                let name = Sym::Str(crate::sym::IStr::from(q.name.clone())).to_soar();
                if show {
                    o.push_str(&format!("{}, with bindings:\n", name));
                    for (f, t) in &bs {
                        o.push_str(&format!("   (<{}> -> <{}>)\n", f, t));
                    }
                } else {
                    o.push_str(&format!("{}\n", name));
                }
            }
        }
        self.print(&o);
        found
    }
}
