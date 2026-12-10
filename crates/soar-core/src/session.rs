//! Building an agent from loaded source text, as soar-lean's `main` does (Lean `Main.lean`):
//! the agent settings, the semantic store (file-backed if so configured) with its load-time
//! commands, symbol ranks, exploration settings and the random seed.

use crate::agent::St;
use crate::config::{self, SMemConfig};
use crate::parse::{self, SMemOp};
use crate::rand::Mt;
use crate::smem::SMemDB;
use crate::store;
use crate::sym::Sym;
use crate::syntax::Production;
use std::collections::HashSet;
use std::path::PathBuf;

/// Where the file-backed stores live: `path` relative to `--db-dir D` if given.
#[derive(Clone, Debug, Default)]
pub struct DbDir(pub Option<String>);

impl DbDir {
    pub fn path(&self, p: &str) -> PathBuf {
        let fp = PathBuf::from(p);
        match &self.0 {
            Some(d) if !fp.is_absolute() => PathBuf::from(d).join(fp),
            _ => fp,
        }
    }
}

/// A built agent: its state, its productions and its semantic-memory settings.
pub struct Built {
    pub st: St,
    pub pm: Vec<Production>,
    pub cfg: SMemConfig,
    pub smem_file: bool,
}

impl Built {
    /// Write the file-backed store when the agent ends (Soar closes its database then).
    pub fn close_store(&self, st: &St, db: &DbDir) -> Result<(), String> {
        if self.smem_file && (self.cfg.enabled || !self.cfg.ops.is_empty()) {
            std::fs::write(db.path(&self.cfg.path), store::render(&store::put_smem(&st.smem))).map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}

/// The semantic store before the file's `smem` commands run, and the symbols in the agent's
/// symbol table while they run: the predefined ones and the constants of the loaded rules
/// (`SMemDB.cliRemove`).
pub fn smem_start(cfg: &SMemConfig, pm: &[Production], db: &DbDir) -> Result<(SMemDB, HashSet<Sym>), String> {
    let smem_file = cfg.database == "file" && !cfg.path.is_empty();
    let fresh = SMemDB::init(cfg);
    let sdb = if smem_file && cfg.append {
        match std::fs::read_to_string(db.path(&cfg.path)).ok() {
            Some(txt) => match store::get_smem(&store::tokens(&txt)) {
                Some(stored) => SMemDB::reopen(&stored, &fresh),
                None => return Err(format!("cannot read the semantic store {}", cfg.path)),
            },
            None => fresh.clone(),
        }
    } else {
        fresh.clone()
    };
    // (only the file's smem commands look at them)
    let agent_syms: HashSet<Sym> = if cfg.ops.is_empty() {
        HashSet::new()
    } else {
        config::symbol_order(&pm.iter().map(|p| p.to_soar()).collect::<Vec<_>>().join("\n")).into_iter().collect()
    };
    Ok((sdb, agent_syms))
}

/// Build an agent from loaded source text `src`, with the `--settings` commands `pre`.
pub fn build(src: &str, pre: &[String], db: &DbDir) -> Result<Built, String> {
    build_with(src, pre, db, None)
}

/// `build` with the productions of `src` already parsed.
pub fn build_with(src: &str, pre: &[String], db: &DbDir, prods: Option<Vec<Production>>) -> Result<Built, String> {
    let ac = config::agent_config(src);
    let cfg = config::smem_config(src).map_err(|e| format!("parse error: {}", e))?;
    let pm = match prods {
        Some(ps) => ps,
        None => parse::parse_file(src).map_err(|e| format!("parse error: {}", e))?,
    };
    let smem_file = cfg.database == "file" && !cfg.path.is_empty();
    let (mut sdb, agent_syms) = smem_start(&cfg, &pm, db)?;
    for o in &cfg.ops {
        sdb.run_op(&|y: &Sym| agent_syms.contains(y), o);
        if let SMemOp::Backup(f) = o {
            std::fs::write(db.path(f), store::render(&store::put_smem(&sdb))).map_err(|e| e.to_string())?;
        }
    }
    let sym_ord = config::symbol_order(src);
    let mut st = St::init();
    st.smem_on = cfg.enabled;
    st.smem = sdb;
    st.max_elab = ac.max_elab;
    st.max_goal_depth = ac.max_goal_depth;
    st.wait_snc = ac.wait_snc;
    st.keep_top_oprefs = ac.keep_top_oprefs;
    st.multi = config::multi_attributes(src);
    st.sym_ix = sym_ord.iter().enumerate().fold(crate::kernel::fx::FxMap::default(), |mut m, (k, y)| {
        m.insert(y.clone(), k as u64);
        m
    });
    st.sym_rank = sym_ord;
    let (xc, seed) = config::explore_config(&format!("{}\n{}", pre.join("\n"), src));
    st.explore = xc;
    st.rng = Mt::seed(seed.unwrap_or(0));
    Ok(Built { st, pm, cfg, smem_file })
}
