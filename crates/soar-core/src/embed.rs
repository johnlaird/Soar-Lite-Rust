//! The embedding interface: an agent driven from a host program as Soar 9.6.6's SML client
//! drives one (`sml::Kernel`, `sml::Agent`, `sml::Identifier`, `sml::WMElement`).
//!
//! Input follows `AgentSML`: the client's changes are buffered and made at the next input
//! phase, in the order the client made them (`InputListener::ProcessPendingInput`); a new
//! identifier is named with the upper-cased first letter of its attribute (`I` if that is not
//! a letter: `AgentSML::AddIdInputWME`); an update is a removal and an addition with a new
//! timetag (`WorkingMemory::UpdateString` with blink-if-no-change on). Output follows the
//! client's change tracking: the output link's elements are read after each output phase, and
//! the commands are the identifiers just added on the output link since the changes were last
//! cleared (cleared after each apply phase by default: `SetOutputLinkChangeTracking`).
//! Events: print text, and the update event after every output phase
//! (`smlEVENT_AFTER_ALL_OUTPUT_PHASES`).

use crate::agent::{INPUT_LINK, OUTPUT_LINK};
use crate::cli::Agent as Cli;
use crate::sym::{Sym, Wme};
use std::collections::{HashMap, HashSet};


/// An identifier as the client knows it: one in the kernel, or one the client made that the
/// next input phase will make.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cid {
    K(u64),
    New(u64),
}

/// A value the client gives an element.
#[derive(Clone, Debug, PartialEq)]
pub enum Val {
    Str(String),
    Int(i64),
    Float(f64),
    /// An identifier: a new one (made with the element) or a shared one.
    Id(Cid),
}

#[derive(Clone, Debug)]
pub enum Op {
    Add { h: u64, id: Cid, attr: String, val: Val },
    Remove { h: u64 },
}

/// An element on the output link as the client sees it.
#[derive(Clone, Debug, PartialEq)]
pub struct OutWme {
    pub id: u64,
    pub attr: String,
    pub val: Sym,
    pub timetag: u64,
    /// The identifier's name and the value as Soar prints them.
    pub id_name: String,
    pub val_text: String,
}

/// The state the host shares with the running agent.
#[derive(Default)]
pub struct Io {
    pub pending: Vec<Op>,
    next_handle: u64,
    next_new: u64,
    /// Client identifiers made by the client, once the kernel has made them.
    pub kmap: HashMap<u64, u64>,
    /// The timetags of the client's elements, by handle.
    pub wmes: HashMap<u64, u64>,
    /// The output link's elements after the last output phase.
    pub output: Vec<OutWme>,
    seen_out: HashSet<u64>,
    /// Timetags of the output link's top-level elements added since the changes were cleared.
    pub just_added: Vec<u64>,
    /// Text printed since the host last took it.
    pub prints: Vec<String>,
    pub stop_requested: bool,
    /// SGEL sent since the last input phase.
    pub svs: Vec<String>,
}

impl Io {
    pub fn handle(&mut self) -> u64 {
        self.next_handle += 1;
        self.next_handle
    }

    /// A new client identifier.
    pub fn new_id(&mut self) -> Cid {
        self.next_new += 1;
        Cid::New(self.next_new)
    }

    pub fn resolve(&self, c: Cid) -> Option<u64> {
        match c {
            Cid::K(n) => Some(n),
            Cid::New(k) => self.kmap.get(&k).copied(),
        }
    }

    /// The commands: identifiers just added on the output link, in the order they came.
    pub fn commands(&self) -> Vec<&OutWme> {
        self.just_added
            .iter()
            .filter_map(|t| self.output.iter().find(|w| w.timetag == *t && w.id == OUTPUT_LINK && matches!(w.val, Sym::Id(_))))
            .collect()
    }

    pub fn clear_output_changes(&mut self) {
        self.just_added.clear();
    }
}

/// The client's input in the input phase (the kernel's `pre_input` hook). First (`ops` false)
/// the SGEL it sent (`Agent::SendSVSInput`), for SVS's input callback; then its buffered
/// changes (`ProcessPendingInput`, with `add_input_wme` and `remove_input_wme`); the input
/// cycle that follows does the buffered working-memory changes, and the identifiers the input
/// no longer links to the top state lose their input elements there (`garbage_collect_id`).
pub(crate) fn apply_input(k: &mut crate::kernel::core::Kernel, io: &std::cell::RefCell<Io>, ops: bool) {
    if !ops {
        let svs = std::mem::take(&mut io.borrow_mut().svs);
        for t in svs {
            k.svs_add_input(&t);
        }
        return;
    }
    let ops = std::mem::take(&mut io.borrow_mut().pending);
    if k.top_state == crate::kernel::list::NIL {
        return;
    }
    Io::apply_ops(k, io, ops);
}

