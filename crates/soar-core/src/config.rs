//! Settings read from the commands in a source file (Lean `Soar/Parse.lean`: `smemConfig`,
//! `agentConfig`, `exploreConfig`, `multiAttributes`, `symbolOrder`). Episodic memory, WMA,
//! chunking and SVS settings are outside Soar-Lite's scope and are not read here.

use crate::lean::{self, before_hash, words};
use crate::parse::{self, add_clauses, brace_scan, const_of, query_clauses, remove_clause, tokenize, SMemOp, P};
use crate::rhsfns::RHS_FUNCTIONS;
use crate::sym::Sym;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BaseUpdate {
    Stable,
    Naive,
    Incremental,
}

#[derive(Clone, Debug)]
pub struct SMemConfig {
    pub enabled: bool,
    pub ops: Vec<SMemOp>,
    pub activate_on_query: bool,
    pub frequency: bool,
    pub base_level: bool,
    pub base_decay: f64,
    pub base_update: BaseUpdate,
    pub base_threshes: Vec<u64>,
    pub base_offset: u64,
    pub base_inhibition: bool,
    pub thresh: u64,
    pub activate_on_add: bool,
    pub spreading: bool,
    pub sp_baseline: f64,
    pub sp_continue: f64,
    pub sp_limit: u64,
    pub sp_depth: u64,
    pub sp_loop: bool,
    pub sp_wma_source: bool,
    pub sp_edge_upd: bool,
    pub sp_edge_factor: f64,
    pub database: String,
    pub path: String,
    pub append: bool,
}

impl Default for SMemConfig {
    fn default() -> Self {
        SMemConfig {
            enabled: false,
            ops: vec![],
            activate_on_query: true,
            frequency: false,
            base_level: false,
            base_decay: 0.5,
            base_update: BaseUpdate::Stable,
            base_threshes: vec![10],
            base_offset: 0,
            base_inhibition: false,
            thresh: 100,
            activate_on_add: false,
            spreading: false,
            sp_baseline: 0.0001,
            sp_continue: 0.9,
            sp_limit: 300,
            sp_depth: 10,
            sp_loop: false,
            sp_wma_source: false,
            sp_edge_upd: false,
            sp_edge_factor: 0.99,
            database: "memory".into(),
            path: String::new(),
            append: true,
        }
    }
}

fn num(v: &str) -> Option<f64> {
    const_of(v).num()
}

fn store_open(cfg: &SMemConfig) -> bool {
    cfg.ops.iter().any(|o| matches!(o, SMemOp::Add(_) | SMemOp::Remove(..) | SMemOp::Query(_)))
}

