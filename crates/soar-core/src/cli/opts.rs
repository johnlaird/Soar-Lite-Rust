//! `cli::Options::ProcessOptions`: Soar's command-option parser, shared by the commands that
//! use it.

/// An option: short letter, long name, and its argument (0 none, 1 optional, 2 required).
pub type Opt = (char, &'static str, u8);

/// Each option with its argument, and the arguments that are not options. A word shorter than
/// two characters, a negative number, or one not starting with `-` is not an option; `--` ends
/// the options; a unique prefix of a long name names it; `-wr` is `-w -r`. An optional
/// argument is taken when the next word does not start with `-`.
#[allow(clippy::type_complexity)]
pub fn process_options(argv: &[String], table: &[Opt]) -> Result<(Vec<(char, String)>, Vec<String>), String> {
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
        let found: Opt = if let Some(long) = a.strip_prefix("--") {
            if long.is_empty() {
                break;
            }
            let exact = table.iter().find(|o| o.1 == long);
            let poss: Vec<&Opt> = table.iter().filter(|o| o.1.starts_with(long)).collect();
            match exact {
                Some(o) => *o,
                None => {
                    if poss.is_empty() {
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
            match table.iter().find(|o| o.0 == c) {
                Some(o) => {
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
