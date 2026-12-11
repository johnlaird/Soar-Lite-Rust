//! `wm` (Soar 9.6.6 `cli_wm.cpp`): adding and removing elements by hand. They are input
//! elements: they keep their timetag until removed.

use super::Agent;
use crate::parse::const_of;

impl Agent {
    pub fn cmd_wm(&mut self, argv: &[String]) -> Result<String, String> {
        match argv.get(1).map(|s| s.as_str()) {
            Some("add") => self.wm_add(argv),
            Some("remove") => self.wm_remove(argv),
            Some("activation") if cfg!(feature = "wma") => self.cmd_wma(argv),
            Some("activation") if argv.len() == 2 => Ok(super::excluded::WMA.into()),
            Some("activation") => Ok("Warning: working-memory activation is not supported in Soar-Lite (the feature is excluded).\n".into()),
            Some("watch") => self.wm_watch(argv),
            Some("?") | Some("help") => Ok(format!("{}command failed (see return string for details)\n", WM_HELP)),
            None => Err("The 'wm' commands contains commands and settings related to working memomory: add, remove, activation and watch.\n\nUse 'wm ?' to see an overview of the command or 'help wm' to read the manual page.".into()),
            _ => Err("Invalid wm command.  Use 'wm ?' to see a list of valid settings.".into()),
        }
    }

    /// `wm watch` (`ParseWMEWatch`, `DoWatchWMEs`): filters on the `=>WM:`/`<=WM:` trace.
    fn wm_watch(&mut self, argv: &[String]) -> Result<String, String> {
        const OPTS: &[super::opts::Opt] = &[('a', "add-filter", 0), ('r', "remove-filter", 0), ('l', "list-filter", 0), ('R', "reset-filter", 0), ('t', "type", 1)];
        const SYNTAX: &str = "Syntax: wm watch -[a|r]  -t <type>  <pattern>\nwm watch -[l|R] [-t <type>]";
        let (opts, rest) = super::opts::process_options(&argv[1..], OPTS).map_err(|e| format!("{}\nUse 'wm ?' or 'help wm' to learn more about the wm command.", e))?;
        let mut mode = 'l';
        let (mut adds, mut rems) = (false, false);
        for (c, a) in opts {
            match c {
                't' => match a.as_str() {
                    "adds" => adds = true,
                    "removes" => rems = true,
                    "both" => {
                        adds = true;
                        rems = true
                    }
                    _ => return Err(format!("Invalid wme filter type, got: {}", a)),
                },
                m => mode = m,
            }
        }
        if mode == 'a' || mode == 'r' {
            if !adds && !rems {
                return Err("Wme type required.".into());
            }
            if rest.len() != 3 {
                return Err(SYNTAX.into());
            }
            let comp = |a: &Agent, s: &str, what: &str| -> Result<crate::sym::Sym, String> {
                let looks_id = {
                    let b = s.as_bytes();
                    b.len() > 1 && b[0].is_ascii_alphabetic() && s[1..].bytes().all(|c| c.is_ascii_digit())
                };
                if looks_id {
                    return a.k.find_id_name(s).map(crate::sym::Sym::Id).ok_or_else(|| format!("Invalid {}, got: {}", what, s));
                }
                Ok(const_of(s))
            };
            let i = comp(self, &rest[0], "id")?;
            let at = comp(self, &rest[1], "attribute")?;
            let v = comp(self, &rest[2], "value")?;
            let pos = self.k.wme_filters.iter().position(|f| f.0 == i && f.1 == at && f.2 == v && f.3 == adds && f.4 == rems);
            if mode == 'a' {
                if pos.is_some() {
                    return Err("That WME filter already exists.".into());
                }
                let text = format!("({} ^{} {})", self.k.sname(&i), self.k.sname(&at), self.k.sname(&v));
                self.k.wme_filters.insert(0, (i, at, v, adds, rems, text));
            } else {
                match pos {
                    Some(k) => {
                        self.k.wme_filters.remove(k);
                    }
                    None => return Err("The specified WME filter was not found.".into()),
                }
            }
            return Ok(String::new());
        }
        if !rest.is_empty() {
            return Err(SYNTAX.into());
        }
        if !adds && !rems {
            adds = true;
            rems = true;
        }
        let hit = |f: &(crate::sym::Sym, crate::sym::Sym, crate::sym::Sym, bool, bool, String)| adds && f.3 || rems && f.4;
        let line = |w: &str, f: &(crate::sym::Sym, crate::sym::Sym, crate::sym::Sym, bool, bool, String)| format!("{}: {} {} {}\n", w, f.5, if f.3 { "adds" } else { "" }, if f.4 { "removes" } else { "" });
        let mut o = String::new();
        if mode == 'l' {
            for f in &self.k.wme_filters {
                if hit(f) {
                    o.push_str(&line("wme filter", f));
                }
            }
        } else {
            // (Soar's unlinking loses filters after the first removed one when several match;
            // this removes exactly the matching ones)
            let (gone, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut self.k.wme_filters).into_iter().partition(|f| hit(f));
            self.k.wme_filters = kept;
            if gone.is_empty() {
                return Err("The specified WME filter was not found.".into());
            }
            for f in &gone {
                o.push_str(&line("Removed", f));
            }
        }
        self.print(&o);
        Ok(String::new())
    }

