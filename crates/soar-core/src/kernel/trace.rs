//! The run trace at Soar's print points (run_soar.cpp `print_phase`, decide.cpp's subphase
//! lines, instantiation.cpp's firing and retracting lines, preference.cpp's `+`/`-` lines,
//! print.cpp `print_wme`/`print_preference`/`print_instantiation_with_wmes`). Lines are kept
//! as the specification port's trace events (`crate::agent::Ev`), part by part with symbols,
//! so the command line renders them (names, columns, XML) as before.

use super::core::*;
use super::list::NIL;
use super::sym::Sym;
use crate::agent::trace::{l, valtype, TP, TR_CHUNKW, TR_FIRE_DEFAULT, TR_FIRE_JUST, TR_FIRINGS, TR_PHASES, TR_PREFS, TR_WATERFALL, TR_WMES};
use crate::agent::Ev;
use crate::sym::Sym as SSym;

/// `preference_to_char`.
pub fn pref_char(ty: u8) -> char {
    match ty {
        ACCEPTABLE => '+',
        REQUIRE => '!',
        REJECT => '-',
        PROHIBIT => '~',
        RECONSIDER => '@',
        UNARY_INDIFFERENT | BINARY_INDIFFERENT | NUMERIC_INDIFFERENT => '=',
        UNARY_PARALLEL | BINARY_PARALLEL => '&',
        BEST | BETTER => '>',
        WORST | WORSE => '<',
        _ => '?',
    }
}

// (bits 17, 19, 20: RL, WMA and epmem traces; see rl.rs, wma.rs, epmem.rs)
/// Context-decision trace (`trace --decisions`), kept beside the spec's flags.
pub const TR_DECISIONS: u32 = 1 << 16;
/// Firings of Soar-RL templates (`trace --template`).
pub const TR_FIRE_TEMPLATES: u32 = 1 << 18;
/// Firings of chunks (`trace --chunks`).
pub const TR_FIRE_CHUNKS: u32 = 1 << 22;
/// `trace --learning print`: the names of learned rules (chunk and justification names).
pub const TR_LEARN_NAMES: u32 = 1 << 23;
/// `trace --learning fullprint`: the learned rules themselves.
pub const TR_LEARN_FULL: u32 = 1 << 24;

impl Kernel {
    /// The values of `id ^attr` as `%v[attr]` prints them (space separated), if any.
    fn tr_values(&self, id: Sym, attr: Sym) -> Option<String> {
        let vs: Vec<String> = self
            .id_wmes(id)
            .into_iter()
            .filter(|&w| self.wmes.get(w).attr == attr)
            .map(|w| self.syms.sym(self.wmes.get(w).val).to_soar())
            .collect();
        if vs.is_empty() {
            None
        } else {
            Some(vs.join(" "))
        }
    }

    /// `print_lowest_slot_in_context_stack` (run_soar.cpp, after each decision and at
    /// `init_agent_memory`), as the spec's `Ev::Op` / `Ev::State`.
    pub fn tr_decision(&mut self) {
        if !self.tr_on(TR_DECISIONS) {
            return;
        }
        let g = self.bottom_goal;
        if g == NIL {
            return;
        }
        let dc = self.d_cycle_count;
        let level = self.idd(g).level.max(0) as u64;
        let os = self.idd(g).operator_slot;
        let ow = if os != NIL { self.slots.get(os).wmes.first } else { NIL };
        if ow != NIL {
            let o = self.wmes.get(ow).val;
            let name = match self.tr_values(o, self.pre.name) {
                Some(n) => n,
                None if self.is_id(o) => format!("#{}", self.idd(o).gnum),
                None => self.syms.sym(o).to_soar(),
            };
            let op = self.ssym(o);
            self.events.push(Ev::Op { dc, level, op, name });
        } else {
            let what = match (self.tr_values(g, self.pre.attribute), self.tr_values(g, self.pre.impasse)) {
                (Some(a), Some(i)) => format!("{} {}", a, i),
                _ => String::new(),
            };
            let id = self.idd(g).gnum;
            self.events.push(Ev::State { dc, level, id, what });
        }
    }

    #[inline]
    pub fn tr_on(&self, f: u32) -> bool {
        self.tflags & f != 0
    }

    /// A kernel symbol as the trace keeps it.
    pub fn ssym(&self, s: Sym) -> SSym {
        self.syms.sym(s).clone()
    }

