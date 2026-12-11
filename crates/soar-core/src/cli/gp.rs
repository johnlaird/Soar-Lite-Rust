//! `gp` (Soar 9.6.6 `cli_gp.cpp`): a production with `[v1 v2 …]` value lists stands for one
//! production per combination, named `name*1`, `name*2`, … (the first list varies fastest).

use super::Agent;

impl Agent {
    pub fn cmd_gp(&mut self, argv: &[String]) -> Result<String, String> {
        let Some(s) = argv.get(1) else { return Err("Production addition failed.".into()) };
        let b: Vec<char> = s.chars().collect();
        let mut top: Vec<Vec<String>> = vec![];
        let mut pipe = false;
        let mut in_values = false;
        let mut coll: Vec<String> = vec![];
        let mut tok = String::new();
        let mut total: usize = 0;
        let mut sp = 0usize;
        let sub = |a: usize, n: usize| -> String { b[a.min(b.len())..(a + n).min(b.len())].iter().collect() };
        let find = |from: usize| -> Option<usize> { (from..b.len()).find(|&i| "\\|[] \n\r\t#".contains(b[i])) };
        let mut pos = find(sp);
        while let Some(p) = pos {
            match b[p] {
                '\\' => {
                    if b.get(p + 1) == Some(&' ') {
                        tok += &sub(sp, p - sp);
                        tok += &sub(p + 1, 1);
                    } else {
                        tok += &sub(sp, p - sp + 2);
                    }
                    sp = p + 2;
                }
                '|' => {
                    pipe = !pipe;
                    tok += &sub(sp, p - sp + 1);
                    sp = p + 1;
                    if !pipe && in_values && !tok.is_empty() {
                        coll.push(std::mem::take(&mut tok));
                    }
                }
                '[' => {
                    if !pipe {
                        if b.len() < p + 2 {
                            return Err("gp production ends with [".into());
                        }
                        if b[p + 1] == ']' {
                            return Err("gp can't have empty value collections".into());
                        }
                        tok += &sub(sp, p - sp);
                        coll.push(std::mem::take(&mut tok));
                        top.push(std::mem::take(&mut coll));
                        in_values = true;
                    } else {
                        tok += &sub(sp, p - sp + 1);
                    }
                    sp = p + 1;
                }
                ']' => {
                    if !pipe {
                        if b.len() < p + 2 {
                            return Err("gp production ends with ]".into());
                        }
                        if b[p + 1] == '[' {
                            return Err("gp production requires space between value lists".into());
                        }
                        tok += &sub(sp, p - sp);
                        if !tok.is_empty() {
                            coll.push(std::mem::take(&mut tok));
                        }
                        if !coll.is_empty() {
                            total = if total == 0 { coll.len() } else { total * coll.len() };
                            top.push(std::mem::take(&mut coll));
                        }
                        in_values = false;
                        coll.clear();
                    } else {
                        tok += &sub(sp, p - sp + 1);
                    }
                    sp = p + 1;
                }
                ' ' | '\n' | '\r' | '\t' => {
                    if in_values {
                        if pipe {
                            tok += &sub(sp, p - sp + 1);
                        } else {
                            tok += &sub(sp, p - sp);
                            if !tok.is_empty() {
                                coll.push(std::mem::take(&mut tok));
                            }
                        }
                    } else {
                        tok += &sub(sp, p - sp + 1);
                    }
                    sp = p + 1;
                }
                _ => {
                    // '#': a comment to the end of the line (outside pipes)
                    if !pipe {
                        match (p + 1..b.len()).find(|&i| b[i] == '\n') {
                            Some(i) => sp = i,
                            None => {
                                sp = b.len();
                                break;
                            }
                        }
                    } else {
                        tok += &sub(sp, p - sp + 1);
                        sp = p + 1;
                    }
                }
            }
            pos = find(sp);
        }
        tok += &sub(sp, b.len().saturating_sub(sp));
        if !tok.is_empty() {
            coll.push(std::mem::take(&mut tok));
        }
        top.push(coll);
        if pipe || in_values {
            let mut m = String::from("gp syntax error, unmatched ");
            if pipe {
                m.push_str("pipe");
            }
            if pipe && in_values {
                m.push_str(", ");
            }
            if in_values {
                m.push_str("values bracket");
            }
            m.push('.');
            return Err(m);
        }
        let max = self.soar_params.max_gp.max(0) as usize;
        if max != 0 && total > max {
            return Err(format!(
                "gp-max of {}exceeded, current production produces {} productions. You can run 'soar gp-max' to set a higher limit.",
                max, total
            ));
        }
        // (an empty collection, which Soar would dereference past its end, stands for nothing)
        let mut cur: Vec<usize> = vec![0; top.len()];
        let mut out = String::new();
        let mut n = 1u64;
        loop {
            let mut g = String::new();
            for (k, c) in top.iter().enumerate() {
                if let Some(t) = c.get(cur[k]) {
                    g.push_str(t);
                }
                if k == 0 {
                    if let Some(i) = g.find(['\n', ' ', '\t', '\r']) {
                        g.insert_str(i, &format!("*{}", n));
                    }
                    n += 1;
                }
            }
            let r = self.cmd_sp(&["sp".to_string(), g]);
            match r {
                Ok(s) => out.push_str(&s),
                Err(e) => {
                    self.print(&out);
                    return Err(e);
                }
            }
            let mut done = true;
            for (k, c) in top.iter().enumerate() {
                cur[k] += 1;
                if cur[k] >= c.len() {
                    cur[k] = 0;
                } else {
                    done = false;
                    break;
                }
            }
            if done {
                break;
            }
        }
        Ok(out)
    }
}
