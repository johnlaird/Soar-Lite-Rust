//! Reading Soar source (Lean `Soar/Parse.lean`): the tokenizer, constants, productions,
//! `gp` expansion and `parseFile`, and the `smem --add/--remove/--query` clauses.
//! Command settings read from a file are in `config.rs`.

use crate::lean::{self, is_alnum, is_alpha, is_digit, is_ws};
use crate::rhsfns;
use crate::sym::{IStr, Sym};
use crate::syntax::*;

#[derive(Clone, Debug, PartialEq)]
pub enum Tok {
    Lp,
    Rp,
    Lb,
    Rb,
    Caret,
    Dot,
    Comma,
    Arrow,
    Var(IStr),
    Sym(IStr),
    Quoted(String),
    Str(String),
    Op(&'static str),
}

/// Lean's derived `Repr` for a token (used in error messages), as `Format.pretty` renders it
/// at width 120: a constructor with an argument is a group nested by 2 that breaks after the
/// constructor name when it does not fit in the `room` left on the line.
pub fn repr_tok(t: &Tok) -> String {
    repr_tok_in(t, 120)
}

fn repr_tok_in(t: &Tok, room: usize) -> String {
    let flat = repr_tok_flat(t);
    match flat.split_once(' ') {
        Some((name, arg)) if flat.chars().count() > room => format!("{}\n  {}", name, arg),
        _ => flat,
    }
}

fn repr_tok_flat(t: &Tok) -> String {
    let q = |s: &str| lean_quote(s);
    match t {
        Tok::Lp => "Soar.Parse.Tok.lp".into(),
        Tok::Rp => "Soar.Parse.Tok.rp".into(),
        Tok::Lb => "Soar.Parse.Tok.lb".into(),
        Tok::Rb => "Soar.Parse.Tok.rb".into(),
        Tok::Caret => "Soar.Parse.Tok.caret".into(),
        Tok::Dot => "Soar.Parse.Tok.dot".into(),
        Tok::Comma => "Soar.Parse.Tok.comma".into(),
        Tok::Arrow => "Soar.Parse.Tok.arrow".into(),
        Tok::Var(s) => format!("Soar.Parse.Tok.var {}", q(s)),
        Tok::Sym(s) => format!("Soar.Parse.Tok.sym {}", q(s)),
        Tok::Quoted(s) => format!("Soar.Parse.Tok.quoted {}", q(s)),
        Tok::Str(s) => format!("Soar.Parse.Tok.str {}", q(s)),
        Tok::Op(s) => format!("Soar.Parse.Tok.op {}", q(s)),
    }
}

/// Lean's `String.quote`.
pub fn lean_quote(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '\n' => o.push_str("\\n"),
            '\t' => o.push_str("\\t"),
            '\\' => o.push_str("\\\\"),
            '"' => o.push_str("\\\""),
            '\r' => o.push_str("\\r"),
            c if (c as u32) < 0x20 || c as u32 == 0x7f => o.push_str(&format!("\\x{:02x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

pub fn is_sym_char(c: char) -> bool {
    is_alnum(c) || matches!(c, '-' | '_' | '*' | '$' | '%' | '&' | '/' | '?' | ':' | '+' | '!')
}

fn soar_constituent(c: char) -> bool {
    is_alnum(c) || matches!(c, '$' | '%' | '&' | '*' | '+' | '-' | '/' | ':' | '<' | '=' | '>' | '?' | '_' | '@')
}

/// `readQuoted`: a `|…|` body after the opening bar; returns the text and the index after the
/// closing bar.
fn read_quoted(cs: &[char], mut i: usize) -> (String, usize) {
    let mut acc = String::new();
    while i < cs.len() {
        let c = cs[i];
        if c == '\\' && i + 1 < cs.len() {
            acc.push(cs[i + 1]);
            i += 2;
        } else if c == '|' {
            return (acc, i + 1);
        } else {
            acc.push(c);
            i += 1;
        }
    }
    (acc, i)
}

fn take_while(cs: &[char], i: usize, f: impl Fn(char) -> bool) -> usize {
    let mut j = i;
    while j < cs.len() && f(cs[j]) {
        j += 1;
    }
    j - i
}

/// A token as `tokenize_with` gives it: texts are borrowed where they can be.
pub enum TokRef<'b> {
    /// a token without text, or an operator
    Plain(Tok),
    Var(&'b [char]),
    Sym(&'b [char]),
    SymOwned(String),
    Quoted(String),
    Str(&'b [char]),
}

/// `tokenize`.
pub fn tokenize(cs: &[char]) -> Vec<Tok> {
    let mut acc = Vec::with_capacity(cs.len() / 4);
    let st = |x: &[char]| -> String {
        // (sized up front: most tokens are ASCII)
        let mut s = String::with_capacity(x.len());
        s.extend(x.iter());
        s
    };
    // (names are interned as they are read, through one reused buffer)
    let mut buf = String::new();
    let mut is = move |x: &[char]| -> IStr {
        buf.clear();
        buf.extend(x.iter());
        IStr::intern(&buf)
    };
    tokenize_with(cs, &mut |t| {
        acc.push(match t {
            TokRef::Plain(t) => t,
            TokRef::Var(x) => Tok::Var(is(x)),
            TokRef::Sym(x) => Tok::Sym(is(x)),
            TokRef::SymOwned(x) => Tok::Sym(IStr::intern(&x)),
            TokRef::Quoted(x) => Tok::Quoted(x),
            TokRef::Str(x) => Tok::Str(st(x)),
        })
    });
    acc
}

/// `tokenize`, giving each token to `emit`.
pub fn tokenize_with<'b>(cs: &'b [char], emit: &mut dyn FnMut(TokRef<'b>)) {
    let mut i = 0;
    let n = cs.len();
    let s = |a: usize, b: usize| -> String { cs[a..b].iter().collect() };
    let mut acc = |t: TokRef<'b>| emit(t);
    while i < n {
        let c = cs[i];
        let rest = i + 1;
        if is_ws(c) || c == '^' {
            if c == '^' {
                acc(TokRef::Plain(Tok::Caret));
            }
            if rest + 1 < n && cs[rest] == '.' && is_digit(cs[rest + 1]) {
                let d = cs[rest + 1];
                let r = rest + 2;
                let k = take_while(cs, r, |x| is_sym_char(x) || x == '.');
                let mut t = String::from("0.");
                t.push(d);
                t.push_str(&s(r, r + k));
                acc(TokRef::SymOwned(t));
                i = r + k;
            } else {
                i = rest;
            }
        } else if c == '#' {
            let mut j = rest;
            while j < n && cs[j] != '\n' {
                j += 1;
            }
            i = j;
        } else if c == ';' {
            i = rest;
        } else if c == '(' {
            acc(TokRef::Plain(Tok::Lp));
            i = rest;
        } else if c == ')' {
            acc(TokRef::Plain(Tok::Rp));
            i = rest;
        } else if c == '{' {
            acc(TokRef::Plain(Tok::Lb));
            i = rest;
        } else if c == '}' {
            acc(TokRef::Plain(Tok::Rb));
            i = rest;
        } else if c == '.' {
            acc(TokRef::Plain(Tok::Dot));
            i = rest;
        } else if c == ',' {
            acc(TokRef::Plain(Tok::Comma));
            i = rest;
        } else if c == '|' {
            let (body, r) = read_quoted(cs, rest);
            acc(TokRef::Quoted(body));
            i = r;
        } else if c == '"' {
            let k = take_while(cs, rest, |x| x != '"');
            acc(TokRef::Str(&cs[rest..rest + k]));
            i = (rest + k + 1).min(n);
        } else if c == '-' && rest + 1 < n && cs[rest] == '-' && cs[rest + 1] == '>' {
            acc(TokRef::Plain(Tok::Arrow));
            i = rest + 2;
        } else if c == '<' {
            if rest + 1 < n && cs[rest] == '=' && cs[rest + 1] == '>' {
                acc(TokRef::Plain(Tok::Op("<=>")));
                i = rest + 2;
            } else if rest < n && cs[rest] == '>' {
                acc(TokRef::Plain(Tok::Op("<>")));
                i = rest + 1;
            } else if rest < n && cs[rest] == '=' {
                acc(TokRef::Plain(Tok::Op("<=")));
                i = rest + 1;
            } else if rest < n && cs[rest] == '<' {
                acc(TokRef::Plain(Tok::Op("<<")));
                i = rest + 1;
            } else {
                let k = take_while(cs, rest, |x| x != '>' && !is_ws(x) && x != '<' && x != '(' && x != ')');
                if k > 0 && rest + k < n && cs[rest + k] == '>' {
                    acc(TokRef::Var(&cs[rest..rest + k]));
                    i = rest + k + 1;
                } else {
                    acc(TokRef::Plain(Tok::Op("<")));
                    i = rest;
                }
            }
        } else if c == '>' {
            if rest < n && cs[rest] == '=' {
                acc(TokRef::Plain(Tok::Op(">=")));
                i = rest + 1;
            } else if rest < n && cs[rest] == '>' {
                acc(TokRef::Plain(Tok::Op(">>")));
                i = rest + 1;
            } else {
                acc(TokRef::Plain(Tok::Op(">")));
                i = rest;
            }
        } else if c == '=' {
            acc(TokRef::Plain(Tok::Op("=")));
            i = rest;
        } else if c == '~' {
            acc(TokRef::Plain(Tok::Op("~")));
            i = rest;
        } else if c == '@' {
            if rest < n && (cs[rest] == '+' || cs[rest] == '-') {
                let next_sym = rest + 1 < n && is_sym_char(cs[rest + 1]);
                if next_sym {
                    acc(TokRef::Plain(Tok::Op("@")));
                    i = rest;
                } else {
                    acc(TokRef::Plain(Tok::Op(if cs[rest] == '+' { "@+" } else { "@-" })));
                    i = rest + 1;
                }
            } else {
                acc(TokRef::Plain(Tok::Op("@")));
                i = rest;
            }
        } else if c == '!' && rest < n && cs[rest] == '@' {
            acc(TokRef::Plain(Tok::Op("!@")));
            i = rest + 1;
        } else if (c == '-' || c == '+') && rest < n && is_digit(cs[rest]) {
            let k = take_while(cs, rest, |x| is_sym_char(x) || x == '.');
            let mut t = String::new();
            t.push(c);
            t.push_str(&s(rest, rest + k));
            acc(TokRef::SymOwned(t));
            i = rest + k;
        } else if (c == '-' || c == '+') && rest + 1 < n && cs[rest] == '.' && is_digit(cs[rest + 1]) {
            let k = take_while(cs, rest, |x| is_sym_char(x) || x == '.');
            let mut t = String::new();
            t.push(c);
            t.push_str(&s(rest, rest + k));
            acc(TokRef::SymOwned(t));
            i = rest + k;
        } else if c == '-' && rest < n && cs[rest] == '-' {
            let k = take_while(cs, rest, is_sym_char);
            let mut t = String::new();
            t.push(c);
            t.push_str(&s(rest, rest + k));
            acc(TokRef::SymOwned(t));
            i = rest + k;
        } else if c == '-' || c == '+' || c == '!' {
            acc(TokRef::Plain(Tok::Op(match c {
                '-' => "-",
                '+' => "+",
                _ => "!",
            })));
            i = rest;
        } else if is_digit(c) {
            let k = take_while(cs, rest, is_sym_char);
            let tok_end = rest + k;
            let tok: String = s(i, tok_end);
            let after = tok_end;
            if tok.chars().all(is_digit) && after < n && cs[after] == '.' {
                let r1 = after + 1;
                let nd = take_while(cs, r1, is_digit);
                let r2 = r1 + nd;
                let mut ex = String::new();
                let mut r3 = r2;
                if r2 < n && (cs[r2] == 'e' || cs[r2] == 'E') {
                    let mut r = r2 + 1;
                    ex.push(cs[r2]);
                    if r < n && (cs[r] == '+' || cs[r] == '-') {
                        ex.push(cs[r]);
                        r += 1;
                    }
                    let ne = take_while(cs, r, is_digit);
                    ex.push_str(&s(r, r + ne));
                    r3 = r + ne;
                }
                if r3 < n && soar_constituent(cs[r3]) {
                    acc(TokRef::SymOwned(tok));
                    acc(TokRef::Plain(Tok::Dot));
                    i = after + 1;
                } else {
                    let mut t = tok;
                    t.push('.');
                    t.push_str(&s(r1, r2));
                    t.push_str(&ex);
                    acc(TokRef::SymOwned(t));
                    i = r3;
                }
            } else {
                acc(TokRef::SymOwned(tok));
                i = after;
            }
        } else if is_sym_char(c) {
            let k = take_while(cs, rest, is_sym_char);
            acc(TokRef::Sym(&cs[i..rest + k]));
            i = rest + k;
        } else {
            i = rest;
        }
    }
}

/// `constOf`.
pub fn const_of(s: &str) -> Sym {
    let digits = |t: &str| !t.is_empty() && t.chars().all(is_digit);
    if digits(s) {
        return Sym::int(lean::to_nat_bang_i128(s));
    }
    if let Some(r) = s.strip_prefix('-') {
        if digits(r) {
            return Sym::int(-lean::to_nat_bang_i128(r));
        }
    }
    if let Some(r) = s.strip_prefix('+') {
        if digits(r) {
            return Sym::int(lean::to_nat_bang_i128(r));
        }
    }
    if let Some(f) = parse_float(s) {
        return Sym::of_float(f);
    }
    let mut cs = s.chars();
    if let Some(c) = cs.next() {
        let r = cs.as_str();
        if is_alpha(c) && !r.is_empty() && r.chars().all(is_digit) {
            return Sym::Str(IStr::intern(&s.to_ascii_uppercase()));
        }
    }
    Sym::Str(IStr::intern(s))
}

/// `const_of` of a token's interned text: a plain symbol keeps the shared text.
pub fn const_of_i(s: &IStr) -> Sym {
    let b = s.as_bytes();
    match b.first() {
        Some(c) if c.is_ascii_alphabetic() => {
            if b.len() > 1 && b[1..].iter().all(|x| x.is_ascii_digit()) {
                return const_of(s);
            }
            Sym::Str(s.clone())
        }
        _ => const_of(s),
    }
}

/// `constOf.parseFloat?`: `[+-]digits.digits` (either side may be empty, not both), correctly
/// rounded (Lean 4.35 `Float.ofScientific`).
fn parse_float(s: &str) -> Option<f64> {
    let (neg, body) = if let Some(r) = s.strip_prefix('-') {
        (true, r)
    } else if let Some(r) = s.strip_prefix('+') {
        (false, r)
    } else {
        (false, s)
    };
    let parts: Vec<&str> = body.split('.').collect();
    if parts.len() != 2 {
        return None;
    }
    let (a, b) = (parts[0], parts[1]);
    if a.chars().all(is_digit) && b.chars().all(is_digit) && !(a.is_empty() && b.is_empty()) {
        let f: f64 = format!("0{}.{}0", a, b).parse().ok()?;
        Some(if neg { -f } else { f })
    } else {
        None
    }
}

// ---------------------------------------------------------------- parser state

pub struct P<'a> {
    /// (a token is taken out when consumed)
    pub toks: &'a mut [Tok],
    pub pos: usize,
    pub fresh: usize,
    pub lits: Vec<String>,
}

type R<T> = Result<T, String>;

impl<'a> P<'a> {
    pub fn new(toks: &'a mut [Tok]) -> P<'a> {
        P { toks, pos: 0, fresh: 0, lits: Vec::new() }
    }
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }
    fn peek_is(&self, t: &Tok) -> bool {
        self.peek() == Some(t)
    }
    fn peek_op(&self, o: &str) -> bool {
        matches!(self.peek(), Some(Tok::Op(x)) if *x == o)
    }
    fn advance(&mut self) {
        self.pos += 1;
    }
    fn next(&mut self) -> R<Tok> {
        match self.toks.get_mut(self.pos) {
            Some(t) => {
                let t = std::mem::replace(t, Tok::Lp);
                self.pos += 1;
                Ok(t)
            }
            None => Err("unexpected end of production".into()),
        }
    }
    fn expect(&mut self, t: &Tok) -> R<()> {
        let u = self.next()?;
        if &u != t {
            return Err(format!("expected {}, found {}", repr_tok(t), repr_tok(&u)));
        }
        Ok(())
    }
    fn fresh_var(&mut self, pfx: &str) -> String {
        let mut v = String::with_capacity(pfx.len() + 8);
        v.push('_');
        v.push_str(pfx);
        push_num(&mut v, self.fresh as u64);
        self.fresh += 1;
        v
    }
}

fn rel_of(o: &str) -> Option<RelOp> {
    Some(match o {
        "<>" => RelOp::Ne,
        "<" => RelOp::Lt,
        "<=" => RelOp::Le,
        ">=" => RelOp::Ge,
        ">" => RelOp::Gt,
        "<=>" => RelOp::SameType,
        _ => return None,
    })
}

// ---------------------------------------------------------------- left-hand side

fn parse_single(p: &mut P) -> R<Term> {
    match p.next()? {
        Tok::Var(v) => Ok(Term::Var(v)),
        Tok::Sym(s) => Ok(Term::Sym(const_of_i(&s))),
        Tok::Quoted(s) => Ok(Term::Sym(Sym::Str(IStr::intern(&s)))),
        t => Err(format!("expected a variable or constant, found {}", repr_tok(&t))),
    }
}

fn parse_simple(p: &mut P) -> R<Test> {
    match p.peek() {
        Some(Tok::Op(o)) if *o == "<<" => {
            p.advance();
            let mut acc = Vec::new();
            loop {
                match p.next()? {
                    Tok::Op(x) if x == ">>" => break,
                    Tok::Sym(s) => acc.push(const_of_i(&s)),
                    Tok::Quoted(s) => acc.push(Sym::Str(IStr::intern(&s))),
                    t => return Err(format!("bad disjunction element {}", repr_tok(&t))),
                }
            }
            Ok(smallvec::smallvec![STest::Disj(acc)])
        }
        Some(Tok::Op(o)) if *o == "@+" => {
            p.advance();
            Ok(smallvec::smallvec![STest::Lti(true)])
        }
        Some(Tok::Op(o)) if *o == "@-" => {
            p.advance();
            Ok(smallvec::smallvec![STest::Lti(false)])
        }
        Some(Tok::Op(o)) if *o == "@" => {
            p.advance();
            Ok(smallvec::smallvec![STest::LtiRel(true, parse_single(p)?)])
        }
        Some(Tok::Op(o)) if *o == "!@" => {
            p.advance();
            Ok(smallvec::smallvec![STest::LtiRel(false, parse_single(p)?)])
        }
        Some(Tok::Op(o)) if *o == "=" => {
            p.advance();
            parse_simple(p)
        }
        // `$ x` is Soar's `{ x $$ x }`; `$$ x` is its constant-match test (the value is `x`
        // and not an identifier), a Rete test. They also mark `x` to become a constant in a
        // chunk. (Departure from soar-lean, John 2026-12-10: the specification reads both as
        // `x`, an equality test only.)
        Some(Tok::Sym(s)) if s == "$" || s == "$$" => {
            let single = s == "$";
            p.advance();
            let t = parse_simple(p)?;
            for st in &t {
                if let STest::Var(v) = st {
                    p.lits.insert(0, v.to_string());
                }
            }
            let mut out = Test::new();
            for st in t {
                let r = match &st {
                    STest::Var(v) => Term::Var(v.clone()),
                    STest::Const(c) => Term::Sym(c.clone()),
                    _ => {
                        out.push(st);
                        continue;
                    }
                };
                if single {
                    out.push(st);
                }
                out.push(STest::Rel(RelOp::ConstMatch, r));
            }
            Ok(out)
        }
        Some(Tok::Op(o)) => match rel_of(o) {
            Some(r) => {
                p.advance();
                Ok(smallvec::smallvec![STest::Rel(r, parse_single(p)?)])
            }
            None => Err(format!("unexpected {} in a test", o)),
        },
        _ => match parse_single(p)? {
            Term::Var(v) => Ok(smallvec::smallvec![STest::Var(v)]),
            Term::Sym(c) => Ok(smallvec::smallvec![STest::Const(c)]),
        },
    }
}

fn is_eq(st: &STest) -> bool {
    matches!(st, STest::Var(_) | STest::Const(_))
}

fn parse_test(p: &mut P) -> R<Test> {
    if p.peek_is(&Tok::Lb) {
        p.advance();
        let mut acc: Vec<STest> = Vec::new();
        let mut eq_dd = false;
        loop {
            if p.peek_is(&Tok::Rb) {
                p.advance();
                let mut out: Test = acc.iter().filter(|s| is_eq(s)).cloned().collect();
                out.extend(acc.iter().filter(|s| !is_eq(s)).cloned());
                return Ok(with_cm_eq(out));
            }
            let dd = false;
            let sts = parse_simple(p)?;
            for st in sts {
                if !is_eq(&st) || !acc.iter().any(is_eq) {
                    if is_eq(&st) {
                        eq_dd = dd;
                    }
                    acc.push(st);
                } else if dd || eq_dd {
                    if eq_dd && !dd {
                        eq_dd = false;
                    }
                } else {
                    let mut w = String::from("Soar does not support having two equality tests in one conjunctive test!\n");
                    if acc.len() == 1 && matches!(acc[0], STest::Var(_)) && matches!(st, STest::Const(_)) {
                        w.push_str(&format!("Ignoring {} in favor of constant {}.  Rule semantics may have changed!\n", acc[0].to_soar(), st.to_soar()));
                        acc = vec![st];
                    } else {
                        let e = acc.iter().find(|x| is_eq(x)).unwrap();
                        w.push_str(&format!("Ignoring {} in favor of existing {}.  Rule semantics may have changed!\n", st.to_soar(), e.to_soar()));
                    }
                    PARSE_WARN.with(|x| x.borrow_mut().push(w));
                }
            }
        }
    } else {
        Ok(with_cm_eq(parse_simple(p)?))
    }
}

/// A test with a constant-match test and no equality test (`$$ <z>` on its own) gets the
/// equality test too, as soar-lean reads it. (Soar 9.6.6 leaves the field untested and prints a
/// made-up variable: a defect not reproduced.)
fn with_cm_eq(mut t: Test) -> Test {
    if !t.iter().any(is_eq) {
        if let Some(r) = t.iter().find_map(|s| match s {
            STest::Rel(RelOp::ConstMatch, r) => Some(r.clone()),
            _ => None,
        }) {
            t.insert(
                0,
                match r {
                    Term::Var(v) => STest::Var(v),
                    Term::Sym(c) => STest::Const(c),
                },
            );
        }
    }
    t
}

fn starts_test(t: Option<&Tok>) -> bool {
    match t {
        Some(Tok::Var(_)) | Some(Tok::Sym(_)) | Some(Tok::Quoted(_)) | Some(Tok::Lb) => true,
        Some(Tok::Op(o)) => {
            let o: &str = o;
            o == "<<" || rel_of(o).is_some() || o == "=" || o == "@" || o == "@+" || o == "@-" || o == "!@"
        }
        _ => false,
    }
}

fn kids_of(inner: &[Cond]) -> NegNodes {
    let mut kids = Vec::new();
    for c in inner {
        match c {
            Cond::Pos(_) => {}
            Cond::Neg(ps) => kids.push((1, ps.clone())),
            Cond::Ncc(ps, ns) => {
                kids.push((1, ps.clone()));
                for n in ns {
                    kids.push((2, n.clone()));
                }
            }
            Cond::Nccg(ns) => {
                for (d, ps) in ns {
                    kids.push((d + 1, ps.clone()));
                }
            }
        }
    }
    kids
}

fn pat(id: Test, attr: Test, val: Test, acc: bool) -> Pat {
    Pat { id, attr, val, acc, goal: false }
}

/// An attribute group's conditions, appended to `out`.
fn parse_attr_group(p: &mut P, id_test: &Test, out: &mut Vec<Cond>) -> R<()> {
    let neg = if p.peek_op("-") {
        p.advance();
        true
    } else {
        false
    };
    p.expect(&Tok::Caret)?;
    let mut attrs: smallvec::SmallVec<[Test; 2]> = smallvec::smallvec![parse_test(p)?];
    while p.peek_is(&Tok::Dot) {
        p.advance();
        attrs.push(parse_test(p)?);
    }
    let mut vs: smallvec::SmallVec<[(Test, bool); 2]> = smallvec::SmallVec::new();
    let mut more: Vec<Cond> = Vec::new();
    loop {
        if starts_test(p.peek()) {
            let t = parse_test(p)?;
            let a = if p.peek_op("+") {
                p.advance();
                true
            } else {
                false
            };
            vs.push((t, a));
        } else if p.peek_is(&Tok::Lp) {
            let (t, cs) = parse_struct_value(p)?;
            vs.push((t, false));
            more.extend(cs);
        } else {
            break;
        }
    }
    if vs.is_empty() {
        vs.push((smallvec::smallvec![], false));
    }
    let last_attr = attrs.pop().unwrap_or_default();
    if !neg {
        // links, then the last attribute's values, then the structured values' conditions
        let mut cur = id_test.clone();
        for a in attrs.into_iter() {
            let v = IStr::intern(&p.fresh_var("p"));
            out.push(Cond::Pos(pat(cur, a, smallvec::smallvec![STest::Var(v.clone())], false)));
            cur = smallvec::smallvec![STest::Var(v)];
        }
        let k = vs.len();
        for (j, (t, a)) in vs.into_iter().enumerate() {
            let c = if j + 1 == k { std::mem::take(&mut cur) } else { cur.clone() };
            out.push(Cond::Pos(pat(c, last_attr.clone(), t, a)));
        }
        out.extend(more);
        return Ok(());
    }
    let mut pfx: Vec<Pat> = Vec::new();
    let mut cur = id_test.clone();
    for a in attrs.into_iter() {
        let v = p.fresh_var("p");
        pfx.push(pat(cur.clone(), a, smallvec::smallvec![STest::Var(IStr::intern(&v))], false));
        cur = smallvec::smallvec![STest::Var(IStr::intern(&v))];
    }
    let pats: Vec<Pat> = vs.into_iter().map(|(t, a)| pat(cur.clone(), last_attr.clone(), t, a)).collect();
    let extra: Vec<Pat> = more.iter().filter_map(|c| if let Cond::Pos(q) = c { Some(q.clone()) } else { None }).collect();
    let inner: Vec<Cond> = more.iter().filter(|c| !matches!(c, Cond::Pos(_))).cloned().collect();
    let mut all = pfx;
    all.extend(pats);
    all.extend(extra);
    if inner.is_empty() {
        out.push(Cond::Neg(all));
        return Ok(());
    }
    let kids = kids_of(&inner);
    if kids.iter().all(|k| k.0 == 1) {
        out.push(Cond::Ncc(all, kids.into_iter().map(|k| k.1).collect()));
        return Ok(());
    }
    let mut nodes = vec![(0, all)];
    nodes.extend(kids);
    out.push(Cond::Nccg(nodes));
    Ok(())
}

fn parse_struct_value(p: &mut P) -> R<(Test, Vec<Cond>)> {
    p.expect(&Tok::Lp)?;
    let id_test = if p.peek_is(&Tok::Caret) || p.peek_op("-") {
        smallvec::smallvec![STest::Var(IStr::intern(&p.fresh_var("sv")))]
    } else {
        parse_test(p)?
    };
    let mut acc = Vec::new();
    loop {
        if p.peek_is(&Tok::Rp) {
            p.advance();
            return Ok((id_test, acc));
        }
        parse_attr_group(p, &id_test, &mut acc)?;
    }
}

fn parse_cond_paren(p: &mut P) -> R<Vec<Cond>> {
    p.expect(&Tok::Lp)?;
    let kw = match p.peek() {
        Some(Tok::Sym(s)) if s == "state" => {
            p.advance();
            Some("state")
        }
        Some(Tok::Sym(s)) if s == "impasse" => {
            p.advance();
            Some("impasse")
        }
        _ => None,
    };
    let id_test = parse_test(p)?;
    let mut extra: Vec<Cond> = Vec::new();
    if kw.is_some() {
        extra.push(Cond::Pos(Pat {
            id: id_test.clone(),
            attr: smallvec::smallvec![STest::Const(Sym::str("type"))],
            val: smallvec::smallvec![STest::Const(Sym::str("state"))],
            acc: false,
            goal: kw == Some("state"),
        }));
    }
    if kw == Some("impasse") {
        extra.push(Cond::Pos(pat(id_test.clone(), smallvec::smallvec![STest::Const(Sym::str("impasse"))], Test::new(), false)));
    }
    let mut gs = Vec::new();
    loop {
        if p.peek_is(&Tok::Rp) {
            p.advance();
            break;
        }
        parse_attr_group(p, &id_test, &mut gs)?;
    }
    if kw.is_some() && gs.is_empty() {
        return Err("expected an attribute-value test after the state/impasse test".into());
    }
    let all_neg = kw == Some("state") && !gs.is_empty() && !gs.iter().any(|c| matches!(c, Cond::Pos(_)));
    let mut out = if all_neg { vec![] } else { extra };
    out.extend(gs);
    Ok(out)
}

/// A condition list on its own (`parse_lhs`, for `production find`).
pub fn parse_lhs_text(src: &str) -> R<Vec<Cond>> {
    let cs: Vec<char> = src.chars().collect();
    let mut toks = tokenize(&cs);
    let mut p = P::new(&mut toks);
    let mut out = vec![];
    if p.peek().is_none() {
        return Err("empty".into());
    }
    while p.peek().is_some() {
        out.extend(parse_cond(&mut p)?);
    }
    Ok(out)
}

fn parse_cond(p: &mut P) -> R<Vec<Cond>> {
    if p.peek_op("-") {
        p.advance();
        let inner = parse_cond_positive(p)?;
        let pats: Vec<Pat> = inner.iter().filter_map(|c| if let Cond::Pos(q) = c { Some(q.clone()) } else { None }).collect();
        let deep = inner.iter().any(|c| matches!(c, Cond::Ncc(..) | Cond::Nccg(_)));
        if deep {
            let mut kids: NegNodes = Vec::new();
            for c in &inner {
                match c {
                    Cond::Pos(_) => {}
                    Cond::Neg(ps) => kids.push((1, ps.clone())),
                    Cond::Ncc(ps, ns) => {
                        kids.push((1, ps.clone()));
                        for n in ns {
                            kids.push((2, n.clone()));
                        }
                    }
                    Cond::Nccg(ns) => {
                        for (d, ps) in ns {
                            kids.push((d + 1, ps.clone()));
                        }
                    }
                }
            }
            let mut nodes = vec![(0, pats)];
            nodes.extend(kids);
            return Ok(vec![Cond::Nccg(nodes)]);
        }
        let negs: Vec<Vec<Pat>> = inner.iter().filter_map(|c| if let Cond::Neg(ps) = c { Some(ps.clone()) } else { None }).collect();
        Ok(vec![if negs.is_empty() { Cond::Neg(pats) } else { Cond::Ncc(pats, negs) }])
    } else {
        parse_cond_positive(p)
    }
}

fn parse_cond_positive(p: &mut P) -> R<Vec<Cond>> {
    if p.peek_is(&Tok::Lb) {
        p.advance();
        let mut acc = Vec::new();
        loop {
            if p.peek_is(&Tok::Rb) {
                p.advance();
                return Ok(acc);
            }
            acc.extend(parse_cond(p)?);
        }
    } else {
        parse_cond_paren(p)
    }
}

// ---------------------------------------------------------------- right-hand side

fn parse_rval(p: &mut P) -> R<RVal> {
    match p.next()? {
        Tok::Var(v) => Ok(RVal::Var(v.to_string())),
        Tok::Sym(s) => Ok(RVal::Sym(const_of_i(&s))),
        Tok::Quoted(s) => Ok(RVal::Sym(Sym::Str(IStr::intern(&s)))),
        Tok::Lp => parse_call(p),
        Tok::Op(o) if o == "-" => {
            let mut pre = String::from("-");
            loop {
                match p.peek() {
                    Some(Tok::Op(x)) if *x == "-" => {
                        p.advance();
                        pre.push('-');
                    }
                    Some(Tok::Sym(s)) => {
                        let s = s.clone();
                        p.advance();
                        return Ok(RVal::Sym(const_of(&(pre + &s))));
                    }
                    _ => return Ok(RVal::Sym(Sym::Str(IStr::intern(&pre)))),
                }
            }
        }
        t => Err(format!("expected a right-hand-side value, found {}", repr_tok(&t))),
    }
}

fn parse_call(p: &mut P) -> R<RVal> {
    let f = match p.next()? {
        Tok::Sym(s) => s.to_string(),
        Tok::Op(o) => o.to_string(),
        Tok::Quoted(s) => s,
        t => return Err(format!("expected a function name, found {}", repr_tok(&t))),
    };
    let mut args = Vec::new();
    loop {
        if p.peek_is(&Tok::Rp) {
            p.advance();
            return Ok(RVal::Call(f, args));
        }
        args.push(parse_rval(p)?);
    }
}

fn starts_rval(t: Option<&Tok>) -> bool {
    matches!(t, Some(Tok::Var(_)) | Some(Tok::Sym(_)) | Some(Tok::Quoted(_)) | Some(Tok::Lp))
}

enum PSpec {
    Unary(PrefKind),
    Binary(PrefKind, RVal),
    Numeric(Sym),
}

fn parse_prefs(p: &mut P) -> R<Vec<PSpec>> {
    let mut acc = Vec::new();
    loop {
        match p.peek() {
            Some(Tok::Comma) => p.advance(),
            Some(Tok::Op(o)) => {
                let o: &'static str = o;
                let unary = match &*o {
                    "+" => Some(PrefKind::Acceptable),
                    "-" => Some(PrefKind::Reject),
                    "!" => Some(PrefKind::Require),
                    "~" => Some(PrefKind::Prohibit),
                    _ => None,
                };
                if let Some(k) = unary {
                    p.advance();
                    acc.push(PSpec::Unary(k));
                } else if o == ">" || o == "<" || o == "=" {
                    p.advance();
                    if starts_rval(p.peek()) {
                        let v = parse_rval(p)?;
                        match (&*o, &v) {
                            ("=", RVal::Sym(Sym::Int(n))) => acc.push(PSpec::Numeric(Sym::Int(*n))),
                            ("=", RVal::Sym(Sym::Float(b))) => acc.push(PSpec::Numeric(Sym::Float(*b))),
                            (">", _) => acc.push(PSpec::Binary(PrefKind::Better, v)),
                            ("<", _) => acc.push(PSpec::Binary(PrefKind::Worse, v)),
                            _ => acc.push(PSpec::Binary(PrefKind::BinaryIndiff, v)),
                        }
                    } else {
                        let k = if o == ">" {
                            PrefKind::Best
                        } else if o == "<" {
                            PrefKind::Worst
                        } else {
                            PrefKind::UnaryIndiff
                        };
                        acc.push(PSpec::Unary(k));
                    }
                } else {
                    return Ok(acc);
                }
            }
            _ => return Ok(acc),
        }
    }
}

fn parse_make_group(p: &mut P, id: &str) -> R<Vec<Action>> {
    p.expect(&Tok::Caret)?;
    let mut attrs = vec![parse_rval(p)?];
    while p.peek_is(&Tok::Dot) {
        p.advance();
        attrs.push(parse_rval(p)?);
    }
    let mut pre = Vec::new();
    let mut target = id.to_string();
    for a in attrs.iter().take(attrs.len() - 1) {
        let v = p.fresh_var("r");
        // (`make_placeholder_var(first_letter_from_rhs_value(attr))`)
        let c = match a {
            RVal::Sym(Sym::Str(s)) => s.chars().next().unwrap_or('v'),
            RVal::Var(x) => x.chars().next().unwrap_or('v'),
            RVal::Sym(Sym::Int(_)) => 'i',
            RVal::Sym(Sym::Float(_)) => 'f',
            _ => 'v',
        };
        let c = if c.is_ascii_alphabetic() { c.to_ascii_uppercase() } else { 'V' };
        PARSE_DOT.with(|w| w.borrow_mut().push((v.clone(), c as u64)));
        let act = match a {
            RVal::Sym(Sym::Str(s)) if s == "operator" => {
                Action::Pref(target.clone(), RVal::Var(v.clone()), PrefKind::Acceptable, None, None)
            }
            _ => Action::Make(target.clone(), a.clone(), RVal::Var(v.clone())),
        };
        pre.push(act);
        target = v;
    }
    let attr = attrs.last().unwrap().clone();
    let is_op = matches!(&attr, RVal::Sym(Sym::Str(s)) if s == "operator");
    let mut out = pre;
    while starts_rval(p.peek()) {
        let v = parse_rval(p)?;
        let ps = parse_prefs(p)?;
        if is_op {
            let ps = if ps.is_empty() { vec![PSpec::Unary(PrefKind::Acceptable)] } else { ps };
            for sp in ps {
                out.push(match sp {
                    PSpec::Unary(k) => Action::Pref(target.clone(), v.clone(), k, None, None),
                    PSpec::Binary(k, o) => Action::Pref(target.clone(), v.clone(), k, Some(o), None),
                    PSpec::Numeric(n) => Action::Pref(target.clone(), v.clone(), PrefKind::NumericIndiff, None, Some(n)),
                });
            }
        } else {
            if ps.iter().any(|s| !matches!(s, PSpec::Unary(_))) {
                return Err("binary preference illegal for non-operator".into());
            }
            for sp in &ps {
                if let PSpec::Unary(k) = sp {
                    if *k != PrefKind::Acceptable && *k != PrefKind::Reject {
                        let w = format!(
                            "\nWARNING: The only allowable non-operator preference \nis REJECT - .\nIgnoring specified preferences.\nid = <{}>\t attr = {}\t value = {}\n",
                            target,
                            attr.to_soar(),
                            v.to_soar()
                        );
                        PARSE_WARN.with(|x| x.borrow_mut().push(w));
                    }
                }
            }
            let mut ks: Vec<PrefKind> = ps
                .iter()
                .filter_map(|s| match s {
                    PSpec::Unary(k) if *k == PrefKind::Acceptable || *k == PrefKind::Reject => Some(*k),
                    _ => None,
                })
                .collect();
            if ks.is_empty() {
                ks.push(PrefKind::Acceptable);
            }
            for k in lean::erase_dups(&ks) {
                out.push(if k == PrefKind::Reject {
                    Action::Remove(target.clone(), attr.clone(), v.clone())
                } else {
                    Action::Make(target.clone(), attr.clone(), v.clone())
                });
            }
        }
    }
    Ok(out)
}

fn parse_action(p: &mut P) -> R<Vec<Action>> {
    p.expect(&Tok::Lp)?;
    match p.peek() {
        Some(Tok::Var(id)) => {
            let id = id.clone();
            p.advance();
            let mut acc = Vec::new();
            loop {
                if p.peek_is(&Tok::Rp) {
                    p.advance();
                    return Ok(acc);
                }
                acc.extend(parse_make_group(p, &id)?);
            }
        }
        Some(Tok::Sym(s)) if s == "cmd" => {
            p.advance();
            let mut acc = Vec::new();
            let mut raw = Vec::new();
            for _ in 0..1000 {
                match p.next()? {
                    Tok::Rp => {
                        PARSE_CALLS.with(|c| c.borrow_mut().push(RVal::Call("cmd".into(), raw)));
                        return Ok(vec![Action::Cmd(acc)]);
                    }
                    t @ (Tok::Sym(_) | Tok::Quoted(_)) => {
                        let w = match t {
                            Tok::Sym(w) => w.to_string(),
                            Tok::Quoted(w) => w,
                            _ => unreachable!(),
                        };
                        raw.push(RVal::Sym(Sym::Str(IStr::intern(&w))));
                        acc.push(w)
                    }
                    Tok::Var(v) => {
                        raw.push(RVal::Var(v.to_string()));
                        acc.push(format!("<{}>", v))
                    }
                    _ => {}
                }
            }
            Err("unterminated (cmd …)".into())
        }
        _ => {
            let call = parse_call(p)?;
            PARSE_CALLS.with(|c| c.borrow_mut().push(call.clone()));
            let RVal::Call(f, args) = call else { return Err("bad action".into()) };
            if f == "succeeded" || f == "failed" {
                let w = format!("WARNING: Replacing function named {} with halt since this is a unit test but running in a non-unit testing environment.\n", f);
                PARSE_WARN.with(|x| x.borrow_mut().push(w));
            }
            let f = f.as_str();
            match (f, args.as_slice()) {
                ("halt", []) => Ok(vec![Action::Halt]),
                ("interrupt", []) => Ok(vec![Action::Cmd(vec!["interrupt".into()])]),
                ("write", _) => Ok(vec![Action::Write(args.clone())]),
                ("crlf", []) => Ok(vec![Action::Write(vec![RVal::Call("crlf".into(), vec![])])]),
                ("force-learn", [RVal::Var(v)]) => Ok(vec![Action::Cmd(vec!["force-learn".into(), format!("<{}>", v)])]),
                ("link-stm-to-ltm", [RVal::Var(v), RVal::Sym(Sym::Int(k))]) => {
                    Ok(vec![Action::Cmd(vec!["link-stm-to-ltm".into(), format!("<{}>", v), k.to_string()])])
                }
                ("dont-learn", [RVal::Var(v)]) => Ok(vec![Action::Cmd(vec!["dont-learn".into(), format!("<{}>", v)])]),
                ("succeeded", _) | ("failed", _) | ("success", _) => Ok(vec![Action::Halt]),
                _ => {
                    if ["log", "trace", "count", "wait", "exec"].contains(&f) || rhsfns::is_value_fn(f) {
                        Ok(vec![Action::Cmd(vec![])])
                    } else {
                        Err(format!("right-hand-side function '{}' is not supported as an action", f))
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------- productions and files

/// What Soar keeps of a production that the specification's `Production` leaves out: its
/// documentation string and the `:default` / `:interrupt` flags (for `print`).
#[derive(Clone, Debug, Default)]
pub struct ProdMeta {
    pub doc: Option<String>,
    pub default: bool,
    pub interrupt: bool,
    /// Warnings Soar's parser prints for this production.
    pub warnings: Vec<String>,
    /// The function-call actions as written, in order (the specification keeps some only in
    /// part: `log`, `count`, `succeeded` …).
    pub calls: Vec<RVal>,
    /// The letters Soar gives the identifiers its dot-path placeholder variables make (the
    /// first letter of the attribute; the specification names them `_rN`).
    pub dot_letters: Vec<(String, u64)>,
}

thread_local! {
    /// The dot-path letters of the production the kernel is compiling.
    static CUR_DOT: std::cell::RefCell<Vec<(String, u64)>> = Default::default();
}

/// Set the dot-path placeholder letters for the production being compiled.
pub fn set_dot_letters(d: &[(String, u64)]) {
    CUR_DOT.with(|c| *c.borrow_mut() = d.to_vec());
}

/// The letter of a dot-path placeholder variable of the production being compiled.
pub fn prod_meta_dot_letter(v: &str) -> Option<u8> {
    CUR_DOT.with(|c| c.borrow().iter().find(|x| x.0 == v).map(|x| x.1 as u8))
}

thread_local! {
    /// Production name -> `ProdMeta`, filled as productions are parsed.
    static PARSE_WARN: std::cell::RefCell<Vec<String>> = Default::default();
    static PARSE_CALLS: std::cell::RefCell<Vec<RVal>> = Default::default();
    static PARSE_DOT: std::cell::RefCell<Vec<(String, u64)>> = Default::default();
    pub static PROD_META: std::cell::RefCell<crate::kernel::fx::FxMap<String, ProdMeta>> = Default::default();
}

pub fn prod_meta(name: &str) -> ProdMeta {
    PROD_META.with(|m| m.borrow().get(name).cloned().unwrap_or_default())
}

pub fn parse_production(p: &mut P, name: &str) -> R<Production> {
    let mut sup: Option<bool> = None;
    let mut tmpl = false;
    let mut chunk = false;
    let mut meta = ProdMeta::default();
    PARSE_WARN.with(|w| w.borrow_mut().clear());
    PARSE_CALLS.with(|w| w.borrow_mut().clear());
    PARSE_DOT.with(|w| w.borrow_mut().clear());
    loop {
        match p.peek() {
            Some(Tok::Str(d)) => {
                meta.doc = Some(d.clone());
                p.advance()
            }
            Some(Tok::Sym(s)) => {
                if s == ":default" {
                    meta.default = true;
                }
                if s == ":interrupt" {
                    meta.interrupt = true;
                }
                if s == ":o-support" {
                    sup = Some(true);
                    p.advance();
                } else if s == ":i-support" {
                    sup = Some(false);
                    p.advance();
                } else if s == ":template" {
                    tmpl = true;
                    p.advance();
                } else if s == ":chunk" && cfg!(feature = "chunking") {
                    chunk = true;
                    p.advance();
                } else if s.starts_with(':') {
                    p.advance();
                } else {
                    break;
                }
            }
            _ => break,
        }
    }
    let mut cs = Vec::new();
    loop {
        if p.peek_is(&Tok::Arrow) {
            p.advance();
            break;
        }
        cs.extend(parse_cond(p)?);
    }
    let mut acts = Vec::new();
    loop {
        match p.peek() {
            None | Some(Tok::Rb) => break,
            _ => acts.extend(parse_action(p)?),
        }
    }
    if tmpl {
        let ok = matches!(acts.as_slice(), [Action::Pref(_, _, PrefKind::NumericIndiff, _, Some(_))])
            || matches!(acts.as_slice(), [Action::Pref(_, _, PrefKind::BinaryIndiff, Some(RVal::Var(_)), _)]);
        if !ok {
            return Err("invalid Soar-RL template".into());
        }
    }
    meta.warnings = PARSE_WARN.with(|w| std::mem::take(&mut *w.borrow_mut()));
    meta.calls = PARSE_CALLS.with(|w| std::mem::take(&mut *w.borrow_mut()));
    meta.dot_letters = PARSE_DOT.with(|w| std::mem::take(&mut *w.borrow_mut()));
    PROD_META.with(|m| m.borrow_mut().insert(name.to_string(), meta));
    // (a file's rules are all held until they go to the kernel: no spare room)
    cs.shrink_to_fit();
    acts.shrink_to_fit();
    Ok(Production {
        name: name.to_string(),
        conds: cs,
        acts,
        lits: lean::erase_dups(&p.lits),
        support: sup,
        template: tmpl,
        chunk,
        src: Default::default(),
    })
}

/// A character of source text as the block scanners read it: a `char`, or a byte of UTF-8
/// text (the scanners look only at ASCII characters, which UTF-8 never uses inside a
/// multi-byte character).
pub trait Ch: Copy {
    fn ch(self) -> char;
    fn ascii(c: u8) -> Self;
}

impl Ch for char {
    #[inline(always)]
    fn ch(self) -> char {
        self
    }
    #[inline(always)]
    fn ascii(c: u8) -> char {
        c as char
    }
}

impl Ch for u8 {
    #[inline(always)]
    fn ch(self) -> char {
        if self < 0x80 { self as char } else { '\u{80}' }
    }
    #[inline(always)]
    fn ascii(c: u8) -> u8 {
        c
    }
}

fn take_while_t<T: Ch>(cs: &[T], i: usize, f: impl Fn(char) -> bool) -> usize {
    let mut j = i;
    while j < cs.len() && f(cs[j].ch()) {
        j += 1;
    }
    j - i
}

/// `braceScan`: up to the brace closing a block whose `{` has been read. Returns the body (with
/// comments removed, `|…|` and `"…"` verbatim) and the index after the closing brace.
pub fn brace_scan<T: Ch>(xs: &[T], start: usize) -> (Vec<T>, usize) {
    // (the text is copied in runs: only comments are left out, and an unclosed string
    // gains its closing quote)
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut i = start;
    let n = xs.len();
    let mut seg = start;
    while i < n {
        match xs[i].ch() {
            '|' => {
                i += 1;
                loop {
                    if i >= n {
                        out.extend_from_slice(&xs[seg..n]);
                        return (out, n);
                    }
                    if xs[i].ch() == '\\' && i + 1 < n {
                        i += 2;
                    } else if xs[i].ch() == '|' {
                        i += 1;
                        break;
                    } else {
                        i += 1;
                    }
                }
            }
            '"' => {
                let k = take_while_t(xs, i + 1, |x| x != '"');
                if i + 1 + k >= n {
                    out.extend_from_slice(&xs[seg..n]);
                    out.push(T::ascii(b'"'));
                    return (out, n);
                }
                i = i + 1 + k + 1;
            }
            '#' => {
                out.extend_from_slice(&xs[seg..i]);
                while i < n && xs[i].ch() != '\n' {
                    i += 1;
                }
                seg = i;
            }
            '{' => {
                depth += 1;
                i += 1;
            }
            '}' => {
                if depth == 0 {
                    out.extend_from_slice(&xs[seg..i]);
                    return (out, i + 1);
                }
                depth -= 1;
                i += 1;
            }
            _ => i += 1,
        }
    }
    out.extend_from_slice(&xs[seg..n]);
    (out, n)
}

/// `spBlocks`: the bodies of all `sp {…}` (and `sp "…"`) blocks.
pub fn sp_blocks(cs: &[char]) -> Vec<Vec<char>> {
    let mut acc = Vec::new();
    sp_blocks_each(cs, &mut |b| {
        acc.push(b);
        true
    });
    acc
}

/// `sp_blocks`, giving each block to `f` as it is found (`f` returns false to stop).
pub fn sp_blocks_each<T: Ch>(cs: &[T], f: &mut dyn FnMut(Vec<T>) -> bool) {
    let mut i = 0;
    let n = cs.len();
    while i < n {
        if cs[i].ch() == '#' {
            while i < n && cs[i].ch() != '\n' {
                i += 1;
            }
            continue;
        }
        if cs[i].ch() == 's' && i + 2 < n && cs[i + 1].ch() == 'p' {
            let c = cs[i + 2].ch();
            if is_ws(c) || c == '{' {
                let mut j = i + 2;
                while j < n && is_ws(cs[j].ch()) {
                    j += 1;
                }
                if j < n && cs[j].ch() == '{' {
                    let (b, r) = brace_scan(cs, j + 1);
                    if !f(b) {
                        return;
                    }
                    i = r;
                } else if j < n && cs[j].ch() == '"' {
                    let mut k = j + 1;
                    let mut in_bar = false;
                    let mut out = Vec::new();
                    loop {
                        if k >= n {
                            break;
                        }
                        let x = cs[k];
                        if x.ch() == '\\' && k + 1 < n {
                            out.push(T::ascii(b'\\'));
                            out.push(cs[k + 1]);
                            k += 2;
                        } else if x.ch() == '|' {
                            in_bar = !in_bar;
                            out.push(T::ascii(b'|'));
                            k += 1;
                        } else if x.ch() == '"' {
                            if in_bar {
                                out.push(T::ascii(b'"'));
                                k += 1;
                            } else {
                                k += 1;
                                break;
                            }
                        } else {
                            out.push(x);
                            k += 1;
                        }
                    }
                    if !f(out) {
                        return;
                    }
                    i = k;
                } else {
                    i = j;
                }
                continue;
            } else {
                // `spBlocks (c :: rest)`: continue at c
                i += 2;
                continue;
            }
        }
        i += 1;
    }
}

// ---------------------------------------------------------------- gp

enum GpPart {
    Lit(String),
    List(Vec<String>),
}

fn gp_parts(cs: &[char]) -> R<Vec<GpPart>> {
    // strip comments
    let mut st = Vec::new();
    let mut in_p = false;
    let mut i = 0;
    let n = cs.len();
    while i < n {
        let c = cs[i];
        if c == '\\' && i + 1 < n {
            st.push('\\');
            st.push(cs[i + 1]);
            i += 2;
        } else if c == '|' {
            in_p = !in_p;
            st.push('|');
            i += 1;
        } else if c == '#' {
            if in_p {
                st.push('#');
                i += 1;
            } else {
                while i < n && cs[i] != '\n' {
                    i += 1;
                }
            }
        } else {
            st.push(c);
            i += 1;
        }
    }
    let cs = st;
    let n = cs.len();
    let mut acc = Vec::new();
    let mut lit = String::new();
    let mut in_p = false;
    let mut i = 0;
    while i < n {
        let c = cs[i];
        if c == '\\' && i + 1 < n {
            lit.push('\\');
            lit.push(cs[i + 1]);
            i += 2;
        } else if c == '|' {
            in_p = !in_p;
            lit.push('|');
            i += 1;
        } else if c == '[' {
            if in_p {
                lit.push('[');
                i += 1;
                continue;
            }
            // value list
            let mut vs: Vec<String> = Vec::new();
            let mut cur = String::new();
            let mut in_q = false;
            let mut closed_pipe = false;
            let mut j = i + 1;
            let push = |cur: &mut String, vs: &mut Vec<String>| {
                if !cur.is_empty() {
                    vs.push(std::mem::take(cur));
                }
            };
            loop {
                if j >= n {
                    return Err("unmatched [ in gp".into());
                }
                let y = cs[j];
                if y == '\\' && j + 1 < n && cs[j + 1] == ' ' {
                    if in_q {
                        cur.push('\\');
                    }
                    cur.push(' ');
                    closed_pipe = false;
                    j += 2;
                } else if y == '\\' && j + 1 < n {
                    cur.push('\\');
                    cur.push(cs[j + 1]);
                    closed_pipe = false;
                    j += 2;
                } else if y == '|' {
                    if in_q {
                        cur.push('|');
                        in_q = false;
                        closed_pipe = true;
                    } else if closed_pipe {
                        push(&mut cur, &mut vs);
                        cur = String::from("|");
                        in_q = true;
                        closed_pipe = false;
                    } else {
                        cur.push('|');
                        in_q = true;
                        closed_pipe = false;
                    }
                    j += 1;
                } else if y == ']' {
                    if in_q {
                        cur.push(']');
                        closed_pipe = false;
                        j += 1;
                    } else {
                        push(&mut cur, &mut vs);
                        j += 1;
                        break;
                    }
                } else {
                    if !in_q && is_ws(y) {
                        push(&mut cur, &mut vs);
                    } else {
                        cur.push(y);
                    }
                    closed_pipe = false;
                    j += 1;
                }
            }
            if vs.is_empty() {
                return Err("a gp value list needs at least one value".into());
            }
            acc.push(GpPart::Lit(std::mem::take(&mut lit)));
            acc.push(GpPart::List(vs));
            in_p = false;
            i = j;
        } else {
            lit.push(c);
            i += 1;
        }
    }
    acc.push(GpPart::Lit(lit));
    Ok(acc)
}

/// `expandGp`.
/// Append a number's decimal digits.
pub(crate) fn push_num(out: &mut String, mut n: u64) {
    let mut b = [0u8; 20];
    let mut i = b.len();
    loop {
        i -= 1;
        b[i] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    out.push_str(std::str::from_utf8(&b[i..]).unwrap_or(""));
}

/// `expand_gp`'s output in pieces: text copied as is, and each generated `sp` command.
pub(crate) enum GpOut<'a> {
    Lit(&'a str),
    Gen(&'a str),
}

pub fn expand_gp(src: &str) -> R<String> {
    let mut out = String::new();
    expand_gp_with(src, &mut |x| match x {
        GpOut::Lit(t) | GpOut::Gen(t) => out.push_str(t),
    })?;
    Ok(out)
}

/// `expand_gp`, giving its output to `sink` piece by piece (a large `gp` need not be held
/// expanded).
pub(crate) fn expand_gp_with(src: &str, sink: &mut dyn FnMut(GpOut)) -> R<()> {
    // (no `gp` at the start of a line, after white space only: nothing to change)
    let at_line_start = |k: usize| {
        let pre = &src[..k];
        let ls = pre.rfind('\n').map(|x| x + 1).unwrap_or(0);
        pre[ls..].chars().all(is_ws)
    };
    if !src.match_indices("gp").any(|(k, _)| at_line_start(k)) {
        sink(GpOut::Lit(src));
        return Ok(());
    }
    let cs: Vec<char> = src.chars().collect();
    let n = cs.len();
    let mut out = String::new();
    let mut at_start = true;
    let mut i = 0;
    while i < n {
        if cs[i] == 'g' && i + 2 < n && cs[i + 1] == 'p' {
            let c = cs[i + 2];
            if at_start && (is_ws(c) || c == '{') {
                let mut j = i + 2;
                while j < n && is_ws(cs[j]) {
                    j += 1;
                }
                if j < n && cs[j] == '{' {
                    // scan to the matching brace
                    let mut k = j + 1;
                    let mut d = 0usize;
                    let mut in_p = false;
                    let mut body = Vec::new();
                    let mut found = None;
                    while k < n {
                        let y = cs[k];
                        if y == '\\' && k + 1 < n {
                            body.push('\\');
                            body.push(cs[k + 1]);
                            k += 2;
                        } else if y == '|' {
                            in_p = !in_p;
                            body.push('|');
                            k += 1;
                        } else if y == '#' {
                            if in_p {
                                body.push('#');
                                k += 1;
                            } else {
                                body.push('#');
                                k += 1;
                                while k < n && cs[k] != '\n' {
                                    body.push(cs[k]);
                                    k += 1;
                                }
                            }
                        } else if y == '{' {
                            if !in_p {
                                d += 1;
                            }
                            body.push('{');
                            k += 1;
                        } else if y == '}' {
                            if in_p {
                                body.push('}');
                                k += 1;
                            } else if d == 0 {
                                found = Some(k + 1);
                                break;
                            } else {
                                d -= 1;
                                body.push('}');
                                k += 1;
                            }
                        } else {
                            body.push(y);
                            k += 1;
                        }
                    }
                    let Some(after) = found else { return Err("unterminated gp".into()) };
                    let b0 = body.iter().take_while(|c| is_ws(**c)).count();
                    let b = &body[b0..];
                    let nl = b.iter().take_while(|c| !is_ws(**c)).count();
                    let name: String = b[..nl].iter().collect();
                    let parts = gp_parts(&b[nl..])?;
                    let lists: Vec<&Vec<String>> = parts.iter().filter_map(|p| if let GpPart::List(v) = p { Some(v) } else { None }).collect();
                    let total: usize = lists.iter().fold(1usize, |a, l| a.saturating_mul(l.len()));
                    if !out.is_empty() {
                        sink(GpOut::Lit(&out));
                        out.clear();
                    }
                    let mut one = String::new();
                    for kk in 0..total {
                        let mut k2 = kk;
                        let out = &mut one;
                        out.clear();
                        out.push_str("sp {");
                        out.push_str(&name);
                        out.push('*');
                        push_num(out, kk as u64 + 1);
                        for p in &parts {
                            match p {
                                GpPart::Lit(t) => out.push_str(t),
                                GpPart::List(vs) => {
                                    out.push_str(&vs[k2 % vs.len()]);
                                    k2 /= vs.len();
                                }
                            }
                        }
                        out.push_str("}\n");
                        sink(GpOut::Gen(out));
                    }
                    at_start = false;
                    i = after;
                    continue;
                } else {
                    out.push('g');
                    out.push('p');
                    at_start = false;
                    i = j; // `find rest`: rest is after dropping whitespace
                    continue;
                }
            } else {
                out.push('g');
                out.push('p');
                at_start = false;
                i += 2;
                continue;
            }
        }
        let c = cs[i];
        out.push(c);
        at_start = c == '\n' || (at_start && is_ws(c));
        i += 1;
    }
    sink(GpOut::Lit(&out));
    Ok(())
}

/// What sourcing a rule prints needs of it (the output pass of `load file`, `sp`): its name,
/// its body's key (for the duplicate check) and its connectivity warnings.
#[derive(Clone, Debug)]
pub struct SrcInfo {
    pub name: String,
    pub body: u128,
    pub warn: String,
}

impl SrcInfo {
    pub fn of(p: &Production) -> SrcInfo {
        SrcInfo { name: p.name.clone(), body: body_key_of(p), warn: crate::cli::connect_warnings(p) }
    }
    /// Without the warnings (a rule already in the agent).
    pub fn bare(p: &Production) -> SrcInfo {
        SrcInfo { name: p.name.clone(), body: body_key_of(p), warn: String::new() }
    }
}

/// A 128-bit key of a value (two independent folded-multiply lanes, `fx::Key128`). Rules whose
/// keys are equal are taken to be equal.
fn key128<T: std::hash::Hash + ?Sized>(x: &T) -> u128 {
    let mut h = crate::kernel::fx::Key128::default();
    x.hash(&mut h);
    h.finish128()
}

/// `key128` of a block's UTF-8 bytes, eight to a word.
fn key_bytes(b: &[u8]) -> u128 {
    use std::hash::Hasher;
    let mut h = crate::kernel::fx::Key128::default();
    h.write_usize(b.len());
    let mut it = b.chunks_exact(8);
    for c in &mut it {
        h.write_u64(u64::from_le_bytes(c.try_into().unwrap()));
    }
    let r = it.remainder();
    if !r.is_empty() {
        let mut w = [0u8; 8];
        w[..r.len()].copy_from_slice(r);
        h.write_u64(u64::from_le_bytes(w));
    }
    h.finish128()
}

/// The key of a rule's body (conditions and actions).
pub fn body_key(p: &Production) -> u128 {
    key128(&(&p.conds, &p.acts))
}

/// `body_key`, as the parser worked it out when it did.
pub fn body_key_of(p: &Production) -> u128 {
    if p.src.1 != 0 {
        p.src.1
    } else {
        body_key(p)
    }
}

thread_local! {
    /// While a file loads (`with_parse_cache`): the key of each `sp` block's text to what the
    /// second pass over the file (what `source` prints) needs of its parse, so that pass
    /// neither parses the rules again nor holds copies of them.
    static PARSE_CACHE: std::cell::RefCell<Option<crate::kernel::fx::FxMap<u128, Result<SrcInfo, String>>>> =
        const { std::cell::RefCell::new(None) };
}

/// Run `f` with parses of `sp` blocks remembered.
pub fn with_parse_cache<T>(f: impl FnOnce() -> T) -> T {
    let was = PARSE_CACHE.with(|c| c.borrow().is_some());
    if !was {
        PARSE_CACHE.with(|c| *c.borrow_mut() = Some(Default::default()));
    }
    let r = f();
    if !was {
        PARSE_CACHE.with(|c| *c.borrow_mut() = None);
    }
    r
}

/// Soar's parser message for a rule name its lexer does not read as a symbol.
pub const BAD_NAME: &str = "Expected symbol for production name";

/// Whether Soar's lexer reads a rule name as a symbolic constant (`parse_production` wants
/// STR_CONSTANT_LEXEME): not a number, a variable, or an identifier (a letter and digits).
pub fn soar_name_ok(n: &str) -> bool {
    let b = n.as_bytes();
    if b.is_empty() || b[0] == b'|' {
        return true;
    }
    if b[0] == b'<' && b[b.len() - 1] == b'>' {
        return false;
    }
    let s = if b[0] == b'+' || b[0] == b'-' { &n[1..] } else { n };
    if !s.is_empty() && s.parse::<f64>().is_ok() && s.bytes().all(|c| c.is_ascii_digit() || c == b'.' || c == b'e' || c == b'E' || c == b'+' || c == b'-') {
        return false;
    }
    !(b.len() > 1 && b[0].is_ascii_alphabetic() && b[1..].iter().all(|c| c.is_ascii_digit()))
}

/// One `sp` block (after its leading white space; the name is its first `nl` characters).
fn parse_block(b: &[char], nl: usize, name: &str) -> Result<Production, String> {
    if !soar_name_ok(name) {
        return Err(format!("in production {}: {}", name, BAD_NAME));
    }
    let mut toks = tokenize(&b[nl..]);
    let mut p = P::new(&mut toks);
    match parse_production(&mut p, name) {
        Ok(mut prod) => {
            if p.pos < p.toks.len() {
                Err(format!("in {}: unexpected {}", prod.name, repr_tok(&p.toks[p.pos])))
            } else {
                prod.src = crate::syntax::SrcText(Some(b.iter().collect::<String>().into()), 0);
                Ok(prod)
            }
        }
        Err(e) => Err(format!("in production {}: {}", name, e)),
    }
}

/// A rule parsed again from its source text (`Production::src`).
pub fn reparse(src: &str) -> Result<Production, String> {
    let b: Vec<char> = src.chars().collect();
    let nl = b.iter().take_while(|c| !is_ws(**c)).count();
    let name: String = b[..nl].iter().collect();
    parse_block(&b, nl, &name)
}

/// A block's parse (for the loader), remembering what the output pass needs of it.
/// (with the rule's `body_key`)
fn parse_block_cached(bk: u128, b: Vec<char>, nl: usize, name: &str) -> Result<(Production, u128), String> {
    let mut r = parse_block(&b, nl, name);
    let key = r.as_ref().map(body_key).unwrap_or(0);
    if let Ok(p) = r.as_mut() {
        p.src.1 = key;
    }
    PARSE_CACHE.with(|c| {
        if let Some(m) = c.borrow_mut().as_mut() {
            let info = r.as_ref().map(|p| SrcInfo { name: p.name.clone(), body: key, warn: crate::cli::connect_warnings(p) });
            m.insert(bk, info.map_err(|e| e.clone()));
        }
    });
    r.map(|p| (p, key))
}

/// A block's `SrcInfo` (for the output pass): from the cache, or parsed.
fn parse_block_info(bk: u128, raw: &[u8]) -> Result<SrcInfo, String> {
    let hit = PARSE_CACHE.with(|c| c.borrow_mut().as_mut().and_then(|m| m.remove(&bk)));
    if let Some(r) = hit {
        return r;
    }
    let (b, nl, name) = block_chars(raw);
    parse_block(&b, nl, &name).map(|p| SrcInfo::of(&p))
}

/// A block's characters (its leading white space already gone), its name's length and name.
fn block_chars(raw: &[u8]) -> (Vec<char>, usize, String) {
    let mut b: Vec<char> = Vec::with_capacity(raw.len());
    match std::str::from_utf8(raw) {
        Ok(t) => b.extend(t.chars()),
        Err(_) => b.extend(String::from_utf8_lossy(raw).chars()),
    }
    let nl = b.iter().take_while(|c| !is_ws(**c)).count();
    let name: String = b[..nl].iter().collect();
    (b, nl, name)
}

/// `parseFile`: every production of a source text (later ones of a name replace earlier ones;
/// one identical to an existing production is dropped with its namesake).
pub fn parse_file(src: &str) -> R<Vec<Production>> {
    // (linear: a slot per production in load order, the live one of each name, and the
    // bodies seen, so a reload or duplicate needs no scan of the earlier rules)
    let mut out: Vec<Option<Production>> = Vec::new();
    let mut keys: Vec<u128> = Vec::new();
    let mut by_name: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let mut bodies: std::collections::HashMap<u128, Vec<usize>> = std::collections::HashMap::new();
    let mut err = None;
    each_block(src, &mut |bk, raw| {
        let (b, nl, name) = block_chars(raw);
        let (prod, kp) = match parse_block_cached(bk, b, nl, &name) {
            Ok(p) => p,
            Err(e) => {
                err = Some(e);
                return false;
            }
        };
        if let Some(k) = by_name.remove(&prod.name) {
            if out[k].take().is_some() {
                if let Some(v) = bodies.get_mut(&keys[k]) {
                    v.retain(|&i| i != k);
                }
            }
        }
        let dup = bodies.get(&kp).is_some_and(|v| {
            v.iter().any(|&i| out[i].as_ref().is_some_and(|q| q.conds == prod.conds && q.acts == prod.acts))
        });
        if !dup {
            bodies.entry(kp).or_default().push(out.len());
            by_name.insert(prod.name.clone(), out.len());
            out.push(Some(prod));
            keys.push(kp);
        }
        true
    })?;
    if let Some(e) = err {
        return Err(e);
    }
    Ok(out.into_iter().flatten().collect())
}

/// `parse_file` for the output pass: what sourcing prints needs of each production.
pub fn parse_file_info(src: &str) -> R<Vec<SrcInfo>> {
    let mut out: Vec<Option<SrcInfo>> = Vec::new();
    let mut by_name: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let mut bodies: std::collections::HashMap<u128, Vec<usize>> = std::collections::HashMap::new();
    let mut err = None;
    each_block(src, &mut |bk, raw| {
        let info = match parse_block_info(bk, raw) {
            Ok(p) => p,
            Err(e) => {
                err = Some(e);
                return false;
            }
        };
        if let Some(k) = by_name.remove(&info.name) {
            if let Some(q) = out[k].take() {
                if let Some(v) = bodies.get_mut(&q.body) {
                    v.retain(|&i| i != k);
                }
            }
        }
        let dup = bodies.get(&info.body).is_some_and(|v| v.iter().any(|&i| out[i].is_some()));
        if !dup {
            bodies.entry(info.body).or_default().push(out.len());
            by_name.insert(info.name.clone(), out.len());
            out.push(Some(info));
        }
        true
    })?;
    if let Some(e) = err {
        return Err(e);
    }
    Ok(out.into_iter().flatten().collect())
}

/// Each `sp` block of a source text, one at a time (`f` returns false to stop).
fn each_block(src: &str, f: &mut dyn FnMut(u128, &[u8]) -> bool) -> R<()> {
    // (a text that is only `gp` commands: each generated `sp` is scanned as it is made, when
    // each one alone scans as one whole block, as it does in the whole expansion)
    if src.trim_start().starts_with("gp") {
        let mut ok = true;
        expand_gp_with(src, &mut |x| match x {
            GpOut::Lit(t) => ok &= t.chars().all(is_ws),
            GpOut::Gen(t) => {
                let b = t.as_bytes();
                ok &= b.len() > 5 && b.starts_with(b"sp {") && b.ends_with(b"}\n") && brace_scan(b, 4).1 == b.len() - 1;
            }
        })?;
        if ok {
            let mut go = true;
            expand_gp_with(src, &mut |x| {
                if let (true, GpOut::Gen(t)) = (go, x) {
                    sp_blocks_each(t.as_bytes(), &mut |b: Vec<u8>| {
                        let b0 = b.iter().take_while(|c| matches!(c, b' ' | b'\t' | b'\r' | b'\n')).count();
                        let raw = &b[b0..];
                        go = f(key_bytes(raw), raw);
                        go
                    });
                }
            })?;
            return Ok(());
        }
    }
    // (a text with `gp` commands: each generated `sp` and each stretch of other text is
    // scanned as it is made, so a large `gp` is never held expanded, when that gives the same
    // blocks as scanning the whole expansion: checked against the whole expansion's keys,
    // made before any block is used)
    if src.contains("gp") {
        let mut whole: Vec<u128> = Vec::new();
        {
            let all = expand_gp(src)?;
            if all.len() > (1 << 16) {
                sp_blocks_each(all.as_bytes(), &mut |b: Vec<u8>| {
                    let b0 = b.iter().take_while(|c| matches!(c, b' ' | b'\t' | b'\r' | b'\n')).count();
                    whole.push(key_bytes(&b[b0..]));
                    true
                });
            }
        }
        if !whole.is_empty() {
            let seg = |g: &mut dyn FnMut(u128, &[u8]) -> bool| -> R<()> {
                let mut go = true;
                expand_gp_with(src, &mut |x| {
                    let t = match x {
                        GpOut::Lit(t) | GpOut::Gen(t) => t,
                    };
                    if go {
                        sp_blocks_each(t.as_bytes(), &mut |b: Vec<u8>| {
                            let b0 = b.iter().take_while(|c| matches!(c, b' ' | b'\t' | b'\r' | b'\n')).count();
                            let raw = &b[b0..];
                            go = g(key_bytes(raw), raw);
                            go
                        });
                    }
                })
            };
            let mut k = 0;
            let mut same = true;
            seg(&mut |key, _| {
                same = whole.get(k) == Some(&key);
                k += 1;
                same
            })?;
            if same && k == whole.len() {
                drop(whole);
                return seg(f);
            }
        }
    }
    let src = expand_gp(src)?;
    // (scanned as UTF-8 bytes, keyed by them without their leading white space: each block
    // becomes characters only where it is parsed)
    sp_blocks_each(src.as_bytes(), &mut |b: Vec<u8>| {
        let b0 = b.iter().take_while(|c| matches!(c, b' ' | b'\t' | b'\r' | b'\n')).count();
        let raw = &b[b0..];
        f(key_bytes(raw), raw)
    });
    Ok(())
}

// ---------------------------------------------------------------- smem clauses

#[derive(Clone, Debug, PartialEq)]
pub enum AddRef {
    Var(String),
    Lti(u64),
    Alias(String),
    Const(Sym),
}

#[derive(Clone, Debug, PartialEq)]
pub struct AddClause {
    pub id: AddRef,
    pub augs: Vec<(AddRef, Sym, AddRef)>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum CliVal {
    Any,
    Const(Sym),
    Lti(u64),
    Alias(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum SMemOp {
    Add(Vec<AddClause>),
    Remove(CliVal, Vec<(Sym, Vec<CliVal>)>),
    Query(Vec<(Sym, CliVal, bool)>),
    Clear,
    Backup(String),
    Init,
}

fn all_digits_nonempty(s: &str) -> bool {
    !s.is_empty() && s.chars().all(is_digit)
}

fn add_ref(p: &mut P) -> R<AddRef> {
    match p.next()? {
        Tok::Var(v) => Ok(AddRef::Var(v.to_string())),
        Tok::Op(o) if o == "@" => match p.next()? {
            Tok::Sym(n) => Ok(if all_digits_nonempty(&n) { AddRef::Lti(lean::to_nat_bang(&n)) } else { AddRef::Alias(n.to_string()) }),
            t => Err(format!("bad LTI reference {}", repr_tok(&t))),
        },
        Tok::Sym(s) => {
            if let Some(r) = s.strip_prefix('@') {
                return Ok(AddRef::Lti(lean::to_nat_bang(r)));
            }
            let cs: Vec<char> = s.chars().collect();
            if let Some((c, r)) = cs.split_first() {
                if is_alpha(*c) && !r.is_empty() && r.iter().all(|x| is_digit(*x)) {
                    return Ok(AddRef::Const(Sym::Str(IStr::from(s))));
                }
            }
            Ok(AddRef::Const(const_of(&s)))
        }
        Tok::Quoted(s) => Ok(AddRef::Const(Sym::Str(IStr::from(s)))),
        t => Err(format!("bad value {}", repr_tok(&t))),
    }
}

fn add_attr(p: &mut P) -> R<Sym> {
    match p.next()? {
        Tok::Sym(s) => Ok(const_of(&s)),
        Tok::Quoted(s) => Ok(Sym::Str(IStr::from(s))),
        t => Err(format!("bad attribute {}", repr_tok(&t))),
    }
}

fn parse_add_clause(p: &mut P) -> R<AddClause> {
    p.expect(&Tok::Lp)?;
    let idr = add_ref(p)?;
    let mut acc: Vec<(AddRef, Sym, AddRef)> = Vec::new();
    let mut k: usize = 1;
    loop {
        match p.peek() {
            Some(Tok::Rp) => {
                p.advance();
                if p.peek_is(&Tok::Caret) {
                    continue;
                }
                return Ok(AddClause { id: idr, augs: acc });
            }
            Some(Tok::Caret) => {
                p.advance();
                let mut a = add_attr(p)?;
                let mut par = idr.clone();
                while p.peek_is(&Tok::Dot) {
                    p.advance();
                    let a2 = add_attr(p)?;
                    let pos = p.pos;
                    let first: String = a.to_soar().chars().take(1).collect();
                    let mid = AddRef::Var(format!("<{}#{}.{}>", first, k + 1, pos));
                    acc.push((par.clone(), a.clone(), mid.clone()));
                    par = mid;
                    a = a2;
                    k += 1;
                }
                loop {
                    match p.peek() {
                        Some(Tok::Caret) | Some(Tok::Rp) => break,
                        Some(Tok::Lp) => {
                            p.advance();
                            p.next()?;
                            p.expect(&Tok::Rp)?;
                        }
                        _ => {
                            let v = add_ref(p)?;
                            acc.push((par.clone(), a.clone(), v));
                        }
                    }
                }
            }
            Some(t) => return Err(format!("bad smem --add clause at {}", repr_opt_tok(Some(t)))),
            None => return Err(format!("bad smem --add clause at {}", repr_opt_tok(None))),
        }
    }
}

/// Lean's `repr` of an `Option Tok`.
pub fn repr_opt_tok(t: Option<&Tok>) -> String {
    match t {
        None => "none".into(),
        Some(t) => {
            let flat = repr_tok_flat(t);
            let _ = flat;
            format!("some ({})", repr_tok_in(t, 120 - 7))
        }
    }
}

/// The `@` markers `smem --add` prints: one per identifier `LTM_to_DB` stores, each clause's
/// and each dot-path intermediate's.
pub fn add_marks(cls: &[AddClause]) -> String {
    let mids: usize = cls.iter().map(|c| c.augs.iter().filter(|(_, _, v)| matches!(v, AddRef::Var(n) if n.contains('#'))).count()).sum();
    "@".repeat(cls.len() + mids)
}

pub fn add_clauses(p: &mut P) -> R<Vec<AddClause>> {
    let mut acc = Vec::new();
    while p.peek_is(&Tok::Lp) {
        acc.push(parse_add_clause(p)?);
    }
    Ok(acc)
}

fn cli_val(p: &mut P) -> R<CliVal> {
    match p.next()? {
        Tok::Var(_) => Ok(CliVal::Any),
        Tok::Op(o) if o == "@" => match p.next()? {
            Tok::Sym(n) => Ok(if all_digits_nonempty(&n) { CliVal::Lti(lean::to_nat_bang(&n)) } else { CliVal::Alias(n.to_string()) }),
            t => Err(format!("bad LTI reference {}", repr_tok(&t))),
        },
        Tok::Sym(s) => {
            if let Some(n) = s.strip_prefix('@') {
                Ok(if all_digits_nonempty(n) { CliVal::Lti(lean::to_nat_bang(n)) } else { CliVal::Alias(n.to_string()) })
            } else {
                Ok(CliVal::Const(const_of(&s)))
            }
        }
        Tok::Quoted(s) => Ok(CliVal::Const(Sym::Str(IStr::from(s)))),
        t => Err(format!("bad value {}", repr_tok(&t))),
    }
}

pub fn remove_clause(p: &mut P) -> R<(CliVal, Vec<(Sym, Vec<CliVal>)>)> {
    if p.peek_is(&Tok::Lp) {
        p.advance();
    }
    let r = cli_val(p)?;
    let mut acc = Vec::new();
    while p.peek_is(&Tok::Caret) {
        p.advance();
        let a = add_attr(p)?;
        let mut vs = Vec::new();
        loop {
            match p.peek() {
                Some(Tok::Caret) | Some(Tok::Rp) | None => break,
                _ => vs.push(cli_val(p)?),
            }
        }
        acc.push((a, vs));
    }
    p.expect(&Tok::Rp)?;
    Ok((r, acc))
}

pub fn query_clauses(p: &mut P) -> R<Vec<(Sym, CliVal, bool)>> {
    let mut acc = Vec::new();
    while p.peek_is(&Tok::Lp) {
        p.advance();
        p.next()?;
        loop {
            match p.peek() {
                Some(Tok::Op(o)) if *o == "-" => {
                    p.advance();
                    p.expect(&Tok::Caret)?;
                    let a = add_attr(p)?;
                    let v = cli_val(p)?;
                    acc.push((a, v, false));
                }
                Some(Tok::Caret) => {
                    p.advance();
                    let a = add_attr(p)?;
                    loop {
                        match p.peek() {
                            Some(Tok::Caret) | Some(Tok::Rp) | None => break,
                            Some(Tok::Op(o)) if *o == "-" => break,
                            _ => {
                                let v = cli_val(p)?;
                                acc.push((a.clone(), v, true));
                            }
                        }
                    }
                }
                _ => break,
            }
        }
        p.expect(&Tok::Rp)?;
    }
    Ok(acc)
}

#[cfg(test)]
mod brace_scan_tests {
    /// The character-by-character `brace_scan` this file had before the run-copying one.
    fn brace_scan_ref(xs: &[char], start: usize) -> (Vec<char>, usize) {
        let mut out = Vec::new();
        let mut depth = 0usize;
        let mut i = start;
        let n = xs.len();
        while i < n {
            let c = xs[i];
            match c {
                '|' => {
                    out.push('|');
                    i += 1;
                    loop {
                        if i >= n {
                            return (out, n);
                        }
                        if xs[i] == '\\' && i + 1 < n {
                            out.push('\\');
                            out.push(xs[i + 1]);
                            i += 2;
                        } else if xs[i] == '|' {
                            out.push('|');
                            i += 1;
                            break;
                        } else {
                            out.push(xs[i]);
                            i += 1;
                        }
                    }
                }
                '"' => {
                    let mut k = 0;
                    while i + 1 + k < n && xs[i + 1 + k] != '"' {
                        k += 1;
                    }
                    out.push('"');
                    out.extend_from_slice(&xs[i + 1..i + 1 + k]);
                    out.push('"');
                    i = (i + 1 + k + 1).min(n);
                }
                '#' => {
                    while i < n && xs[i] != '\n' {
                        i += 1;
                    }
                }
                '{' => {
                    depth += 1;
                    out.push('{');
                    i += 1;
                }
                '}' => {
                    if depth == 0 {
                        return (out, i + 1);
                    }
                    depth -= 1;
                    out.push('}');
                    i += 1;
                }
                x => {
                    out.push(x);
                    i += 1;
                }
            }
        }
        (out, n)
    }

    #[test]
    fn brace_scan_matches_reference() {
        let alphabet: Vec<char> = "ab {}|\"#\\\n ".chars().collect();
        let mut seed = 12345u64;
        for _ in 0..200000 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let len = (seed >> 58) as usize;
            let mut s = Vec::with_capacity(len);
            let mut x = seed;
            for _ in 0..len {
                x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                s.push(alphabet[(x >> 33) as usize % alphabet.len()]);
            }
            for st in 0..=s.len().min(2) {
                assert_eq!(super::brace_scan(&s, st), brace_scan_ref(&s, st), "{:?} {}", s.iter().collect::<String>(), st);
            }
        }
    }
}
