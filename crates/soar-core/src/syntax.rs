//! The production language (Lean `Soar/Syntax.lean`): tests, patterns, conditions, actions,
//! productions, and their printing as Soar source (`toSoar`).

use crate::sym::{IStr, Sym};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RelOp {
    Ne,
    SameType,
    Lt,
    Le,
    Ge,
    Gt,
    /// Soar's constant-match test `$$`: the value is the referent and is not an identifier.
    ConstMatch,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Term {
    Var(IStr),
    Sym(Sym),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum STest {
    Var(IStr),
    Const(Sym),
    Rel(RelOp, Term),
    Disj(Vec<Sym>),
    /// `@+` (true) / `@-` (false)
    Lti(bool),
    /// `@ x` (true) / `!@ x` (false)
    LtiRel(bool, Term),
}

/// A conjunction of simple tests; empty matches anything. (Nearly every field holds one
/// test, kept inline.)
pub type Test = smallvec::SmallVec<[STest; 1]>;
pub use smallvec::smallvec;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Pat {
    pub id: Test,
    pub attr: Test,
    pub val: Test,
    pub acc: bool,
    /// The identifier must be a state (`state` keyword).
    pub goal: bool,
}

/// A negated conjunction as preorder nodes with depths.
pub type NegNodes = Vec<(usize, Vec<Pat>)>;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Cond {
    Pos(Pat),
    Neg(Vec<Pat>),
    Ncc(Vec<Pat>, Vec<Vec<Pat>>),
    Nccg(NegNodes),
}

impl Cond {
    /// `Cond.pats`.
    pub fn pats(&self) -> Vec<&Pat> {
        match self {
            Cond::Pos(p) => vec![p],
            Cond::Neg(ps) => ps.iter().collect(),
            Cond::Ncc(ps, ns) => ps.iter().chain(ns.iter().flatten()).collect(),
            Cond::Nccg(ns) => ns.iter().flat_map(|(_, ps)| ps.iter()).collect(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PrefKind {
    Acceptable,
    Reject,
    Require,
    Prohibit,
    Best,
    Worst,
    Better,
    Worse,
    UnaryIndiff,
    BinaryIndiff,
    NumericIndiff,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum RVal {
    Var(String),
    Sym(Sym),
    Call(String, Vec<RVal>),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Action {
    Make(String, RVal, RVal),
    Remove(String, RVal, RVal),
    Pref(String, RVal, PrefKind, Option<RVal>, Option<Sym>),
    Halt,
    Write(Vec<RVal>),
    Cmd(Vec<String>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Production {
    pub name: String,
    pub conds: Vec<Cond>,
    pub acts: Vec<Action>,
    pub lits: Vec<String>,
    pub support: Option<bool>,
    pub template: bool,
    /// A chunk learned by EBC (Soar-Rust).
    pub chunk: bool,
    /// The rule's source text (its `sp` block body), when it was parsed from one: production
    /// memory keeps only this and parses it again when the conditions are needed.
    pub src: SrcText,
}

/// A rule's source text, and the key of its body as parsed (`parse::body_key`, 0 when not
/// known); not part of a rule's identity (always equal).
#[derive(Clone, Debug, Default)]
pub struct SrcText(pub Option<std::sync::Arc<str>>, pub u128);

impl PartialEq for SrcText {
    fn eq(&self, _: &SrcText) -> bool {
        true
    }
}

// ---- printing as Soar source (`toSoar`) ----

impl RelOp {
    pub fn to_soar(self) -> &'static str {
        match self {
            RelOp::Ne => "<>",
            RelOp::SameType => "<=>",
            RelOp::Lt => "<",
            RelOp::Le => "<=",
            RelOp::Ge => ">=",
            RelOp::Gt => ">",
            RelOp::ConstMatch => "$$",
        }
    }
}

impl Term {
    pub fn to_soar(&self) -> String {
        match self {
            Term::Var(v) => format!("<{}>", v),
            Term::Sym(s) => s.to_soar(),
        }
    }
}

impl STest {
    pub fn to_soar(&self) -> String {
        match self {
            STest::Var(v) => format!("<{}>", v),
            STest::Const(c) => c.to_soar(),
            STest::Rel(r, t) => format!("{} {}", r.to_soar(), t.to_soar()),
            STest::Disj(cs) => format!("<< {} >>", cs.iter().map(|c| c.to_soar()).collect::<Vec<_>>().join(" ")),
            STest::Lti(b) => (if *b { "@+" } else { "@-" }).to_string(),
            STest::LtiRel(b, t) => format!("{}{}", if *b { "@ " } else { "!@ " }, t.to_soar()),
        }
    }
}

pub fn test_to_soar(fresh: &str, t: &Test) -> String {
    match t.len() {
        0 => format!("<{}>", fresh),
        1 => t[0].to_soar(),
        _ => format!("{{ {} }}", t.iter().map(|s| s.to_soar()).collect::<Vec<_>>().join(" ")),
    }
}

impl Pat {
    pub fn to_soar(&self, k: usize, first: bool) -> String {
        let st = if first { "state " } else { "" };
        format!(
            "({}{} ^{} {}{})",
            st,
            test_to_soar(&format!("_i{}", k), &self.id),
            test_to_soar(&format!("_a{}", k), &self.attr),
            test_to_soar(&format!("_v{}", k), &self.val),
            if self.acc { " +" } else { "" }
        )
    }
}

fn pats_to_soar(ps: &[Pat], base: usize) -> String {
    ps.iter().enumerate().map(|(i, p)| p.to_soar(base + i, false)).collect::<Vec<_>>().join(" ")
}

impl Cond {
    pub fn to_soar(&self, k: usize, first: bool) -> String {
        match self {
            Cond::Pos(p) => p.to_soar(k, first),
            Cond::Neg(ps) if ps.len() == 1 => format!("-{}", ps[0].to_soar(k, false)),
            Cond::Neg(ps) => format!("-{{ {} }}", pats_to_soar(ps, 100 * (k + 1))),
            Cond::Ncc(ps, ns) => {
                let inner: Vec<String> = ns
                    .iter()
                    .enumerate()
                    .map(|(j, n)| format!("-{{ {} }}", pats_to_soar(n, 10000 * (k + 1) + 100 * j)))
                    .collect();
                format!("-{{ {} {} }}", pats_to_soar(ps, 100 * (k + 1)), inner.join(" "))
            }
            Cond::Nccg(ns) => {
                let mut out = String::new();
                let mut open: Vec<usize> = Vec::new(); // innermost first
                for (j, (d, ps)) in ns.iter().enumerate() {
                    let closing = open.iter().take_while(|&&x| x >= *d).count();
                    for _ in 0..closing {
                        out.push_str(" }");
                    }
                    open.drain(..closing);
                    out.push_str(" -{ ");
                    out.push_str(&pats_to_soar(ps, 1000000 * (k + 1) + 100 * j));
                    open.insert(0, *d);
                }
                for _ in 0..open.len() {
                    out.push_str(" }");
                }
                crate::lean::trim(&out).to_string()
            }
        }
    }
}

impl PrefKind {
    pub fn to_soar(self) -> &'static str {
        match self {
            PrefKind::Acceptable => "+",
            PrefKind::Reject => "-",
            PrefKind::Require => "!",
            PrefKind::Prohibit => "~",
            PrefKind::Best | PrefKind::Better => ">",
            PrefKind::Worst | PrefKind::Worse => "<",
            PrefKind::UnaryIndiff | PrefKind::BinaryIndiff | PrefKind::NumericIndiff => "=",
        }
    }
}

impl RVal {
    pub fn to_soar(&self) -> String {
        match self {
            RVal::Var(v) => format!("<{}>", v),
            RVal::Sym(s) => s.to_soar(),
            RVal::Call(f, args) => {
                let mut parts = vec![f.clone()];
                parts.extend(args.iter().map(|a| a.to_soar()));
                format!("({})", parts.join(" "))
            }
        }
    }
}

impl Action {
    pub fn to_soar(&self) -> String {
        match self {
            Action::Make(i, a, v) => format!("(<{}> ^{} {})", i, a.to_soar(), v.to_soar()),
            Action::Remove(i, a, v) => format!("(<{}> ^{} {} -)", i, a.to_soar(), v.to_soar()),
            Action::Pref(s, o, k, other, num) => {
                let tail = match (other, num) {
                    (Some(o2), _) => format!(" {}", o2.to_soar()),
                    (None, Some(n)) => format!(" {}", n.to_soar()),
                    (None, None) => String::new(),
                };
                format!("(<{}> ^operator {} {}{})", s, o.to_soar(), k.to_soar(), tail)
            }
            Action::Halt => "(halt)".into(),
            Action::Write(vs) => format!("(write {})", vs.iter().map(|v| v.to_soar()).collect::<Vec<_>>().join(" ")),
            Action::Cmd(ws) if ws.first().map(|s| s.as_str()) == Some("link-stm-to-ltm") => {
                format!("(link-stm-to-ltm {})", ws[1..].join(" "))
            }
            Action::Cmd(ws) => format!("(cmd {})", ws.join(" ")),
        }
    }
}

impl Production {
    pub fn to_soar(&self) -> String {
        let cs: Vec<String> = self.conds.iter().enumerate().map(|(i, c)| c.to_soar(i, i == 0)).collect();
        let acts: Vec<String> = self.acts.iter().map(|a| a.to_soar()).collect();
        format!("sp {{{}\n   {}\n-->\n   {}\n}}", self.name, cs.join("\n   "), acts.join("\n   "))
    }
}
