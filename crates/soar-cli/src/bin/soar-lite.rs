//! `soar-lite`: run a Soar program on the Rust port, with soar-lean's command line and output
//! (Lean `Main.lean`). Episodic memory, reinforcement learning, working-memory activation,
//! chunking and SVS are out of scope.

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

use soar_core::agent::decide::default_choose;
use soar_core::agent::wm::reach;
use soar_core::agent::{St, INPUT_LINK};
use soar_core::loader;
use soar_core::parse;
use soar_core::sym::{Sym, Wme};
use soar_core::session::{self, DbDir};
use soar_core::smem::LVal;
use soar_core::sym::fixed_str_bits;


/// `fmtFloat`: nine decimal places.
fn fmt_float(x: f64) -> String {
    let neg = x < 0.0;
    let y = (if neg { -x } else { x }) * 1000000000.0;
    let n = lean_round_u64(y);
    let ip = n / 1000000000;
    let fp = (n % 1000000000).to_string();
    format!("{}{}.{}{}", if neg { "-" } else { "" }, ip, "0".repeat(9 - fp.len()), fp)
}

/// `Float.round` then `Float.toUInt64` (saturating; NaN is 0).
fn lean_round_u64(y: f64) -> u64 {
    let r = y.round();
    if r.is_nan() || r <= 0.0 {
        0
    } else if r >= 18446744073709551615.0 {
        u64::MAX
    } else {
        r as u64
    }
}

const VALUE_OPTIONS: [&str; 17] = [
    "--commands",
    "--xml",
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
                cur(&v, &names).map(Sym::Id).unwrap_or_else(|| Sym::Str(v.as_str().into()))
            }
        } else if v.len() >= 2 && v.starts_with('|') && v.ends_with('|') {
            Sym::Str(v[1..v.len() - 1].into())
        } else {
            parse::const_of(&v)
        };
        if let Some(n) = target {
            out.push((soar_core::lean::to_nat_bang(k), add, n, Sym::str(&a[1..]), vsym));
        }
    }
    out
}

/// `$NAME` and `${NAME}` replaced by environment variables (as Python's `os.path.expandvars`:
/// unknown names stay as written).
fn expand_vars(s: &str) -> String {
    let cs: Vec<char> = s.chars().collect();
    let mut o = String::new();
    let mut i = 0;
    while i < cs.len() {
        if cs[i] == '$' {
            let (name, end) = if i + 1 < cs.len() && cs[i + 1] == '{' {
                match cs[i + 2..].iter().position(|c| *c == '}') {
                    Some(k) => (cs[i + 2..i + 2 + k].iter().collect::<String>(), i + 3 + k),
                    None => (String::new(), i + 1),
                }
            } else {
                let mut j = i + 1;
                while j < cs.len() && (cs[j].is_ascii_alphanumeric() || cs[j] == '_') {
                    j += 1;
                }
                (cs[i + 1..j].iter().collect::<String>(), j)
            };
            if let (false, Ok(v)) = (name.is_empty(), std::env::var(&name)) {
                o.push_str(&v);
                i = end;
                continue;
            }
        }
        o.push(cs[i]);
        i += 1;
    }
    o
}

/// The run on the Soar-style kernel (phase 7), writing the specification's output files.
fn write_smem_file(f: &str, db: &soar_core::smem::SMemDB) {
    let mut ls: Vec<String> = vec![];
    for l in &db.ltis {
        for e in db.edges_of(*l) {
            let v = match &e.val {
                LVal::Const(Sym::Float(b)) => fmt_float(f64::from_bits(*b)),
                LVal::Const(c) => c.to_soar(),
                LVal::Lti(m) => format!("@{}", m),
            };
            ls.push(format!("{} {} {}", l, e.attr.to_soar(), v));
        }
        let act = match db.spread.fake.iter().find(|x| x.0 == *l) {
            Some((_, f)) => f.value,
            None => db.lti_act.iter().find(|x| x.0 == *l).map(|x| x.1).unwrap_or(0.0),
        };
        ls.push(format!("{} ACT {}", l, fixed_str_bits(act.to_bits(), 6)));
    }
    std::fs::write(f, ls.join("\n")).expect("cannot write the smem file");
}

fn run_kernel(st: &St, pm: &[soar_core::syntax::Production], script: &Resolved, n: u64, args: &[String], opt_val: &dyn Fn(&str) -> Option<String>) -> Option<Box<soar_core::smem::SMemDB>> {
    use soar_core::kernel::core::ProdType;
    let mut k = soar_core::kernel::Kernel::new();
    k.rete_only = false;
    k.max_elaborations = st.max_elab;
    k.max_goal_depth = st.max_goal_depth;
    k.waitsnc = st.wait_snc;
    k.keep_top_oprefs = st.keep_top_oprefs;
    k.explore = st.explore;
    k.rstate = soar_core::rhs::RState::new(st.rng.clone());
    k.hints = st.hints.clone();
    k.smem_on = st.smem_on;
    k.spec_compat = true;
    k.smem_db = Some(Box::new(st.smem.clone()));
    k.input_script = script.iter().map(|(d, a, p, at, v)| (*d, *a, *p, at.clone(), v.clone())).collect();
    k.init_agent_memory();
    for p in pm {
        let o = soar_core::agent::matchglue::place_goals(st.rete_order_of(p));
        k.add_production(p, o, ProdType::User);
    }
    k.run_for_n_decision_cycles(n);
    for l in &k.log {
        println!("{}", l);
    }
    if let Some(f) = opt_val("--trace-file") {
        std::fs::write(f, k.log.join("\n")).expect("cannot write the trace file");
    }
    if let Some(f) = opt_val("--wm-file") {
        let all = args.iter().any(|a| a == "--all-wm");
        std::fs::write(f, k.spec_wm_lines(all).join("\n")).expect("cannot write the working-memory file");
    }
    k.smem_db.take()
}

