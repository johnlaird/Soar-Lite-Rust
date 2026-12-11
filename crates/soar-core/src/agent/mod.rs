//! The decision cycle (Lean `Soar/Cycle.lean`): the architecture state and its phases, without
//! the excluded features (episodic memory, reinforcement learning, working-memory activation,
//! chunking, SVS). Each function names the Lean definition it follows.
//!
//! The specification is written as pure functions on a state `St`; here they are methods on
//! `St` that change it in place. Lean lists keep their order as `Vec`s.

pub mod wm;
pub mod prefmem;
pub mod goals;
pub mod matchglue;
pub mod results;
pub mod wmphase;
pub mod elab;
pub mod decide;
pub mod smem;
pub mod trace;

use crate::config::ExploreCfg;
use crate::matching::Binding;
use crate::prefs::{Impasse, Pref};
use crate::rand::Mt;
use crate::rete::Net;
use crate::sym::{Sym, Wme};
use crate::syntax::*;
use std::collections::{HashMap, HashSet};

/// `Firing`: which kind of instantiations an elaboration cycle fires.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Firing {
    Ie,
    Pe,
}

/// `InstKind`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum InstKind {
    #[default]
    Rule,
    Justification,
    Chunk,
    Memory,
}

/// `Inst`: an instantiation.
#[derive(Clone, Debug)]
pub struct Inst {
    pub iid: u64,
    pub name: String,
    pub ws: Vec<Wme>,
    pub tts: Vec<u64>,
    pub level: u64,
    pub goal: u64,
    pub osup: bool,
    pub kind: InstKind,
    pub in_ms: bool,
    pub made: Vec<Wme>,
    pub prefs: Vec<Pref>,
    pub rems: Vec<Wme>,
    pub uid: String,
    pub rkey: Vec<u64>,
    pub negs: Vec<(Vec<Pat>, Binding)>,
    /// Its preferences in the order Soar lists them.
    pub pord: Vec<u64>,
}

impl Inst {
    pub fn new(name: String, ws: Vec<Wme>, level: u64) -> Inst {
        Inst {
            iid: 0,
            name,
            ws,
            tts: vec![],
            level,
            goal: 0,
            osup: false,
            kind: InstKind::Rule,
            in_ms: true,
            made: vec![],
            prefs: vec![],
            rems: vec![],
            uid: String::new(),
            rkey: vec![],
            negs: vec![],
            pord: vec![],
        }
    }
    /// `Inst.just`.
    pub fn just(&self) -> bool {
        self.kind == InstKind::Justification
    }
}

/// `PRec`: a preference in preference memory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PRec {
    pub pid: u64,
    pub id: u64,
    pub attr: Sym,
    pub val: Sym,
    pub kind: PrefKind,
    pub r#ref: Option<Sym>,
    pub num: Option<Sym>,
    pub osup: bool,
    pub inst: u64,
    pub level: u64,
    pub goal: u64,
    pub pass: u64,
    pub aseq: u64,
}

impl PRec {
    /// `PRec.toPref`.
    pub fn to_pref(&self) -> Pref {
        Pref { state: self.id, op: self.val.clone(), kind: self.kind, other: self.r#ref.clone(), num: self.num.clone() }
    }
    /// `PRec.linkIds`.
    pub fn link_ids(&self) -> Vec<u64> {
        let mut v = vec![];
        if let Sym::Id(n) = self.val {
            v.push(n);
        }
        if let Sym::Id(n) = self.attr {
            v.push(n);
        }
        if let Some(Sym::Id(r)) = self.r#ref {
            v.push(r);
        }
        v
    }
}

/// `WEnt`: an element made from preference memory, with its supporting preference.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WEnt {
    pub w: Wme,
    pub pref: u64,
}

/// `Goal`: a state in the goal stack (reinforcement-learning fields left out).
#[derive(Clone, Debug)]
pub struct Goal {
    pub id: u64,
    pub level: u64,
    pub impasse: Option<(Impasse, Sym, Vec<Sym>)>,
    pub gds: Vec<(Wme, u64)>,
    pub gds_made: bool,
    pub saved_ft: Option<Firing>,
}

impl Goal {
    pub fn new(id: u64, level: u64) -> Goal {
        Goal { id, level, impasse: None, gds: vec![], gds_made: false, saved_ft: None }
    }
}