/// `smemConfig`.
pub fn smem_config(src: &str) -> Result<SMemConfig, String> {
    let mut cfg = SMemConfig::default();
    if !cmd_lines(src).iter().any(|l| head(l) == "smem") {
        return Ok(cfg);
    }
    let mut lines: Vec<String> = src.split('\n').map(|s| s.to_string()).collect();
    let mut idx = 0;
    while idx < lines.len() {
        if head(&lines[idx]) != "smem" {
            idx += 1;
            continue;
        }
        let l = lines[idx].clone();
        let w = words(before_hash(&l));
        let protected_set = match w.as_slice() {
            ["smem", "--set", k, _, ..] => {
                (cfg.spreading
                    && [
                        "spreading-loop-avoidance",
                        "spreading-wma-source",
                        "spreading-limit",
                        "spreading-depth-limit",
                        "spreading-baseline",
                        "spreading-continue-probability",
                    ]
                    .contains(k))
                    || (!cfg.ops.is_empty() && (*k == "spreading-limit" || *k == "spreading-depth-limit"))
            }
            _ => false,
        };
        idx += 1;
        if protected_set {
            continue;
        }
        let block = |lines: &[String], start: usize| -> (Vec<char>, String) {
            // the text from this line on; the block after the first `{`
            let text: String = lines[start - 1..].join("\n");
            let cs: Vec<char> = text.chars().collect();
            let k = cs.iter().position(|c| *c == '{').map(|k| k + 1).unwrap_or(cs.len());
            let (body, after) = brace_scan(&cs, k);
            (body, cs[after..].iter().collect())
        };
        match w.as_slice() {
            ["smem", "--enable", ..] | ["smem", "-e", ..] | ["smem", "--on", ..] => cfg.enabled = true,
            ["smem", "--set", "learning", "on", ..] | ["smem", "--set", "enabled", "on", ..] => cfg.enabled = true,
            ["smem", "--set", "database", v, ..] => {
                if *v == "file" || *v == "memory" {
                    cfg.database = v.to_string();
                }
            }
            ["smem", "--set", "path", v, ..] => cfg.path = v.to_string(),
            ["smem", "--set", "append", v, ..] => cfg.append = *v == "on",
            ["smem", "--set", "activate-on-query", v, ..] => cfg.activate_on_query = *v == "on",
            ["smem", "--set", "activation-mode", v, ..] => {
                if !cfg.spreading {
                    cfg.frequency = *v == "frequency";
                    cfg.base_level = *v == "base-level";
                }
            }
            ["smem", "--set", "base-decay", v, ..] => {
                if let Some(d) = num(v) {
                    if d > 0.0 {
                        cfg.base_decay = d;
                    }
                }
            }
            ["smem", "--set", "base-update-policy", v, ..] => {
                cfg.base_update = match *v {
                    "naive" => BaseUpdate::Naive,
                    "incremental" => BaseUpdate::Incremental,
                    "stable" => BaseUpdate::Stable,
                    _ => cfg.base_update,
                }
            }
            ["smem", "--set", "base-incremental-threshes", v, ..] => {
                let t: String = v.chars().map(|c| if c == ',' { ' ' } else { c }).collect();
                let toks: Vec<&str> = t.split(' ').filter(|x| !x.is_empty()).collect();
                let parsed: Option<Vec<i64>> = toks.iter().map(|x| lean::to_int(x)).collect();
                if let Some(ks) = parsed {
                    if !ks.is_empty() {
                        let nn: Vec<u64> = ks.iter().filter(|i| **i >= 0).map(|i| *i as u64).collect();
                        let mut d = lean::erase_dups(&nn);
                        d.sort();
                        cfg.base_threshes = d;
                    }
                }
            }
            ["smem", "--set", "base-unused-age-offset", v, ..] => cfg.base_offset = lean::to_nat(v).unwrap_or(cfg.base_offset),
            ["smem", "--set", "base-inhibition", v, ..] => cfg.base_inhibition = *v == "on",
            ["smem", "--set", "thresh", v, ..] => cfg.thresh = lean::to_nat(v).unwrap_or(cfg.thresh),
            ["smem", "--set", "activate-on-add", v, ..] => cfg.activate_on_add = *v == "on",
            ["smem", "--set", "spreading", v, ..] => {
                if *v == "on" {
                    if cfg.base_level {
                        cfg.spreading = true;
                    }
                } else {
                    cfg.spreading = false;
                }
            }
            ["smem", "--set", "spreading-loop-avoidance", v, ..] => cfg.sp_loop = *v == "on",
            ["smem", "--set", "spreading-wma-source", v, ..] => cfg.sp_wma_source = *v == "on",
            ["smem", "--set", "spreading-edge-updating", v, ..] => cfg.sp_edge_upd = *v == "on",
            ["smem", "--set", "spreading-limit", v, ..] => cfg.sp_limit = lean::to_nat(v).unwrap_or(cfg.sp_limit),
            ["smem", "--set", "spreading-depth-limit", v, ..] => cfg.sp_depth = lean::to_nat(v).unwrap_or(cfg.sp_depth),
            ["smem", "--set", "spreading-baseline", v, ..] => {
                if let Some(x) = num(v) {
                    if x > 0.0 {
                        cfg.sp_baseline = x;
                    }
                }
            }
            ["smem", "--set", "spreading-continue-probability", v, ..] => {
                if let Some(x) = num(v) {
                    if x > 0.0 {
                        cfg.sp_continue = x;
                    }
                }
            }
            ["smem", "--set", "spreading-edge-update-factor", v, ..] => {
                if let Some(x) = num(v) {
                    if x > 0.0 {
                        cfg.sp_edge_factor = x;
                    }
                }
            }
            ["smem", "--add", ..] | ["smem", "-a", ..] => {
                let (body, after) = block(&lines, idx);
                let mut toks = tokenize(&body);
                let mut p = P::new(&mut toks);
                match add_clauses(&mut p) {
                    Ok(cls) => cfg.ops.push(SMemOp::Add(cls)),
                    Err(e) => return Err(format!("in smem --add: {}", e)),
                }
                lines = after.split('\n').map(|s| s.to_string()).collect();
                idx = 0;
            }
            ["smem", "--clear"] => {
                if store_open(&cfg) {
                    cfg.ops.push(SMemOp::Clear);
                }
            }
            ["smem", "--backup", f] => {
                if store_open(&cfg) {
                    cfg.ops.push(SMemOp::Backup(f.to_string()));
                }
            }
            ["smem", "--init"] => cfg.ops.push(SMemOp::Init),
            ["smem", o, ..] if *o == "--remove" || *o == "-r" || *o == "--query" || *o == "-q" => {
                let is_remove = *o == "--remove" || *o == "-r";
                let (body, after) = block(&lines, idx);
                let mut toks = tokenize(&body);
                let mut p = P::new(&mut toks);
                if is_remove {
                    match remove_clause(&mut p) {
                        Ok((r, a)) => cfg.ops.push(SMemOp::Remove(r, a)),
                        Err(e) => return Err(format!("in smem --remove: {}", e)),
                    }
                } else {
                    match query_clauses(&mut p) {
                        Ok(els) => cfg.ops.push(SMemOp::Query(els)),
                        Err(e) => return Err(format!("in smem --query: {}", e)),
                    }
                }
                lines = after.split('\n').map(|s| s.to_string()).collect();
                idx = 0;
            }
            _ => {}
        }
    }
    Ok(cfg)
}

