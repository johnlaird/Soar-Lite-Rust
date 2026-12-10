//! `production` (Soar 9.6.6 `cli_production.cpp`): matches, firing counts, excise.

use super::Agent;
use crate::agent::decide::default_choose;
use crate::agent::matchglue::Pend;

impl Agent {
    pub fn cmd_production(&mut self, argv: &[String]) -> Result<String, String> {
        match argv.get(1).map(|s| s.as_str()) {
            Some("matches") => self.prod_matches(&argv[1..]),
            Some("firing-counts") => self.prod_firing_counts(&argv[1..]),
            Some("excise") => self.prod_excise(&argv[1..]),
            Some(x) => Err(format!("Warning: 'production {}' is not yet implemented in Soar-Lite.\n", x)),
            None => Err("Warning: 'production' without a subcommand is not yet implemented in Soar-Lite.\n".into()),
        }
    }

    /// The current match set (Soar's `ms_o_assertions`, `ms_i_assertions`, `ms_retractions`),
    /// computed on a copy of the state as the next elaboration cycle would see it.
    pub fn match_set(&self) -> Pend {
        let mut s = self.st.clone();
        s.retag();
        s.rete_sync(&self.pm);
        let pd = s.pending(&self.pm);
        s.rete_note(&pd);
        let _ = default_choose;
        s.rete_order(pd)
    }

    /// `production matches` without a production: the match set by rule name and match goal.
    fn prod_matches(&mut self, argv: &[String]) -> Result<String, String> {
        let mut asserts = true;
        let mut retracts = true;
        for a in &argv[1..] {
            match a.as_str() {
                "-a" | "--assertions" => retracts = false,
                "-r" | "--retractions" => asserts = false,
                "-n" | "--names" | "-c" | "--count" => {}
                _ => return Err(format!("Warning: 'matches {}' is not yet implemented in Soar-Lite.\n", a)),
            }
        }
        self.names.sync(&self.st);
        let pd = self.match_set();
        let goal_at = |l: u64| self.st.goals.iter().find(|g| g.level == l).map(|g| g.id).unwrap_or(0);
        // `print_match_set` with no WME detail: entries are pushed on the front of a list,
        // one per (rule, goal), counting repeats
        let group = |items: Vec<(String, u64)>| -> Vec<(String, u64, u64)> {
            let mut tr: Vec<(String, u64, u64)> = vec![];
            for (n, g) in items {
                match tr.iter_mut().find(|e| e.0 == n && e.1 == g) {
                    Some(e) => e.2 += 1,
                    None => tr.insert(0, (n, g, 1)),
                }
            }
            tr
        };
        let line = |a: &Agent, (n, g, c): &(String, u64, u64)| -> String {
            format!("  {}  [{}] {}\n", n, a.names.name(*g), if *c > 1 { format!("({})", c) } else { String::new() })
        };
        let mut o = String::new();
        if asserts {
            o.push_str("O Assertions:\n");
            for e in group(pd.o_ass.iter().map(|m| (m.prod.name.clone(), goal_at(m.level))).collect()) {
                o.push_str(&line(self, &e));
            }
            o.push_str("I Assertions:\n");
            for e in group(pd.i_ass.iter().map(|m| (m.prod.name.clone(), goal_at(m.level))).collect()) {
                o.push_str(&line(self, &e));
            }
        }
        if retracts {
            o.push_str("Retractions:\n");
            for e in group(pd.retr.iter().filter(|i| !i.just()).map(|i| (i.name.clone(), i.goal)).collect()) {
                o.push_str(&line(self, &e));
            }
        }
        self.print(&o);
        Ok(String::new())
    }

    /// `production firing-counts [N] [name]`.
    fn prod_firing_counts(&mut self, argv: &[String]) -> Result<String, String> {
        let mut n: i64 = -1;
        let mut name: Option<String> = None;
        for a in &argv[1..] {
            match a.parse::<i64>() {
                Ok(k) => n = k,
                Err(_) => name = Some(a.clone()),
            }
        }
        let count = |p: &str| self.st.stats.per_prod.get(p).copied().unwrap_or(0);
        let mut fs: Vec<(String, u64)> = match &name {
            Some(p) => {
                if !self.pm.iter().any(|q| &q.name == p) {
                    return Err("Production not found.".into());
                }
                vec![(p.clone(), count(p))]
            }
            None => {
                // Soar's production list holds the newest rule first; `firing-counts 0` lists
                // only the rules that have not fired
                let v: Vec<(String, u64)> = self.pm.iter().rev().map(|p| (p.name.clone(), count(&p.name))).filter(|e| n != 0 || e.1 == 0).collect();
                if v.is_empty() {
                    return Err("No productions in memory of those type(s).".into());
                }
                v
            }
        };
        fs.sort_by_key(|e| e.1);
        let mut o = String::new();
        for (i, (p, c)) in fs.iter().rev().enumerate() {
            if n > 0 && i as i64 >= n {
                break;
            }
            o.push_str(&format!("{:>6}:  {}\n", c, p));
        }
        Ok(o)
    }

    /// `production excise name…` / `--all` / `--user`.
    fn prod_excise(&mut self, argv: &[String]) -> Result<String, String> {
        let mut o = String::new();
        for a in &argv[1..] {
            match a.as_str() {
                "-a" | "--all" | "-u" | "--user" => {
                    let k = self.pm.len();
                    self.pm.clear();
                    o.push_str(&format!("{} production{} excised.\n", k, if k == 1 { "" } else { "s" }));
                }
                p => {
                    if !self.pm.iter().any(|q| q.name == p) {
                        return Err(format!("Production not found: {}", p));
                    }
                    self.pm.retain(|q| q.name != p);
                    o.push_str("1 production excised.\n");
                }
            }
        }
        Ok(o)
    }
}

pub(crate) const PRODUCTION_HELP: &str = "==================================================================\n-               Production Sub-Commands and Options              -\n==================================================================\nproduction                    [? | help]\n------------------------------------------------------------------\nproduction break              [--clear --print]\nproduction break              --set <prod-name>\n------------------------------------------------------------------\nproduction excise             <production-name>\nproduction excise             [--all --chunks --default ]\n                              [--never-fired --rl       ]\n                              [--task --templates --user]\n------------------------------------------------------------------\nproduction find               [--lhs --rhs         ] <pattern>\n                              [--show-bindings     ]\n                              [--chunks --nochunks ]\n------------------------------------------------------------------\nproduction firing-counts      [--all --chunks --default --rl]  [n]\n                              [--task --templates --user --fired]\nproduction firing-counts      <prod-name>\n------------------------------------------------------------------\nproduction matches            [--names --count  ]  <prod-name>\n                              [--timetags --wmes]\nproduction matches            [--names --count  ] [--assertions ]\n                              [--timetags --wmes] [--retractions]\n------------------------------------------------------------------\nproduction memory-usage       [options] [max]                        \nproduction memory-usage       <production_name>                      \n------------------------------------------------------------------\nproduction optimize-attribute [symbol [n]]\n------------------------------------------------------------------\nproduction watch              [--disable --enable] <prod-name>\n------------------------------------------------------------------\n\nFor a detailed explanation of sub-commands:    help production\n";
