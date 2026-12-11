//! `_soarlite`: the Python extension behind `soarlite.sml` (python/soarlite/sml.py), which
//! gives the Rust port Soar 9.6.6's Python SML client interface.
//!
//! An `Agent` holds the command-driven agent and the state it shares with the host
//! (`soar_core::embed::Io`). While the agent runs, the host's handlers are called before every
//! input phase and after every output phase; they may make input changes and read the output
//! link, but they cannot run commands.
//!
//! Threads (pysoarlib runs the agent in a thread of its own, as SML's
//! `CreateKernelInNewThread` allows): a run releases the GIL, and takes it again only to call
//! a handler. The agent's kernel is used by one thread at a time (`Shared::enter`, reentrant
//! for the handlers the running thread calls); input changes, output reads and stop requests
//! use only the locked shared state, so other threads can make them while the agent runs.

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

use pyo3::exceptions::PyRuntimeError;
use pyo3::prelude::*;
use soar_core::embed::{Agent as Embedded, Cid, Val};
use soar_core::sym::Sym;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::ThreadId;

struct Shared {
    a: Embedded,
    /// The thread using the kernel, and how many times it has entered.
    owner: Mutex<(Option<ThreadId>, usize)>,
    cv: Condvar,
}

// The embedded agent is used by one thread at a time: `enter` serialises the kernel's use, and
// the state shared with other threads (`Io`) is behind its own lock.
unsafe impl Send for Shared {}
unsafe impl Sync for Shared {}

struct Entered<'a>(&'a Shared);

impl Drop for Entered<'_> {
    fn drop(&mut self) {
        let mut g = self.0.owner.lock().unwrap_or_else(|e| e.into_inner());
        g.1 -= 1;
        if g.1 == 0 {
            g.0 = None;
            self.0.cv.notify_all();
        }
    }
}

impl Shared {
    /// Use the kernel: wait (without the GIL) while another thread uses it.
    fn enter(&self, py: Python<'_>) -> Entered<'_> {
        let me = std::thread::current().id();
        {
            let mut g = self.owner.lock().unwrap_or_else(|e| e.into_inner());
            if g.0 == Some(me) || g.0.is_none() {
                g.0 = Some(me);
                g.1 += 1;
                return Entered(self);
            }
        }
        py.allow_threads(|| {
            let mut g = self.owner.lock().unwrap_or_else(|e| e.into_inner());
            while g.0.is_some() {
                g = self.cv.wait(g).unwrap_or_else(|e| e.into_inner());
            }
            g.0 = Some(me);
            g.1 = 1;
        });
        Entered(self)
    }

    /// Use the kernel if no other thread is using it.
    fn try_enter(&self) -> Option<Entered<'_>> {
        let me = std::thread::current().id();
        let mut g = self.owner.lock().unwrap_or_else(|e| e.into_inner());
        if g.0 == Some(me) || g.0.is_none() {
            g.0 = Some(me);
            g.1 += 1;
            return Some(Entered(self));
        }
        None
    }

    /// Whether another thread is using the kernel (running the agent).
    fn busy_elsewhere(&self) -> bool {
        let g = self.owner.lock().unwrap_or_else(|e| e.into_inner());
        g.0.is_some() && g.0 != Some(std::thread::current().id())
    }
}

#[pyclass]
struct Agent {
    s: Arc<Shared>,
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

fn py_handler(f: PyObject) -> Box<dyn FnMut()> {
    Box::new(move || {
        Python::with_gil(|py| {
            if let Err(e) = f.call0(py) {
                e.print(py);
            }
        })
    })
}

#[pymethods]
impl Agent {
    #[new]
    fn new() -> Self {
        Agent { s: Arc::new(Shared { a: Embedded::new(), owner: Mutex::new((None, 0)), cv: Condvar::new() }) }
    }

    /// A command line: (printed text, result). A run releases the GIL.
    fn execute(&self, py: Python<'_>, line: &str) -> PyResult<(String, String)> {
        self.execute_ok(py, line).map(|(o, r, _)| (o, r))
    }

    /// A command line: (printed text, result, whether it failed).
    fn execute_ok(&self, py: Python<'_>, line: &str) -> PyResult<(String, String, bool)> {
        let _e = self.s.enter(py);
        let s: &Shared = &self.s;
        py.allow_threads(|| s.a.execute_ok(line)).map_err(|_| busy())
    }

    /// Text printed while the agent ran, since last taken.
    fn take_prints(&self) -> Vec<String> {
        self.s.a.take_prints()
    }

    /// The handler called after every output phase (None to remove it).
    #[pyo3(signature = (f=None))]
    fn set_update_handler(&self, py: Python<'_>, f: Option<PyObject>) -> PyResult<()> {
        let _e = self.s.enter(py);
        self.s.a.set_update_handler(f.map(py_handler)).map_err(|_| busy())
    }