    pub fn tr_push(&mut self, f: u32, parts: Vec<TP>) {
        if self.tflags & f != 0 {
            self.events.push(Ev::Tr(parts));
        }
    }

    /// `print_phase`.
    pub fn tr_phase(&mut self, s: &str, name: &str, end: bool) {
        if !self.tr_on(TR_PHASES) {
            return;
        }
        let mut v = vec![l(s), TP::XB("phase"), TP::XA("name", name.into())];
        if end {
            v.push(TP::XA("status", "end".into()));
        }
        v.push(TP::XE);
        self.tr_push(TR_PHASES, v);
    }

    /// `do_preference_phase`'s `--- Firing Productions (PE|IE) For State At Depth N ---`.
    pub fn tr_fireprods(&mut self) {
        if !self.tr_on(TR_PHASES) || self.current_phase != Phase::Apply {
            return;
        }
        let t = if self.firing_type == PE_PRODS { "PE" } else { "IE" };
        let h = self.active_level;
        let v = vec![
            TP::XB("subphase"),
            TP::XA("name", "firingprods".into()),
            TP::L(format!("\t--- Firing Productions ({}) For State At Depth {} ---\n", t, h)),
            TP::XA("firing_type", t.into()),
            TP::XA("level_num", h.to_string()),
            TP::XE,
        ];
        self.tr_push(TR_PHASES, v);
    }

    /// `do_working_memory_phase`'s `--- Change Working Memory (PE|IE) ---`.
    pub fn tr_changewm(&mut self) {
        if !self.tr_on(TR_PHASES) || self.current_phase != Phase::Apply {
            return;
        }
        let t = if self.firing_type == PE_PRODS { "PE" } else { "IE" };
        let v = vec![
            TP::XB("subphase"),
            TP::XA("name", "changingwm".into()),
            TP::L(format!("\t--- Change Working Memory ({}) ---\n", t)),
            TP::XA("firing_type", t.into()),
            TP::XE,
        ];
        self.tr_push(TR_PHASES, v);
    }

    /// The waterfall trace's `--- Inner Elaboration Phase, active level N goal G ---`.
    pub fn tr_inner(&mut self) {
        if !self.tr_on(TR_WATERFALL) {
            return;
        }
        // (`%y` prints a missing symbol as `#`)
        let g = if self.active_goal == NIL { l("#") } else { TP::S(self.ssym(self.active_goal)) };
        let v = vec![TP::L(format!("\n--- Inner Elaboration Phase, active level {} goal ", self.active_level)), g, l(" ---\n")];
        self.tr_push(TR_WATERFALL, v);
    }

    /// `shouldCreateInstantiation`'s waterfall abort line.
    pub fn tr_waterfall_abort(&mut self, sym: u32) {
        if !self.tr_on(TR_WATERFALL) {
            return;
        }
        let v = vec![
            l("*** Waterfall: aborting firing because ("),
            TP::S(self.ssym(sym)),
            TP::L(format!(" * *) level {} is on or higher (lower int) than change level {}\n", self.level(sym), self.change_level)),
        ];
        self.tr_push(TR_WATERFALL, v);
    }

    /// `ebc_error_no_conditions` feedback and the firing that led to it.
    pub fn tr_no_conditions(&mut self, inst: u32) {
        if !self.tr_on(TR_CHUNKW) {
            return;
        }
        let v = vec![
            l("\nWarning: Soar has created a chunk or justification with no conditions.  Ignoring.\n\n         Any results created will lose support when the sub-state disappears.\n         To avoid this issue, the problem-solving in the sub-state must\n         positively test at least one item in the super-state.\n"),
            l("\nRule firing that led to invalid chunk: "),
            TP::Prod(self.inst_name(inst)),
            l("\n"),
        ];
        self.tr_push(TR_CHUNKW, v);
    }

    /// `xml_object(wme)`.
    fn wme_xml(&self, w: u32, tt: bool) -> Vec<TP> {
        let x = self.wmes.get(w);
        let mut v = vec![TP::XB("wme")];
        if tt {
            v.push(TP::XA("tag", x.tt.to_string()));
        }
        let val = self.ssym(x.val);
        let vt = valtype(&val);
        v.extend([TP::XS("id", self.ssym(x.id)), TP::XS("attr", self.ssym(x.attr)), TP::XS("value", val), TP::XA("valtype", vt.into())]);
        if x.acc {
            v.push(TP::XA("preference", "+".into()));
        }
        v.push(TP::XE);
        v
    }

