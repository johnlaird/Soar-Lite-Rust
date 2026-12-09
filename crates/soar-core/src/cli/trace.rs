//! `trace` (Soar 9.6.6 `cli_trace.h`, `CommandLineInterface::DoTrace`): trace levels, the
//! individual trace settings and their summary screen.

use super::Agent;

/// The individual trace settings (`cli::WatchBitset`), in `DoTrace`'s order of feedback.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum W {
    Assertions,
    Backtracing,
    Chunks,
    ChunkWarnings,
    Consistency,
    Decisions,
    Default,
    GdsWmes,
    GdsStateRemoval,
    Indifferent,
    Rl,
    Epmem,
    Justifications,
    Templates,
    Phases,
    Preferences,
    Smem,
    User,
    Wmes,
    Waterfall,
    Wma,
    Learning,
    WmeDetail,
}

const ALL: [W; 23] = [
    W::Assertions,
    W::Backtracing,
    W::Chunks,
    W::ChunkWarnings,
    W::Consistency,
    W::Decisions,
    W::Default,
    W::GdsWmes,
    W::GdsStateRemoval,
    W::Indifferent,
    W::Rl,
    W::Epmem,
    W::Justifications,
    W::Templates,
    W::Phases,
    W::Preferences,
    W::Smem,
    W::User,
    W::Wmes,
    W::Waterfall,
    W::Wma,
    W::Learning,
    W::WmeDetail,
];

fn bit(w: W) -> u32 {
    1 << (w as u32)
}

/// The agent's trace settings (`trace_settings`): flags, the WME detail of firings
/// (0 none, 1 timetags, 2 full) and the learning verbosity (0–2).
#[derive(Clone, Copy, Debug)]
pub struct TraceSet {
    pub on: u32,
    pub wme: u8,
    pub learn: u8,
}

impl Default for TraceSet {
    /// `init_trace_settings`: decisions only.
    fn default() -> Self {
        TraceSet { on: bit(W::Decisions), wme: 0, learn: 0 }
    }
}

impl TraceSet {
    pub fn has(&self, w: W) -> bool {
        self.on & bit(w) != 0
    }

    fn set(&mut self, w: W, v: bool) {
        if v {
            self.on |= bit(w);
        } else {
            self.on &= !bit(w);
        }
    }

    /// The kernel's trace flags for this setting.
    pub fn tflags(&self) -> u32 {
        use crate::agent::trace::*;
        let mut f = 0;
        let pairs = [
            (W::Phases, TR_PHASES),
            (W::User, TR_FIRINGS),
            (W::Default, TR_FIRE_DEFAULT),
            (W::Justifications, TR_FIRE_JUST),
            (W::Wmes, TR_WMES),
            (W::Preferences, TR_PREFS),
            (W::Waterfall, TR_WATERFALL),
            (W::Consistency, TR_CONSIST),
            (W::GdsStateRemoval, TR_GDS),
            (W::ChunkWarnings, TR_CHUNKW),
        ];
        for (w, t) in pairs {
            if self.has(w) {
                f |= t;
            }
        }
        f
    }
}

/// `DoTrace`'s feedback for one setting.
fn feedback(w: W) -> &'static str {
    match w {
        W::Assertions => "assertions of rule instantiations and the preferences they generate.\n",
        W::Backtracing => "chunking's dependency analysis trace messages.\n",
        W::Chunks => "when chunks fire.\n",
        W::ChunkWarnings => "warnings when issues detected while learning rules.\n",
        W::Consistency => "operator proposal consistency messages and any states removed as a result.\n",
        W::Decisions => "states created and operators selected.\n",
        W::Default => "when rules marked as :default fire.\n",
        W::GdsWmes => "all WMEs added or removed from the Goal Dependency Set.\n",
        W::GdsStateRemoval => "when a state is removed because of a GDS violation.\n",
        W::Indifferent => "how Soar calculates and resolves numeric preferences.\n",
        W::Rl => "reinforcement learning value updates and gap intervals.\n",
        W::Epmem => "when episodic memory records a new episode or considers an episode in a query.\n",
        W::Justifications => "when justifications fire.\n",
        W::Templates => "when templates match.\n",
        W::Phases => "each individual phase.\n",
        W::Preferences => "preferences as they are created.\n",
        W::Smem => "additions to semantic memory.\n",
        W::User => "when user rules fire.\n",
        W::Wmes => "when working memory elements are added to or removed from memory.\n",
        W::Waterfall => "when rules do not fire because a higher level rule matches and needs to fire first.\n",
        W::Wma => "working memory activations, changed values, and removals caused by forgetting (if enabled).\n",
        W::Learning | W::WmeDetail => "",
    }
}