    /// The handler called before every input phase (None to remove it).
    #[pyo3(signature = (f=None))]
    fn set_input_handler(&self, py: Python<'_>, f: Option<PyObject>) -> PyResult<()> {
        let _e = self.s.enter(py);
        self.s.a.set_input_handler(f.map(py_handler)).map_err(|_| busy())
    }

    /// The handler called before (True) and after (False) each init-soar (None to remove it).
    #[pyo3(signature = (f=None))]
    fn set_reinit_handler(&self, py: Python<'_>, f: Option<PyObject>) -> PyResult<()> {
        let _e = self.s.enter(py);
        let h = f.map(|f| {
            let b: Box<dyn FnMut(bool)> = Box::new(move |before: bool| {
                Python::with_gil(|py| {
                    if let Err(e) = f.call1(py, (before,)) {
                        e.print(py);
                    }
                })
            });
            b
        });
        self.s.a.set_reinit_handler(h).map_err(|_| busy())
    }

    /// The host's right-hand-side functions (`exec`): f(name, argument) gives the result
    /// string, or None when the host has no function of that name.
    #[pyo3(signature = (f=None))]
    fn set_rhs_handler(&self, py: Python<'_>, f: Option<PyObject>) -> PyResult<()> {
        let _e = self.s.enter(py);
        let h = f.map(|f| {
            let b: Box<dyn FnMut(&str, &str) -> Option<String>> = Box::new(move |name: &str, arg: &str| {
                Python::with_gil(|py| match f.call1(py, (name, arg)) {
                    Ok(r) => r.extract::<Option<String>>(py).unwrap_or(Some(String::new())),
                    Err(e) => {
                        e.print(py);
                        Some(String::new())
                    }
                })
            });
            b
        });
        self.s.a.set_rhs_handler(h).map_err(|_| busy())
    }

    /// `Agent::SendSVSInput`.
    fn svs_input(&self, text: &str) {
        self.s.a.send_svs_input(text)
    }

    /// `Agent::SVSQuery` (waits while another thread runs the agent).
    fn svs_query(&self, py: Python<'_>, q: &str) -> String {
        let _e = self.s.enter(py);
        self.s.a.svs_query(q)
    }

    fn input_link(&self) -> u64 {
        soar_core::agent::INPUT_LINK
    }

    fn output_link(&self) -> u64 {
        soar_core::agent::OUTPUT_LINK
    }

    /// The name Soar gives a kernel identifier, or for a client identifier the one the kernel
    /// gave it (None before the input phase that makes it).
    fn id_name(&self, py: Python<'_>, known: bool, n: u64) -> Option<String> {
        if !known {
            // (known once the kernel made it, without the kernel)
            return self.s.a.id_name(Cid::New(n)).or_else(|| {
                let _e = self.s.try_enter()?;
                self.s.a.id_name(Cid::New(n))
            });
        }
        let _e = self.s.enter(py);
        self.s.a.id_name(cid(known, n))
    }

    /// A new client identifier (for `CreateIdWME`).
    fn new_id(&self) -> u64 {
        match self.s.a.new_id() {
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
        Ok(self.s.a.add(cid(id_known, id), &attr, val))
    }

    /// Buffer a removal for the next input phase.
    fn remove(&self, h: u64) {
        self.s.a.remove(h)
    }

    /// The timetag the kernel gave an element (0 before the input phase that adds it). While
    /// another thread runs the agent, the timetag it was given.
    fn timetag(&self, h: u64) -> u64 {
        match self.s.try_enter() {
            Some(_e) => self.s.a.timetag(h),
            None => self.s.a.given_timetag(h),
        }
    }

    /// The output link's elements after the last output phase:
    /// (id, id name, attr, kind, value text, value id or 0, timetag).
    fn output(&self) -> Vec<(u64, String, String, String, String, u64, u64)> {
        self.s
            .a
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
        self.s.a.commands().iter().map(|w| w.timetag).collect()
    }

    /// Timetags of the output link's top-level elements added since the changes were cleared.
    fn just_added(&self) -> Vec<u64> {
        self.s.a.just_added()
    }

    fn clear_output_changes(&self) {
        self.s.a.clear_output_changes()
    }

    fn halted(&self) -> bool {
        match self.s.try_enter() {
            Some(_e) => self.s.a.halted(),
            None => false,
        }
    }

    /// Whether another thread is running the agent.
    fn running_elsewhere(&self) -> bool {
        self.s.busy_elsewhere()
    }

    /// Ask a running agent to stop (after the input phase, or after the output phase).
    fn stop(&self) {
        self.s.a.stop()
    }
}

#[pymodule]
fn _soarlite(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<Agent>()?;
    Ok(())
}
