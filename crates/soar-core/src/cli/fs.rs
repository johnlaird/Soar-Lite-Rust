//! `help` (Soar 9.6.6 `cli_help.cpp`) and the file-system commands `cd`, `pwd`, `dirs`,
//! `pushd`, `popd`, `ls` (`cli_file_system_cmds.cpp`).

use super::help_text::{DOCS, OLD_NAMES};
use super::Agent;

fn cwd() -> Result<String, String> {
    std::env::current_dir().map(|d| d.display().to_string()).map_err(|_| "Error getting current working directory.".to_string())
}

fn cd(d: &str) -> Result<(), String> {
    std::env::set_current_dir(d).map_err(|_| format!("Error changing to {}", d))
}

impl Agent {
    pub fn cmd_help(&mut self, argv: &[String]) -> Result<String, String> {
        let doc = |k: &str| DOCS.iter().find(|d| d.0 == k).map(|d| d.1);
        let Some(arg) = argv.get(1) else {
            let mut o = format!("{} Command List:\n\n", crate::product_version());
            for (k, _) in DOCS {
                o.push_str(k);
                o.push('\n');
            }
            o.push_str("\nTo read an in-depth description of the command:               help <command>\n");
            o.push_str("To get a quick summary of sub-command and settings:           <command> ?\n");
            o.push_str("\nNote:  Many previous Soar commands are now sub-commands. To locate a help \n       entry, try 'help <old command name>'.");
            return Ok(o);
        };
        if let Some(t) = doc(arg) {
            return Ok(t.to_string());
        }
        if let Some((old, new, full)) = OLD_NAMES.iter().find(|m| m.0 == arg) {
            return Ok(match doc(new) {
                Some(t) => format!("{}\nNote: This was the '{}' help page.  The '{}' command is now '{}'.\n", t, new, old, full),
                None => String::new(),
            });
        }
        // `Find_Closest_Help_Command`: pages whose names start with the word
        let found: Vec<&str> = DOCS.iter().map(|d| d.0).filter(|k| k.starts_with(arg.as_str())).collect();
        match found.len() {
            // (the command fails without an error message; SML reports the failure)
            0 => Ok(format!("No such command '{}'.\ncommand failed (see return string for details)\n", arg)),
            1 => Ok(doc(found[0]).unwrap_or("").to_string()),
            n => {
                let mut o = String::from("I'm not sure which help page you want.  Did you mean");
                for (k, f) in found[..n - 1].iter().enumerate() {
                    o.push_str(if k == 0 || n == 2 { " " } else { ", " });
                    o.push_str(f);
                }
                o.push_str(&format!(" or {}?\n", found[n - 1]));
                Ok(o)
            }
        }
    }

    pub fn cmd_fs(&mut self, argv: &[String]) -> Result<String, String> {
        match argv[0].as_str() {
            "pwd" => cwd(),
            "cd" => {
                let d = match argv.get(1) {
                    Some(d) => d.clone(),
                    None => std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")).unwrap_or_else(|_| "/".into()),
                };
                cd(&d).map(|_| String::new())
            }
            "dirs" => {
                let mut o = cwd()?;
                for d in &self.dir_stack {
                    o.push(' ');
                    o.push_str(d);
                }
                Ok(o)
            }
            "pushd" => {
                let Some(d) = argv.get(1) else { return Ok(String::new()) };
                if d.is_empty() {
                    return Ok(String::new());
                }
                let old = cwd()?;
                cd(d)?;
                self.dir_stack.insert(0, old);
                Ok(String::new())
            }
            "popd" => {
                if self.dir_stack.is_empty() {
                    return Err("Directory stack is empty.".into());
                }
                let d = self.dir_stack[0].clone();
                cd(&d)?;
                self.dir_stack.remove(0);
                Ok(String::new())
            }
            _ => {
                // `ls`: the directory's entries in the order the file system gives them
                let rd = std::fs::read_dir(".").map_err(|_| "Error opening directory.".to_string())?;
                let mut o = String::from("\n[.]\n[..]");
                for e in rd.flatten() {
                    let n = e.file_name().to_string_lossy().to_string();
                    o.push('\n');
                    if e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                        o.push_str(&format!("[{}]", n));
                    } else {
                        o.push_str(&n);
                    }
                }
                Ok(o)
            }
        }
    }
}