/// `cli::Options::ProcessOptions` over `trace`'s options: each option with its argument, and
/// the arguments that are not options.
#[allow(clippy::type_complexity)]
fn parse_opts(argv: &[String]) -> Result<(Vec<(char, String)>, Vec<String>), String> {
    // (short, long, argument: 0 none, 1 optional, 2 required)
    const OPTS: [(char, &str, u8); 28] = [
        ('a', "wma", 1),
        ('A', "assertions", 1),
        ('b', "backtracing", 1),
        ('c', "chunks", 1),
        ('C', "chunk-warnings", 1),
        ('d', "decisions", 1),
        ('D', "default-productions", 1),
        ('e', "epmem", 1),
        ('f', "fullwmes", 0),
        ('g', "gds", 1),
        ('G', "gds-wmes", 1),
        ('i', "indifferent-selection", 1),
        ('j', "justifications", 1),
        ('L', "learning", 2),
        ('l', "level", 2),
        ('N', "none", 0),
        ('n', "nowmes", 0),
        ('o', "consistency", 1),
        ('p', "phases", 1),
        ('P', "productions", 1),
        ('r', "preferences", 1),
        ('R', "rl", 1),
        ('s', "smem", 1),
        ('t', "timetags", 0),
        ('T', "templates", 1),
        ('u', "user-productions", 1),
        ('w', "wmes", 1),
        ('W', "waterfall", 1),
    ];
    let is_neg_num = |s: &str| s.len() > 1 && s.starts_with('-') && s[1..].parse::<f64>().is_ok();
    let mut args: Vec<String> = argv[1..].to_vec();
    let mut opts = vec![];
    let mut non = vec![];
    let mut i = 0;
    while i < args.len() {
        let a = args[i].clone();
        if a.len() < 2 || is_neg_num(&a) || !a.starts_with('-') {
            non.push(a);
            i += 1;
            continue;
        }
        let found: (char, &str, u8) = if let Some(long) = a.strip_prefix("--") {
            if long.is_empty() {
                break;
            }
            // (a unique prefix of a long option names it)
            let exact = OPTS.iter().find(|o| o.1 == long);
            let poss: Vec<&(char, &str, u8)> = OPTS.iter().filter(|o| o.1.starts_with(long)).collect();
            match exact {
                Some(o) => *o,
                None => {
                    if poss.is_empty() {
                        // (`ProcessOptions` reports the prefix where no option is left)
                        let mut k = 1;
                        while k < long.len() && OPTS.iter().any(|o| o.1.starts_with(&long[..k + 1])) {
                            k += 1;
                        }
                        let _ = k;
                        return Err(format!("No such option: {}", long));
                    }
                    if poss.len() != 1 {
                        let mut e = String::from("Ambiguous option, possibilities: ");
                        for o in &poss {
                            e.push_str(&format!("'--{}' ", o.1));
                        }
                        return Err(e);
                    }
                    *poss[0]
                }
            }
        } else {
            let c = a[1..].chars().next().unwrap_or(' ');
            match OPTS.iter().find(|o| o.0 == c) {
                Some(o) => {
                    // (`-wr` is `-w -r`)
                    if a.len() > 2 {
                        args.insert(i + 1, format!("-{}", &a[1 + c.len_utf8()..]));
                    }
                    *o
                }
                None => return Err(format!("No such option: {}", c)),
            }
        };
        i += 1;
        let mut arg = String::new();
        match found.2 {
            2 => {
                if i >= args.len() {
                    return Err(format!("Option '{}' requires an argument.", found.1));
                }
                arg = args[i].clone();
                i += 1;
            }
            1 => {
                if i < args.len() && !args[i].is_empty() && !args[i].starts_with('-') {
                    arg = args[i].clone();
                    i += 1;
                }
            }
            _ => {}
        }
        opts.push((found.0, arg));
    }
    Ok((opts, non))
}

