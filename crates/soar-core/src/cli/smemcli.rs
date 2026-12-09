//! What `smem --remove` and `smem --query` print (Soar 9.6.6 `SMem_Manager::CLI_remove`,
//! `CLI_query` and `print_LTM`, through `cli_smem.cpp`). Their effect on the store is the
//! specification's (`SMemDB.cliRemove`, `cliQuery`); this works out the messages.

use crate::parse::CliVal;
use crate::smem::{CueEl, CueKind, LVal, SMemDB};
use crate::sym::Sym;

/// C++ `operator<<` on a double with `setprecision(p)` (`%.{p}g`).
pub fn gfmt(x: f64, p: usize) -> String {
    if x == 0.0 {
        return "0".into();
    }
    if !x.is_finite() {
        return if x.is_nan() { "nan".into() } else if x > 0.0 { "inf".into() } else { "-inf".into() };
    }
    let sci = format!("{:.*e}", p - 1, x);
    let (m, ex) = sci.split_once('e').unwrap();
    let e: i32 = ex.parse().unwrap();
    let trim = |t: &str| if t.contains('.') { t.trim_end_matches('0').trim_end_matches('.').to_string() } else { t.to_string() };
    if e < -4 || e >= p as i32 {
        format!("{}e{}{:02}", trim(m), if e < 0 { '-' } else { '+' }, e.abs())
    } else {
        trim(&format!("{:.*}", (p as i32 - 1 - e).max(0) as usize, x))
    }
}

fn const_str(c: &Sym) -> String {
    match c {
        Sym::Float(_) => gfmt(c.num().unwrap_or(0.0), 16),
        _ => c.to_soar(),
    }
}

impl SMemDB {
    /// `print_LTM`: `(@N ^attr v … [+act])`, attributes in string order, values in row order.
    pub fn print_ltm(&self, n: u64, act: f64) -> String {
        let mut augs: Vec<(String, Vec<String>)> = vec![];
        for (a, v) in self.expand(n) {
            let k = const_str(&a);
            let v = match v {
                LVal::Lti(m) => format!("@{}", m),
                LVal::Const(c) => const_str(&c),
            };
            match augs.iter_mut().find(|x| x.0 == k) {
                Some(x) => x.1.push(v),
                None => augs.push((k, vec![v])),
            }
        }
        augs.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
        let mut s = format!("(@{}", n);
        for (a, vs) in augs {
            s.push_str(" ^");
            s.push_str(&a);
            for v in vs {
                s.push(' ');
                s.push_str(&v);
            }
        }
        s.push_str(" [");
        if act >= 0.0 {
            s.push('+');
        }
        s.push_str(&format!("{:.3}", act));
        s.push_str("])\n");
        s
    }

    /// What `smem --remove` prints, before the removal is applied. `known` says whether a
    /// constant is in the agent's symbol table.
    pub fn remove_message(&self, r: &CliVal, attrs: &[(Sym, Vec<CliVal>)], known: &dyn Fn(&Sym) -> bool) -> Result<String, String> {
        let fail = |e: &str| Err(format!("Error while attempting removal.\n{}", e));
        let n = match self.cli_lti(r) {
            Some(n) if self.ltis.contains(&n) => n,
            _ => return fail("Error: No LTI found for that id.\n"),
        };
        let mut ch = self.expand(n);
        let mut err = String::new();
        // a constant is in the symbol table if a rule or the LTI's own retrieved
        // augmentations hold it (or it is one of the integers Soar makes at startup)
        let has = |ch: &[(Sym, LVal)], c: &Sym| {
            known(c)
                || ch.iter().any(|(a, v)| a == c || *v == LVal::Const(c.clone()))
                || matches!(c, Sym::Int(i) if (0..=100).contains(i))
        };
        for (a, vs) in attrs {
            if !has(&ch, a) {
                err.push_str("Error: Attribute was not found.\n");
                return fail(&err);
            }
            if vs.is_empty() {
                ch.retain(|x| x.0 != *a);
                continue;
            }
            for v in vs {
                let target = match v {
                    CliVal::Const(c) => {
                        if !has(&ch, c) {
                            // (the value is skipped; Soar complains only if more values follow)
                            if !std::ptr::eq(v, vs.last().unwrap()) {
                                err.push_str("Error: Attribute contained a value that could not be found.\n");
                                break;
                            }
                            continue;
                        }
                        LVal::Const(c.clone())
                    }
                    v => match self.cli_lti(v) {
                        Some(m) => LVal::Lti(m),
                        None => continue,
                    },
                };
                match ch.iter().position(|x| x.0 == *a && x.1 == target) {
                    Some(i) => {
                        ch.remove(i);
                    }
                    None => err.push_str("Error: Value does not exist on attribute.\n"),
                }
            }
        }
        Ok(format!("@\n{}\nSMem| Removal complete.\n", err))
    }

    /// What `smem --query {…} [N]` prints, after the query's own effect on the store.
    pub fn query_message(&self, els: &[(Sym, CliVal, bool)], limit: usize) -> Result<String, String> {
        for (_, v, _) in els {
            if let CliVal::Lti(_) | CliVal::Alias(_) = v {
                if !self.cli_lti(v).map(|m| self.ltis.contains(&m)).unwrap_or(false) {
                    return Err("Error while parsing query\nError: LTI was not found.\nError parsing clause #1.".into());
                }
            }
        }
        let known = |x: &Sym| self.syms.contains(x);
        let el = |a: &Sym, v: &CliVal, pos: bool| -> Option<CueEl> {
            match v {
                CliVal::Any => Some(CueEl { attr: a.clone(), kind: CueKind::Any, pos }),
                CliVal::Const(c) => Some(CueEl { attr: a.clone(), kind: CueKind::Const(c.clone()), pos }),
                v => self.cli_lti(v).map(|m| CueEl { attr: a.clone(), kind: CueKind::Lti(m), pos }),
            }
        };
        let mut all: Vec<CueEl> = vec![];
        let mut ok = true;
        for (a, v, pos) in els {
            match el(a, v, *pos) {
                Some(e) if known(a) && (!matches!(&e.kind, CueKind::Const(c) if !known(c))) => all.push(e),
                _ => {
                    if *pos {
                        ok = false;
                    }
                }
            }
        }
        let found = if ok { self.query_n(&all, &[], false, limit.max(1)) } else { vec![] };
        let mut s = String::new();
        for m in &found {
            s.push_str(&self.print_ltm(*m, 1.0));
        }
        if found.is_empty() {
            s.push_str("SMem| No results for query.");
        }
        Ok(format!("{}\nSMem| Query complete.\n", s))
    }
}