/// `OrdEntry`: the condition orders of one rule.
#[derive(Clone, Debug)]
pub struct OrdEntry {
    pub conds: Vec<Cond>,
    pub multi: Vec<(String, u64)>,
    pub join: Vec<Cond>,
    pub sord: Vec<(usize, Pat)>,
    pub rord: Vec<(Option<usize>, Cond)>,
    pub rassign: Vec<Option<usize>>,
}

/// A decision-trace event for the command line (Soar's trace level 1): an operator selected,
/// or a state created for an impasse (or kept, with `wait-snc`).
#[derive(Clone, Debug, PartialEq)]
pub enum Ev {
    Op { dc: u64, level: u64, op: Sym, name: String },
    State { dc: u64, level: u64, id: u64, what: String },
    /// Text the agent prints: `write` output and kernel warnings, as Soar prints them.
    Text(String),
    /// Text printed whatever the trace settings.
    Always(String),
    /// What a `write` printed, value by value.
    Write(Vec<Sym>),
    /// A line of Soar's run trace above level 1 (phases, firings, working-memory changes,
    /// preferences), part by part.
    Tr(Vec<trace::TP>),
    /// `xml_invoke_callback`: the XML trace so far goes to its listeners.
    XFlush,
    /// XML trace elements whatever the trace settings (warnings, messages).
    Xml(Vec<trace::TP>),
}

/// Run statistics for the command line (`stats`, `production firing-counts`).
#[derive(Clone, Debug, Default)]
pub struct Stats {
    pub firings: u64,
    pub elab_cycles: u64,
    pub pe_cycles: u64,
    pub inner_cycles: u64,
    /// Working-memory size samples (Soar samples after each top-level phase call).
    pub wm_sum: u64,
    pub wm_samples: u64,
    pub wm_max: u64,
    pub per_prod: HashMap<String, u64>,
}

impl Stats {
    pub fn sample(&mut self, n: u64) {
        self.wm_sum += n;
        self.wm_samples += 1;
        self.wm_max = self.wm_max.max(n);
    }
}

