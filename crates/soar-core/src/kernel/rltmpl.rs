//! Soar-RL templates (`rl_build_template_instantiation`): a `:template` rule's match makes a
//! new RL rule, `rl*TEMPLATE*N`, from the instantiated conditions, its identifiers turned
//! into variables.
//!
//! Soar builds the conditions from the Rete with `WM_Trace_w_Inequalities`: a positive
//! condition tests the matched element's symbols, plus a `<>` test against each identifier a
//! variable inequality of the template compared with; a negated condition (or one inside a
//! conjunctive negation) keeps the alpha-memory constants, its variable names, the bound
//! identifier its identifier test joins on, and the `=`/`<>` variable tests whose referent is
//! an identifier or a variable (the other relational tests and disjunctions are dropped).
//! Goal tests go on the first positive condition of each state; then every identifier
//! becomes a variable (`sti_variablize_test`), the rule is reordered as any sourced rule,
//! and a rule the Rete already holds (same conditions and action) is dropped with its number.

use super::core::*;
use super::list::NIL;
use super::rete::RC;
use super::sym::Sym;
use crate::sym::Sym as SSym;
use crate::syntax::*;
use std::collections::HashMap;

struct Gen<'a> {
    k: &'a Kernel,
    /// Template variable -> the symbol it is bound to in this match.
    binds: HashMap<String, Sym>,
    /// Identifier -> its new variable (`m_sym_to_var_map`).
    vars: HashMap<Sym, String>,
    used: std::collections::HashSet<String>,
    counters: [u64; 26],
}

impl<'a> Gen<'a> {
    /// `sti_variablize_test`'s variable for an identifier.
    fn var_of(&mut self, s: Sym) -> String {
        if let Some(v) = self.vars.get(&s) {
            return v.clone();
        }
        let d = self.k.idd(s);
        let mut c = (d.letter as char).to_ascii_lowercase();
        if (c == 's' && !self.k.isa_goal(s)) || (c == 'o' && d.isa_operator == 0) {
            c = 'c';
        }
        let first = if c.is_ascii_alphabetic() { c } else { 'v' };
        let name = loop {
            let i = (first as u8 - b'a') as usize;
            let n = format!("<{}{}>", c, self.counters[i]);
            self.counters[i] += 1;
            if !self.used.contains(&n) {
                break n;
            }
        };
        self.vars.insert(s, name.clone());
        name
    }

    /// A symbol in a condition: identifiers become variables.
    fn term(&mut self, s: Sym) -> STest {
        if self.k.is_id(s) {
            STest::Var(crate::sym::IStr::from(self.var_of(s)))
        } else {
            STest::Const(self.k.syms.sym(s).clone())
        }
    }

    /// A positive condition: the element's symbols, with the inequalities against identifiers.
    fn pos(&mut self, q: &Pat, c: &ICond) -> Pat {
        let field = |g: &mut Self, t: &Test, v: Sym| -> Test {
            let mut out = vec![g.term(v)];
            for x in t {
                if let STest::Rel(RelOp::Ne, Term::Var(n)) = x {
                    if let Some(&b) = g.binds.get(n.as_str()) {
                        if g.k.is_id(b) {
                            let tv = g.var_of(b);
                            out.push(STest::Rel(RelOp::Ne, Term::Var(crate::sym::IStr::from(tv))));
                        }
                    }
                }
            }
            crate::syntax::Test::from_vec(out)
        };
        Pat { id: field(self, &q.id, c.id), attr: field(self, &q.attr, c.attr), val: field(self, &q.val, c.val), acc: c.acc, goal: false }
    }

    /// A condition inside a negation: constants, local variables, bound identifiers.
    fn neg(&mut self, q: &Pat) -> Pat {
        let field = |g: &mut Self, t: &Test, is_id: bool| -> Test {
            let mut out: Test = smallvec::smallvec![];
            for x in t {
                match x {
                    STest::Const(c) => out.push(STest::Const(c.clone())),
                    STest::Var(n) => match g.binds.get(n.as_str()).copied() {
                        // (the id field joins on the bound symbol, whatever it is; the others
                        // keep a bound identifier, and lose a bound constant)
                        Some(b) if is_id || g.k.is_id(b) => out.push(g.term(b)),
                        _ => out.push(STest::Var(n.clone())),
                    },
                    STest::Rel(RelOp::Ne, Term::Var(n)) => match g.binds.get(n.as_str()).copied() {
                        Some(b) if g.k.is_id(b) => {
                            let tv = g.var_of(b);
                            out.push(STest::Rel(RelOp::Ne, Term::Var(crate::sym::IStr::from(tv))));
                        }
                        Some(_) => {}
                        None => out.push(x.clone()),
                    },
                    _ => {}
                }
            }
            out
        };
        Pat { id: field(self, &q.id, true), attr: field(self, &q.attr, false), val: field(self, &q.val, false), acc: q.acc, goal: false }
    }
}

