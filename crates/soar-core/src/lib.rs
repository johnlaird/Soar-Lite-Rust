//! Soar-Lite kernel, ported from the Lean specification of Soar (cmcsoar, release 2026-11-14).
//!
//! Each module names the Lean file it follows. Behaviour is the specification's, including its
//! reproductions of Soar 9.6.6 behaviour; see the Lean docstrings for the Soar sources.

/// The release `version` reports.
pub const VERSION: &str = "0.0.3";

/// The product: Soar-Lite, or Soar-Rust when built with the `soar-rust` feature (the Soar-Lite
/// kernel plus RL, WMA, episodic memory, chunking and SVS).
pub const PRODUCT: &str = if cfg!(feature = "soar-rust") { "Soar-Rust" } else { "Soar-Lite (Rust)" };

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
pub mod epmem;
pub mod store;
pub mod session;
pub mod embed;
pub mod cli;
pub mod agent;

pub use sym::{Sym, Wme};
pub use syntax::*;

/// The product and version as headers print it ("Soar-Lite (Rust) 0.0.1").
pub fn product_version() -> String {
    format!("{} {}", PRODUCT, VERSION)
}

/// The machine's name (`HOSTNAME`/`COMPUTERNAME`, else /etc/hostname).
pub fn host_name() -> String {
    for v in ["HOSTNAME", "COMPUTERNAME"] {
        if let Ok(h) = std::env::var(v) {
            if !h.trim().is_empty() {
                return h.trim().to_string();
            }
        }
    }
    std::fs::read_to_string("/etc/hostname").map(|h| h.trim().to_string()).ok().filter(|h| !h.is_empty()).unwrap_or_else(|| "localhost".into())
}

/// The current time as C's `ctime` writes it, in UTC ("Thu Dec 10 22:05:00 2026 UTC").
pub fn now_ctime_utc() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    let days = secs.div_euclid(86400);
    let sod = secs.rem_euclid(86400);
    // (civil date from days since 1970-01-01, H. Hinnant's algorithm)
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    let wd = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"][days.rem_euclid(7) as usize];
    let mn = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"][(m - 1) as usize];
    format!("{} {} {:2} {:02}:{:02}:{:02} {} UTC", wd, mn, d, sod / 3600, sod % 3600 / 60, sod % 60, y)
}
