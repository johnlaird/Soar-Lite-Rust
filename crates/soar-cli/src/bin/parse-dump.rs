//! `parse-dump FILE.soar`: what Soar-Lite reads from a source file, in the format of the
//! reference `parse-dump` built from the Lean specification (tools/lean/ParseDump.lean), so
//! the two can be compared line for line (phase 1 acceptance).

use soar_core::config::{self, BaseUpdate, Policy};
use soar_core::loader;
use soar_core::parse;
use soar_core::*;

#[path = "../dump.rs"]
mod dump;
use dump::*;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let Some(file) = args.get(1) else {
        eprintln!("usage: parse-dump FILE.soar");
        std::process::exit(2);
    };
    let ld = match loader::load(file) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("{}", e);
            std::process::exit(1);
        }
    };
    let mut out = String::new();
    if let Some(n) = &ld.cut {
        out.push_str(&format!("cut {}\n", q(n)));
    }
    let src = &ld.src;
    match parse::parse_file(src) {
        Err(e) => out.push_str(&format!("parse-error {}\n", q(&e))),
        Ok(pm) => {
            out.push_str(&format!("productions {}\n", pm.len()));
            for p in &pm {
                out.push_str(&format!("prod {}\n", prod(p)));
            }
            for p in &pm {
                out.push_str(&format!("print {}\n", q(&p.to_soar())));
            }
        }
    }
    match config::smem_config(src) {
        Err(e) => out.push_str(&format!("smem-error {}\n", q(&e))),
        Ok(c) => {
            let bu = match c.base_update {
                BaseUpdate::Stable => "stable",
                BaseUpdate::Naive => "naive",
                BaseUpdate::Incremental => "incremental",
            };
            let lines = vec![
                format!("enabled {}", b(c.enabled)),
                format!("activate-on-query {}", b(c.activate_on_query)),
                format!("frequency {}", b(c.frequency)),
                format!("base-level {}", b(c.base_level)),
                format!("base-decay {}", fl(c.base_decay)),
                format!("base-update {}", bu),
                format!("base-threshes {}", lst(|x: &u64| x.to_string(), &c.base_threshes)),
                format!("base-offset {}", c.base_offset),
                format!("base-inhibition {}", b(c.base_inhibition)),
                format!("thresh {}", c.thresh),
                format!("activate-on-add {}", b(c.activate_on_add)),
                format!("spreading {}", b(c.spreading)),
                format!("sp-baseline {}", fl(c.sp_baseline)),
                format!("sp-continue {}", fl(c.sp_continue)),
                format!("sp-limit {}", c.sp_limit),
                format!("sp-depth {}", c.sp_depth),
                format!("sp-loop {}", b(c.sp_loop)),
                format!("sp-wma-source {}", b(c.sp_wma_source)),
                format!("sp-edge-upd {}", b(c.sp_edge_upd)),
                format!("sp-edge-factor {}", fl(c.sp_edge_factor)),
                format!("database {}", q(&c.database)),
                format!("path {}", q(&c.path)),
                format!("append {}", b(c.append)),
            ];
            for l in lines {
                out.push_str(&format!("smem {}\n", l));
            }
            for o in &c.ops {
                out.push_str(&format!("smem op {}\n", smem_op(o)));
            }
        }
    }
    let a = config::agent_config(src);
    for l in [
        format!("max-elab {}", a.max_elab),
        format!("max-goal-depth {}", a.max_goal_depth),
        format!("wait-snc {}", b(a.wait_snc)),
        format!("keep-top-oprefs {}", b(a.keep_top_oprefs)),
        format!("rl-learning {}", opt(|x: &bool| b(*x).to_string(), &a.rl_learning)),
        format!("alpha {}", fl(a.alpha)),
        format!("gamma {}", fl(a.gamma)),
        format!("temporal-extension {}", b(a.temporal_extension)),
        format!("hrl-discount {}", b(a.hrl_discount)),
        format!("policy {}", q(&a.policy)),
        format!("lambda {}", fl(a.lambda)),
        format!("et-tolerance {}", fl(a.et_tolerance)),
        format!("decay {}", q(&a.decay)),
        format!("eta {}", fl(a.eta)),
        format!("theta {}", fl(a.theta)),
        format!("temporal-discount {}", b(a.temporal_discount)),
    ] {
        out.push_str(&format!("agent {}\n", l));
    }
    let (x, seed) = config::explore_config(src);
    let pol = match x.policy {
        Policy::First => "first",
        Policy::Last => "last",
        Policy::Softmax => "softmax",
        Policy::EpsilonGreedy => "epsilon-greedy",
        Policy::Boltzmann => "boltzmann",
    };
    for l in [
        format!("policy {}", pol),
        format!("epsilon {}", red(&x.epsilon)),
        format!("temperature {}", red(&x.temperature)),
        format!("auto-reduce {}", b(x.auto_reduce)),
        format!("avg {}", b(x.avg)),
        format!("seed {}", opt(|s: &u32| s.to_string(), &seed)),
    ] {
        out.push_str(&format!("explore {}\n", l));
    }
    for (a, n) in config::multi_attributes(src) {
        out.push_str(&format!("multi {} {}\n", q(&a), n));
    }
    for y in config::symbol_order(src) {
        let f17 = match &y {
            Sym::Float(b) => soar_core::sym::fixed_str_bits(*b, 17),
            _ => String::new(),
        };
        out.push_str(&format!("sym {} {} {}\n", sym(&y), q(&y.to_soar()), q(&f17)));
    }
    use std::io::Write;
    std::io::stdout().write_all(out.as_bytes()).unwrap();
}