/// The interactive command line: each line is a command; `exit` or end of input stops.
fn interactive(files: &[String]) {
    use std::io::{BufRead, Write};
    let mut a = soar_core::cli::Agent::new();
    let show = |o: &str| {
        if o.is_empty() {
            return;
        }
        if o.ends_with('\n') {
            print!("{}", o);
        } else {
            println!("{}", o);
        }
    };
    println!("{}", a.execute("version"));
    for f in files {
        show(&a.execute(&format!("source {{{}}}", f)));
    }
    let stdin = std::io::stdin();
    let mut line = String::new();
    loop {
        print!("soar % ");
        let _ = std::io::stdout().flush();
        line.clear();
        match stdin.lock().read_line(&mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        let l = line.trim();
        if l.is_empty() {
            continue;
        }
        if l == "exit" || l == "quit" {
            break;
        }
        show(&a.execute(l));
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let opt_val = |o: &str| -> Option<String> { args.windows(2).find(|w| w[0] == o).map(|w| w[1].clone()) };
    let opt_vals = |o: &str| -> Vec<String> { args.windows(2).filter(|w| w[0] == o).map(|w| w[1].clone()).collect() };
    // `--commands F`: run the command lines of F, printing each line and its output as the
    // scripted-session harness does (tools/clicmp.py)
    if let Some(f) = opt_val("--commands") {
        let mut a = soar_core::cli::Agent::new();
        a.db = DbDir(opt_val("--db-dir"));
        // `--xml F`: the XML trace messages each command sent, one per line (tools/xmlcmp.py)
        let xf = opt_val("--xml");
        let mut xo = String::new();
        a.xml_on = xf.is_some();
        for line in std::fs::read_to_string(&f).unwrap_or_default().lines() {
            if line.trim().is_empty() {
                continue;
            }
            let line = &expand_vars(line);
            println!("### {}", line);
            let o = a.execute(line);
            if xf.is_some() {
                xo.push_str(&format!("### {}\n", line));
                for m in std::mem::take(&mut a.xml_msgs) {
                    xo.push_str(&m.replace('\\', "\\\\").replace('\n', "\\n"));
                    xo.push('\n');
                }
                let _ = std::fs::write(xf.as_ref().unwrap(), &xo);
            }
            if o.ends_with('\n') {
                print!("{}", o);
            } else {
                println!("{}", o);
            }
        }
        return;
    }
    // no arguments, or `--cli [-s FILE]...`: an interactive command line, like SoarCLI
    if args.is_empty() || args[0] == "--cli" || args[0] == "-s" {
        interactive(&opt_vals("-s"));
        return;
    }
    let Some(file) = positional(&args) else {
        eprintln!("usage: soar-lite FILE.soar [-d N] [--wm] [--trace-file F] [--wm-file F]");
        eprintln!("       soar-lite [--cli] [-s FILE]...   (interactive)");
        eprintln!("       soar-lite --commands FILE");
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
    let db = DbDir(opt_val("--db-dir"));
    let pre: Vec<String> = opt_vals("--settings").iter().flat_map(|s| s.split(';').map(|x| x.to_string()).collect::<Vec<_>>()).collect();
    let built = match session::build(&src, &pre, &db) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("{}", e);
            std::process::exit(1);
        }
    };
    let pm = built.pm.clone();
    println!("{} productions loaded", pm.len());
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
    let mut st = built.st.clone();
    st.hints = hints;
    st.verbose = watch;
    st.rete_on = !args.iter().any(|a| a == "--no-rete");
    st.check_match = args.iter().any(|a| a == "--check-match");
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
    if std::env::var("SOAR_KERNEL").map(|v| v == "new").unwrap_or(false) {
        if let Some(d) = run_kernel(&st, &pm, &script, n, &args, &opt_val) {
            st.smem = *d;
        }
        if let Err(e) = built.close_store(&st, &db) {
            eprintln!("cannot write the semantic store: {}", e);
            std::process::exit(1);
        }
        if let Some(f) = opt_val("--smem-file") {
            write_smem_file(&f, &st.smem);
        }
        return;
    }
    st.run(&pm, &input, n, &default_choose);
    // the store kept in a file, written when the agent ends (Soar closes its database then)
    if let Err(e) = built.close_store(&st, &db) {
        eprintln!("cannot write the semantic store: {}", e);
        std::process::exit(1);
    }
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
    if let Some(f) = opt_val("--smem-file") {
        write_smem_file(&f, &st.smem);
    }
    if let Some(f) = opt_val("--rete-debug") {
        let mut ls = vec![format!("misses {}", st.rete.misses)];
        ls.extend(st.rete.miss_ex.iter().cloned());
        std::fs::write(f, ls.join("\n")).expect("cannot write the Rete debug file");
    }
}
