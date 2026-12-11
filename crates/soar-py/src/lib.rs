//! `_soarlite`: the Python extension behind `soarlite.sml` (python/soarlite/sml.py), which
//! gives the Rust port Soar 9.6.6's Python SML client interface.
//!
//! An `Agent` holds the command-driven agent and the state it shares with the host
//! (`soar_core::embed::Io`). While the agent runs, the host's update handler is called after
//! every output phase; it may make input changes and read the output link (they use only the
//! shared state), but it cannot run commands.

#[cfg(feature = "mimalloc")]
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

use pyo3::exceptions::PyRuntimeError;
use pyo3::prelude::*;
use soar_core::embed::{Agent as Embedded, Cid, Val};
use soar_core::sym::Sym;

#[pyclass(unsendable)]
struct Agent {
    a: Embedded,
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
        Agent { a: Embedded::new() }
    }

    /// A command line: (printed text, result).
    fn execute(&self, line: &str) -> PyResult<(String, String)> {
        self.a.execute(line).map_err(|_| busy())
    }

    /// Text printed while the agent ran, since last taken.
    fn take_prints(&self) -> Vec<String> {
        self.a.take_prints()
    }

    /// The handler called after every output phase (None to remove it).
    #[pyo3(signature = (f=None))]
    fn set_update_handler(&self, f: Option<PyObject>) -> PyResult<()> {
        let h = f.map(|f| {
            let b: Box<dyn FnMut()> = Box::new(move || {
                Python::with_gil(|py| {
                    if let Err(e) = f.call0(py) {
                        e.print(py);
                    }
                })
            });
            b
        });
        self.a.set_update_handler(h).map_err(|_| busy())
    }

    /// The handler called before every input phase (None to remove it).
    #[pyo3(signature = (f=None))]
    fn set_input_handler(&self, f: Option<PyObject>) -> PyResult<()> {
        let h = f.map(|f| {
            let b: Box<dyn FnMut()> = Box::new(move || {
                Python::with_gil(|py| {
                    if let Err(e) = f.call0(py) {
                        e.print(py);
                    }
                })
            });
            b
        });
        self.a.set_input_handler(h).map_err(|_| busy())
    }

    /// `Agent::SendSVSInput`.
    fn svs_input(&self, text: &str) {
        self.a.send_svs_input(text)
    }

    /// `Agent::SVSQuery`.
    fn svs_query(&self, q: &str) -> String {
        self.a.svs_query(q)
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
        self.a.id_name(cid(known, n))
    }

    /// A new client identifier (for `CreateIdWME`).
    fn new_id(&self) -> u64 {
        match self.a.new_id() {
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
        Ok(self.a.add(cid(id_known, id), &attr, val))
    }

    /// Buffer a removal for the next input phase.
    fn remove(&self, h: u64) {
        self.a.remove(h)
    }

    /// The timetag the kernel gave an element (0 before the input phase that adds it).
    fn timetag(&self, h: u64) -> u64 {
        self.a.timetag(h)
    }

    /// The output link's elements after the last output phase:
    /// (id, id name, attr, kind, value text, value id or 0, timetag).
    fn output(&self) -> Vec<(u64, String, String, String, String, u64, u64)> {
        self.a
            .output()
            .into_iter()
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
        self.a.commands().iter().map(|w| w.timetag).collect()
    }

    fn clear_output_changes(&self) {
        self.a.clear_output_changes()
    }

    fn halted(&self) -> bool {
        self.a.halted()
    }

    /// Ask a running agent to stop after the current output phase.
    fn stop(&self) {
        self.a.stop()
    }
}

#[pymodule]
fn _soarlite(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<Agent>()?;
    Ok(())
}
