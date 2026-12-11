//! Loading a source file as `soar-lean` does (Lean `Main.lean`, release 2026-11-14:
//! `readSource`, `expandSource`, `applyExcise`, `normalizeSetOption`, and the cut at the first
//! production that does not parse).

use crate::lean::{self, trim, words};
use crate::parse::parse_file;

thread_local! {
    /// A text that stands in for one file while a part of it is loaded (`source` that runs
    /// a file's commands in order).
    static OVERRIDE: std::cell::RefCell<Option<(String, String)>> = const { std::cell::RefCell::new(None) };
}

/// Read `path` as `text` while `f` runs.
pub fn with_override<R>(path: &str, text: String, f: impl FnOnce() -> R) -> R {
    let old = OVERRIDE.with(|o| o.borrow_mut().replace((path.to_string(), text)));
    let r = f();
    OVERRIDE.with(|o| *o.borrow_mut() = old);
    r
}

/// `readSource`: UTF-8 if valid, otherwise Latin-1 byte by byte.
pub fn read_source(path: &str) -> std::io::Result<String> {
    if let Some(t) = OVERRIDE.with(|o| o.borrow().as_ref().filter(|(p, _)| p == path).map(|(_, t)| t.clone())) {
        return Ok(t);
    }
    let bs = std::fs::read(path)?;
    let t = match String::from_utf8(bs) {
        Ok(t) => t,
        Err(e) => e.into_bytes().iter().map(|&b| b as char).collect(),
    };
    Ok(if t.contains("sp \"") || t.contains("gp \"") { unquote_productions(&t) } else { t })
}