// ---------------------------------------------------------------- agent settings

#[derive(Clone, Debug)]
pub struct AgentCfg {
    pub max_elab: u64,
    pub max_goal_depth: u64,
    pub wait_snc: bool,
    pub keep_top_oprefs: bool,
    pub rl_learning: Option<bool>,
    pub alpha: f64,
    pub gamma: f64,
    pub temporal_extension: bool,
    pub hrl_discount: bool,
    pub policy: String,
    pub lambda: f64,
    pub et_tolerance: f64,
    pub decay: String,
    pub eta: f64,
    pub theta: f64,
    pub temporal_discount: bool,
}

impl Default for AgentCfg {
    fn default() -> Self {
        AgentCfg {
            max_elab: 100,
            max_goal_depth: 100,
            wait_snc: false,
            keep_top_oprefs: false,
            rl_learning: None,
            alpha: 0.3,
            gamma: 0.9,
            temporal_extension: true,
            hrl_discount: false,
            policy: "sarsa".into(),
            lambda: 0.0,
            et_tolerance: 0.001,
            decay: "normal".into(),
            eta: 1.0,
            theta: 0.1,
            temporal_discount: true,
        }
    }
}

/// `agentConfig`.
pub fn agent_config(src: &str) -> AgentCfg {
    let on_off = |v: &str| v == "on" || v == "true" || v == "1";
    let mut c = AgentCfg::default();
    for &l in cmd_lines(src).iter() {
        if !matches!(head(l), "soar" | "max-elaborations" | "waitsnc" | "rl") {
            continue;
        }
        let w = words(before_hash(l));
        match w.as_slice() {
            ["soar", "max-elaborations", n] | ["max-elaborations", n] => {
                if let Some(k) = lean::to_nat(n) {
                    if k > 0 {
                        c.max_elab = k;
                    }
                }
            }
            ["soar", "max-goal-depth", n] => {
                if let Some(k) = lean::to_nat(n) {
                    if k > 1 {
                        c.max_goal_depth = k;
                    }
                }
            }
            ["soar", "wait-snc", v] => c.wait_snc = on_off(v),
            ["waitsnc", "-e"] | ["waitsnc", "--on"] | ["waitsnc", "--enable"] => c.wait_snc = true,
            ["waitsnc", "-d"] | ["waitsnc", "--off"] | ["waitsnc", "--disable"] => c.wait_snc = false,
            ["soar", "keep-all-top-oprefs", v] => c.keep_top_oprefs = on_off(v),
            ["rl", "--set", k, v] | ["rl", "-s", k, v] => {
                let in01 = |x: f64| (0.0..=1.0).contains(&x);
                match *k {
                    "learning" => c.rl_learning = Some(on_off(v)),
                    "learning-rate" => {
                        if let Some(x) = num(v) {
                            if in01(x) {
                                c.alpha = x
                            }
                        }
                    }
                    "discount-rate" => {
                        if let Some(x) = num(v) {
                            if in01(x) {
                                c.gamma = x
                            }
                        }
                    }
                    "temporal-extension" => c.temporal_extension = on_off(v),
                    "hrl-discount" => c.hrl_discount = on_off(v),
                    "temporal-discount" => c.temporal_discount = on_off(v),
                    "learning-policy" => {
                        if ["sarsa", "q-learning", "on-policy-gq-lambda", "off-policy-gq-lambda"].contains(v) {
                            c.policy = v.to_string()
                        }
                    }
                    "decay-mode" => {
                        if ["normal", "exp", "log", "delta-bar-delta"].contains(v) {
                            c.decay = v.to_string()
                        }
                    }
                    "eligibility-trace-decay-rate" => {
                        if let Some(x) = num(v) {
                            if in01(x) {
                                c.lambda = x
                            }
                        }
                    }
                    "eligibility-trace-tolerance" => {
                        if let Some(x) = num(v) {
                            if x > 0.0 {
                                c.et_tolerance = x
                            }
                        }
                    }
                    "step-size-parameter" => {
                        if let Some(x) = num(v) {
                            if in01(x) {
                                c.eta = x
                            }
                        }
                    }
                    "meta-learning-rate" => {
                        if let Some(x) = num(v) {
                            if in01(x) {
                                c.theta = x
                            }
                        }
                    }
                    _ => {}
                }
            }
            ["rl", "--enable"] | ["rl", "-e"] | ["rl", "--on"] => c.rl_learning = Some(true),
            ["rl", "--disable"] | ["rl", "-d"] | ["rl", "--off"] => c.rl_learning = Some(false),
            _ => {}
        }
    }
    c
}

