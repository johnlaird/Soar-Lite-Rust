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
    pub(crate) fn apply_embedded_input(&mut self) {
        let Some(io) = self.io.clone() else { return };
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
                    }
                }
            }
        }
    }

    fn new_io_id(&mut self, letter: char) -> u64 {
        self.names.sync(&self.st);
        let n = self.st.next_id;
        self.st.next_id += 1;
        self.names.arch.insert(n, letter);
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

