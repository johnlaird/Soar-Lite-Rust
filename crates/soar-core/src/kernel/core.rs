//! The kernel's state (Soar's `agent` struct, agent.h) and the records it keeps: identifiers'
//! decision data, slots, preferences, instantiations, match-set changes, goal-dependency sets
//! and productions. Each lives in an arena; Soar's doubly-linked lists are `Head`/`Link` pairs
//! with Soar's insertion points.

use super::fx::{self, FxMap};
use super::list::{Arena, Head, Link, NIL};
use super::rete::{Am, Node, PInfo, Rm, Tok};
use super::sym::{Sym, SymTab};
use super::wmem::Wme;
use crate::sym::Sym as SSym;

pub const NUM_PREF_TYPES: usize = 14;
pub const ACCEPTABLE: u8 = 0;
pub const REQUIRE: u8 = 1;
pub const REJECT: u8 = 2;
pub const PROHIBIT: u8 = 3;
pub const RECONSIDER: u8 = 4;
pub const UNARY_INDIFFERENT: u8 = 5;
pub const UNARY_PARALLEL: u8 = 6;
pub const BEST: u8 = 7;
pub const WORST: u8 = 8;
pub const BINARY_INDIFFERENT: u8 = 9;
pub const BINARY_PARALLEL: u8 = 10;
pub const BETTER: u8 = 11;
pub const WORSE: u8 = 12;
pub const NUMERIC_INDIFFERENT: u8 = 13;

/// `preference_is_binary` (`p > 8`: numeric indifferents count too, their number is the
/// referent).
#[inline]
pub fn pref_is_binary(t: u8) -> bool {
    t > WORST
}

pub const NONE_IMPASSE: u8 = 0;
pub const CONSTRAINT_FAILURE_IMPASSE: u8 = 1;
pub const CONFLICT_IMPASSE: u8 = 2;
pub const TIE_IMPASSE: u8 = 3;
pub const NO_CHANGE_IMPASSE: u8 = 4;
pub const ONC_IMPASSE: u8 = 5;
pub const SNC_IMPASSE: u8 = 6;

pub const NOTHING_DF: u8 = 0;
pub const CANDIDATE_DF: u8 = 1;
pub const CONFLICTED_DF: u8 = 2;
pub const FORMER_CANDIDATE_DF: u8 = 3;
pub const BEST_DF: u8 = 4;
pub const WORST_DF: u8 = 5;
pub const UNARY_INDIFFERENT_DF: u8 = 6;
pub const ALREADY_EXISTING_WME_DF: u8 = 7;
pub const UNARY_INDIFFERENT_CONSTANT_DF: u8 = 8;

pub const TOP_GOAL_LEVEL: i32 = 1;
pub const ATTRIBUTE_IMPASSE_LEVEL: i32 = 32767;
pub const LOWEST_POSSIBLE_GOAL_LEVEL: i32 = 32767;
pub const NO_WME_LEVEL: i32 = 0;

/// Firing types (`IE_PRODS`, `PE_PRODS`).
pub const IE_PRODS: u8 = 0;
pub const PE_PRODS: u8 = 1;
pub const NO_SAVED_PRODS: i8 = -1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Input,
    Propose,
    Decide,
    Apply,
    Output,
    Preference,
    Wm,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkMode {
    Normally,
    DisconnectedList,
    JustCount,
}

/// Which list an identifier's `unknown_level` cons is on.
pub const UL_NONE: u8 = 0;
pub const UL_UNKNOWN: u8 = 1;
pub const UL_DISCONNECTED: u8 = 2;

/// An identifier's data (`idSymbol`).
#[derive(Clone, Debug)]
pub struct IdData {
    pub sym: Sym,
    pub letter: u8,
    pub num: u64,
    /// The specification's identifier number (one counter for all letters).
    pub gnum: u64,
    pub isa_impasse: bool,
    pub impasse_type: u8,
    pub isa_operator: u32,
    pub could_be_a_link_from_below: bool,
    pub level: i32,
    pub promotion_level: i32,
    pub link_count: u64,
    pub ul: u8,
    pub ul_link: Link,
    pub slots: Head,
    pub impasse_wmes: Head,
    pub higher_goal: Sym,
    pub lower_goal: Sym,
    pub operator_slot: u32,
    pub prefs_from_goal: Head,
    pub gds: u32,
    pub saved_firing_type: i8,
    pub ms_o: Head,
    pub ms_i: Head,
    pub ms_r: Head,
    pub input_wmes: Head,
    pub allow_bottom_up_chunks: bool,
    /// Linked at some time (the specification's runs list never-linked identifiers' elements).
    pub ever_linked: bool,
    /// The state's smem link, command and result identifiers.
    pub smem: [Sym; 3],
    /// `smem_info`: the link, command and result elements; `last_cmd_time`,
    /// `last_cmd_count` (indexed by store-only); `smem_wmes` (the status preferences).
    pub smem_w: [u32; 3],
    pub smem_time: [u64; 2],
    pub smem_count: [u64; 2],
    pub smem_prefs: Vec<u32>,
    /// `rl_info` (goals, with Soar-RL compiled in).
    pub rl: Option<Box<super::rl::RlData>>,
}

