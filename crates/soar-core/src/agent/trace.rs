//! Soar's run trace above level 1 (`trace` levels 2 to 5 and their flags): phase headers,
//! rule firings and retractions, working-memory changes and preferences, as Soar 9.6.6
//! prints them (`run_soar.cpp`, `decide.cpp`, `instantiation.cpp`, `preference.cpp`,
//! `consistency.cpp`, `print.cpp`). The agent records them as events; the command line prints
//! them with Soar's identifier names.

use super::{Ev, PRec, St};
use crate::sym::{Sym, Wme};
use crate::syntax::PrefKind;

pub const TR_PHASES: u32 = 1;
pub const TR_FIRINGS: u32 = 2;
pub const TR_WMES: u32 = 4;
pub const TR_PREFS: u32 = 8;
pub const TR_WATERFALL: u32 = 16;
pub const TR_CONSIST: u32 = 32;
pub const TR_GDS: u32 = 64;
pub const TR_CHUNKW: u32 = 128;

/// A part of a trace line: literal text, a symbol (printed as Soar prints it), a newline
/// unless at the start of a line (`%e`), or a production name.
#[derive(Clone, Debug, PartialEq)]
pub enum TP {
    L(String),
    S(Sym),
    Fresh,
    Prod(String),
}

pub fn l(s: &str) -> TP {
    TP::L(s.to_string())
}

/// `print_wme`: `(tt: id ^attr value [+])` and a newline.
pub fn wme_parts(w: &Wme, tt: u64) -> Vec<TP> {
    let mut v = vec![TP::L(format!("({}: ", tt)), TP::S(Sym::Id(w.id)), l(" ^"), TP::S(w.attr.clone()), l(" "), TP::S(w.val.clone())];
    if w.acc {
        v.push(l(" +"));
    }
    v.push(l(")\n"));
    v
}

pub fn pref_char(k: PrefKind) -> char {
    match k {
        PrefKind::Acceptable => '+',
        PrefKind::Reject => '-',
        PrefKind::Require => '!',
        PrefKind::Prohibit => '~',
        PrefKind::Best => '>',
        PrefKind::Worst => '<',
        PrefKind::Better => '>',
        PrefKind::Worse => '<',
        PrefKind::UnaryIndiff => '=',
        PrefKind::BinaryIndiff => '=',
        PrefKind::NumericIndiff => '=',
    }
}

impl St {
    pub fn tr_on(&self, f: u32) -> bool {
        self.tflags & f != 0
    }

    pub fn tr(&mut self, f: u32, parts: Vec<TP>) {
        if self.tflags & f != 0 {
            self.events.push(Ev::Tr(parts));
        }
    }

    pub fn tr_text(&mut self, f: u32, s: &str) {
        self.tr(f, vec![l(s)]);
    }

    /// The name of the instantiation that made a preference.
    pub fn inst_name(&self, iid: u64) -> String {
        match self.insts.iter().find(|i| i.iid == iid) {
            // (semantic memory's results: `|Memory System Recall|`)
            Some(i) if i.kind == super::InstKind::Memory => "Memory System Recall".into(),
            Some(i) => i.name.clone(),
            None => String::new(),
        }
    }

