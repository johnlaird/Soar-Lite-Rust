//! The Soar-style kernel (phase 7; docs/kernel-design.md). It copies the design of Soar
//! 9.6.6's C++ kernel (SoarGroup/Soar 2b8dae987) so that it runs incrementally, as Soar does,
//! and orders firings, retractions and trace lines as Soar does. The port of the Lean
//! specification (`crate::agent`) stays as the oracle it is checked against.
//!
//! Pointers become `u32` indices into arenas; Soar's intrusive doubly-linked lists become
//! index lists (`list`) with the same insertion points, since their order is observable.

pub mod fx;
pub mod list;
pub mod sym;
pub mod wmem;
pub mod rete;
pub mod rccodec;
pub mod core;
pub mod wm;
pub mod ms;
pub mod inst;
pub mod hooks;
pub mod decide;
pub mod consistency;
pub mod cycle;
pub mod ebc;

pub use self::core::Kernel;
pub mod smem;
pub mod trace;
pub mod api;
pub mod idgc;
pub mod rl;
pub mod rltmpl;
pub mod wma;
pub mod epmem;
pub mod chunk;
pub mod svs;
