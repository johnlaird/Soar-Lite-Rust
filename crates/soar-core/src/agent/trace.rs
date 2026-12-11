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
pub const TR_FIRE_DEFAULT: u32 = 256;
pub const TR_FIRE_JUST: u32 = 512;

/// The trace flag of a rule's firings and retractions: user rules, `:default` rules, or
/// justifications.
pub fn fire_flag(name: &str) -> u32 {
    if name.starts_with("justification-") {
        TR_FIRE_JUST
    } else if crate::parse::prod_meta(name).default {
        TR_FIRE_DEFAULT
    } else {
        TR_FIRINGS
    }
}

/// A part of a trace line: literal text, a symbol (printed as Soar prints it), a newline
/// unless at the start of a line (`%e`), or a production name.
#[derive(Clone, Debug, PartialEq)]
pub enum TP {
    L(String),
    S(Sym),
    Fresh,
    Prod(String),
    /// A learned rule printed whole (`print_production`), by name.
    FullProd(String),
    /// The XML trace (`xml_begin_tag`, `xml_end_tag`, `xml_att_val`): begin a tag, end it, an
    /// attribute with a literal value, with a symbol (rereadable), with the text of parts, or
    /// with a production's name.
    XB(&'static str),
    XE,
    XA(&'static str, String),
    XS(&'static str, Sym),
    XT(&'static str, Vec<TP>),
    XP(&'static str, String),
}

/// `xml_object(wme)`: `<wme tag id attr value valtype [preference]>`.
pub fn wme_xml(w: &Wme, tt: Option<u64>) -> Vec<TP> {
    let mut v = vec![TP::XB("wme")];
    if let Some(t) = tt {
        v.push(TP::XA("tag", t.to_string()));
    }
    v.push(TP::XS("id", Sym::Id(w.id)));
    v.push(TP::XS("attr", w.attr.clone()));
    v.push(TP::XS("value", w.val.clone()));
    v.push(TP::XA("valtype", valtype(&w.val).into()));
    if w.acc {
        v.push(TP::XA("preference", "+".into()));
    }
    v.push(TP::XE);
    v
}

/// `symbol_type_to_string`.
pub fn valtype(s: &Sym) -> &'static str {
    match s {
        Sym::Id(_) => "id",
        Sym::Int(_) => "int",
        Sym::Float(_) => "double",
        _ => "string",
    }
}

/// `xml_object(tag, "string", text)`: a warning, message, error or verbose line.
pub fn xml_string(tag: &'static str, text: &str) -> Vec<TP> {
    vec![TP::XB(tag), TP::XA("string", text.to_string()), TP::XE]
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
    v.extend(wme_xml(w, Some(tt)));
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

    /// `trace_firings_of_inst`: the rule's kind is traced, or the rule is watched
    /// (`production watch`).
    pub fn fire_on(&self, name: &str) -> bool {
        self.tr_on(fire_flag(name)) || self.pwatch.contains(name)
    }

    pub fn tr(&mut self, f: u32, parts: Vec<TP>) {
        if self.tflags & f != 0 {
            self.events.push(Ev::Tr(parts));
        }
    }

    pub fn tr_text(&mut self, f: u32, s: &str) {
        self.tr(f, vec![l(s)]);
    }

    /// `print_phase`: a phase header and `<phase name [status="end"]>`.
    pub fn tr_phase(&mut self, s: &str, name: &str, end: bool) {
        let mut v = vec![l(s), TP::XB("phase"), TP::XA("name", name.into())];
        if end {
            v.push(TP::XA("status", "end".into()));
        }
        v.push(TP::XE);
        self.tr(TR_PHASES, v);
    }

    /// `do_preference_phase`'s line for the application phase, with
    /// `<subphase name="firingprods" firing_type level_num>`.
    pub fn tr_fireprods(&mut self, t: &str, h: u64) {
        let v = vec![
            TP::XB("subphase"),
            TP::XA("name", "firingprods".into()),
            TP::L(format!("\t--- Firing Productions ({}) For State At Depth {} ---\n", t, h)),
            TP::XA("firing_type", t.into()),
            TP::XA("level_num", h.to_string()),
            TP::XE,
        ];
        self.tr(TR_PHASES, v);
    }

    /// `do_working_memory_phase`'s line for the application phase, with
    /// `<subphase name="changingwm" firing_type>`.
    pub fn tr_changewm(&mut self, t: &str) {
        let v = vec![
            TP::XB("subphase"),
            TP::XA("name", "changingwm".into()),
            TP::L(format!("\t--- Change Working Memory ({}) ---\n", t)),
            TP::XA("firing_type", t.into()),
            TP::XE,
        ];
        self.tr(TR_PHASES, v);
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
        v.extend(self.pref_xml(p));
        v.push(l(" ("));
        v.push(TP::Prod(self.inst_name(p.inst)));
        v.push(l(")\n"));
        v
    }

    /// `print_preference`'s XML: `<preference id attr value pref_type [referent] [o_supported]>`.
    pub fn pref_xml(&self, p: &PRec) -> Vec<TP> {
        let mut v = vec![TP::XB("preference"), TP::XS("id", Sym::Id(p.id)), TP::XS("attr", p.attr.clone()), TP::XS("value", p.val.clone())];
        v.push(TP::XA("pref_type", pref_char(p.kind).to_string()));
        match p.kind {
            PrefKind::Better | PrefKind::Worse | PrefKind::BinaryIndiff => {
                if let Some(r) = &p.r#ref {
                    v.push(TP::XS("referent", r.clone()));
                }
            }
            PrefKind::NumericIndiff => {
                if let Some(r) = &p.num {
                    v.push(TP::XS("referent", r.clone()));
                }
            }
            _ => {}
        }
        if p.osup {
            v.push(TP::XA("o_supported", ":O".into()));
        }
        v.push(TP::XE);
        v
    }

    /// A timetag as Soar numbers it: the top state's architecture elements are the first
    /// thirteen, in the order Soar makes them (the model numbers them its own way, and only
    /// once the agent first runs).
    pub fn soar_tt(&self, w: &Wme, t: u64) -> u64 {
        if t > 13 || w.acc || !self.arch.contains(w) {
            return t;
        }
        let a = match &w.attr {
            Sym::Str(a) => a.as_str(),
            _ => return t,
        };
        match (w.id, a) {
            (1, "type") => 1,
            (1, "superstate") => 2,
            (1, "reward-link") => 3,
            (1, "epmem") => 4,
            (5, "command") => 5,
            (5, "result") => 6,
            (5, "present-id") => 7,
            (1, "smem") => 8,
            (8, "command") => 9,
            (8, "result") => 10,
            (1, "io") => 11,
            (2, "input-link") => 12,
            (2, "output-link") => 13,
            _ => t,
        }
    }

    /// A preference as a traced firing lists it (`%e ` and `print_preference`).
    pub fn pref_line(&self, p: &PRec) -> Vec<TP> {
        let mut v = self.pref_parts(" ", p);
        v.truncate(v.len() - 3);
        v.push(l("\n"));
        v
    }

    /// A traced firing's matched elements (`print_instantiation_with_wmes`) and ` -->`.
    pub fn tr_conds(&mut self, ord: Option<Vec<(Option<usize>, crate::syntax::Cond)>>, key: &[u64], retracting: bool) {
        // (the instantiation's conditions are in the order Soar reordered them to)
        let tts: Vec<u64> = match ord {
            Some(o) => o.iter().filter_map(|(i, _)| i.and_then(|i| key.get(i).copied())).collect(),
            None => key.to_vec(),
        };
        let mut v = vec![];
        for t in tts.iter().filter(|t| **t != 0) {
            let w = self.rete.wm.get(t).cloned();
            let st = match &w {
                Some(w) => self.soar_tt(w, *t),
                None => *t,
            };
            let tag_only = vec![TP::XB("wme"), TP::XA("tag", st.to_string()), TP::XE];
            if self.twme == 1 {
                v.push(TP::L(format!(" {}", st)));
                v.extend(tag_only);
            } else {
                match w {
                    Some(w) if !retracting && self.id_level(w.id) > 1 => {
                        v.push(l(" "));
                        v.extend(wme_parts(&w, st));
                    }
                    _ => {
                        v.push(TP::L(format!("WME with time tag {}\n", st)));
                        v.extend(tag_only);
                    }
                }
            }
        }
        // (the end of `<production>` and of `<firing_production>` / `<retracting_production>`)
        v.push(TP::XE);
        v.push(TP::XE);
        v.push(l(" -->\n"));
        v.extend([TP::XB("actionsidemarker"), TP::XE]);
        self.events.push(Ev::Tr(v));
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

    /// `passes_wme_filtering`: a change is traced only if every filter for its kind matches it.
    pub fn wme_passes(&self, w: &Wme, add: bool) -> bool {
        let m = |f: &Sym, x: &Sym| matches!(f, Sym::Str(s) if s == "*") || f == x;
        self.wme_filters.iter().all(|(i, a, v, ad, rm, _)| !(if add { *ad } else { *rm }) || m(i, &Sym::Id(w.id)) && m(a, &w.attr) && m(v, &w.val))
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
            if !self.wme_passes(w, true) {
                continue;
            }
            let mut v = vec![l("=>WM: "), TP::XB("adding_wme")];
            v.extend(wme_parts(w, t));
            v.push(TP::XE);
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
            if !self.wme_passes(w, false) {
                continue;
            }
            let mut v = vec![l("<=WM: "), TP::XB("removing_wme")];
            v.extend(wme_parts(w, t));
            v.push(TP::XE);
            self.events.push(Ev::Tr(v));
        }
    }

    /// The held-back `<=WM:` lines of the nil-goal retraction cycle.
    pub fn tr_nil_wm(&mut self) {
        self.nil_defer.clear();
        for (w, t) in std::mem::take(&mut self.nil_wm) {
            if !self.wme_passes(&w, false) {
                continue;
            }
            let mut v = vec![l("<=WM: "), TP::XB("removing_wme")];
            v.extend(wme_parts(&w, t));
            v.push(TP::XE);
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
        // (`gds_invalid_so_remove_goal`: `<verbose>` around the first element)
        v.extend([TP::XB("verbose"), TP::XT("string", vec![l("Removing state "), gid.clone(), l(" because element in GDS changed. WME: ")])]);
        v.extend(wme_parts(w, t));
        v.push(TP::XE);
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