    /// `print_wme`: `(tt: id ^attr value [+])` and a newline.
    pub fn wme_parts(&self, w: u32) -> Vec<TP> {
        let x = self.wmes.get(w);
        let mut v = vec![TP::L(format!("({}: ", x.tt)), TP::S(self.ssym(x.id)), l(" ^"), TP::S(self.ssym(x.attr)), l(" "), TP::S(self.ssym(x.val))];
        if let Some(a) = self.wma_wme_suffix(w) {
            v.push(TP::L(a));
        }
        if x.acc {
            v.push(l(" +"));
        }
        v.push(l(")\n"));
        v.extend(self.wme_xml(w, true));
        v
    }

    /// The name an instantiation prints with (`inst->prod_name`).
    pub fn inst_name(&self, inst: u32) -> String {
        let p = self.insts.get(inst).prod;
        if p == NIL {
            "Memory System Recall".into()
        } else {
            self.prods[p as usize].name.clone()
        }
    }

    /// `print_preference` (without the line feed) and its XML.
    pub fn pref_parts(&self, p: u32) -> Vec<TP> {
        let x = self.prefs.get(p);
        let c = pref_char(x.ty);
        let mut v = vec![l("("), TP::S(self.ssym(x.id)), l(" ^"), TP::S(self.ssym(x.attr)), l(" "), TP::S(self.ssym(x.value)), l(" "), TP::L(c.to_string())];
        let binary = pref_is_binary(x.ty);
        if binary {
            v.push(l(" "));
            v.push(TP::S(self.ssym(x.referent)));
        }
        if x.o_supported {
            v.push(l("  :O "));
        }
        if x.level > TOP_GOAL_LEVEL {
            v.push(TP::L(format!(") [level {}]", x.level)));
        } else {
            v.push(l(")"));
        }
        v.extend([TP::XB("preference"), TP::XS("id", self.ssym(x.id)), TP::XS("attr", self.ssym(x.attr)), TP::XS("value", self.ssym(x.value))]);
        v.push(TP::XA("pref_type", c.to_string()));
        if binary {
            v.push(TP::XS("referent", self.ssym(x.referent)));
        }
        if x.o_supported {
            v.push(TP::XA("o_supported", ":O".into()));
        }
        v.push(TP::XE);
        v
    }

    /// preference.cpp's `%e+ ` / `%e- ` lines.
    pub fn tr_pref(&mut self, sign: &str, p: u32) {
        if !self.tr_on(TR_PREFS) {
            return;
        }
        let mut v = vec![TP::Fresh, l(sign)];
        v.extend(self.pref_parts(p));
        let inst = self.prefs.get(p).inst;
        v.push(l(" ("));
        v.push(TP::Prod(self.inst_name(inst)));
        v.push(l(")\n"));
        self.events.push(Ev::Tr(v));
    }

    /// `trace_firings_of_inst`.
    pub fn trace_firings_of(&self, inst: u32) -> bool {
        let p = self.insts.get(inst).prod;
        if p == NIL {
            return false;
        }
        let pr = &self.prods[p as usize];
        let f = match pr.ty {
            ProdType::User => TR_FIRINGS,
            ProdType::Default => TR_FIRE_DEFAULT,
            ProdType::Justification => TR_FIRE_JUST,
            ProdType::Template => TR_FIRE_TEMPLATES,
            ProdType::Chunk => TR_FIRE_CHUNKS,
        };
        self.tr_on(f) || pr.trace_firings
    }

    /// `Firing ` / `Retracting ` and `print_instantiation_with_wmes`.
    fn inst_with_wmes(&self, inst: u32, retracting: bool) -> Vec<TP> {
        let (head, tag) = if retracting { ("\nRetracting ", "retracting_production") } else { ("\nFiring ", "firing_production") };
        let name = self.inst_name(inst);
        let mut v = vec![l(head), TP::XB(tag), TP::XB("production"), TP::XP("prodname", name.clone()), TP::Prod(name), l("\n")];
        if self.twme != 0 {
            for c in &self.insts.get(inst).conds {
                if c.kind != 0 || c.w == NIL {
                    continue;
                }
                let tt = self.wmes.get(c.w).tt;
                let tag_only = vec![TP::XB("wme"), TP::XA("tag", tt.to_string()), TP::XE];
                if self.twme == 1 {
                    v.push(TP::L(format!(" {}", tt)));
                    v.extend(tag_only);
                } else if !retracting && c.level > TOP_GOAL_LEVEL {
                    v.push(l(" "));
                    v.extend(self.wme_parts(c.w));
                } else {
                    v.push(TP::L(format!("WME with time tag {}\n", tt)));
                    v.extend(tag_only);
                }
            }
            v.push(TP::XE);
            v.push(TP::XE);
            v.push(l(" -->\n"));
            v.extend([TP::XB("actionsidemarker"), TP::XE]);
        } else {
            v.push(TP::XE);
            v.push(TP::XE);
            if retracting {
                v.extend([TP::XB("actionsidemarker"), TP::XE]);
            }
        }
        v
    }