/// Soar's tokenizer also groups a command's argument with double quotes (`sp "name ... "`):
/// such a production is rewritten with braces when the braces in its body balance.
pub fn unquote_productions(t: &str) -> String {
    let mut out = String::with_capacity(t.len());
    let mut rest = t;
    loop {
        let at_line = |s: &str, i: usize| s[..i].rsplit('\n').next().map(|p| p.trim().is_empty()).unwrap_or(true);
        let found = ["sp \"", "gp \""].iter().filter_map(|k| {
            let mut from = 0;
            while let Some(i) = rest[from..].find(k) {
                let i = from + i;
                if at_line(rest, i) {
                    return Some(i);
                }
                from = i + 1;
            }
            None
        }).min();
        let Some(i) = found else { break };
        let body_start = i + 4;
        match rest[body_start..].find('"') {
            Some(j) if rest[body_start..body_start + j].matches('{').count() == rest[body_start..body_start + j].matches('}').count() => {
                out.push_str(&rest[..i + 3]);
                out.push('{');
                out.push_str(&rest[body_start..body_start + j]);
                out.push('}');
                rest = &rest[body_start + j + 1..];
            }
            _ => {
                out.push_str(&rest[..body_start]);
                rest = &rest[body_start..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// `braceDelta`.
pub fn brace_delta(l: &str) -> i64 {
    let mut d = 0i64;
    let mut in_bar = false;
    // (bytes: every character tested is ASCII, which no byte of a longer character equals)
    let mut prev = b' ';
    for &c in l.as_bytes() {
        if in_bar {
            if c == b'|' && prev != b'\\' {
                in_bar = false;
            }
        } else if c == b'|' {
            in_bar = true;
        } else if c == b'#' && (prev == b' ' || prev == b'\t') && d == 0 {
            break;
        } else if c == b'{' {
            d += 1;
        } else if c == b'}' {
            d -= 1;
        }
        prev = c;
    }
    d
}

fn drop_chars(s: &str, n: usize) -> &str {
    match s.char_indices().nth(n) {
        Some((i, _)) => &s[i..],
        None => "",
    }
}

/// `prodNameOf`.
pub fn prod_name_of(l: &str) -> Option<String> {
    let t = trim(l);
    if !t.starts_with("sp") {
        return None;
    }
    let mut rest = trim(drop_chars(t, 2));
    if rest.starts_with('{') {
        rest = drop_chars(rest, 1);
    }
    let ws: Vec<&str> = rest.split(' ').filter(|w| !w.is_empty()).collect();
    ws.first().map(|n| trim(n.split('\n').next().unwrap_or(n)).to_string())
}

/// `applyExcise`.
pub fn apply_excise(text: &str) -> String {
    // (no `excise` command: the text as it is)
    if !text.split('\n').any(|l| first_word(l) == "excise") {
        return text.to_string();
    }
    let mut items: Vec<(Option<String>, Vec<String>)> = Vec::new();
    let mut cur: Option<(String, Vec<String>)> = None;
    let mut depth: i64 = 0;
    for l in text.split('\n') {
        if let Some((n, mut ls)) = cur.take() {
            ls.push(l.to_string());
            depth += brace_delta(l);
            if depth <= 0 {
                items.push((Some(n), ls));
                depth = 0;
            } else {
                cur = Some((n, ls));
            }
            continue;
        }
        let ws = words(l);
        if ws.first() == Some(&"excise") {
            let names = &ws[1..];
            if names.iter().all(|n| !n.starts_with('-')) {
                items.retain(|(n, _)| match n {
                    Some(n) => !names.contains(&n.as_str()),
                    None => true,
                });
            } else {
                items.push((None, vec![l.to_string()]));
            }
            continue;
        }
        match prod_name_of(l) {
            Some(n) => {
                depth = brace_delta(l);
                if depth <= 0 {
                    items.push((Some(n), vec![l.to_string()]));
                    depth = 0;
                } else {
                    cur = Some((n, vec![l.to_string()]));
                }
            }
            None => items.push((None, vec![l.to_string()])),
        }
    }
    if let Some((n, ls)) = cur {
        items.push((Some(n), ls));
    }
    items.into_iter().flat_map(|(_, ls)| ls).collect::<Vec<_>>().join("\n")
}

/// `normalizeSetOption`: `-s` for `--set` in epmem, smem, rl and wma commands.
pub fn normalize_set_option(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 64);
    for (k, l) in text.split('\n').enumerate() {
        if k > 0 {
            out.push('\n');
        }
        if matches!(first_word(l), "epmem" | "smem" | "rl" | "wma") {
            let ws = words(l);
            if ws.get(1) == Some(&"-s") {
                let mut v = vec![ws[0], "--set"];
                v.extend(ws[2..].iter());
                out.push_str(&v.join(" "));
                continue;
            }
        }
        out.push_str(l);
    }
    out
}

/// Lean's `FilePath.join` (`/`): an absolute `sub` replaces `p`.
pub fn path_join(p: &str, sub: &str) -> String {
    if is_abs_path(sub) {
        sub.to_string()
    } else {
        format!("{}/{}", p, sub)
    }
}

/// An absolute path (on Windows also `C:...` and `\\...`).
pub fn is_abs_path(p: &str) -> bool {
    if cfg!(windows) {
        let b = p.as_bytes();
        p.starts_with('/') || p.starts_with('\\') || (b.len() >= 2 && b[1] == b':' && b[0].is_ascii_alphabetic())
    } else {
        p.starts_with('/')
    }
}

/// Lean's `FilePath.parent` (on Windows `\\` also separates).
pub fn path_parent(p: &str) -> Option<String> {
    let k = if cfg!(windows) { p.rfind(['/', '\\'])? } else { p.rfind('/')? };
    if p.starts_with('/') {
        if p.len() == 1 {
            return None;
        }
        if k == 0 {
            return Some("/".into());
        }
    }
    Some(p[..k].to_string())
}

pub struct Expanded {
    pub text: String,
    pub dir: String,
    pub stack: Vec<String>,
    pub stopped: bool,
    /// Messages soar-lean prints to standard error.
    pub warnings: Vec<String>,
}

/// `expandSource`.
pub fn expand_source(dir: &str, text: &str, fuel: usize, warnings: &mut Vec<String>) -> Result<(String, String, Vec<String>, bool), String> {
    let mut out = Joined::default();
    let mut dir = dir.to_string();
    let mut stack: Vec<String> = Vec::new();
    let mut depth: i64 = 0;
    for l in text.split('\n') {
        // (only `source`, `pushd`, `popd` and `cd` at the top level do more than pass the line on)
        if depth != 0 || !matches!(first_word(l), "source" | "pushd" | "popd" | "cd") {
            out.push(l);
            depth += brace_delta(l);
            continue;
        }
        let line = trim(l);
        let ws: Vec<&str> = line.split(' ').filter(|w| !w.is_empty()).collect();
        let rest: &str = if ws.len() >= 2 { trim(drop_chars(line, ws[0].chars().count())) } else { "" };
        let arg: String = if (rest.starts_with('"') && rest.ends_with('"')) || (rest.starts_with('{') && rest.ends_with('}')) {
            let v: Vec<char> = rest.chars().collect();
            if v.len() >= 2 { v[1..v.len() - 1].iter().collect() } else { String::new() }
        } else {
            ws.get(1).map(|s| s.to_string()).unwrap_or_default()
        };
        if depth == 0 {
            match ws.as_slice() {
                ["source", _, ..] => {
                    let path = path_join(&dir, &arg);
                    if fuel == 0 {
                        return Err(format!("source nested too deeply at {}", path));
                    }
                    match read_source(&path) {
                        Err(_) => {
                            warnings.push(format!("Failed to open file for reading: {} (loading stops there, as in Soar)", arg));
                            return Ok((out.s, dir, stack, true));
                        }
                        Ok(t) => {
                            let fdir = path_parent(&path).unwrap_or_else(|| dir.clone());
                            let (t2, _, _, stop) = expand_source(&fdir, &t, fuel - 1, warnings)?;
                            out.push(&t2);
                            if stop {
                                return Ok((out.s, dir, stack, true));
                            }
                        }
                    }
                }
                ["pushd", _, ..] => {
                    stack.insert(0, dir.clone());
                    dir = path_join(&dir, &arg);
                }
                ["popd"] => {
                    if !stack.is_empty() {
                        dir = stack.remove(0);
                    }
                }
                ["cd", _, ..] => dir = path_join(&dir, &arg),
                _ => out.push(l),
            }
        } else {
            out.push(l);
        }
        depth += brace_delta(l);
    }
    Ok((out.s, dir, stack, false))
}

/// The loaded text of a file, as `soar-lean` parses it, with the name of the production at
/// which loading was cut (if any) and the warnings printed.
pub struct Loaded {
    pub src: String,
    pub cut: Option<String>,
    pub warnings: Vec<String>,
    /// The productions of `src`, when its parse succeeded (so a builder need not parse again).
    pub prods: Option<Vec<crate::syntax::Production>>,
}

/// Load `file` as soar-lean's `main` does, up to the text it parses.
pub fn load(file: &str) -> Result<Loaded, String> {
    let src = read_source(file).map_err(|e| format!("{}: {}", file, e))?;
    let mut warnings = Vec::new();
    let dir = path_parent(file).unwrap_or_else(|| ".".into());
    let (src, _, _, _) = expand_source(&dir, &src, 64, &mut warnings)?;
    let src = normalize_set_option(&apply_excise(&src));
    let mut cut = None;
    let mut prods = None;
    let src = match parse_file(&src) {
        Err(e) => {
            let last = e.split("in production ").last().unwrap_or("");
            let n = last.split(':').next().unwrap_or("").to_string();
            let sep = format!("sp {{{}", n);
            let pieces: Vec<&str> = src.split(sep.as_str()).collect();
            let ok = |x: &str| parse_file(x).is_ok();
            let k = (1..pieces.len()).find(|&k| {
                let pre = pieces[..k].join(&sep);
                let body = pieces.get(k).copied().unwrap_or("").split("sp {").next().unwrap_or("");
                ok(&pre) && !ok(&format!("{}{}{}", pre, sep, body))
            });
            match k {
                Some(k) => {
                    warnings.push(format!("warning: {}; loading stops there, as in Soar", e));
                    cut = Some(n.clone());
                    apply_excise(&format!("{}\nexcise {}\n", pieces[..k].join(&sep), n))
                }
                None => src,
            }
        }
        Ok(ps) => {
            prods = Some(ps);
            src
        }
    };
    let _ = lean::trim;
    Ok(Loaded { src, cut, warnings, prods })
}

/// The first word of a line as `words` splits it ("" for none).
fn first_word(l: &str) -> &str {
    lean::line_head(l, false)
}

/// Pieces joined by newlines as they come (`Vec::join("\n")` without the vector).
#[derive(Default)]
struct Joined {
    s: String,
    any: bool,
}

impl Joined {
    fn push(&mut self, x: &str) {
        if self.any {
            self.s.push('\n');
        }
        self.any = true;
        self.s.push_str(x);
    }
}
