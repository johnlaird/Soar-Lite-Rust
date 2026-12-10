//! `_soarlite`: the Python extension behind `soarlite.sml` (python/soarlite/sml.py), which
//! gives the Rust port Soar 9.6.6's Python SML client interface.
//!
//! An `Agent` holds the command-driven agent and the state it shares with the host
//! (`soar_core::embed::Io`). While the agent runs, the host's update handler is called after
//! every output phase; it may make input changes and read the output link (they use only the
//! shared state), but it cannot run commands.

use pyo3::exceptions::PyRuntimeError;
use pyo3::prelude::*;
use soar_core::cli::Agent as Cli;
use soar_core::embed::{Cid, Io, Op, Val};
use soar_core::sym::Sym;
use std::cell::RefCell;
use std::rc::Rc;

#[pyclass(unsendable)]
struct Agent {
    cli: RefCell<Cli>,
    io: Rc<RefCell<Io>>,
}

fn cid(k: bool, n: u64) -> Cid {
    if k {
        Cid::K(n)
    } else {
        Cid::New(n)
    }
}

fn busy() -> PyErr {
    PyRuntimeError::new_err("the agent is running (commands cannot be run from an update handler)")
}

#[pymethods]
impl Agent {
    #[new]
    fn new() -> Self {
        let io = Rc::new(RefCell::new(Io::default()));
        let mut cli = Cli::new();
        cli.io = Some(io.clone());
        Agent { cli: RefCell::new(cli), io }
    }

    /// A command line: (printed text, result).
    fn execute(&self, line: &str) -> PyResult<(String, String)> {
        let mut c = self.cli.try_borrow_mut().map_err(|_| busy())?;
        Ok(c.execute_parts(line))
    }

    /// Text printed while the agent ran, since last taken.
    fn take_prints(&self) -> Vec<String> {
        std::mem::take(&mut self.io.borrow_mut().prints)
    }

    /// The handler called after every output phase (None to remove it).
    #[pyo3(signature = (f=None))]
    fn set_update_handler(&self, f: Option<PyObject>) -> PyResult<()> {
        let mut c = self.cli.try_borrow_mut().map_err(|_| busy())?;
        c.update_hook = f.map(|f| {
            let b: Box<dyn FnMut()> = Box::new(move || {
                Python::with_gil(|py| {
                    if let Err(e) = f.call0(py) {
                        e.print(py);
                    }
                })
            });
            b
        });
        Ok(())
    }

    fn input_link(&self) -> u64 {
        soar_core::agent::INPUT_LINK
    }

    fn output_link(&self) -> u64 {
        soar_core::agent::OUTPUT_LINK
    }

    /// The name Soar gives a kernel identifier, or for a client identifier the one the kernel
    /// gave it (None before the input phase that makes it).
    fn id_name(&self, known: bool, n: u64) -> Option<String> {
        let k = self.io.borrow().resolve(cid(known, n))?;
        let c = self.cli.try_borrow().ok()?;
        Some(c.names.name(k))
    }

    /// A new client identifier (for `CreateIdWME`).
    fn new_id(&self) -> u64 {
        match self.io.borrow_mut().new_id() {
            Cid::New(k) => k,
            Cid::K(n) => n,
        }
    }

    /// Buffer an element for the next input phase; returns its handle. `kind` is one of
    /// "string", "int", "float", "id" (value: (known, number)).
    fn add(&self, id_known: bool, id: u64, attr: String, kind: &str, value: &Bound<'_, PyAny>) -> PyResult<u64> {
        let val = match kind {
            "string" => Val::Str(value.extract()?),
            "int" => Val::Int(value.extract()?),
            "float" => Val::Float(value.extract()?),
            "id" => {
                let (k, n): (bool, u64) = value.extract()?;
                Val::Id(cid(k, n))
            }
            _ => return Err(PyRuntimeError::new_err("unknown value kind")),
        };
        let mut io = self.io.borrow_mut();
        let h = io.handle();
        io.pending.push(Op::Add { h, id: cid(id_known, id), attr, val });
        Ok(h)
    }

    /// Buffer a removal for the next input phase.
    fn remove(&self, h: u64) {
        self.io.borrow_mut().pending.push(Op::Remove { h });
    }

    /// The timetag the kernel gave an element (0 before the input phase that adds it).
    fn timetag(&self, h: u64) -> u64 {
        let w = self.io.borrow().wmes.get(&h).cloned();
        match (w, self.cli.try_borrow()) {
            (Some(w), Ok(c)) => c.st.tt_of(&w),
            _ => 0,
        }
    }

    /// The output link's elements after the last output phase:
    /// (id, id name, attr, kind, value text, value id or 0, timetag).
    fn output(&self) -> Vec<(u64, String, String, String, String, u64, u64)> {
        self.io
            .borrow()
            .output
            .iter()
            .map(|w| {
                let (kind, vid) = match &w.val {
                    Sym::Id(n) => ("id", *n),
                    Sym::Str(_) => ("string", 0),
                    Sym::Int(_) => ("int", 0),
                    Sym::Float(_) => ("float", 0),
                };
                (w.id, w.id_name.clone(), w.attr.clone(), kind.to_string(), w.val_text.clone(), vid, w.timetag)
            })
            .collect()
    }

    /// Timetags of the commands (identifiers just added on the output link).
    fn commands(&self) -> Vec<u64> {
        self.io.borrow().commands().iter().map(|w| w.timetag).collect()
    }

    fn clear_output_changes(&self) {
        self.io.borrow_mut().clear_output_changes();
    }

    /// Ask a running agent to stop after the current step.
    fn stop(&self) {
        self.io.borrow_mut().stop_requested = true;
    }
}

#[pymodule]
fn _soarlite(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<Agent>()?;
    Ok(())
}
