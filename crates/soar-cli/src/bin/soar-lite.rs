//! `soar-lite`: run a Soar program on the Rust port, with soar-lean's command line and output
//! (Lean `Main.lean`). Episodic memory, reinforcement learning, working-memory activation,
//! chunking and SVS are out of scope; semantic memory comes in phase 5.

use soar_core::agent::decide::default_choose;
use soar_core::agent::wm::reach;
use soar_core::agent::{St, INPUT_LINK};
use soar_core::config;
use soar_core::loader;
use soar_core::parse;
use soar_core::rand::Mt;
use soar_core::sym::{Sym, Wme};
use std::collections::HashMap;

const VALUE_OPTIONS: [&str; 15] = [
    "--chunks-file",
    "-d",
    "--trace-file",
    "--wm-file",
    "--hints",
    "--rl-values",
    "--smem-file",
    "--ep-file",
    "--settings",
    "--mem-support",
    "--smem-debug",
    "--wma-debug",
    "--input",
    "--rete-debug",
    "--db-dir",
];
const FLAG_OPTIONS: [&str; 6] = ["--wm", "--watch", "--rl", "--no-rete", "--check-match", "--all-wm"];

fn positional(args: &[String]) -> Option<String> {
    let mut file = None;
    let mut i = 0;
    while i < args.len() {
        let o = args[i].as_str();
        if VALUE_OPTIONS.contains(&o) {
            i += 2;
        } else {
            if !FLAG_OPTIONS.contains(&o) {
                file = Some(args[i].clone());
            }
            i += 1;
        }
    }
    file
}

/// `wmLines`.
fn wm_lines(st: &St, all: bool) -> Vec<String> {
    let wm = st.wm();
    let mut roots: Vec<u64> = st.goals.iter().map(|g| g.id).collect();
    roots.extend(st.never_linked());
    let shown = reach(wm.iter(), &roots);
    wm.iter()
        .filter(|w| all || shown.contains(&w.id))
        .map(|w| format!("{} {} {}{}", w.id, w.attr.to_soar(), w.val.to_soar(), if w.acc { " +" } else { "" }))
        .collect()
}

type Resolved = Vec<(u64, bool, u64, Sym, Sym)>;

