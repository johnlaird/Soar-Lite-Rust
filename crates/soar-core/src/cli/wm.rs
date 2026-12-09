//! `wm` (Soar 9.6.6 `cli_wm.cpp`): adding and removing elements by hand. They are input
//! elements: they keep their timetag until removed.

use super::Agent;
use crate::parse::const_of;
use crate::sym::{Sym, Wme};

impl Agent {
    pub fn cmd_wm(&mut self, argv: &[String]) -> Result<String, String> {
        match argv.get(1).map(|s| s.as_str()) {
            Some("add") => self.wm_add(argv),
            Some("remove") => self.wm_remove(argv),
            Some("activation") if argv.len() == 2 => Ok(super::excluded::WMA.into()),
            Some("activation") => Ok("Warning: working-memory activation is not supported in Soar-Lite (the feature is excluded).\n".into()),
            _ => Err("Warning: this 'wm' option is not yet implemented in Soar-Lite.\n".into()),
        }
    }

    /// A new identifier made by `wm add` (`make_new_identifier('I', …)`).
    fn new_cli_id(&mut self) -> u64 {
        self.names.sync(&self.st);
        let n = self.st.next_id;
        self.st.next_id += 1;
        self.names.arch.insert(n, 'I');
        self.names.sync(&self.st);
        n
    }

    fn wm_add(&mut self, argv: &[String]) -> Result<String, String> {
        if argv.len() < 5 || argv.len() > 6 {
            return Err("Syntax: wm add id [^]attribute value [+]".into());
        }
        let acc = argv.len() == 6 && argv[5] == "+";
        self.names.sync(&self.st);
        let id = self.names.lookup(&argv[2]).ok_or("Invalid identifier")?;
        let at = argv[3].strip_prefix('^').unwrap_or(&argv[3]).to_string();
        let attr = if at == "*" { Sym::Id(self.new_cli_id()) } else { self.read_sym(&at)? };
        let val = if argv[4] == "*" { Sym::Id(self.new_cli_id()) } else { self.read_sym(&argv[4])? };
        let w = Wme { id, attr, val, acc, dup: 0 };
        let t = self.st.t_next;
        self.st.t_next += 1;
        self.st.tt.push((w.clone(), t));
        self.st.input.push(w.clone());
        self.cli_wmes.push(w);
        Ok(format!("Timetag: {}", t))
    }

    fn read_sym(&self, t: &str) -> Result<Sym, String> {
        if let Some(n) = self.names.lookup(t) {
            return Ok(Sym::Id(n));
        }
        Ok(const_of(t))
    }

    fn wm_remove(&mut self, argv: &[String]) -> Result<String, String> {
        if argv.len() != 3 {
            return Err("Syntax: wm remove <time-tag>".into());
        }
        let t: u64 = argv[2].parse().unwrap_or(0);
        if t == 0 {
            return Err("<time-tag> must be positive".into());
        }
        if let Some(k) = self.cli_wmes.iter().position(|w| self.disp_tt(w) == t) {
            let w = self.cli_wmes.remove(k);
            self.st.input.retain(|x| *x != w);
            self.st.tt.retain(|(x, tt)| !(*x == w && *tt == t));
        }
        Ok(String::new())
    }
}