/// `St`: the architecture state. Fields of the excluded features (RL, episodic memory, WMA,
/// chunking, SVS) are left out; they are inert when those features are off.
#[derive(Clone, Debug)]
pub struct St {
    pub arch: Vec<Wme>,
    pub input: Vec<Wme>,
    pub insts: Vec<Inst>,
    pub prefs: Vec<PRec>,
    pub slots: Vec<WEnt>,
    pub p_next: u64,
    pub i_next: u64,
    pub tt: Vec<(Wme, u64)>,
    pub t_next: u64,
    pub ctx_changed: Vec<u64>,
    pub ctx_top: Option<u64>,
    pub fresh: Vec<PRec>,
    pub goals: Vec<Goal>,
    pub next_id: u64,
    pub halted: bool,
    pub stopped: bool,
    pub out: Vec<String>,
    pub dc: u64,
    pub log: Vec<String>,
    pub hints: Vec<(u64, String)>,
    pub rng: Mt,
    pub pass_no: u64,
    pub max_elab: u64,
    pub firing: Firing,
    pub max_goal_depth: u64,
    pub wait_snc: bool,
    /// The state as it was when a `write` with a `(cmd ...)` fired, one per such firing, in
    /// event order: Soar runs the command during the firing, before working memory changes.
    pub cmd_snaps: Vec<St>,
    pub keep_top_oprefs: bool,
    pub mcs: u64,
    pub mcs_made: Vec<String>,
    pub explore: ExploreCfg,
    pub smem_on: bool,
    pub lti_of: Vec<(u64, u64)>,
    pub lti_pre: Vec<(u64, u64)>,
    pub lti_hold: Vec<Wme>,
    pub ever_linked: HashSet<u64>,
    pub letters: HashMap<u64, u64>,
    /// Soar's letters for identifiers the specification letters differently (printing only).
    pub name_letters: HashMap<u64, u64>,
    pub smem_meta: Vec<(u64, Vec<Wme>)>,
    pub smem_snap: Vec<((u64, bool), Vec<Wme>)>,
    pub slot_seq: Vec<(u64, Sym)>,
    pub elem_seq: Vec<(Wme, u64)>,
    pub wave_no: u64,
    pub verbose: bool,
    /// Soar's trace settings (`trace::TR_*`) for the run trace above level 1.
    pub tflags: u32,
    /// Timetags taken without adding an element (a command-line `smem --query`'s cue): not
    /// working-memory changes.
    pub tt_skipped: u64,
    /// The detail of a traced firing: none, timetags, or full elements (`trace -n/-t/-f`).
    pub twme: u8,
    /// (while set, removed preferences are not traced: the caller traced them)
    pub tr_mute: bool,
    /// (inside a working-memory phase, which traces its own removals)
    pub in_wmp: bool,
    /// Instantiations of removed states still to retract in Soar (`nil_goal_retractions`).
    pub nil_ret: bool,
    pub nil_first: bool,
    pub gds_removing: bool,
    /// (in the application phase, for the trace)
    pub tr_apply: bool,
    /// (waterfall trace lines, by how many firings come before them)
    pub tr_blocked: Vec<(usize, Vec<trace::TP>)>,
    pub just_no: u64,
    pub just_names: HashMap<String, String>,
    /// Results' substates analyzed (`chunk`'s "Substates analyzed"): justifications built or
    /// refused for having no conditions.
    pub just_tried: u64,
    /// Identifiers one smem retrieval made, in the order Soar makes them (printing only).
    pub name_batches: Vec<Vec<u64>>,
    /// Results a removed state took away, whose `<=WM:` lines Soar prints in its nil-goal
    /// retraction cycle, and those lines held back until then.
    pub nil_defer: Vec<(u64, crate::sym::Sym, crate::sym::Sym)>,
    pub nil_wm: Vec<(Wme, u64)>,
    /// Preferences Soar never adds (the clone of a result's o-reject), so never traces.
    pub tr_hidden: std::collections::HashSet<u64>,
    /// `wm watch` filters, newest first: (id, attr, value, adds, removes, printed pattern);
    /// `*` matches anything. An identifier from before `init-soar` is `Id(u64::MAX)`: Soar's
    /// filter keeps the old symbol, which no new element has.
    pub wme_filters: Vec<(crate::sym::Sym, crate::sym::Sym, crate::sym::Sym, bool, bool, String)>,
    /// The command line's per-rule settings (Soar keeps them on the production): `:interrupt`
    /// (and `production break`) with the count Soar keeps in the flag, `production watch`,
    /// and the multi-attribute declarations in force when the rule was loaded (only rules
    /// loaded after `production optimize-attribute` are reordered with it).
    pub int_prods: HashMap<String, u64>,
    pub int_seen: std::collections::HashSet<(String, Vec<u64>)>,
    pub pwatch: std::collections::HashSet<String>,
    pub pbreak: std::collections::HashSet<String>,
    /// Justifications excised with `production excise` (they retract in the next cycle).
    pub just_excised: std::collections::HashSet<String>,
    pub pmulti: HashMap<String, std::sync::Arc<Vec<(String, u64)>>>,
    /// Soar's `current_phase` (0 input … 4 output) for the interrupt message, and the reason
    /// printed when a phase ends with the agent stopped.
    pub cur_phase: u8,
    pub stop_reason: Option<String>,
    /// Where the last working-memory phase's trace began (the Rete matches before Soar
    /// prints the changes).
    pub wm_ev0: usize,
    /// Identifiers smem made for what it retrieved (Soar letters them `L`).
    pub smem_ids: std::collections::HashSet<u64>,
    /// The identifier each `deep-copy` copy was copied from (for its letter).
    pub copy_of: HashMap<u64, u64>,
    /// The command line samples working memory's size once per top-level step itself
    /// (`do_one_top_level_phase`), not once per phase.
    pub sample_off: bool,
    pub firings: Vec<String>,
    pub osk: Vec<(u64, Vec<String>, String)>,
    pub multi: Vec<(String, u64)>,
    pub op_pref: Vec<(u64, u64)>,
    pub op_uid: Vec<(u64, String)>,
    pub sym_rank: Vec<Sym>,
    pub sym_ix: crate::kernel::fx::FxMap<Sym, u64>,
    pub dc_levels: Vec<(u64, u64)>,
    pub lv: HashMap<u64, u64>,
    pub rete: Net,
    pub rete_on: bool,
    pub ord_cache: HashMap<String, OrdEntry>,
    pub mcache: HashMap<(String, Vec<u64>), Vec<(Binding, Vec<Wme>, bool)>>,
    pub check_match: bool,
    pub marks: Vec<(u64, Sym)>,
    pub cmarks: Vec<(u64, Sym)>,
    pub a_next: u64,
    pub push_rem: Vec<Wme>,
    pub smem: crate::smem::SMemDB,
    pub events: Vec<Ev>,
    pub stats: Stats,
    /// `decide select`: the operator to select at the next decision it is a candidate in.
    pub forced: Option<Sym>,
}