// ---------------------------------------------------------------- exploration

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Policy {
    First,
    Last,
    Softmax,
    EpsilonGreedy,
    Boltzmann,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reduction {
    Exponential,
    Linear,
}

#[derive(Clone, Copy, Debug)]
pub struct Reducible {
    pub value: f64,
    pub policy: Reduction,
    pub exp_rate: f64,
    pub lin_rate: f64,
}

impl Reducible {
    fn new(value: f64) -> Reducible {
        Reducible { value, policy: Reduction::Exponential, exp_rate: 1.0, lin_rate: 0.0 }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ExploreCfg {
    pub policy: Policy,
    pub epsilon: Reducible,
    pub temperature: Reducible,
    pub auto_reduce: bool,
    pub avg: bool,
}

impl Default for ExploreCfg {
    fn default() -> Self {
        ExploreCfg {
            policy: Policy::Softmax,
            epsilon: Reducible::new(0.1),
            temperature: Reducible::new(25.0),
            auto_reduce: false,
            avg: false,
        }
    }
}

/// `exploreConfig`: the exploration settings and the `srand` seed.
pub fn explore_config(src: &str) -> (ExploreCfg, Option<u32>) {
    let red = |r: &mut Reducible, pol: &str| {
        if pol == "linear" {
            r.policy = Reduction::Linear
        } else if pol == "exponential" {
            r.policy = Reduction::Exponential
        }
    };
    let rate = |r: &mut Reducible, pol: &str, x: &str| {
        if let Some(v) = num(x) {
            if pol == "linear" {
                if v >= 0.0 {
                    r.lin_rate = v
                }
            } else if pol == "exponential" && (0.0..=1.0).contains(&v) {
                r.exp_rate = v
            }
        }
    };
    let mut c = ExploreCfg::default();
    let mut seed = None;
    for &l in cmd_lines(src).iter() {
        if !matches!(head(l), "decide" | "indifferent-selection" | "srand" | "numeric-indifferent-mode") {
            continue;
        }
        let w = words(before_hash(l));
        let sel: Option<&[&str]> = match w.as_slice() {
            ["decide", "indifferent-selection", r @ ..] => Some(r),
            ["indifferent-selection", r @ ..] => Some(r),
            _ => None,
        };
        if let Some(r) = sel {
            match r {
                ["--first"] | ["-f"] => c.policy = Policy::First,
                ["--last"] | ["-l"] => c.policy = Policy::Last,
                ["--softmax"] | ["-s"] => c.policy = Policy::Softmax,
                ["--epsilon-greedy"] | ["-g"] => c.policy = Policy::EpsilonGreedy,
                ["--boltzmann"] | ["-b"] => c.policy = Policy::Boltzmann,
                ["--epsilon", x] | ["-e", x] => {
                    if let Some(v) = num(x) {
                        if (0.0..=1.0).contains(&v) {
                            c.epsilon.value = v
                        }
                    }
                }
                ["--temperature", x] | ["-t", x] => {
                    if let Some(v) = num(x) {
                        if v > 0.0 {
                            c.temperature.value = v
                        }
                    }
                }
                ["--auto-reduce", v] | ["-a", v] => c.auto_reduce = *v == "on",
                ["--reduction-policy", "epsilon", p] | ["-p", "epsilon", p] => red(&mut c.epsilon, p),
                ["--reduction-policy", "temperature", p] | ["-p", "temperature", p] => red(&mut c.temperature, p),
                ["--reduction-rate", "epsilon", p, x] | ["-r", "epsilon", p, x] => rate(&mut c.epsilon, p, x),
                ["--reduction-rate", "temperature", p, x] | ["-r", "temperature", p, x] => rate(&mut c.temperature, p, x),
                _ => {}
            }
            continue;
        }
        match w.as_slice() {
            ["decide", "numeric-indifferent-mode", m] | ["numeric-indifferent-mode", m] => {
                if *m == "--avg" || *m == "-a" {
                    c.avg = true
                } else if *m == "--sum" || *m == "-s" {
                    c.avg = false
                }
            }
            ["srand", n] | ["decide", "srand", n] => seed = Some(lean::to_nat_bang_u32(n)),
            _ => {}
        }
    }
    (c, seed)
}

/// `multiAttributes`: (attribute, n), most recent first.
pub fn multi_attributes(src: &str) -> Vec<(String, u64)> {
    let mut acc: Vec<(String, u64)> = Vec::new();
    for &l in cmd_lines(src).iter() {
        if !matches!(head(l), "multi-attributes" | "production") {
            continue;
        }
        let w = words(before_hash(l));
        let (a, n) = match w.as_slice() {
            ["multi-attributes", a] | ["production", "optimize-attribute", a] => (a.to_string(), 10),
            ["multi-attributes", a, n] | ["production", "optimize-attribute", a, n] => (a.to_string(), lean::to_nat_bang(n)),
            _ => continue,
        };
        acc.retain(|x| x.0 != a);
        acc.insert(0, (a, n));
    }
    acc
}

/// The multi-attribute declarations each rule of `src` is loaded under (Soar orders a rule's
/// conditions with the declarations made before it), starting from `init`; and the list in
/// effect at the end. Lists are most recent first.
pub fn multi_attributes_by_prod(src: &str, init: &[(String, u64)]) -> (std::collections::HashMap<String, std::sync::Arc<Vec<(String, u64)>>>, Vec<(String, u64)>) {
    let mut acc: Vec<(String, u64)> = init.to_vec();
    let mut out = std::collections::HashMap::new();
    // (rules between two declarations share one copy)
    let mut shared: Option<std::sync::Arc<Vec<(String, u64)>>> = None;
    for &l in cmd_lines(src).iter() {
        let t = before_hash(l);
        let w = if matches!(head(l), "multi-attributes" | "production") { words(t) } else { vec![] };
        let (a, n) = match w.as_slice() {
            ["multi-attributes", a] | ["production", "optimize-attribute", a] => (a.to_string(), 10),
            ["multi-attributes", a, n] | ["production", "optimize-attribute", a, n] => (a.to_string(), lean::to_nat_bang(n)),
            _ => {
                let tt = t.trim_start();
                if let Some(r) = tt.strip_prefix("sp") {
                    let r = r.trim_start();
                    if let Some(r) = r.strip_prefix('{') {
                        let name: String = r.trim_start().chars().take_while(|c| !c.is_whitespace() && *c != '(').collect();
                        if !name.is_empty() {
                            let v = shared.get_or_insert_with(|| std::sync::Arc::new(acc.clone())).clone();
                            out.insert(name, v);
                        }
                    }
                }
                continue;
            }
        };
        shared = None;
        match acc.iter_mut().find(|x| x.0 == a) {
            Some(x) => x.1 = n,
            None => acc.insert(0, (a, n)),
        }
    }
    (out, acc)
}

/// `predefinedSyms`: Soar's predefined symbols in creation order.
/// The first word of a line as `words(before_hash(l))` gives it ("" for none), without
/// collecting the rest.
fn head(l: &str) -> &str {
    lean::line_head(l, true)
}

/// The lines of `src` whose first non-blank character is a letter: every line a command
/// can start on (rule bodies start theirs with `(`, `^`, `-`, `}` and the like). The
/// configuration scans below each look only at such lines, so they share one pass over
/// the source (remembered for the last source scanned).
fn cmd_lines(src: &str) -> Vec<&str> {
    thread_local! {
        static LAST: std::cell::RefCell<Option<(String, std::rc::Rc<Vec<(usize, usize)>>)>> = const { std::cell::RefCell::new(None) };
    }
    let spans = LAST.with(|c| match &*c.borrow() {
        Some((t, v)) if t == src => Some(v.clone()),
        _ => None,
    });
    let spans = spans.unwrap_or_else(|| {
        let mut v = vec![];
        let mut at = 0usize;
        for l in src.split('\n') {
            let first = l.bytes().find(|&c| !matches!(c, b' ' | b'\t' | b'\r'));
            if first.is_some_and(|c| c.is_ascii_alphabetic()) {
                v.push((at, at + l.len()));
            }
            at += l.len() + 1;
        }
        let v = std::rc::Rc::new(v);
        LAST.with(|c| *c.borrow_mut() = Some((src.to_string(), v.clone())));
        v
    });
    spans.iter().map(|&(a, b)| &src[a..b]).collect()
}

pub fn predefined_syms() -> Vec<String> {
    let mut v = vec!["\n".to_string()];
    v.extend(
        "@ problem-space state operator superstate io object attribute impasse choices none constraint-failure no-change multiple item-count non-numeric-count constant conflict tie item non-numeric quiescence t nil type goal name"
            .split(' ')
            .map(|s| s.to_string()),
    );
    v.extend(["Memory System Recall", "Architecture", "[STI]"].iter().map(|s| s.to_string()));
    v.extend(
        "input-link output-link reward-link reward value epmem command result retrieved status match-score cue-size normalized-match-score match-cardinality memory-id present-id no-memory graph-match mapping node cue success failure bad-cmd retrieve next previous query neg-query before after prohibit yes no smem depth-retrieved activation depth store-new link-to-new-ltm link-to-ltm store math-query less greater less-or-equal greater-or-equal max min"
            .split(' ')
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string()),
    );
    v
}

/// `symbolOrder`: constants in the order Soar would first make them.
pub fn symbol_order(src: &str) -> Vec<Sym> {
    let skip = |t: &str| {
        t.starts_with('<')
            || t.starts_with("-->")
            || t == "-"
            || t == "+"
            || t == "!"
            || t == "~"
            || t == "="
            || t == ">"
            || t == "<"
            || t == "@"
            || t.starts_with(':')
            || t == "sp"
    };
    // (`dedupFirst` as the symbols come)
    let mut seen: crate::kernel::fx::FxSet<Sym> = Default::default();
    let mut all: Vec<Sym> = Vec::new();
    let mut push = |y: Sym| {
        if !seen.contains(&y) {
            seen.insert(y.clone());
            all.push(y);
        }
    };
    predefined_syms().into_iter().map(|s| Sym::Str(s.into())).for_each(&mut push);
    RHS_FUNCTIONS.iter().filter(|r| r.kernel).map(|r| Sym::str(r.name)).for_each(&mut push);
    // (a token text seen before gives the same symbol again)
    let mut raw: crate::kernel::fx::FxSet<String> = Default::default();
    let mut cs: Vec<char> = Vec::new();
    let mut wb = String::new();
    for l in src.split('\n') {
        let l = before_hash(l);
        cs.clear();
        cs.extend(l.chars());
        parse::tokenize_with(&cs, &mut |t| {
            let w: &str = match &t {
                parse::TokRef::Sym(x) => {
                    wb.clear();
                    wb.extend(x.iter());
                    &wb
                }
                parse::TokRef::SymOwned(x) => x,
                parse::TokRef::Quoted(q) => {
                    push(Sym::Str(crate::sym::IStr::from(q.clone())));
                    return;
                }
                _ => return,
            };
            if skip(w) || raw.contains(w) {
                return;
            }
            raw.insert(w.to_string());
            if w.starts_with('|') && w.ends_with('|') && w.chars().count() >= 2 {
                let inner: String = { let v: Vec<char> = w.chars().collect(); v[1..v.len() - 1].iter().collect() };
                push(Sym::Str(crate::sym::IStr::from(inner)));
            } else {
                push(const_of(w));
            }
        });
    }
    drop(push);
    all
}

#[allow(unused)]
fn _uses(_: parse::Tok) {}