impl Io {
    fn apply_ops(k: &mut crate::kernel::core::Kernel, io: &std::cell::RefCell<Io>, ops: Vec<Op>) {
        for op in ops {
            match op {
                Op::Add { h, id, attr, val } => {
                    let Some(id) = io.borrow().resolve(id) else { continue };
                    let kid = k.gsym(id);
                    if kid == crate::kernel::list::NIL {
                        continue;
                    }
                    let v = match val {
                        Val::Str(s) => k.syms.intern(&Sym::Str(crate::sym::IStr::from(s))),
                        Val::Int(i) => k.syms.intern(&Sym::int(i as i128)),
                        Val::Float(f) => k.syms.intern(&Sym::of_float(f)),
                        Val::Id(c) => {
                            let known = io.borrow().resolve(c).map(|n| k.gsym(n)).filter(|s| *s != crate::kernel::list::NIL);
                            match (known, c) {
                                (Some(s), _) => s,
                                (None, Cid::New(cn)) => {
                                    let letter = attr.chars().next().filter(|c| c.is_ascii_alphabetic()).map(|c| c.to_ascii_uppercase()).unwrap_or('I');
                                    let letter = if letter == 'S' { 'I' } else { letter };
                                    let s = k.make_id(letter as u8, crate::kernel::core::TOP_GOAL_LEVEL);
                                    io.borrow_mut().kmap.insert(cn, k.idd(s).gnum);
                                    s
                                }
                                (None, Cid::K(_)) => continue,
                            }
                        }
                    };
                    let a = k.syms.intern(&Sym::Str(crate::sym::IStr::from(attr)));
                    let w = k.add_input_wme(kid, a, v);
                    let tt = k.wmes.get(w).tt;
                    io.borrow_mut().wmes.insert(h, tt);
                }
                Op::Remove { h } => {
                    let tt = io.borrow_mut().wmes.remove(&h);
                    if let Some(tt) = tt {
                        if let Some(w) = k.wme_by_tt(tt) {
                            k.remove_input_wme(w);
                        }
                    }
                }
            }
        }
    }
}

impl Cli {
    /// Share `io` with a host: its input is made in each input phase.
    pub fn attach_io(&mut self, io: std::rc::Rc<std::cell::RefCell<Io>>) {
        self.io = Some(io.clone());
        self.k.pre_input = Some(std::rc::Rc::new(move |k: &mut crate::kernel::core::Kernel, ops: bool| apply_input(k, &io, ops)));
    }

    /// Before an input phase: the host's run event (`smlEVENT_BEFORE_INPUT_PHASE`).
    pub(crate) fn before_input_phase(&mut self) {
        if let Some(mut h) = self.input_hook.take() {
            h();
            self.input_hook = Some(h);
        }
    }

    /// After an output phase: the decision's trace printed, the output link read, and the
    /// host's update handler run.
    pub(crate) fn after_output_phase(&mut self) {
        let Some(io) = self.io.clone() else { return };
        self.emit_events();
        let ows = self.k.output_link_wmes();
        let out: Vec<Wme> = ows.iter().map(|&w| self.k.view_wme(w)).collect();
        let tts: HashMap<Wme, u64> = ows.iter().map(|&w| (self.k.view_wme(w), self.k.wmes.get(w).tt)).collect();
        {
            let mut b = io.borrow_mut();
            let printed = std::mem::take(&mut self.out);
            if !printed.is_empty() {
                b.prints.push(printed);
            }
            let mut ow: Vec<OutWme> = out
                .iter()
                .map(|w| OutWme {
                    id: w.id,
                    attr: match &w.attr {
                        Sym::Str(t) => t.clone().to_string(),
                        a => self.k.sname(a),
                    },
                    val: w.val.clone(),
                    timetag: tts.get(w).copied().unwrap_or(0),
                    id_name: self.k.gname(w.id),
                    val_text: match &w.val {
                        Sym::Str(t) => t.clone().to_string(),
                        v => self.k.sname(v),
                    },
                })
                .collect();
            ow.sort_by_key(|w| w.timetag);
            let fresh: Vec<u64> = ow.iter().filter(|w| w.id == OUTPUT_LINK && !b.seen_out.contains(&w.timetag)).map(|w| w.timetag).collect();
            b.seen_out = ow.iter().map(|w| w.timetag).collect();
            b.just_added.extend(fresh);
            b.output = ow;
        }
        if let Some(mut h) = self.update_hook.take() {
            h();
            self.update_hook = Some(h);
        }
        if io.borrow().stop_requested {
            io.borrow_mut().stop_requested = false;
            self.k.stop_soar = true;
        }
    }

    /// After an apply phase: the output-link changes cleared (the client's automatic change
    /// tracking).
    pub(crate) fn after_apply_phase(&mut self) {
        if let Some(io) = &self.io {
            io.borrow_mut().clear_output_changes();
        }
    }

    /// The identifier of the input link.
    pub fn input_link(&self) -> u64 {
        INPUT_LINK
    }
}