/// `inputEnv`: the input-link script.
fn input_env(text: &str) -> Resolved {
    let mut out: Resolved = vec![];
    let mut names: Vec<(String, u64)> = vec![];
    let mut next = 1000000u64;
    for l in text.split('\n') {
        let ws: Vec<&str> = soar_core::lean::trim(l).split(' ').filter(|x| !x.is_empty()).collect();
        if ws.len() < 5 {
            continue;
        }
        let (k, op, i, a) = (ws[0], ws[1], ws[2], ws[3]);
        if !((op == "+" || op == "-") && a.starts_with('^')) {
            continue;
        }
        let add = op == "+";
        let v = ws[4..].join(" ");
        let cur = |t: &str, names: &Vec<(String, u64)>| -> Option<u64> {
            if t == "I2" || t == "input-link" {
                Some(INPUT_LINK)
            } else {
                names.iter().find(|x| x.0 == t).map(|x| x.1)
            }
        };
        let target = cur(i, &names);
        let vsym = if v.starts_with('#') {
            if add {
                let s = Sym::Id(next);
                names.insert(0, (v.clone(), next));
                next += 1;
                s
            } else {
                cur(&v, &names).map(Sym::Id).unwrap_or_else(|| Sym::Str(v.clone()))
            }
        } else if v.len() >= 2 && v.starts_with('|') && v.ends_with('|') {
            Sym::Str(v[1..v.len() - 1].to_string())
        } else {
            parse::const_of(&v)
        };
        if let Some(n) = target {
            out.push((soar_core::lean::to_nat_bang(k), add, n, Sym::str(&a[1..]), vsym));
        }
    }
    out
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let opt_val = |o: &str| -> Option<String> { args.windows(2).find(|w| w[0] == o).map(|w| w[1].clone()) };
    let opt_vals = |o: &str| -> Vec<String> { args.windows(2).filter(|w| w[0] == o).map(|w| w[1].clone()).collect() };
    let Some(file) = positional(&args) else {
        eprintln!("usage: soar-lite FILE.soar [-d N] [--wm] [--trace-file F] [--wm-file F]");
        std::process::exit(2);
    };
    let n = opt_val("-d").map(|x| soar_core::lean::to_nat_bang(&x)).unwrap_or(100);
    let show_wm = args.iter().any(|a| a == "--wm");
    let watch = args.iter().any(|a| a == "--watch");
    let ld = match loader::load(&file) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("{}", e);
            std::process::exit(1);
        }
    };
    for w in &ld.warnings {
        eprintln!("{}", w);
    }
    let src = ld.src;
    let ac = config::agent_config(&src);
    let cfg = match config::smem_config(&src) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("parse error: {}", e);
            std::process::exit(1);
        }
    };
    let pm = match parse::parse_file(&src) {
        Ok(pm) => pm,
        Err(e) => {
            eprintln!("parse error: {}", e);
            std::process::exit(1);
        }
    };
    println!("{} productions loaded", pm.len());
    if cfg.enabled {
        eprintln!("warning: semantic memory is not yet ported (phase 5); running with it off");
    }
    let hints: Vec<(u64, String)> = match opt_val("--hints") {
        Some(f) => std::fs::read_to_string(&f)
            .unwrap_or_default()
            .lines()
            .filter_map(|l| {
                let mut it = l.split(' ');
                let k = it.next()?;
                Some((soar_core::lean::to_nat_bang(k), it.collect::<Vec<_>>().join(" ")))
            })
            .collect(),
        None => vec![],
    };
    let sym_ord = config::symbol_order(&src);
    let mut st = St::init();
    st.hints = hints;
    st.verbose = watch;
    st.rete_on = !args.iter().any(|a| a == "--no-rete");
    st.check_match = args.iter().any(|a| a == "--check-match");
    st.max_elab = ac.max_elab;
    st.max_goal_depth = ac.max_goal_depth;
    st.wait_snc = ac.wait_snc;
    st.keep_top_oprefs = ac.keep_top_oprefs;
    st.multi = config::multi_attributes(&src);
    st.sym_ix = sym_ord.iter().enumerate().fold(HashMap::new(), |mut m, (k, y)| {
        m.insert(y.clone(), k as u64);
        m
    });
    st.sym_rank = sym_ord;
    let pre: Vec<String> = opt_vals("--settings").iter().flat_map(|s| s.split(';').map(|x| x.to_string()).collect::<Vec<_>>()).collect();
    let (xc, seed) = config::explore_config(&format!("{}\n{}", pre.join("\n"), src));
    st.explore = xc;
    st.rng = Mt::seed(seed.unwrap_or(0));
    let script: Resolved = match opt_val("--input") {
        Some(f) => input_env(&std::fs::read_to_string(&f).unwrap_or_default()),
        None => vec![],
    };
    let input = |dc: u64, _out: &[Wme]| -> Vec<Wme> {
        let mut acc: Vec<Wme> = vec![];
        for (_, add, n, a, v) in script.iter().filter(|x| x.0 <= dc + 1) {
            let w = Wme { id: *n, attr: a.clone(), val: v.clone(), acc: false, dup: 0 };
            if *add {
                acc.push(w);
            } else if let Some(i) = acc.iter().position(|x| *x == w) {
                acc.remove(i);
            }
        }
        acc
    };
    st.run(&pm, &input, n, &default_choose);
    if watch {
        for l in &st.firings {
            println!("{}", l);
        }
    }
    for l in &st.log {
        println!("{}", l);
    }
    if !st.out.is_empty() {
        println!("--- write output ---");
        println!("{}", st.out.concat());
    }
    if st.halted {
        println!("System halted.");
    }
    if show_wm {
        println!("--- working memory ---");
        for l in wm_lines(&st, false) {
            println!("{}", l);
        }
    }
    if let Some(f) = opt_val("--trace-file") {
        std::fs::write(f, st.log.join("\n")).expect("cannot write the trace file");
    }
    if let Some(f) = opt_val("--wm-file") {
        let all = args.iter().any(|a| a == "--all-wm");
        std::fs::write(f, wm_lines(&st, all).join("\n")).expect("cannot write the working-memory file");
    }
    if let Some(f) = opt_val("--rete-debug") {
        let mut ls = vec![format!("misses {}", st.rete.misses)];
        ls.extend(st.rete.miss_ex.iter().cloned());
        std::fs::write(f, ls.join("\n")).expect("cannot write the Rete debug file");
    }
}