/// A failure that `SetError` reports twice, the second time with an empty message.
fn failed(msg: &str) -> Result<String, String> {
    Ok(format!("{}\n\ncommand failed (see return string for details)\n", msg))
}

impl Agent {
    pub(crate) fn cmd_trace(&mut self, argv: &[String]) -> Result<String, String> {
        let (opts, non) = parse_opts(argv)?;
        let mut options: u32 = 0;
        let mut settings: u32 = 0;
        let mut learn: u8 = 0;
        let mut wme: u8 = 0;
        let mut from_watch = false;
        let mut msgs = String::new();
        let level_of = |level: i64, options: &mut u32, settings: &mut u32, learn: &mut u8, wme: &mut u8, msgs: &mut String| -> Result<(), String> {
            if !(0..=5).contains(&level) {
                return Err("Expected trace level from 0 to 5.".into());
            }
            let touched = [
                W::Preferences,
                W::Wmes,
                W::Default,
                W::User,
                W::Chunks,
                W::ChunkWarnings,
                W::Justifications,
                W::Templates,
                W::Phases,
                W::Decisions,
                W::Waterfall,
                W::GdsStateRemoval,
                W::Consistency,
            ];
            for w in touched {
                *options |= bit(w);
                *settings &= !bit(w);
            }
            let on = |s: &mut u32, ws: &[W]| ws.iter().for_each(|w| *s |= bit(*w));
            if level == 0 {
                *options = u32::MAX;
                *settings = 0;
                *learn = 0;
                *wme = 0;
                msgs.push_str("Trace level 0 enabled:  All trace messages disabled.\n");
            } else {
                if level >= 5 {
                    msgs.push_str("Trace level 5 enabled: Preferences\n");
                    on(settings, &[W::Preferences]);
                }
                if level >= 4 {
                    msgs.push_str("Trace level 4 enabled:  Working memory element additions and removals\n");
                    on(settings, &[W::Wmes]);
                }
                if level >= 3 {
                    msgs.push_str("Trace level 3 enabled:  All rule firings\n");
                    on(settings, &[W::Default, W::User, W::Chunks, W::Justifications, W::Templates, W::Waterfall]);
                }
                if level >= 2 {
                    msgs.push_str("Trace level 2 enabled:  All phases, state removals caused by operator selection\n                        or a GDS violation, and any learning issues detected\n");
                    on(settings, &[W::Phases, W::Consistency, W::GdsStateRemoval, W::ChunkWarnings]);
                }
                msgs.push_str("Trace level 1 enabled:  Decision cycles, state creation and operator selection\n");
                on(settings, &[W::Decisions]);
            }
            msgs.push_str("\nFor a full list of trace options, use 'trace' (no arguments)\n");
            Ok(())
        };
        for (c, arg) in &opts {
            let flag = match c {
                'a' => Some(W::Wma),
                'A' => Some(W::Assertions),
                'b' => Some(W::Backtracing),
                'c' => Some(W::Chunks),
                'C' => Some(W::ChunkWarnings),
                'd' => Some(W::Decisions),
                'D' => Some(W::Default),
                'e' => Some(W::Epmem),
                'g' => Some(W::GdsStateRemoval),
                'G' => Some(W::GdsWmes),
                'i' => Some(W::Indifferent),
                'j' => Some(W::Justifications),
                'o' => Some(W::Consistency),
                'p' => Some(W::Phases),
                'r' => Some(W::Preferences),
                'R' => Some(W::Rl),
                's' => Some(W::Smem),
                'T' => Some(W::Templates),
                'u' => Some(W::User),
                'w' => Some(W::Wmes),
                'W' => Some(W::Waterfall),
                _ => None,
            };
            let off = |arg: &str| -> Result<bool, String> {
                if arg.is_empty() {
                    Ok(false)
                } else if arg == "remove" || arg == "0" {
                    Ok(true)
                } else {
                    Err(format!("Invalid argument, expected remove or 0. Got: {}", arg))
                }
            };
            if let Some(w) = flag {
                options |= bit(w);
                match off(arg) {
                    Ok(true) => settings &= !bit(w),
                    Ok(false) => settings |= bit(w),
                    Err(e) => return failed(&e),
                }
                continue;
            }
            match c {
                'P' => {
                    let ws = [W::Default, W::User, W::Chunks, W::Justifications];
                    let o = match off(arg) {
                        Ok(o) => o,
                        Err(e) => return failed(&e),
                    };
                    for w in ws {
                        options |= bit(w);
                        if o {
                            settings &= !bit(w);
                        } else {
                            settings |= bit(w);
                        }
                    }
                }
                'f' => {
                    options |= bit(W::WmeDetail);
                    wme = 2;
                }
                't' => {
                    options |= bit(W::WmeDetail);
                    wme = 1;
                }
                'n' => {
                    options |= bit(W::WmeDetail);
                    wme = 0;
                }
                'N' => {
                    options = u32::MAX;
                    learn = 0;
                    wme = 0;
                }
                'L' => {
                    options |= bit(W::Learning);
                    learn = match arg.as_str() {
                        "noprint" | "0" => 0,
                        "print" | "1" => 1,
                        "fullprint" | "2" => 2,
                        _ => return failed(&format!("Invalid learn setting, expected noprint, print, fullprint, or 0-2. Got: {}", arg)),
                    };
                }
                'l' => {
                    let level = arg.parse::<i64>().map_err(|_| "Syntax: trace [options]".to_string())?;
                    if let Err(e) = level_of(level, &mut options, &mut settings, &mut learn, &mut wme, &mut msgs) {
                        return failed(&e);
                    }
                    from_watch = true;
                }
                _ => {}
            }
        }
        if non.len() > 1 {
            return Err("Only non option argument allowed is watch level.".into());
        }
        if let Some(a) = non.first() {
            let level = a.parse::<i64>().map_err(|_| "Integer argument expected.".to_string())?;
            if let Err(e) = level_of(level, &mut options, &mut settings, &mut learn, &mut wme, &mut msgs) {
                return failed(&e);
            }
            from_watch = true;
        }
        if options == 0 {
            return Ok(self.trace_summary());
        }
        let mut fb = String::new();
        for w in ALL {
            if options & bit(w) == 0 {
                continue;
            }
            match w {
                W::Learning => {
                    self.tset.learn = learn;
                    fb.push_str(match learn {
                        1 => "Now printing the names of chunks and justifications that are learned and any chunking issues detected.\n",
                        2 => "Now printing the full chunks and justifications that are learned and any chunking issues detected.\n",
                        _ => "Will not print any information about chunks or justifications learned.\n",
                    });
                }
                W::WmeDetail => {
                    self.tset.wme = wme;
                    fb.push_str(match wme {
                        1 => "Will only print working memory element timetags.\n",
                        2 => "Will print the full working memory element.\n",
                        _ => "Will not print working memory element details.\n",
                    });
                }
                _ => {
                    let v = settings & bit(w) != 0;
                    self.tset.set(w, v);
                    fb.push_str(if v { "Now printing " } else { "Will not print " });
                    fb.push_str(feedback(w));
                }
            }
        }
        self.apply_trace();
        let mut o = msgs;
        if !from_watch {
            o.push_str(&fb);
            o.push('\n');
        }
        Ok(o)
    }