    /// create_instantiation's `Firing ...` through ` -->`.
    pub fn tr_firing_start(&mut self, inst: u32) {
        if self.trace_firings_of(inst) {
            let v = self.inst_with_wmes(inst, false);
            self.events.push(Ev::Tr(v));
        }
    }

    /// create_instantiation's preference lines after the arrow.
    pub fn tr_firing_prefs(&mut self, inst: u32) {
        if self.twme == 0 || !self.trace_firings_of(inst) {
            return;
        }
        for p in self.inst_prefs(inst) {
            self.tr_pref_line(p);
        }
    }

    /// `%e ` and `print_preference` with a line feed.
    fn tr_pref_line(&mut self, p: u32) {
        let mut v = vec![TP::Fresh, l(" ")];
        v.extend(self.pref_parts(p));
        v.push(l("\n"));
        self.events.push(Ev::Tr(v));
    }

    /// retract_instantiation's `Retracting ...` (before its first retracted preference).
    pub fn tr_retracting(&mut self, inst: u32) {
        let v = self.inst_with_wmes(inst, true);
        self.events.push(Ev::Tr(v));
    }

    /// retract_instantiation's line for one retracted preference.
    pub fn tr_retracted_pref(&mut self, inst: u32, p: u32) {
        if self.twme != 0 && self.trace_firings_of(inst) {
            self.tr_pref_line(p);
        }
    }

    /// `passes_wme_filtering`.
    fn wme_passes(&self, w: u32, add: bool) -> bool {
        if self.wme_filters.is_empty() {
            return true;
        }
        let x = self.wmes.get(w);
        let (i, a, v) = (self.ssym(x.id), self.ssym(x.attr), self.ssym(x.val));
        let m = |f: &SSym, y: &SSym| matches!(f, SSym::Str(s) if s == "*") || f == y;
        self.wme_filters.iter().all(|(fi, fa, fv, ad, rm, _)| !(if add { *ad } else { *rm }) || m(fi, &i) && m(fa, &a) && m(fv, &v))
    }

    /// `Removing state S2 because ...` (`trace --consistency`).
    pub fn tr_state_removal(&mut self, g: Sym, why: &str) {
        if self.tr_on(crate::agent::trace::TR_CONSIST) {
            self.events.push(Ev::Tr(vec![l("Removing state "), TP::S(self.ssym(g)), l(why)]));
        }
    }

    /// `gds_invalid_so_remove_goal`'s trace lines (`trace --gds-state-removal`).
    pub fn tr_gds(&mut self, g: Sym, w: u32) {
        if !self.tr_on(crate::agent::trace::TR_GDS) {
            return;
        }
        let gid = TP::S(self.ssym(g));
        let mut v = vec![l("Removing state "), gid.clone(), l(" because element in GDS changed. WME: ")];
        v.extend([TP::XB("verbose"), TP::XT("string", vec![l("Removing state "), gid.clone(), l(" because element in GDS changed. WME: ")])]);
        v.extend(self.wme_parts(w));
        v.push(TP::XE);
        v.push(l("\n    REMOVING GOAL ["));
        v.push(gid);
        v.push(l("] due to change in GDS WME "));
        v.extend(self.wme_parts(w));
        self.events.push(Ev::Tr(v));
    }

    /// `filtered_print_wme_add` / `filtered_print_wme_remove`.
    pub fn tr_wme(&mut self, w: u32, add: bool) {
        if !self.tr_on(TR_WMES) || !self.wme_passes(w, add) {
            return;
        }
        let mut v = vec![l(if add { "=>WM: " } else { "<=WM: " }), TP::XB(if add { "adding_wme" } else { "removing_wme" })];
        v.extend(self.wme_parts(w));
        v.push(TP::XE);
        self.events.push(Ev::Tr(v));
    }
}
