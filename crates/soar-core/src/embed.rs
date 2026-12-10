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
    /// The client's elements that are in working memory, by handle.
    pub wmes: HashMap<u64, Wme>,
    /// The output link's elements after the last output phase.
    pub output: Vec<OutWme>,
    seen_out: HashSet<u64>,
    /// Timetags of the output link's top-level elements added since the changes were cleared.
    pub just_added: Vec<u64>,
    /// Text printed since the host last took it.
    pub prints: Vec<String>,
    pub stop_requested: bool,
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

impl Cli {
    /// Make the client's buffered input changes (the input phase's
    /// `ProcessPendingInput`).
    /// Returns the elements added and removed, for the input phase's trace.
    pub(crate) fn apply_embedded_input(&mut self) -> (Vec<Wme>, Vec<(Wme, u64)>) {
        let Some(io) = self.io.clone() else { return (vec![], vec![]) };
        let mut adds: Vec<Wme> = vec![];
        let mut rems: Vec<(Wme, u64)> = vec![];
        let ops = std::mem::take(&mut io.borrow_mut().pending);
        for op in ops {
            match op {
                Op::Add { h, id, attr, val } => {
                    let Some(id) = io.borrow().resolve(id) else { continue };
                    let v = match val {
                        Val::Str(s) => Sym::Str(s),
                        Val::Int(i) => Sym::Int(i as i128),
                        Val::Float(f) => Sym::of_float(f),
                        Val::Id(c) => {
                            let known = io.borrow().resolve(c);
                            match (known, c) {
                                (Some(n), _) => Sym::Id(n),
                                (None, Cid::New(k)) => {
                                    let letter = attr.chars().next().filter(|c| c.is_ascii_alphabetic()).map(|c| c.to_ascii_uppercase()).unwrap_or('I');
                                    let n = self.new_io_id(letter);
                                    io.borrow_mut().kmap.insert(k, n);
                                    Sym::Id(n)
                                }
                                (None, Cid::K(_)) => continue,
                            }
                        }
                    };
                    let w = Wme { id, attr: Sym::Str(attr), val: v, acc: false, dup: 0 };
                    let t = self.st.t_next;
                    self.st.t_next += 1;
                    self.st.tt.push((w.clone(), t));
                    self.cli_wmes.push(w.clone());
                    adds.push(w.clone());
                    io.borrow_mut().wmes.insert(h, w);
                }
                Op::Remove { h } => {
                    let w = io.borrow_mut().wmes.remove(&h);
                    if let Some(w) = w {
                        if let Some(k) = self.cli_wmes.iter().position(|x| *x == w) {
                            self.cli_wmes.remove(k);
                        }
                        let t = self.st.tt_of(&w);
                        self.st.tt.retain(|(x, tt)| !(*x == w && *tt == t));
                        // (the Rete removes the input's elements in the order the client did)
                        self.st.push_rem.push(w.clone());
                        if let Some(k) = adds.iter().position(|x| *x == w) {
                            adds.remove(k);
                        } else {
                            rems.push((w, t));
                        }
                    }
                }
            }
        }
        let gone = self.prune_embedded_input(&mut io.borrow_mut());
        // (Soar's trace lists the elements its walk removed, then the client's removals, last
        // first)
        rems.reverse();
        let mut all = gone;
        all.extend(rems);
        (adds, all)
    }

    /// A new identifier for the input (`get_io_identifier`: `make_new_identifier`, which
    /// names no identifier but a state with `S`).
    /// Drop the input's elements that are no longer linked to the top state (Soar removes
    /// them; the model's working memory already leaves them out).
    fn prune_embedded_input(&mut self, io: &mut Io) -> Vec<(Wme, u64)> {
        let old_input: std::collections::HashSet<&Wme> = self.st.input.iter().collect();
        let mut all: Vec<Wme> = self.st.wm().into_iter().filter(|w| !old_input.contains(w)).collect();
        all.extend(self.cli_wmes.iter().cloned());
        let ids = crate::agent::wm::reach(all.iter(), &[1]);
        let keep = |w: &Wme| ids.contains(&w.id);
        let gone: Vec<Wme> = self.cli_wmes.iter().filter(|w| !keep(w)).cloned().collect();
        let mut out = vec![];
        if gone.is_empty() {
            return out;
        }
        self.cli_wmes.retain(|w| keep(w));
        // (an element working memory already left out when its structure was cut off, as an
        // output command the agent removed, was traced then)
        let visible: std::collections::HashSet<Wme> = self.st.wm().into_iter().collect();
        for w in gone {
            let t = self.st.tt_of(&w);
            self.st.tt.retain(|(x, tt)| !(*x == w && *tt == t));
            self.st.push_rem.push(w.clone());
            if visible.contains(&w) {
                out.push((w, t));
            }
        }
        io.wmes.retain(|_, w| keep(w));
        out
    }

    fn new_io_id(&mut self, letter: char) -> u64 {
        let letter = if letter == 'S' { 'I' } else { letter };
        self.names.sync(&self.st);
        let n = self.st.next_id;
        self.st.next_id += 1;
        self.st.name_letters.insert(n, letter as u64);
        self.names.sync(&self.st);
        n
    }

    /// After an output phase: the decision's trace printed, the output link read, and the
    /// host's update handler run.
    pub(crate) fn after_output_phase(&mut self) {
        let Some(io) = self.io.clone() else { return };
        self.emit_events();
        let out = self.st.output();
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
                        Sym::Str(t) => t.clone(),
                        a => self.names.sym(a),
                    },
                    val: w.val.clone(),
                    timetag: self.st.tt_of(w),
                    id_name: self.names.name(w.id),
                    val_text: match &w.val {
                        Sym::Str(t) => t.clone(),
                        v => self.names.sym(v),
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
            self.st.stopped = true;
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
        cli.io = Some(io.clone());
        Agent { cli: std::cell::RefCell::new(cli), io }
    }

    /// A command line, as SML's `ExecuteCommandLine`: (text printed through the print event,
    /// result). Fails while the agent runs.
    pub fn execute(&self, line: &str) -> Result<(String, String), String> {
        let mut c = self.cli.try_borrow_mut().map_err(|_| "the agent is running".to_string())?;
        Ok(c.execute_parts(line))
    }

    /// Text printed while the agent ran, since last taken.
    pub fn take_prints(&self) -> Vec<String> {
        std::mem::take(&mut self.io.borrow_mut().prints)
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
        Some(cli.names.name(k))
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
        let w = self.io.borrow().wmes.get(&h).cloned();
        match (w, self.cli.try_borrow()) {
            (Some(w), Ok(c)) => c.st.tt_of(&w),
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

    /// Ask a running agent to stop after the current output phase.
    pub fn stop(&self) {
        self.io.borrow_mut().stop_requested = true;
    }
}
