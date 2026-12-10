//! Soar-Lite kernel, ported from the Lean specification of Soar (cmcsoar, release 2026-11-14).
//!
//! Each module names the Lean file it follows. Behaviour is the specification's, including its
//! reproductions of Soar 9.6.6 behaviour; see the Lean docstrings for the Soar sources.

/// The Soar-Lite release `version` reports.
pub const VERSION: &str = "0.0.1";

pub mod lean;
pub mod xml;
pub mod sym;
pub mod syntax;
pub mod rand;
pub mod graph;
pub mod rhsfns;
pub mod parse;
pub mod config;
pub mod explore;
pub mod loader;
pub mod rhs;
pub mod prefs;
pub mod wmix;
pub mod matching;
pub mod rete;
pub mod kernel;
pub mod smem;
pub mod store;
pub mod session;
pub mod embed;
pub mod cli;
pub mod agent;

pub use sym::{Sym, Wme};
pub use syntax::*;