/// The variables a test binds by equality.
fn eq_var(t: &Test) -> Option<&crate::sym::IStr> {
    t.iter().find_map(|x| if let STest::Var(v) = x { Some(v) } else { None })
}

fn all_vars(t: &Test, out: &mut std::collections::HashSet<String>) {
    for x in t {
        match x {
            STest::Var(v) | STest::Rel(_, Term::Var(v)) | STest::LtiRel(_, Term::Var(v)) => {
                out.insert(v.clone().to_string());
            }
            _ => {}
        }
    }
}

fn rc_vars(rc: &RC, out: &mut std::collections::HashSet<String>) {
    match rc {
        RC::Pos(p) | RC::Neg(p) => {
            all_vars(&p.id, out);
            all_vars(&p.attr, out);
            all_vars(&p.val, out);
        }
        RC::Ncc(v) => v.iter().for_each(|r| rc_vars(r, out)),
    }
}

impl Kernel {
    /// `rl_build_template_instantiation`: the new rule as source, or None (no numeric value, or
    /// a duplicate). The rule's name number is taken from the template counter.
    pub fn rl_template_rule(&mut self, inst: u32, tok: u32, w: u32, act: Option<RAction>) -> Option<Production> {
        let prod = self.insts.get(inst).prod;
        let tname = self.prods[prod as usize].name.clone();
        let rcs = self.prods[prod as usize].rcs.get().into_owned();
        let conds = self.insts.get(inst).conds.clone();
        // the unique name
        let name = loop {
            let id = self.rl.template_count;
            self.rl.template_count += 1;
            let n = format!("rl*{}*{}", tname, id);
            if !self.str_constant_in_use(&n) {
                break n;
            }
        };
        // the bindings of the template's variables in this match
        let mut binds: HashMap<String, Sym> = HashMap::new();
        for (rc, c) in rcs.iter().zip(conds.iter()) {
            if let RC::Pos(q) = rc {
                for (t, v) in [(&q.id, c.id), (&q.attr, c.attr), (&q.val, c.val)] {
                    if let Some(n) = eq_var(t) {
                        binds.entry(n.to_string()).or_insert(v);
                    }
                }
            }
        }
        // the action's symbols (`variablize_rl_action`)
        let Some(RAction::Make { id, value, referent: Some(r), .. }) = act else {
            self.rl.template_count -= 1;
            return None;
        };
        let mut nobind = vec![];
        let id_sym = self.rhs_sym_of(&id, tok, w, &mut nobind);
        let val_sym = self.rhs_sym_of(&value, tok, w, &mut nobind);
        let ref_sym = self.rhs_sym_of(&r, tok, w, &mut nobind);
        if ref_sym == NIL || !matches!(self.syms.sym(ref_sym), SSym::Int(_) | SSym::Float(_)) || id_sym == NIL || val_sym == NIL {
            self.rl.template_count -= 1;
            return None;
        }
        // (a match the Rete already holds the rule of: a duplicate, dropped here)
        let key = self.tmpl_match_key(prod, &conds);
        if self.tmpl_seen.contains(&key) {
            self.rl.template_count -= 1;
            return None;
        }
        self.tmpl_key = key;
        let init = self.sym_number(ref_sym);
        let mut used = std::collections::HashSet::new();
        for rc in &rcs {
            if !matches!(rc, RC::Pos(_)) {
                rc_vars(rc, &mut used);
            }
        }
        let mut g = Gen { k: self, binds, vars: HashMap::new(), used, counters: [1; 26] };
        let mut out: Vec<Cond> = vec![];
        let mut goals_done: Vec<Sym> = vec![];
        for (rc, c) in rcs.iter().zip(conds.iter()) {
            match rc {
                RC::Pos(q) => {
                    let mut p = g.pos(q, c);
                    if g.k.isa_goal(c.id) && !goals_done.contains(&c.id) {
                        goals_done.push(c.id);
                        p.goal = true;
                    }
                    out.push(Cond::Pos(p));
                }
                RC::Neg(q) => {
                    let p = g.neg(q);
                    out.push(Cond::Neg(vec![p]));
                }
                RC::Ncc(v) => {
                    // (a conjunctive negation of positive conditions; nested negations keep
                    // their shape)
                    let mut ps = vec![];
                    let mut ns: Vec<Vec<Pat>> = vec![];
                    for r in v {
                        match r {
                            RC::Pos(q) => ps.push(g.neg(q)),
                            RC::Neg(q) => ns.push(vec![g.neg(q)]),
                            RC::Ncc(inner) => ns.push(inner.iter().filter_map(|x| if let RC::Pos(q) = x { Some(g.neg(q)) } else { None }).collect()),
                        }
                    }
                    if ns.is_empty() {
                        out.push(Cond::Neg(ps));
                    } else {
                        out.push(Cond::Ncc(ps, ns));
                    }
                }
            }
        }
        let rid = g.term(id_sym);
        let rval = g.term(val_sym);
        drop(g);
        let STest::Var(rid) = rid else {
            self.rl.template_count -= 1;
            return None;
        };
        let rval = match rval {
            STest::Var(v) => RVal::Var(v.to_string()),
            STest::Const(c) => RVal::Sym(c),
            _ => unreachable!(),
        };
        let num = self.syms.sym(ref_sym).clone();
        let _ = init;
        Some(Production { name, conds: out, acts: vec![Action::Pref(rid.to_string(), rval, PrefKind::NumericIndiff, None, Some(num))], lits: vec![], support: None, template: false, chunk: false, src: Default::default() })
    }