    /// `wm add` (`DoAddWME`).
    fn wm_add(&mut self, argv: &[String]) -> Result<String, String> {
        if argv.len() < 5 || argv.len() > 6 {
            return Err("Syntax: wm add id [^]attribute value [+]".into());
        }
        let acc = argv.len() == 6 && argv[5] == "+";
        let id = match self.read_id_or_var(&argv[2]) {
            Some(g) => self.k.gsym(g),
            None => return Err("Invalid identifier".into()),
        };
        let level = self.k.idd(id).level;
        let at = argv[3].strip_prefix('^').unwrap_or(&argv[3]).to_string();
        let attr = if at == "*" { self.k.make_id(b'I', level) } else { self.read_ksym(&at, level, "Invalid attribute.")? };
        let val = if argv[4] == "*" { self.k.make_id(b'I', level) } else { self.read_ksym(&argv[4], level, "Invalid value.")? };
        let t = self.k.cli_add_wme(id, attr, val, acc);
        self.emit_events();
        Ok(format!("Timetag: {}", t))
    }

    /// An identifier named or a context variable (`read_id_or_context_var_from_string`).
    fn read_id_or_var(&self, t: &str) -> Option<u64> {
        if t.starts_with('<') {
            return self.read_context_id(t).ok();
        }
        self.k.find_id_name(t)
    }

    /// A value read as Soar's lexer reads it: a constant, an identifier (a new one with that
    /// letter if none has the name) or a context variable.
    fn read_ksym(&mut self, t: &str, level: i32, err: &str) -> Result<crate::kernel::sym::Sym, String> {
        if t.starts_with('<') && t.ends_with('>') {
            return match self.read_context_id(t) {
                Ok(g) => Ok(self.k.gsym(g)),
                Err(_) => Err(err.into()),
            };
        }
        let b = t.as_bytes();
        if b.len() > 1 && b[0].is_ascii_alphabetic() && t[1..].bytes().all(|c| c.is_ascii_digit()) {
            if let Some(g) = self.k.find_id_name(t) {
                return Ok(self.k.gsym(g));
            }
            return Ok(self.k.make_id(b[0].to_ascii_uppercase(), level));
        }
        Ok(self.k.syms.intern(&const_of(t)))
    }

    /// `wm remove` (`DoRemoveWME`).
    fn wm_remove(&mut self, argv: &[String]) -> Result<String, String> {
        if argv.len() != 3 {
            return Err("Syntax: wm remove <time-tag>".into());
        }
        let t: u64 = argv[2].parse().unwrap_or(0);
        if t == 0 {
            return Err("<time-tag> must be positive".into());
        }
        self.k.cli_remove_wme(t);
        self.emit_events();
        Ok(String::new())
    }
}

const WM_HELP: &str = "=========================================================\n-               WM Sub-Commands and Options             -\n=========================================================\nwm              [? | help]\n---------------------------------------------------------\nwm add          <id> [^]<attribute> <value> [+]\nwm remove       <timetag>\n---------------------------------------------------------\nwm activation   --get <parameter>         \n                --set <parameter>                 <value> \n                      activation             [ on | OFF ]\n                      petrov-approx          [ on | OFF ]\n                      forgetting             [ ON | off ]\n                      fake-forgetting        [ on | OFF ]\n                      forget-wme                      all   [all, lti]\n                      decay-rate                     -0.5   [0 to 1]\n                      decay-thresh                     -2   [0 to infinity]\n                      max-pow-cache                    10   MB\n                      timers                          off   [off, one]\n                --history <timetag>\n                --stats                                     Prints forgetting stats\n                --timers [<timer>]                          Prints timing results\n                  <timer> = wma_forgetting or wma_history\n---------------------------------------------------------\nwm watch        --add-filter    --type <t>  pattern\n                --remove-filter --type <t>  pattern\n                --list-filter  [--type <t>]\n                --reset-filter [--type <t>]\n                              <t> = adds, removes or both\n---------------------------------------------------------\n\nFor a detailed explanation of sub-commands:       help wm\n";