/// An embedded agent for Rust hosts: the command-driven agent and the state it shares with
/// the host. The update handler runs after every output phase while the agent runs; it may use
/// every method but `execute` (input changes and output reads use only the shared state).
pub struct Agent {
    cli: std::cell::RefCell<Cli>,
    io: std::rc::Rc<std::cell::RefCell<Io>>,
}

impl Default for Agent {
    fn default() -> Self {
        Self::new()
    }
}

impl Agent {
    pub fn new() -> Agent {
        let io = std::rc::Rc::new(std::cell::RefCell::new(Io::default()));
        let mut cli = Cli::new();
        cli.attach_io(io.clone());
        Agent { cli: std::cell::RefCell::new(cli), io }
    }

    /// A command line, as SML's `ExecuteCommandLine`: (text printed through the print event,
    /// result). Fails while the agent runs.
    pub fn execute(&self, line: &str) -> Result<(String, String), String> {
        let mut c = self.cli.try_borrow_mut().map_err(|_| "the agent is running".to_string())?;
        // (no SML client reads the XML print objects here)
        c.print_xml.clear();
        let r = c.execute_parts(line);
        c.print_xml.clear();
        Ok(r)
    }

    /// Text printed while the agent ran, since last taken.
    pub fn take_prints(&self) -> Vec<String> {
        std::mem::take(&mut self.io.borrow_mut().prints)
    }

    /// The handler called before every input phase while the agent runs (None to remove it).
    pub fn set_input_handler(&self, f: Option<Box<dyn FnMut()>>) -> Result<(), String> {
        let mut c = self.cli.try_borrow_mut().map_err(|_| "the agent is running".to_string())?;
        c.input_hook = f;
        Ok(())
    }

    /// `Agent::SVSQuery`: a query on the top state's scene (empty while SVS is off, or while
    /// the agent runs).
    pub fn svs_query(&self, q: &str) -> String {
        match self.cli.try_borrow() {
            Ok(c) if c.k.svs_on() => c.k.svs_query(q),
            _ => String::new(),
        }
    }

    /// `Agent::SendSVSInput`: SGEL for SVS's next input phase.
    pub fn send_svs_input(&self, text: &str) {
        self.io.borrow_mut().svs.push(text.to_string());
    }

    pub fn set_update_handler(&self, f: Option<Box<dyn FnMut()>>) -> Result<(), String> {
        let mut c = self.cli.try_borrow_mut().map_err(|_| "the agent is running".to_string())?;
        c.update_hook = f;
        Ok(())
    }

    pub fn input_link(&self) -> Cid {
        Cid::K(INPUT_LINK)
    }

    pub fn output_link(&self) -> Cid {
        Cid::K(OUTPUT_LINK)
    }

    /// The name the kernel gave an identifier (None before the input phase that makes it, or
    /// while the agent runs).
    pub fn id_name(&self, c: Cid) -> Option<String> {
        let k = self.io.borrow().resolve(c)?;
        let cli = self.cli.try_borrow().ok()?;
        Some(cli.k.gname(k))
    }

    /// A new client identifier, to give as the value of an element (`CreateIdWME`).
    pub fn new_id(&self) -> Cid {
        self.io.borrow_mut().new_id()
    }

    /// Buffer an element for the next input phase; returns its handle.
    pub fn add(&self, id: Cid, attr: &str, val: Val) -> u64 {
        let mut io = self.io.borrow_mut();
        let h = io.handle();
        io.pending.push(Op::Add { h, id, attr: attr.to_string(), val });
        h
    }

    /// Buffer a removal for the next input phase.
    pub fn remove(&self, h: u64) {
        self.io.borrow_mut().pending.push(Op::Remove { h });
    }

    /// The timetag the kernel gave an element (0 before the input phase that adds it).
    pub fn timetag(&self, h: u64) -> u64 {
        let t = self.io.borrow().wmes.get(&h).copied();
        match (t, self.cli.try_borrow()) {
            (Some(t), Ok(c)) if c.k.wme_by_tt(t).is_some() => t,
            _ => 0,
        }
    }

    /// The output link's elements after the last output phase.
    pub fn output(&self) -> Vec<OutWme> {
        self.io.borrow().output.clone()
    }

    /// The commands: identifiers just added on the output link.
    pub fn commands(&self) -> Vec<OutWme> {
        self.io.borrow().commands().into_iter().cloned().collect()
    }

    pub fn clear_output_changes(&self) {
        self.io.borrow_mut().clear_output_changes();
    }

    /// Whether the agent has halted (`GetRunState` = `sml_RUNSTATE_HALTED`).
    pub fn halted(&self) -> bool {
        self.cli.try_borrow().map(|c| c.k.system_halted).unwrap_or(false)
    }

    /// Ask a running agent to stop after the current output phase.
    pub fn stop(&self) {
        self.io.borrow_mut().stop_requested = true;
    }
}
