//! `output` (Soar 9.6.6 `cli_output.cpp`, `output_settings.cpp`): print settings, the agent's
//! write and log channels, logging to a file.

use super::Agent;

#[derive(Clone, Debug)]
pub struct OutputParams {
    pub enabled: bool,
    pub console: bool,
    pub callbacks: bool,
    pub agent_writes: bool,
    pub warnings: bool,
    pub echo_commands: bool,
    /// Agent log channels switched off (1-based).
    pub logs_off: Vec<usize>,
    /// The file `output log` copies output to.
    pub log: Option<String>,
}

impl Default for OutputParams {
    fn default() -> Self {
        OutputParams { enabled: true, console: false, callbacks: true, agent_writes: true, warnings: true, echo_commands: false, logs_off: vec![], log: None }
    }
}

fn onoff(b: bool) -> &'static str {
    if b { "on" } else { "off" }
}

fn just(a: &str, b: &str, w: usize) -> String {
    format!("{}{}{}", a, " ".repeat(w.saturating_sub(a.len() + b.len()).max(1)), b)
}

const NAMES: [&str; 13] =
    ["print-depth", "echo-commands", "warnings", "agent-writes", "agent-logs", "enabled", "console", "callbacks", "command-to-file", "log", "help", "?", "ctf"];

impl Agent {
    fn channels(&self) -> String {
        let off = &self.output_params.logs_off;
        if off.is_empty() {
            return "All agent log channels enabled.".into();
        }
        let mut v = off.clone();
        v.sort();
        // (Soar leaves channel 100 out of the list unless it is the first one off)
        let shown: Vec<String> = v.iter().enumerate().filter(|(k, c)| *k == 0 || **c != 100).map(|(_, c)| c.to_string()).collect();
        format!("All agent log channels enabled except {}.", shown.join(", "))
    }

    fn output_get(&self, k: &str) -> String {
        let p = &self.output_params;
        match k {
            "print-depth" => self.print_depth.to_string(),
            "echo-commands" => onoff(p.echo_commands).into(),
            "warnings" => onoff(p.warnings).into(),
            "agent-writes" => onoff(p.agent_writes).into(),
            "enabled" => onoff(p.enabled).into(),
            "console" => onoff(p.console).into(),
            "callbacks" => onoff(p.callbacks).into(),
            _ => "on".into(),
        }
    }

    pub fn cmd_output(&mut self, argv: &[String]) -> Result<String, String> {
        let mut a: Vec<&str> = argv[1..].iter().map(|s| s.as_str()).collect();
        // (`--on`/`--enable`/`-e` and `--off`/`--disable`/`-d` stand for the value, as in
        // the old `warnings --off`)
        if !matches!(a.first().copied(), Some("log" | "clog" | "command-to-file" | "ctf")) {
            let mut val = None;
            a.retain(|w| match *w {
                "-e" | "--enable" | "--on" => {
                    val = Some("on");
                    false
                }
                "-d" | "--disable" | "--off" => {
                    val = Some("off");
                    false
                }
                _ => true,
            });
            if let Some(v) = val {
                a.truncate(1);
                a.push(v);
            }
        }
        let Some(k) = a.first().copied() else { return Ok(self.output_summary()) };
        match k {
            "log" | "clog" => return self.output_log(&a[1..]),
            "command-to-file" | "ctf" => return self.output_ctf(&a[1..]),
            _ => {}
        }
        if !NAMES.contains(&k) {
            return Err("Invalid output sub-command.  Use 'output ?' to see a list of valid sub-commands and settings.".into());
        }
        if k == "?" || k == "help" {
            return Ok(self.output_settings_screen());
        }
        if k == "agent-logs" {
            let Some(ch) = a.get(1) else { return Ok(format!("{}\n", self.channels())) };
            let Some(v) = a.get(2) else { return Err("Wrong number of arguments to output agent-trace command.".into()) };
            if *v != "on" && *v != "off" {
                return Err("Agent trace channel setting must be 'on' or 'off'. Use 'output ?' to see a list of valid sub-commands.".into());
            }
            let n = match ch.parse::<usize>() {
                Ok(n) if (1..=100).contains(&n) => n,
                _ => return Err("Agent trace channel must be an integer between 1 and 100.".into()),
            };
            self.output_params.logs_off.retain(|x| *x != n);
            if *v == "off" {
                self.output_params.logs_off.push(n);
            }
            return Ok(String::new());
        }
        let Some(v) = a.get(1) else { return Ok(format!("{} is {}\n", k, self.output_get(k))) };
        let ok = if k == "print-depth" { v.parse::<i64>().map(|x| x >= 1).unwrap_or(false) } else { *v == "on" || *v == "off" };
        if !ok {
            return Err("Invalid argument for output command. Use 'output ?' to see a list of valid sub-commands.".into());
        }
        let on = *v == "on";
        let p = &mut self.output_params;
        match k {
            "print-depth" => self.print_depth = v.parse().unwrap_or(1),
            "echo-commands" => p.echo_commands = on,
            "warnings" => p.warnings = on,
            "agent-writes" => p.agent_writes = on,
            "enabled" => p.enabled = on,
            "console" => p.console = on,
            "callbacks" => p.callbacks = on,
            _ => {}
        }
        Ok(format!("{} is now {}\n", k, v))
    }

