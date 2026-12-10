//! `load` and `save` (`cli_load_save.h`, `cli_load_save.cpp`): files of Soar commands, the
//! agent's rules, semantic memory and settings. Rete-network files, percept streams and shared
//! libraries are not part of Soar-Lite; their commands parse as Soar's do and then say so.

use super::opts::{process_options, Opt};
use super::Agent;
use crate::smem::LVal;

const LOAD_HELP: &str = "============================================================\n-               Load Sub-Commands and Options              -\n============================================================\nload                            [? | help]\n------------------------------------------------------------\nload file                       [--all --disable] <filename>\nload file                       [--verbose]     ]\n------------------------------------------------------------\nload library                    <filename> <args...>\n------------------------------------------------------------\nload rete-network               --load <filename>\n------------------------------------------------------------\nload percepts                   --open <filename>\nload percepts                   --close\n------------------------------------------------------------\n\nFor a detailed explanation of sub-commands:        help load\n";
const SAVE_HELP: &str = "======================================================\n-            Save Sub-Commands and Options           -\n======================================================\nsave [? | help]\n------------------------------------------------------\nsave agent                           <filename>\nsave chunks                          <filename>\n------------------------------------------------------\nsave percepts                        --open <filename>\nsave percepts                        [--close --flush]\n------------------------------------------------------\nsave rete-network                    --save <filename>\n------------------------------------------------------\n\nFor a detailed explanation of sub-commands:  help save\n";

/// The options `load` and `save` accept before their sub-command is known.
const OUTER: [Opt; 9] =
    [('c', "close", 0), ('f', "flush", 0), ('o', "open", 2), ('l', "load", 2), ('r', "restore", 2), ('s', "save", 2), ('a', "all", 0), ('d', "disable", 0), ('v', "verbose", 0)];

/// The sub-command, after `LoadCommand::Parse` / `SaveCommand::Parse` checked the options.
fn sub_command(argv: &[String], what: &str) -> Result<String, String> {
    let syntax = format!("Use '{0} ?' or 'help {0}' to learn more about the {0} command.", what);
    let (_, non) = process_options(argv, &OUTER).map_err(|e| format!("{}\n{}", e, syntax))?;
    match non.first() {
        Some(c) => Ok(c.clone()),
        None => Err(format!("File type is required. \n\n{}", syntax)),
    }
}

/// `ParseReteLoad`: a rete-network file is not something Soar-Lite reads or writes.
fn rete_net(argv: &[String]) -> Result<String, String> {
    let mut v = vec!["rete-net".to_string()];
    v.extend(argv.iter().skip(2).cloned());
    let (opts, non) = process_options(&v, &[('l', "load", 2), ('r', "restore", 2), ('s', "save", 2)])?;
    if opts.is_empty() {
        return Err("Invalid syntax for that command.".into());
    }
    if !non.is_empty() {
        return Err("Please specify a file name.".into());
    }
    Err("Warning: rete-network files are not supported in Soar-Lite (its rule memory is not a Soar Rete).".into())
}

/// `load percepts` / `save percepts`: no stream is ever open; recording and replaying the
/// input link come with the embedding interface.
fn percepts(argv: &[String], save: bool) -> Result<String, String> {
    let table: &[Opt] = if save { &[('c', "close", 0), ('f', "flush", 0), ('o', "open", 2), ('q', "query", 0)] } else { &[('c', "close", 0), ('o', "open", 2), ('q', "query", 0)] };
    let (opts, _) = process_options(argv, table)?;
    let mut mode = 'q';
    let mut path = String::new();
    for (c, a) in opts {
        match c {
            'c' | 'q' => mode = c,
            'o' => {
                mode = 'o';
                path = a;
            }
            _ => {}
        }
    }
    match mode {
        'c' => Err("File is not open.".into()),
        'o' => {
            if path.is_empty() {
                return Err(if save { "File name required." } else { "No filename given." }.into());
            }
            if !save && !std::path::Path::new(&path).is_file() {
                return Err("Open file failed.".into());
            }
            Err("Warning: recording and replaying percepts are not yet supported in Soar-Lite.".into())
        }
        _ => Ok("closed\n".into()),
    }
}

impl Agent {
    /// `load`.
    pub(crate) fn cmd_load(&mut self, argv: &[String]) -> Result<String, String> {
        match sub_command(argv, "load")?.as_str() {
            "file" => self.cmd_load_file(argv),
            "library" => {
                if argv.len() < 3 {
                    return Err("Syntax: load library <filename>".into());
                }
                // (Soar's message where no such library is found; one that is found can't be
                // loaded here)
                let name = &argv[2];
                let found = [format!("lib{}.so", name), format!("{}.so", name), name.clone()].iter().any(|p| std::path::Path::new(p).is_file());
                if !found {
                    return Err("load library failed: Library not found.".into());
                }
                Err("Warning: shared-library extensions are not supported in Soar-Lite.".into())
            }
            "rete-network" => rete_net(argv),
            "percepts" => percepts(argv, false),
            "help" | "?" => Ok(format!("{}command failed (see return string for details)\n", LOAD_HELP)),
            _ => Err("Invalid load command.  Use 'load ?' to see a list of valid settings.".into()),
        }
    }