    /// What a template's new rule is made from: the template, and the positive conditions'
    /// symbols with each identifier replaced by its first place and what names its variable
    /// (letter, goal, operator). Two matches with the same key make the same rule.
    fn tmpl_match_key(&self, prod: u32, conds: &[ICond]) -> Vec<u64> {
        let mut key = Vec::with_capacity(conds.len() * 3 + 1);
        key.push(prod as u64);
        let mut seen: Vec<Sym> = vec![];
        for c in conds {
            if c.kind != 0 {
                continue;
            }
            for s in [c.id, c.attr, c.val] {
                if self.is_id(s) {
                    let k = match seen.iter().position(|&x| x == s) {
                        Some(i) => i as u64,
                        None => {
                            seen.push(s);
                            (seen.len() - 1) as u64
                        }
                    };
                    let d = self.idd(s);
                    let cls = (d.letter as u64) | ((self.isa_goal(s) as u64) << 8) | (((d.isa_operator != 0) as u64) << 9);
                    key.push((1 << 63) | (k << 16) | cls);
                } else {
                    key.push(s as u64);
                }
            }
            key.push((1 << 62) | c.acc as u64);
        }
        key
    }

    /// An RHS value's symbol in this match (no new identifiers).
    fn rhs_sym_of(&mut self, v: &RhsV, tok: u32, w: u32, _b: &mut Vec<Sym>) -> Sym {
        match v {
            RhsV::Sym(s) => *s,
            RhsV::Loc(up, f) => self.sym_from_rete_loc(*up, *f, tok, w),
            _ => NIL,
        }
    }

    /// Add a template's new rule, ordered as a sourced rule is; false (and its number given
    /// back) when the Rete already holds the same rule.
    pub fn rl_add_template_rule(&mut self, p: &Production) -> bool {
        let Some(ord) = self.tmpl_ord.take() else {
            self.rl.template_count -= 1;
            return false;
        };
        let o = crate::agent::matchglue::place_goals(crate::cli::prodprint::OrdView { ord: &ord }.soar_net_order(p));
        self.tmpl_ord = Some(ord);
        let n = self.prods.len() as u32;
        let i = self.add_production_dup_checked(p, o, ProdType::User);
        let key = std::mem::take(&mut self.tmpl_key);
        self.tmpl_seen.insert(key);
        if i.is_none() {
            self.rl.template_count -= 1;
            return false;
        }
        let i = i.unwrap();
        debug_assert_eq!(i, n);
        // (the rule's starting value is the template's)
        let r = &mut self.prods[i as usize].rl;
        r.ecr = 0.0;
        r.gql = 0.0;
        self.tmpl_new.push(p.clone());
        true
    }
}