    /// `output log [--append | -A] <file>`, `--add <text>`, `--close`, or the log's state.
    fn output_log(&mut self, a: &[&str]) -> Result<String, String> {
        match a {
            [] => Ok(match &self.output_params.log {
                Some(f) => format!("Log file '{}' open.\n", f),
                None => "Log file closed.\n".into(),
            }),
            ["--close" | "-c"] => match self.output_params.log.take() {
                Some(f) => Ok(format!("Log file '{}' closed.\n", f)),
                None => Err("Log is not open.".into()),
            },
            ["--add" | "-a", rest @ ..] => {
                let Some(f) = &self.output_params.log else { return Err("Log is not open.".into()) };
                use std::io::Write;
                let mut h = std::fs::OpenOptions::new().append(true).create(true).open(f).map_err(|e| e.to_string())?;
                let _ = writeln!(h, "{}", rest.join(" "));
                Ok(String::new())
            }
            [opt, f] | [f, opt] if *opt == "--append" || *opt == "-A" => {
                if self.output_params.log.is_some() {
                    return Err("Log already open.".into());
                }
                self.output_params.log = Some(f.to_string());
                Ok(format!("Log file '{}' opened.\n", f))
            }
            [f] => {
                if self.output_params.log.is_some() {
                    return Err("Log already open.".into());
                }
                std::fs::write(f, "").map_err(|e| e.to_string())?;
                self.output_params.log = Some(f.to_string());
                Ok(format!("Log file '{}' opened.\n", f))
            }
            _ => Err("Too many arguments.".into()),
        }
    }

    /// `output command-to-file [-a] <file> <command…>`: run the command, writing what it
    /// prints to the file.
    fn output_ctf(&mut self, a: &[&str]) -> Result<String, String> {
        let (append, rest) = match a.first() {
            Some(&"-a") | Some(&"--append") => (true, &a[1..]),
            _ => (false, a),
        };
        if rest.len() < 2 {
            return Err("Expected a file name and a command.".into());
        }
        let f = rest[0];
        let cmd = rest[1..].join(" ");
        let saved = std::mem::take(&mut self.out);
        let r = self.execute(&cmd);
        self.out = saved;
        use std::io::Write;
        let mut h = std::fs::OpenOptions::new().append(append).write(true).truncate(!append).create(true).open(f).map_err(|e| e.to_string())?;
        let _ = h.write_all(r.as_bytes());
        Ok(String::new())
    }

    fn output_summary(&self) -> String {
        let p = &self.output_params;
        let mut o = String::new();
        o.push_str("=======================================================\n");
        o.push_str("-                   Output Status                     -\n");
        o.push_str("=======================================================\n");
        o.push_str(&format!("{}   \n", just("Printing enabled", if p.enabled { "Yes" } else { "No" }, 55)));
        if p.console {
            o.push_str(&format!("{}   \n", just("Printing to std::out", "Yes", 55)));
        }
        o.push_str("-------------------------------------------------------\n");
        o.push_str(&format!("{}   \n", just("Agent RHS write output", onoff(p.agent_writes), 55)));
        o.push_str(&self.channels());
        o.push('\n');
        o.push_str("-------------------------------------------------------\n");
        o.push_str(&format!("{}   \n", just("Warnings", onoff(p.warnings), 55)));
        o.push_str("-------------------------------------------------------\n\n");
        o.push_str("To enable specific types of trace messages, use the 'trace' command.\n");
        o.push_str("Use 'output ?' for a command overview or 'help output' for the manual page.");
        o
    }

    fn output_settings_screen(&self) -> String {
        let p = &self.output_params;
        let l = |a: &str, b: &str, c: &str| format!("{}   {}\n", just(a, b, 55), c);
        let mut o = String::new();
        o.push_str("=======================================================\n");
        o.push_str("-           Output Sub-Commands and Options           -\n");
        o.push_str("=======================================================\n");
        o.push_str(&l("output ?", " ", ""));
        o.push_str("-------------------------------------------------------\n");
        o.push_str(&l("output enabled", onoff(p.enabled), "Globally turn off all output"));
        o.push_str(&l("output console", onoff(p.console), "Send output to std::out for debugging"));
        o.push_str(&l("output callbacks", onoff(p.callbacks), "Send output to standard agent print callback"));
        o.push_str("-------------------------------------------------------\n");
        o.push_str(&l("output agent-logs", "<channel-number> [on | off]", "Controls whether agent trace channel prints"));
        o.push_str(&l("output agent-writes", onoff(p.agent_writes), "Print output from RHS (write) function"));
        o.push_str("-------------------------------------------------------\n");
        o.push_str(&l("output log", "[--append | -A] <filename>", "Log all output to file"));
        o.push_str(&l("output log", "--add <string>", ""));
        o.push_str(&l("output log", "[--close]", ""));
        o.push_str("-------------------------------------------------------\n");
        o.push_str(&l("output command-to-file", "[-a] <file> <cmd> [args]", "Log execution of single command"));
        o.push_str("-------------------------------------------------------\n");
        o.push_str(&l("output echo-commands", onoff(p.echo_commands), "Echo commands to debugger"));
        o.push_str(&l("output print-depth", &self.print_depth.to_string(), "Default print depth for 'print'"));
        o.push_str(&l("output warnings", onoff(p.warnings), "Print all warnings"));
        o.push_str("-------------------------------------------------------\n\n");
        o.push_str(&format!("{:<58}output <setting> [<value>]\n", "To view/change a setting: "));
        o.push_str(&format!("{:<58}help output\n", "For a detailed explanation of these settings:  "));
        o
    }
}
