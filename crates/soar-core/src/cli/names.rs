//! Identifiers' names as Soar prints them (`S1`, `O3`): Soar numbers identifiers letter by
//! letter in the order it makes them. The model numbers its identifiers in the order it makes
//! them too (`St.nextId`), so identifiers are named in that order, with the letters of a
//! state's architecture structure, the letter the model recorded for an identifier a rule made
//! (`St.letters`), or the letter of the attribute that first pointed to it. Soar makes a
//! state's `^reward-link` before its `^epmem` structure; the model makes it last.

use crate::agent::St;
use crate::sym::Sym;
use std::collections::HashMap;

#[derive(Clone, Debug, Default)]
pub struct Namer {
    pub names: HashMap<u64, String>,
    pub counters: HashMap<char, u64>,
    /// Letters of states and their architecture structure, recorded when seen.
    pub arch: HashMap<u64, char>,
    /// Every identifier below this has been considered.
    pub next: u64,
}

/// The letters of the structure `state_links` makes after a state's identifier.
const LINKS: [char; 7] = ['E', 'C', 'R', 'L', 'C', 'R', 'R'];

impl Namer {
    fn give(&mut self, n: u64, c: char) {
        if self.names.contains_key(&n) {
            return;
        }
        let k = self.counters.entry(c).or_insert(0);
        *k += 1;
        self.names.insert(n, format!("{}{}", c, k));
    }

    /// Name the identifiers the model has made since the last call.
    pub fn sync(&mut self, st: &St) {
        if self.next == 0 {
            self.next = 1;
        }
        for g in &st.goals {
            self.arch.insert(g.id, 'S');
            // the top state's io structure comes first (identifiers 2–4), then its links
            let base = if g.id == 1 {
                for k in 2..=4 {
                    self.arch.insert(k, 'I');
                }
                4
            } else {
                g.id
            };
            for (k, c) in LINKS.iter().enumerate() {
                self.arch.insert(base + 1 + k as u64, *c);
            }
        }
        let lt = st.letter_table();
        let mut n = self.next;
        while n < st.next_id {
            if self.arch.get(&n) == Some(&'E') {
                self.give(n + 6, 'R');
            }
            let c = self
                .arch
                .get(&n)
                .copied()
                .or_else(|| st.copy_of.get(&n).and_then(|o| self.names.get(o)).and_then(|x| x.chars().next()))
                .or_else(|| st.name_letters.get(&n).and_then(|c| char::from_u32(*c as u32)))
                .or_else(|| st.letters.get(&n).and_then(|c| char::from_u32(*c as u32)))
                // (semantic memory names the identifiers it retrieves `L`:
                // `get_current_iSTI_for_LTI`)
                .or_else(|| (st.smem_ids.contains(&n) || st.lti_of.iter().any(|e| e.0 == n)).then_some('L'))
                .or_else(|| lt.get(&n).and_then(|c| char::from_u32(*c as u32)));
            if let Some(c) = c {
                // a retrieval's identifiers are named in Soar's order
                match (c == 'L').then(|| st.name_batches.iter().rev().find(|b| b.contains(&n))).flatten() {
                    Some(b) => {
                        for &m in b {
                            self.give(m, 'L');
                        }
                    }
                    _ => self.give(n, c),
                }
            }
            n += 1;
        }
        self.next = n;
    }

    pub fn name(&self, n: u64) -> String {
        self.names.get(&n).cloned().unwrap_or_else(|| format!("#ID{}", n))
    }

    /// A symbol as Soar prints it.
    pub fn sym(&self, y: &Sym) -> String {
        match y {
            Sym::Id(n) => self.name(*n),
            _ => y.to_soar(),
        }
    }

    /// The identifier a name stands for (case-insensitive, as Soar reads `s1`).
    pub fn lookup(&self, t: &str) -> Option<u64> {
        let u = t.to_uppercase();
        self.names.iter().find(|(_, v)| **v == u).map(|(k, _)| *k)
    }
}