    /// `save`.
    pub(crate) fn cmd_save(&mut self, argv: &[String]) -> Result<String, String> {
        match sub_command(argv, "save")?.as_str() {
            "agent" => {
                if argv.len() != 3 {
                    return Err("Syntax: save agent <filename>".into());
                }
                let text = self.agent_text()?;
                std::fs::write(&argv[2], text).map_err(|_| "Error opening file.".to_string())?;
                Ok("Procedural memory, semantic memory and settings written to file.\n".into())
            }
            "chunks" => {
                if argv.len() != 3 {
                    return Err("Syntax: save chunks <filename>".into());
                }
                // (Soar-Lite learns no chunks: `print --chunks --full` prints nothing)
                std::fs::write(&argv[2], "\n").map_err(|_| "Error opening file.".to_string())?;
                Ok(format!("Chunks written to file {}.\n", argv[2]))
            }
            "rete-network" => rete_net(argv),
            "percepts" => percepts(argv, true),
            "help" | "?" => Ok(format!("{}command failed (see return string for details)\n", SAVE_HELP)),
            _ => Err("Invalid save command.  Use 'save ?' to see a list of valid settings.".into()),
        }
    }

    /// What `save agent` writes: the settings, the rules (`print -fcDrTu`) and semantic memory.
    fn agent_text(&mut self) -> Result<String, String> {
        let mut o = String::from("# Settings\n\n");
        let smem_on = self.smem_params.get("learning") == "on";
        if smem_on {
            o.push_str("smem -e\n");
        }
        o.push_str("chunk never\nchunk bottom-only off\nchunk add-osk on\nchunk allow-local-negations on\nchunk add-ltm-links off\nchunk max-chunks 50\nchunk max-dupes 3\n");
        o.push_str(&format!(
            "soar max-elaborations {}\nsoar max-goal-depth {}\nsoar wait-snc {}\n",
            self.k.max_elaborations,
            self.k.max_goal_depth,
            if self.k.waitsnc { "on" } else { "off" }
        ));
        o.push_str("\n# Procedural Memory\n\n");
        let argv: Vec<String> = ["print", "-fcDrTu"].iter().map(|s| s.to_string()).collect();
        let saved = std::mem::take(&mut self.out);
        let r = self.cmd_print(&argv);
        let printed = std::mem::replace(&mut self.out, saved);
        let printed = printed + &r.unwrap_or_default();
        o.push_str(&printed);
        // (the rules, as `DoCommandToFile` writes them, end with one more newline)
        if !printed.is_empty() {
            o.push('\n');
        }
        o.push('\n');
        // (an enabled semantic memory is connected to be saved)
        if smem_on {
            self.smem_params.connected = true;
        }
        if self.smem_params.connected && !self.k.smem().ltis.is_empty() {
            o.push_str("# Semantic Memory\n\n");
            o.push_str(&self.smem_export(None));
            o.push('\n');
        } else {
            o.push_str("# Semantic memory is not enabled.  Did not save.\n");
        }
        Ok(o)
    }

    /// `SMem_Manager::export_smem`: `smem --add` clauses for every long-term identifier with
    /// augmentations, or for one and all it reaches. (Soar orders the identifiers and the
    /// attributes by their addresses; here by identifier and by the store's symbol order.)
    pub(crate) fn smem_export(&self, root: Option<u64>) -> String {
        let d = self.k.smem();
        let ids: Vec<u64> = match root {
            None => {
                let mut v = d.ltis.clone();
                v.sort();
                v
            }
            Some(r) => {
                let mut seen = vec![r];
                let mut k = 0;
                while k < seen.len() {
                    for (_, v) in d.expand_soar(seen[k]) {
                        if let LVal::Lti(l) = v {
                            if !seen.contains(&l) {
                                seen.push(l);
                            }
                        }
                    }
                    k += 1;
                }
                seen
            }
        };
        let mut o = String::from("smem --add {\n");
        for n in ids {
            let kids = d.expand_soar(n);
            if kids.is_empty() {
                continue;
            }
            let mut slots: Vec<(crate::sym::Sym, Vec<String>)> = vec![];
            for (a, v) in kids {
                let s = match v {
                    LVal::Lti(l) => format!("@{}", l),
                    LVal::Const(c) => c.to_soar(),
                };
                match slots.iter_mut().find(|x| x.0 == a) {
                    Some(x) => x.1.push(s),
                    None => slots.push((a, vec![s])),
                }
            }
            o.push_str(&format!("(@{}", n));
            for (a, vs) in slots {
                o.push_str(&format!(" ^{}", a.to_soar()));
                for v in vs {
                    o.push(' ');
                    o.push_str(&v);
                }
            }
            o.push_str(")\n");
        }
        o.push_str("}\n");
        o
    }
}