    /// `print_preference` with its sign and the production's name (`%e+ ` / `%e- `).
    pub fn pref_parts(&self, sign: &str, p: &PRec) -> Vec<TP> {
        let mut v = vec![TP::Fresh, l(sign), l("("), TP::S(Sym::Id(p.id)), l(" ^"), TP::S(p.attr.clone()), l(" "), TP::S(p.val.clone()), l(" ")];
        v.push(TP::L(pref_char(p.kind).to_string()));
        match p.kind {
            PrefKind::Better | PrefKind::Worse | PrefKind::BinaryIndiff => {
                if let Some(r) = &p.r#ref {
                    v.push(l(" "));
                    v.push(TP::S(r.clone()));
                }
            }
            PrefKind::NumericIndiff => {
                if let Some(r) = &p.num {
                    v.push(l(" "));
                    v.push(TP::S(r.clone()));
                }
            }
            _ => {}
        }
        if p.osup {
            v.push(l("  :O "));
        }
        if p.level > 1 {
            v.push(TP::L(format!(") [level {}]", p.level)));
        } else {
            v.push(l(")"));
        }
        v.push(l(" ("));
        v.push(TP::Prod(self.inst_name(p.inst)));
        v.push(l(")\n"));
        v
    }

    pub fn tr_prefs(&mut self, sign: &str, ps: &[PRec]) {
        if !self.tr_on(TR_PREFS) {
            return;
        }
        for p in ps {
            if self.tr_hidden.contains(&p.pid) {
                continue;
            }
            let v = self.pref_parts(sign, p);
            self.events.push(Ev::Tr(v));
        }
    }

    /// `=>WM:` / `<=WM:` lines for a working-memory phase.
    pub fn tr_wm(&mut self, adds: &[Wme], rems: &[Wme], pre_tt: &std::collections::HashMap<Wme, u64>) {
        if !self.tr_on(TR_WMES) {
            return;
        }
        let tm = self.tt_map();
        let mut a: Vec<(u64, &Wme)> = adds.iter().map(|w| (tm.get(w).copied().unwrap_or(0), w)).collect();
        a.sort_by(|x, y| y.0.cmp(&x.0));
        for (t, w) in a {
            let mut v = vec![l("=>WM: ")];
            v.extend(wme_parts(w, t));
            self.events.push(Ev::Tr(v));
        }
        // (with what those results kept linked)
        let mut held: std::collections::HashSet<u64> = std::collections::HashSet::new();
        if self.nil_first && !self.nil_defer.is_empty() {
            loop {
                let before = held.len();
                for w in rems {
                    let direct = !w.acc && self.nil_defer.iter().any(|(i, a, x)| *i == w.id && *a == w.attr && *x == w.val);
                    if direct || held.contains(&w.id) {
                        if let Sym::Id(v) = w.val {
                            held.insert(v);
                        }
                    }
                }
                if held.len() == before {
                    break;
                }
            }
        }
        for w in rems {
            let t = pre_tt.get(w).copied().unwrap_or(0);
            if self.nil_first && (held.contains(&w.id) || !w.acc && self.nil_defer.iter().any(|(i, a, x)| *i == w.id && *a == w.attr && *x == w.val)) {
                self.nil_wm.push((w.clone(), t));
                continue;
            }
            let mut v = vec![l("<=WM: ")];
            v.extend(wme_parts(w, t));
            self.events.push(Ev::Tr(v));
        }
    }

    /// The held-back `<=WM:` lines of the nil-goal retraction cycle.
    pub fn tr_nil_wm(&mut self) {
        self.nil_defer.clear();
        for (w, t) in std::mem::take(&mut self.nil_wm) {
            let mut v = vec![l("<=WM: ")];
            v.extend(wme_parts(&w, t));
            self.events.push(Ev::Tr(v));
        }
    }
}

impl St {
    /// Working memory before a removal outside a working-memory phase, for its `<=WM:` lines.
    pub fn tr_snap(&self) -> Option<(Vec<Wme>, std::collections::HashMap<Wme, u64>)> {
        if self.tr_on(TR_WMES) && !self.in_wmp {
            Some((self.wm(), self.tt_map()))
        } else {
            None
        }
    }

    pub fn tr_removed(&mut self, snap: Option<(Vec<Wme>, std::collections::HashMap<Wme, u64>)>) {
        let Some((w0, tm)) = snap else { return };
        let now: std::collections::HashSet<Wme> = self.wm().into_iter().collect();
        let gone: Vec<Wme> = w0.into_iter().filter(|w| !now.contains(w)).collect();
        self.tr_wm(&[], &gone, &tm);
    }

    /// `gds_invalid_so_remove_goal`'s trace lines.
    pub fn tr_gds(&mut self, g: u64, w: &Wme, t: u64) {
        let gid = TP::S(Sym::Id(g));
        let mut v = vec![l("Removing state "), gid.clone(), l(" because element in GDS changed. WME: ")];
        v.extend(wme_parts(w, t));
        v.push(l("\n    REMOVING GOAL ["));
        v.push(gid);
        v.push(l("] due to change in GDS WME "));
        v.extend(wme_parts(w, t));
        self.tr(TR_GDS, v);
    }

    pub fn goal_name(&self, n: u64) -> TP {
        TP::S(Sym::Id(n))
    }
}