    /// The trace settings in effect in the agent.
    pub(crate) fn apply_trace(&mut self) {
        self.trace = self.tset.has(W::Decisions) as u32;
        self.st.tflags = self.tset.tflags();
        self.st.twme = self.tset.wme;
    }

    /// `DoTrace` with no options: the settings screen.
    fn trace_summary(&self) -> String {
        let t = &self.tset;
        let w = 60usize;
        let mut o = String::new();
        let header = |o: &mut String, h: &str| {
            let hw = h.len() + 2;
            let l = (w - hw) / 2;
            let r = w - l - hw;
            o.push_str(&"=".repeat(w));
            o.push('\n');
            o.push_str(&format!("{} {} {}\n", " ".repeat(l), h, " ".repeat(r)));
            o.push_str(&"=".repeat(w));
            o.push('\n');
        };
        let section = |o: &mut String, h: &str| {
            let hw = h.len() + 2;
            let l = (w - hw) / 2;
            let r = w - l - hw;
            o.push_str(&format!("{} {} {}\n", "-".repeat(l), h, "-".repeat(r)));
        };
        let justify = |o: &mut String, p: &str, v: &str, c: &str| {
            let mid = if w as i64 - p.len() as i64 - v.len() as i64 > 0 { w - p.len() - v.len() } else { 1 };
            o.push_str(&format!("{}{}{}     {}\n", p, " ".repeat(mid), v, c));
        };
        let oo = |x: W| if t.has(x) { "on" } else { "off" };
        header(&mut o, "Soar Trace Messages");
        section(&mut o, "Level 1");
        justify(&mut o, "Operator decisions and states", oo(W::Decisions), "-d, --decisions");
        section(&mut o, "Level 2");
        justify(&mut o, "Phases", oo(W::Phases), "-p, --phases");
        justify(&mut o, "Chunking warnings", oo(W::ChunkWarnings), "-C, --chunk-warnings");
        justify(&mut o, "State removals caused by GDS violation", oo(W::GdsStateRemoval), "-g, --gds");
        justify(&mut o, "State removals caused by operator consistency checks", oo(W::Consistency), "-o, --consistency");
        section(&mut o, "Level 3: Rule firings");
        justify(&mut o, "Default rules", oo(W::Default), "-D, --default");
        justify(&mut o, "User rules", oo(W::User), "-u, --user");
        justify(&mut o, "Chunks", oo(W::Chunks), "-c, --chunks");
        justify(&mut o, "Justifications", oo(W::Justifications), "-j, --justifications");
        justify(&mut o, "Templates", oo(W::Templates), "-T, --template");
        justify(&mut o, "Firings inhibited by higher-level firings", oo(W::Waterfall), "-W, --waterfall");
        section(&mut o, "Level 4");
        justify(&mut o, "WME additions and removals", oo(W::Wmes), "-w, --wmes");
        section(&mut o, "Level 5");
        justify(&mut o, "Preferences", oo(W::Preferences), "-r, --preferences");
        o.push_str(" \n");
        section(&mut o, "Additional General Trace Messages");
        justify(&mut o, "Assertions of rules and preferences", oo(W::Assertions), "-A, --assertions");
        justify(&mut o, "Goal dependency set changes", oo(W::GdsWmes), "-G, --gds-wmes");
        justify(&mut o, "Numeric preference calculations", oo(W::Indifferent), "-i, --indifferent-selection");
        justify(&mut o, "Reinforcement learning value updates", oo(W::Rl), "-R, --rl");
        let d = match t.wme {
            0 => "none",
            1 => "timetag",
            _ => "full detail",
        };
        justify(&mut o, "WME Detail Level", d, "--nowmes, --timetags, --fullwmes");
        o.push_str(" \n");
        section(&mut o, "Additional Chunking Trace Messages");
        justify(&mut o, "Dependency analysis", oo(W::Backtracing), "-b, --backtracing");
        let l = match t.learn {
            0 => "none (0)",
            1 => "rule name (1)",
            _ => "full rules (2)",
        };
        justify(&mut o, "Rules learned (verbosity level)", l, "-L, --learning [0-2]");
        o.push_str(" \n");
        section(&mut o, "Additional Memory System Trace Messages");
        justify(&mut o, "Episodic memory recording and queries", oo(W::Epmem), "-e, --epmem");
        justify(&mut o, "Semantic memory additions", oo(W::Smem), "-s, --smem");
        justify(&mut o, "Working memory activation and forgetting", oo(W::Wma), "-a, --wma");
        o
    }
}