pub const TOP_IO: u64 = 2;
pub const INPUT_LINK: u64 = 3;
pub const OUTPUT_LINK: u64 = 4;

pub fn w(id: u64, attr: &str, val: Sym) -> Wme {
    Wme { id, attr: Sym::str(attr), val, acc: false, dup: 0 }
}

/// `stateLinks`.
pub fn state_links(s: u64, m: u64, present: i128) -> Vec<Wme> {
    vec![
        w(s, "epmem", Sym::Id(m)),
        w(m, "command", Sym::Id(m + 1)),
        w(m, "result", Sym::Id(m + 2)),
        w(m, "present-id", Sym::int(present)),
        w(s, "smem", Sym::Id(m + 3)),
        w(m + 3, "command", Sym::Id(m + 4)),
        w(m + 3, "result", Sym::Id(m + 5)),
        w(s, "reward-link", Sym::Id(m + 6)),
    ]
}

impl St {
    /// `St.init`.
    pub fn init() -> St {
        let mut arch = vec![
            w(1, "type", Sym::str("state")),
            w(1, "superstate", Sym::str("nil")),
            w(1, "io", Sym::Id(TOP_IO)),
            w(TOP_IO, "input-link", Sym::Id(INPUT_LINK)),
            w(TOP_IO, "output-link", Sym::Id(OUTPUT_LINK)),
        ];
        arch.extend(state_links(1, 5, 1));
        St {
            arch,
            input: vec![],
            insts: vec![],
            prefs: vec![],
            slots: vec![],
            p_next: 1,
            i_next: 1,
            tt: vec![],
            t_next: 1,
            ctx_changed: vec![],
            ctx_top: None,
            fresh: vec![],
            goals: vec![Goal::new(1, 1)],
            next_id: 12,
            halted: false,
            stopped: false,
            out: vec![],
            dc: 0,
            log: vec![],
            hints: vec![],
            rng: Mt::seed(0),
            pass_no: 0,
            max_elab: 100,
            firing: Firing::Ie,
            max_goal_depth: 100,
            wait_snc: false,
            cmd_snaps: Vec::new(),
            keep_top_oprefs: false,
            mcs: 1,
            mcs_made: vec![],
            explore: ExploreCfg::default(),
            smem_on: false,
            lti_of: vec![],
            lti_pre: vec![],
            lti_hold: vec![],
            ever_linked: HashSet::new(),
            letters: HashMap::new(),
            name_letters: HashMap::new(),
            smem_meta: vec![],
            smem_snap: vec![],
            slot_seq: vec![],
            elem_seq: vec![],
            wave_no: 0,
            verbose: false,
            tflags: 0,
            twme: 0,
            tt_skipped: 0,
            tr_mute: false,
            in_wmp: false,
            nil_ret: false,
            nil_first: false,
            gds_removing: false,
            tr_apply: false,
            tr_blocked: vec![],
            just_no: 0,
            just_names: HashMap::new(),
            just_tried: 0,
            name_batches: vec![],
            nil_defer: vec![],
            nil_wm: vec![],
            tr_hidden: std::collections::HashSet::new(),
            wme_filters: vec![],
            int_prods: HashMap::new(),
            int_seen: std::collections::HashSet::new(),
            pwatch: std::collections::HashSet::new(),
            pbreak: std::collections::HashSet::new(),
            just_excised: std::collections::HashSet::new(),
            pmulti: HashMap::new(),
            cur_phase: 0,
            stop_reason: None,
            wm_ev0: 0,
            smem_ids: std::collections::HashSet::new(),
            copy_of: HashMap::new(),
            sample_off: false,
            firings: vec![],
            osk: vec![],
            multi: vec![],
            op_pref: vec![],
            op_uid: vec![],
            sym_rank: vec![],
            sym_ix: Default::default(),
            dc_levels: vec![],
            lv: HashMap::new(),
            rete: Net::default(),
            rete_on: true,
            ord_cache: HashMap::new(),
            mcache: HashMap::new(),
            check_match: false,
            marks: vec![],
            cmarks: vec![],
            a_next: 1,
            push_rem: vec![],
            smem: crate::smem::SMemDB::default(),
            events: vec![],
            stats: Stats::default(),
            forced: None,
        }
    }
}