impl IdData {
    pub fn new(letter: u8, num: u64, gnum: u64, level: i32) -> IdData {
        IdData {
            sym: NIL,
            letter,
            num,
            gnum,
            isa_impasse: false,
            impasse_type: NONE_IMPASSE,
            isa_operator: 0,
            could_be_a_link_from_below: false,
            level,
            promotion_level: level,
            link_count: 0,
            ul: UL_NONE,
            ul_link: Link::default(),
            slots: Head::default(),
            impasse_wmes: Head::default(),
            higher_goal: NIL,
            lower_goal: NIL,
            operator_slot: NIL,
            prefs_from_goal: Head::default(),
            gds: NIL,
            saved_firing_type: NO_SAVED_PRODS,
            ms_o: Head::default(),
            ms_i: Head::default(),
            ms_r: Head::default(),
            input_wmes: Head::default(),
            allow_bottom_up_chunks: true,
            ever_linked: false,
            smem: [NIL; 3],
            smem_w: [NIL; 3],
            smem_time: [0; 2],
            smem_count: [0; 2],
            smem_prefs: vec![],
            rl: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Slot {
    pub link: Link,
    pub id: Sym,
    pub attr: Sym,
    pub wmes: Head,
    pub acc_wmes: Head,
    pub all_prefs: Head,
    pub prefs: [Head; NUM_PREF_TYPES],
    pub impasse_id: Sym,
    pub isa_context: bool,
    pub impasse_type: u8,
    pub marked_for_removal: bool,
    /// Non-context slots: on `changed_slots` (`clink`); context slots: just the flag.
    pub changed: bool,
    pub clink: Link,
    pub acc_changed: bool,
    /// `OSK_prefs`: operator selection knowledge for this slot's last decision (head first).
    pub osk_prefs: Vec<u32>,
    /// `instantiation_with_temp_OSK`.
    pub inst_with_temp_osk: u32,
}

#[derive(Clone, Debug)]
pub struct Pref {
    pub ty: u8,
    pub o_supported: bool,
    pub in_tm: bool,
    pub on_goal_list: bool,
    pub level: i32,
    pub refs: u64,
    pub id: Sym,
    pub attr: Sym,
    pub value: Sym,
    pub referent: Sym,
    pub slot: u32,
    /// `next`/`prev`: the slot's list for this type.
    pub tlink: Link,
    pub aslink: Link,
    pub aglink: Link,
    pub next_clone: u32,
    pub prev_clone: u32,
    pub inst: u32,
    pub ilink: Link,
    pub next_candidate: u32,
    pub next_result: u32,
    pub total_prefs_for_candidate: u32,
    pub numeric_value: f64,
    /// `rl_contribution`, `rl_rho` (Soar-RL).
    pub rl_contribution: bool,
    pub rl_rho: f64,
    /// The identities of its symbols (Soar-Rust chunking, learning on).
    pub ebc: Option<Box<super::chunk::PrefEbc>>,
}

impl Pref {
    pub fn new(ty: u8, id: Sym, attr: Sym, value: Sym, referent: Sym) -> Pref {
        Pref {
            ty,
            o_supported: false,
            in_tm: false,
            on_goal_list: false,
            level: 0,
            refs: 0,
            id,
            attr,
            value,
            referent,
            slot: NIL,
            tlink: Link::default(),
            aslink: Link::default(),
            aglink: Link::default(),
            next_clone: NIL,
            prev_clone: NIL,
            inst: NIL,
            ilink: Link::default(),
            next_candidate: NIL,
            next_result: NIL,
            total_prefs_for_candidate: 0,
            numeric_value: 0.0,
            rl_contribution: false,
            rl_rho: 1.0,
            ebc: None,
        }
    }
}

/// An instantiated condition (`condition` with its backtrace data).
#[derive(Clone, Debug)]
pub struct ICond {
    /// 0 positive, 1 negative, 2 conjunctive negation.
    pub kind: u8,
    pub w: u32,
    /// `bt.trace`: the preference that supported the element when the rule fired.
    pub trace: u32,
    pub id: Sym,
    pub attr: Sym,
    pub val: Sym,
    pub acc: bool,
    pub level: i32,
}

#[derive(Clone, Debug)]
pub struct Inst {
    pub prod: u32,
    pub plink: Link,
    pub rete_tok: u32,
    pub rete_wme: u32,
    pub conds: Vec<ICond>,
    pub prefs: Head,
    pub i_id: u64,
    pub match_goal: Sym,
    pub match_goal_level: i32,
    pub in_ms: bool,
    pub in_newly_created: bool,
    pub in_newly_deleted: bool,
    pub gds_evaluated: bool,
    pub tested_quiescence: bool,
    pub tested_local_negation: bool,
    pub backtrace_number: u64,
    pub freed: bool,
    /// `OSK_prefs` (with references), `OSK_proposal_prefs` (without), `OSK_proposal_slot`.
    pub osk_prefs: Vec<u32>,
    pub osk_proposal_prefs: Vec<u32>,
    pub osk_proposal_slot: u32,
    /// The conditions with their explanation (tests and identities; chunking, learning on).
    pub ec: Vec<super::chunk::ECond>,
    /// `prod_naming_depth`, `tested_LTM`, `creates_deep_copy`.
    pub naming_depth: u64,
    pub tested_ltm: bool,
    pub creates_deep_copy: bool,
}

#[derive(Clone, Debug, Default)]
pub struct MsChange {
    pub link: Link,
    pub nlink: Link,
    pub llink: Link,
    pub p_node: u32,
    pub prod: u32,
    pub tok: u32,
    pub w: u32,
    pub inst: u32,
    pub goal: Sym,
    pub level: i32,
}

#[derive(Clone, Debug, Default)]
pub struct Gds {
    pub goal: Sym,
    pub wmes: Head,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProdType {
    User,
    Default,
    Justification,
    /// A Soar-RL `:template` rule (Soar-Rust).
    Template,
    /// A learned rule (Soar-Rust chunking).
    Chunk,
}

/// An RHS value: a symbol, a variable bound on the LHS (rete location), a new identifier
/// (unbound variable with its index and letter), or a function call.
#[derive(Clone, Debug)]
pub enum RhsV {
    Sym(Sym),
    Loc(u32, u8),
    Unbound(u32, u8),
    Call(String, Vec<RhsV>),
}

#[derive(Clone, Debug)]
pub enum RAction {
    Make { id: RhsV, attr: RhsV, value: RhsV, ty: u8, referent: Option<RhsV>, support: u8 },
    Call(RhsV),
}

#[derive(Clone, Debug)]
pub struct Prod {
    pub name: String,
    pub sname: Sym,
    pub ty: ProdType,
    pub declared_support: u8,
    pub actions: Vec<RAction>,
    pub n_unbound: u32,
    pub p_node: u32,
    pub insts: Head,
    pub firing_count: u64,
    /// `production watch` (`prod->trace_firings`).
    pub trace_firings: bool,
    pub interrupt: u32,
    pub already_fired: bool,
    /// `OPERAND_which_assert_list`: 0 none, 1 O_LIST, 2 I_LIST.
    pub which_list: u8,
    pub tentative_assertions: Head,
    pub tentative_retractions: Head,
    pub excised: bool,
    /// The conditions as the Rete builds them (instantiated negations come from these).
    pub rcs: super::rccodec::Rcs,
    pub last_duplicate_dc: u64,
    pub duplicate_chunks_this_cycle: u64,
    /// Soar-RL data (`rl_rule`, update count, ecr/efr/gql, delta-bar-delta, references).
    pub rl: super::rl::RlProd,
    /// `original_rule_name` of a learned rule.
    pub original_name: Option<String>,
    /// A learned rule's condition depths until its Rete nodes are made.
    pub depths: Vec<Option<usize>>,
    /// Creation order of a justification (`all_productions_of_type` puts the newest first).
    pub seq: u64,
    /// `naming_depth`: a learned rule's depth of learned rules it came from.
    pub naming_depth: u64,
}

/// Well-known symbols (`soarSymbols`).
#[derive(Clone, Debug, Default)]
pub struct Pre {
    pub operator: Sym,
    pub state: Sym,
    pub ty: Sym,
    pub superstate: Sym,
    pub nil: Sym,
    pub t: Sym,
    pub impasse: Sym,
    pub attribute: Sym,
    pub choices: Sym,
    pub none: Sym,
    pub constraint_failure: Sym,
    pub conflict: Sym,
    pub tie: Sym,
    pub no_change: Sym,
    pub multiple: Sym,
    pub item: Sym,
    pub item_count: Sym,
    pub non_numeric: Sym,
    pub non_numeric_count: Sym,
    pub quiescence: Sym,
    pub io: Sym,
    pub input_link: Sym,
    pub output_link: Sym,
    pub name: Sym,
    pub reward_link: Sym,
    pub reward: Sym,
    pub value: Sym,
    pub epmem: Sym,
    pub smem: Sym,
    pub command: Sym,
    pub result: Sym,
    pub present_id: Sym,
    pub one: Sym,
    pub object: Sym,
}

/// The host's right-hand-side functions (`Kernel::ext_rhs`).
pub type ExtRhs = std::rc::Rc<std::cell::RefCell<Box<dyn FnMut(&str, &str) -> Option<String>>>>;

#[derive(Clone)]
pub struct Kernel {
    // ---- symbols and working-memory elements ----
    pub syms: SymTab,
    pub ids: Arena<IdData>,
    pub wmes: Arena<Wme>,
    pub all_wmes: Head,
    pub pre: Pre,
    pub letter_counts: [u64; 26],
    pub next_gnum: u64,
    pub current_timetag: u64,
    // ---- the Rete ----
    pub nodes: super::list::UVec<Node>,
    pub ams: super::list::UVec<Am>,
    pub am_ix: FxMap<(Sym, Sym, Sym, bool), u32>,
    /// How many alpha memories test each identifier (Soar's id-keyed alpha tables).
    pub id_ams: FxMap<Sym, u32>,
    pub rms: Arena<Rm>,
    /// Soar's `right_ht`: fixed buckets of right-memory entries keyed by (alpha mem, id).
    pub rbk: Vec<Head>,
    pub toks: Arena<Tok>,
    /// Soar's `left_ht`: fixed buckets of tokens keyed by (node, referent).
    pub tbk: Vec<Head>,
    pub pinfo: Vec<PInfo>,
    pub prod_ix: FxMap<String, u32>,
    pub letters: FxMap<u64, u64>,
    pub track: bool,
    /// Only the Rete (the matcher checks): production-node activations are not turned into
    /// match-set changes.
    pub rete_only: bool,
    pub step: u64,
    pub live: FxMap<super::rete::MatchKey, u64>,
    pub gone: FxMap<super::rete::MatchKey, u64>,
    // ---- decision structures ----
    pub slots: Arena<Slot>,
    pub prefs: Arena<Pref>,
    pub insts: Arena<Inst>,
    pub mscs: Arena<MsChange>,
    pub gdss: Arena<Gds>,
    pub prods: Vec<Prod>,
    /// The last justification `seq`.
    pub prod_seq: u64,
    pub wmes_to_add: Vec<u32>,
    pub wmes_to_remove: Vec<u32>,
    pub ms_o_assertions: Head,
    pub ms_i_assertions: Head,
    pub ms_retractions: Head,
    pub nil_goal_retractions: Head,
    pub postponed_assertions: Head,
    pub promoted_ids: Vec<Sym>,
    pub ids_with_unknown_level: Head,
    pub disconnected_ids: Head,
    pub link_mode: LinkMode,
    pub tc_counter: u64,
    pub mark_tc: u64,
    pub walk_tc: u64,
    pub walk_level: i32,
    pub level_at_which_marking_started: i32,
    pub highest_level_anything_could_fall_from: i32,
    pub lowest_level_anything_could_fall_to: i32,
    pub changed_slots: Head,
    pub context_slots_with_changed_accept_prefs: Vec<u32>,
    pub slots_for_possible_removal: Vec<u32>,
    pub highest_goal_whose_context_changed: Sym,
    pub top_goal: Sym,
    pub bottom_goal: Sym,
    pub top_state: Sym,
    pub io_header: Sym,
    pub io_header_input: Sym,
    pub io_header_output: Sym,
    pub active_goal: Sym,
    pub active_level: i32,
    pub previous_active_goal: Sym,
    pub previous_active_level: i32,
    pub firing_type: u8,
    pub apply_phase: bool,
    pub current_phase: Phase,
    pub e_cycles_this_d_cycle: u64,
    pub pe_cycles_this_d_cycle: u64,
    pub d_cycle_count: u64,
    pub e_cycle_count: u64,
    pub pe_cycle_count: u64,
    pub decision_phases_count: u64,
    pub production_firing_count: u64,
    pub inner_e_cycle_count: u64,
    pub wme_addition_count: u64,
    pub wme_removal_count: u64,
    pub stop_soar: bool,
    pub system_halted: bool,
    pub reason_for_stopping: String,
    /// An SML interrupt requested by the `interrupt` RHS function (the run stops after the
    /// phase).
    pub sml_interrupt: bool,
    pub newly_created_insts: Vec<u32>,
    pub instantiation_count: u64,
    pub max_elaborations: u64,
    pub max_goal_depth: u64,
    pub goal_stack_depth_exceeded: bool,
    pub waitsnc: bool,
    pub waitsnc_detect: bool,
    pub keep_top_oprefs: bool,
    pub max_elab_reached: bool,
    pub parent_list: Vec<Sym>,
    pub gds_tc: u64,
    // ---- outputs (compatibility with the specification's runs) ----
    pub log: Vec<String>,
    pub out: Vec<String>,
    pub hints: Vec<(u64, String)>,
    pub rstate: crate::rhs::RState,
    pub newly_deleted_insts: Vec<u32>,
    pub change_level: i32,
    pub next_change_level: i32,
    pub highest_active_goal: Sym,
    pub highest_active_level: i32,
    pub explore: crate::config::ExploreCfg,
    /// Soar-RL's settings, statistics and template counter (`RL_Manager`).
    pub rl: super::rl::Rl,
    /// Working-memory activation (`WM->wma_*`; Soar-Rust).
    pub wma: super::wma::Wma,
    /// Episodic memory (`epmem_*`; Soar-Rust).
    pub ep: super::epmem::Ep,
    /// The spatial visual system (Soar-Rust), made by `svs --enable`.
    pub svs: Option<super::svs::Svs>,
    /// The embedding host's input, made in the input phase: called with `false` before SVS's
    /// input callback (the host's SGEL) and `true` after it (the host's element changes,
    /// `InputListener::ProcessPendingInput` in `do_input_cycle`).
    pub pre_input: Option<std::rc::Rc<dyn Fn(&mut Kernel, bool)>>,
    /// The host's right-hand-side functions (`exec`: SML's `AddRhsFunction`): the function's
    /// name and argument, its result (None: no host function has that name).
    pub ext_rhs: Option<ExtRhs>,
    /// While a run fires Soar-RL templates: the agent's rule-ordering data (the command line
    /// lends it for each phase), and the rules the templates made (for its rule list).
    pub tmpl_ord: Option<Box<crate::agent::St>>,
    pub tmpl_new: Vec<crate::syntax::Production>,
    /// The chunker (Soar-Rust chunking) and the chunks learned since the agent last looked.
    pub ebc: super::chunk::Ebc,
    pub ebc_m_inst: u32,
    pub chunks_new: Vec<crate::syntax::Production>,
    /// Justifications kept for `trace --learning fullprint` until printed.
    pub just_print: Vec<crate::syntax::Production>,
    pub trace_chunk_warnings: bool,
    pub n_templates: u32,
    /// The matches (template, canonical instantiated conditions) whose rule the Rete already
    /// holds: a template firing them again makes a duplicate, so it is dropped before the rule
    /// is built. Cleared when a rule is excised.
    pub tmpl_seen: super::fx::FxSet<Vec<u64>>,
    /// Rules' conditions unpacked for explaining instantiations (`rccodec`).
    pub rc_cache: super::rccodec::RcCache,
    pub tmpl_key: Vec<u64>,
    /// The specification's number for the next identifier made (0: the next in turn).
    pub forced_gnum: u64,
    /// The trace (`crate::agent::Ev` parts for the command line), its flags
    /// (`crate::agent::trace::TR_*`), the firing WME detail (0 none, 1 timetags, 2 full) and
    /// `wm watch` filters (id, attr, value, adds, removes).
    pub events: Vec<crate::agent::Ev>,
    pub tflags: u32,
    pub twme: u8,
    pub wme_filters: Vec<(SSym, SSym, SSym, bool, bool, String)>,
    /// Semantic memory: enabled, the store, the per-command `lti_to_sti_map` and
    /// `iSti_to_lti_map`, and the specification's numbers for a retrieval's new identifiers.
    pub smem_on: bool,
    /// Follow soar-lean where it orders things differently from Soar (the phase 7 M2/M3
    /// checks against the specification port).
    pub spec_compat: bool,
    pub smem_db: Option<Box<crate::smem::SMemDB>>,
    pub lti_to_sti: FxMap<u64, Sym>,
    /// LTIs whose instance `smem --remove` leaked (Soar's refcount leak): reported and
    /// dropped at `init-soar`.
    pub smem_leaked: std::collections::BTreeSet<u64>,
    pub sti_to_lti: FxMap<Sym, u64>,
    pub smem_gnums: FxMap<u64, u64>,
    /// Debug: print firings and retractions to stderr (env KTRACE).
    pub debug_trace: bool,
    /// Debug: print each retraction made and the element being added/removed (env KMSC).
    pub debug_msc: bool,
    pub dbg_wme_tt: i64,
    pub dbg_msc_from: u64,
    pub dbg_ebc: bool,
    /// `Output_Manager::m_pre_string` was set to "" (a reorder error printed its actions).
    pub pre_string_cleared: bool,
    pub dbg_am_tt: i64,
    pub dbg_am_key: Option<(Sym, Sym)>,
    pub dbg_cur_tt: i64,
    pub next_gnum_fixed: u64,
    /// `glbDeepCopyWMEs`: (id, attr, value, copied wme) made by the last `deep-copy` call.
    pub dc_wmes: Vec<(Sym, Sym, Sym, u32)>,
    /// The specification's numbers for the copies of each identifier (it numbers a firing's
    /// copies, breadth first, before its other new identifiers).
    pub dc_gnums: FxMap<Sym, u64>,
    pub go_elaboration: bool,
    pub input_cycle_flag: bool,
    pub input_period: u64,
    pub input_script: Vec<super::cycle::InputEntry>,
    pub input_have: Vec<((u64, SSym, SSym), u32)>,
    pub max_nil_output_cycles: u64,
    pub messages: Vec<String>,
    pub output_link_changed: bool,
    pub prev_top_state: Sym,
    pub run_phase_count: u64,
    pub run_elaboration_count: u64,
    pub run_last_output_count: u64,
    pub run_generated_output_count: u64,
    pub substate_break_level: i32,
    pub ebc_backtrace_number: u64,
    /// `chunk add-osk` (on in Soar 9.6.6).
    pub add_osk: bool,
    pub justification_counter: u64,
    /// The explainer's `chunks_attempted` and `justifications_succeeded`.
    pub stat_chunks_attempted: u64,
    pub stat_justifications: u64,
    pub max_dupes: u64,
    /// `num_wmes_in_rete`, `max_wm_size`, `cumulative_wm_size`, `num_wm_sizes_accumulated`.
    pub num_wmes_in_rete: u64,
    pub max_wm_size: u64,
    pub cumulative_wm_size: f64,
    pub num_wm_sizes_accumulated: u64,
    /// `init_count` (init-soar calls).
    pub init_count: u64,
    /// Identifiers by name (letter, number), for the command line (`find_identifier`).
    pub name_ix: FxMap<(u8, u64), Sym>,
    /// Identifier collection (`idgc`): the live count that triggers the next one, and the
    /// identifiers freed so far.
    pub idgc_next: u64,
    pub symgc_next: u64,
    pub ids_freed: u64,
    /// `KIDGC=0`: never free identifiers.
    pub idgc_off: bool,
    /// `KIDGC=stress`: collect at every input phase (for the checks).
    pub idgc_stress: bool,
    /// `decide select`: the operator to force at the next decision (`select_operator`).
    pub select_operator: Option<String>,
    /// `predict_seed` and `prediction` (`decide predict`); `predicting` = the `predict` flag.
    pub predict_seed: u32,
    pub prediction: String,
    pub predicting: bool,
    /// Copies of the kernel when a `cmd` ran, for the command line's `print`.
    pub cmd_snaps: Vec<Kernel>,
    /// The dummy matches node's tokens (`dummy_matches_node_tokens`).
    pub dm_toks: Vec<(u32, u32)>,
    /// Deallocated Rete nodes, reused newest first (Soar's node memory pool).
    pub free_nodes: Vec<u32>,
    /// Freed justification slots in `prods`, and freed `pinfo` slots.
    pub free_prods: Vec<u32>,
    pub free_pinfo: Vec<u32>,
    pub free_ams: Vec<u32>,
}

impl Kernel {
    /// Give back the spare room of the tables that loading rules fills (after a `source`).
    pub fn shrink_tables(&mut self) {
        self.nodes.0.shrink_to_fit();
        self.prods.shrink_to_fit();
        self.pinfo.shrink_to_fit();
    }

    pub fn new() -> Kernel {
        let mut toks = Arena::default();
        let t0 = toks.alloc(Tok::new(0, NIL, NIL, NIL));
        let mut top = Node::new(super::rete::Kind::Dummy, NIL);
        top.tokens.first = t0;
        top.tokens.last = t0;
        let mut k = Kernel {
            syms: SymTab::new(),
            ids: Arena::default(),
            wmes: Arena::default(),
            all_wmes: Head::default(),
            pre: Pre::default(),
            letter_counts: [1; 26],
            next_gnum: 1,
            current_timetag: 1,
            nodes: super::list::UVec(vec![top]),
            ams: super::list::UVec(vec![]),
            am_ix: fx::map(),
            id_ams: fx::map(),
            rms: Arena::default(),
            rbk: vec![Head::default(); super::rete::HT_SIZE],
            toks,
            tbk: vec![Head::default(); super::rete::HT_SIZE],
            pinfo: vec![],
            prod_ix: fx::map(),
            letters: fx::map(),
            track: false,
            rete_only: true,
            step: 0,
            live: fx::map(),
            gone: fx::map(),
            slots: Arena::default(),
            prefs: Arena::default(),
            insts: Arena::default(),
            mscs: Arena::default(),
            gdss: Arena::default(),
            prods: vec![],
            wmes_to_add: vec![],
            wmes_to_remove: vec![],
            ms_o_assertions: Head::default(),
            ms_i_assertions: Head::default(),
            ms_retractions: Head::default(),
            nil_goal_retractions: Head::default(),
            postponed_assertions: Head::default(),
            promoted_ids: vec![],
            ids_with_unknown_level: Head::default(),
            disconnected_ids: Head::default(),
            link_mode: LinkMode::Normally,
            tc_counter: 1,
            mark_tc: 0,
            walk_tc: 0,
            walk_level: 0,
            level_at_which_marking_started: 0,
            highest_level_anything_could_fall_from: 0,
            lowest_level_anything_could_fall_to: 0,
            changed_slots: Head::default(),
            context_slots_with_changed_accept_prefs: vec![],
            slots_for_possible_removal: vec![],
            highest_goal_whose_context_changed: NIL,
            top_goal: NIL,
            bottom_goal: NIL,
            top_state: NIL,
            io_header: NIL,
            io_header_input: NIL,
            io_header_output: NIL,
            active_goal: NIL,
            active_level: 0,
            previous_active_goal: NIL,
            previous_active_level: 0,
            firing_type: IE_PRODS,
            apply_phase: false,
            current_phase: Phase::Input,
            e_cycles_this_d_cycle: 0,
            pe_cycles_this_d_cycle: 0,
            d_cycle_count: 0,
            e_cycle_count: 0,
            pe_cycle_count: 0,
            decision_phases_count: 0,
            production_firing_count: 0,
            inner_e_cycle_count: 0,
            wme_addition_count: 0,
            wme_removal_count: 0,
            stop_soar: false,
            system_halted: false,
            reason_for_stopping: String::new(),
            sml_interrupt: false,
            newly_created_insts: vec![],
            instantiation_count: 0,
            max_elaborations: 100,
            max_goal_depth: 100,
            goal_stack_depth_exceeded: false,
            waitsnc: false,
            waitsnc_detect: false,
            keep_top_oprefs: false,
            max_elab_reached: false,
            parent_list: vec![],
            gds_tc: 0,
            log: vec![],
            out: vec![],
            hints: vec![],
            rstate: crate::rhs::RState::new(crate::rand::Mt::seed(0)),
            newly_deleted_insts: vec![],
            change_level: 0,
            next_change_level: 0,
            highest_active_goal: NIL,
            highest_active_level: 0,
            explore: Default::default(),
            rl: Default::default(),
            wma: Default::default(),
            ep: Default::default(),
            svs: None,
            pre_input: None,
            ext_rhs: None,
            tmpl_ord: None,
            tmpl_new: vec![],
            ebc: Default::default(),
            ebc_m_inst: NIL,
            chunks_new: vec![],
            just_print: vec![],
            prod_seq: 0,
            trace_chunk_warnings: true,
            tmpl_seen: Default::default(),
            rc_cache: Default::default(),
            tmpl_key: vec![],
            n_templates: 0,
            forced_gnum: 0,
            events: vec![],
            tflags: 0,
            twme: 0,
            wme_filters: vec![],
            smem_on: false,
            spec_compat: false,
            smem_db: None,
            lti_to_sti: fx::map(),
            smem_leaked: Default::default(),
            sti_to_lti: fx::map(),
            smem_gnums: fx::map(),
            debug_trace: std::env::var_os("KTRACE").is_some(),
            debug_msc: false,
            dbg_wme_tt: 0,
            dbg_am_key: std::env::var("DBGAM").ok().and_then(|v| { let mut i = v.split(',').filter_map(|x| x.parse().ok()); Some((i.next()?, i.next()?)) }),
            dbg_cur_tt: 0,
            dbg_am_tt: std::env::var("DBGTT").ok().and_then(|v| v.parse().ok()).unwrap_or(-1),
            dbg_msc_from: std::env::var("KMSC").ok().and_then(|v| v.parse().ok()).unwrap_or(0),
            dbg_ebc: std::env::var("KEBC").is_ok(),
            pre_string_cleared: false,
            next_gnum_fixed: 0,
            dc_wmes: vec![],
            dc_gnums: fx::map(),
            go_elaboration: false,
            input_cycle_flag: true,
            input_period: 0,
            input_script: vec![],
            input_have: vec![],
            max_nil_output_cycles: 15,
            messages: vec![],
            output_link_changed: false,
            prev_top_state: NIL,
            run_phase_count: 0,
            run_elaboration_count: 0,
            run_last_output_count: 0,
            run_generated_output_count: 0,
            substate_break_level: 0,
            ebc_backtrace_number: 0,
            add_osk: true,
            justification_counter: 0,
            stat_chunks_attempted: 0,
            stat_justifications: 0,
            max_dupes: 3,
            num_wmes_in_rete: 0,
            max_wm_size: 0,
            cumulative_wm_size: 0.0,
            num_wm_sizes_accumulated: 0,
            init_count: 0,
            name_ix: fx::map(),
            idgc_next: if std::env::var("KIDGC").map(|v| v == "stress").unwrap_or(false) { 0 } else { 2048 },
            symgc_next: 8192,
            idgc_stress: std::env::var("KIDGC").map(|v| v == "stress").unwrap_or(false),
            ids_freed: 0,
            idgc_off: std::env::var("KIDGC").map(|v| v == "0").unwrap_or(false),
            select_operator: None,
            predict_seed: 0,
            prediction: String::new(),
            predicting: false,
            cmd_snaps: vec![],
            dm_toks: vec![],
            free_nodes: vec![],
            free_prods: vec![],
            free_pinfo: vec![],
            free_ams: vec![],
        };
        let s = |k: &mut Kernel, x: &str| k.syms.intern(&SSym::str(x));
        k.pre = Pre {
            operator: s(&mut k, "operator"),
            state: s(&mut k, "state"),
            ty: s(&mut k, "type"),
            superstate: s(&mut k, "superstate"),
            nil: s(&mut k, "nil"),
            t: s(&mut k, "t"),
            impasse: s(&mut k, "impasse"),
            attribute: s(&mut k, "attribute"),
            choices: s(&mut k, "choices"),
            none: s(&mut k, "none"),
            constraint_failure: s(&mut k, "constraint-failure"),
            conflict: s(&mut k, "conflict"),
            tie: s(&mut k, "tie"),
            no_change: s(&mut k, "no-change"),
            multiple: s(&mut k, "multiple"),
            item: s(&mut k, "item"),
            item_count: s(&mut k, "item-count"),
            non_numeric: s(&mut k, "non-numeric"),
            non_numeric_count: s(&mut k, "non-numeric-count"),
            quiescence: s(&mut k, "quiescence"),
            io: s(&mut k, "io"),
            input_link: s(&mut k, "input-link"),
            output_link: s(&mut k, "output-link"),
            name: s(&mut k, "name"),
            reward_link: s(&mut k, "reward-link"),
            reward: s(&mut k, "reward"),
            value: s(&mut k, "value"),
            epmem: s(&mut k, "epmem"),
            smem: s(&mut k, "smem"),
            command: s(&mut k, "command"),
            result: s(&mut k, "result"),
            present_id: s(&mut k, "present-id"),
            one: k.syms.intern(&SSym::int(1)),
            object: s(&mut k, "object"),
        };
        k.syms.base = k.syms.syms.len();
        k
    }

    // ---- identifier helpers ----

    #[inline]
    pub fn is_id(&self, s: Sym) -> bool {
        s != NIL && self.syms.get(s).is_id
    }
    #[inline]
    pub fn idd(&self, s: Sym) -> &IdData {
        self.ids.get(self.syms.get(s).idx)
    }
    #[inline]
    pub fn idm(&mut self, s: Sym) -> &mut IdData {
        let i = self.syms.get(s).idx;
        self.ids.get_mut(i)
    }
    #[inline]
    pub fn isa_goal(&self, s: Sym) -> bool {
        self.is_id(s) && self.syms.get(s).goal
    }
    #[inline]
    pub fn level(&self, s: Sym) -> i32 {
        self.idd(s).level
    }

    /// `make_new_identifier`: a fresh identifier with the given letter at `level`. The
    /// specification's number comes from one counter for all letters.
    pub fn make_id(&mut self, letter: u8, level: i32) -> Sym {
        self.make_id_p(letter, level, true)
    }

    /// `make_new_identifier` with `prohibit_S` given (only goals and impasses may be S).
    pub fn make_id_p(&mut self, letter: u8, level: i32, prohibit_s: bool) -> Sym {
        let mut l = if letter.is_ascii_uppercase() { letter } else if letter.is_ascii_lowercase() { letter - 32 } else { b'I' };
        if prohibit_s && l == b'S' {
            l = b'I';
        }
        let num = self.letter_counts[(l - b'A') as usize];
        self.letter_counts[(l - b'A') as usize] += 1;
        let mut g = if self.forced_gnum != 0 {
            let g = self.forced_gnum;
            self.forced_gnum = 0;
            g
        } else {
            let g = self.next_gnum;
            self.next_gnum += 1;
            g
        };
        // (outside the specification's runs an identifier's number only names it for the
        // trace events and the embedding interface, so it must stay unique: the scheme above
        // can hand out a number an earlier, since removed identifier had)
        if !self.spec_compat {
            while self.syms.find(&SSym::Id(g)) != NIL {
                g = self.next_gnum.max(g + 1);
                self.next_gnum = g + 1;
            }
        }
        let s = self.syms.intern(&SSym::Id(g));
        let mut d = IdData::new(l, num, g, level);
        d.sym = s;
        let idx = self.ids.alloc(d);
        self.syms.get_mut(s).idx = idx;
        self.name_ix.insert((l, num), s);
        s
    }

    pub fn new_tc(&mut self) -> u64 {
        self.tc_counter += 1;
        self.tc_counter
    }
}

impl Default for Kernel {
    fn default() -> Self {
        Self::new()
    }
}
