//! The working-memory phase and Soar's order of its changes (Lean `Cycle.lean`: `St.wmPhase`,
//! `St.pushOrder`, `St.candOrder`, `St.creationKey`, `St.soarRetag`, `St.notePush`).

use super::prefmem::pref_before;
use super::wm::is_op_attr;
use super::{PRec, St, WEnt};
use crate::lean::{erase_dups, merge_sort, qsort};
use crate::sym::{Sym, Wme};
use crate::syntax::PrefKind;
use std::collections::{HashMap, HashSet};

/// What the working-memory phase reads of the state before an elaboration cycle (the Lean
/// passes the whole state `pre`).
#[derive(Clone, Debug)]
pub struct Pre {
    pub slots: Vec<WEnt>,
    pub prefs: Vec<PRec>,
    pub arch: Vec<Wme>,
    pub tt_map: HashMap<Wme, u64>,
    pub t_next: u64,
    pub wm: HashSet<Wme>,
}

impl Pre {
    fn slot_set(&self) -> HashSet<&Wme> {
        self.slots.iter().map(|e| &e.w).collect()
    }
}

impl St {
    /// A snapshot of what the working-memory phase reads of this state as `pre`.
    pub fn snap(&self) -> Pre {
        Pre {
            slots: self.slots.clone(),
            prefs: self.prefs.clone(),
            arch: self.arch.clone(),
            tt_map: self.tt_map(),
            t_next: self.t_next,
            wm: self.wm().into_iter().collect(),
        }
    }

    /// `St.candOrder`.
    pub fn cand_order(&self, g: u64, c: &[Sym]) -> Vec<Sym> {
        let mut acc: Vec<&PRec> =
            self.prefs.iter().filter(|p| p.id == g && is_op_attr(&p.attr) && p.kind == PrefKind::Acceptable).collect();
        let pass_no = self.pass_no;
        let rete_on = self.rete_on;
        let before = |a: &&PRec, b: &&PRec| -> bool {
            if rete_on {
                a.level < b.level || (a.level == b.level && a.aseq > b.aseq)
            } else {
                let ka = (a.level, pass_no.saturating_sub(a.pass), a.pid);
                let kb = (b.level, pass_no.saturating_sub(b.pass), b.pid);
                ka < kb
            }
        };
        qsort(&mut acc, &before);
        let mut seen: Vec<Sym> = vec![];
        for p in acc {
            if !seen.contains(&p.val) {
                seen.insert(0, p.val.clone());
            }
        }
        let ordered: Vec<Sym> = seen.into_iter().filter(|v| c.contains(v)).collect();
        if ordered.len() == c.len() {
            ordered
        } else {
            c.to_vec()
        }
    }

    /// `St.creationKey` (no SVS).
    pub fn creation_key(&self, push: &HashMap<Wme, u64>, raw: u64, w: &Wme) -> (u64, u64, u64) {
        let a: &str = match &w.attr {
            Sym::Str(x) => x.as_str(),
            _ => "",
        };
        let top: Option<u64> = match w.id {
            1 => match a {
                "type" => Some(1),
                "superstate" => Some(2),
                "reward-link" => Some(3),
                "epmem" => Some(4),
                "smem" => Some(8),
                "io" => Some(11),
                _ => None,
            },
            5 => match a {
                "command" => Some(5),
                "result" => Some(6),
                "present-id" => Some(7),
                _ => None,
            },
            8 => match a {
                "command" => Some(9),
                "result" => Some(10),
                _ => None,
            },
            2 => match a {
                "input-link" => Some(12),
                "output-link" => Some(13),
                _ => None,
            },
            _ => None,
        };
        if let Some(k) = top {
            return (0, 0, k);
        }
        let sub = self.goals.iter().find_map(|g| {
            if g.level < 2 {
                return None;
            }
            let n = g.id;
            let items: Vec<Sym> = match &g.impasse {
                Some((_, _, is)) => is.clone(),
                None => vec![],
            };
            let pos = |v: &Sym| -> u64 {
                let ord = match self.goals.iter().find(|u| u.level + 1 == g.level) {
                    Some(u) => self.cand_order(u.id, &items),
                    None => items.clone(),
                };
                ord.iter().position(|x| x == v).unwrap_or(ord.len()) as u64
            };
            let l = g.level;
            if w.id == n {
                match a {
                    "type" => Some((l, 0)),
                    "superstate" => Some((l, 1)),
                    "reward-link" => Some((l, 2)),
                    "epmem" => Some((l, 3)),
                    "smem" => Some((l, 7)),
                    "attribute" => Some((l, 10)),
                    "impasse" => Some((l, 11)),
                    "choices" => Some((l, 12)),
                    "quiescence" => Some((l, 13)),
                    "item" => Some((l, 20 + pos(&w.val))),
                    "item-count" => Some((l, 1000)),
                    "non-numeric" => Some((l, 1001 + pos(&w.val))),
                    "non-numeric-count" => Some((l, 3000)),
                    _ => None,
                }
            } else if w.id == n + 1 {
                match a {
                    "command" => Some((l, 4)),
                    "result" => Some((l, 5)),
                    _ => Some((l, 6)),
                }
            } else if w.id == n + 4 {
                match a {
                    "command" => Some((l, 8)),
                    _ => Some((l, 9)),
                }
            } else {
                None
            }
        });
        if let Some((l, k)) = sub {
            return (1, l - 1, k + 1);
        }
        if is_op_attr(&w.attr) && !w.acc && self.is_goal(w.id) {
            return (1, self.goal_level(w.id).unwrap_or(0), 0);
        }
        match push.get(w) {
            Some(k) => (2, 0, *k),
            None => (3, 0, raw),
        }
    }

    /// `St.soarRetag`.
    pub fn soar_retag(&mut self, pre_t_next: u64, push: &[Wme]) {
        let new: Vec<(Wme, u64)> = self.tt.iter().filter(|(_, t)| *t >= pre_t_next).cloned().collect();
        if new.len() <= 1 {
            return;
        }
        let mut pm: HashMap<Wme, u64> = HashMap::new();
        for (k, w) in push.iter().enumerate() {
            pm.insert(w.clone(), k as u64);
        }
        let mut keyed: Vec<((u64, u64, u64), Wme)> =
            new.iter().enumerate().map(|(k, (w, _))| (self.creation_key(&pm, k as u64, w), w.clone())).collect();
        keyed.sort_by(|a, b| a.0.cmp(&b.0));
        let mut tts: Vec<u64> = new.iter().map(|x| x.1).collect();
        tts.sort();
        let mut m: HashMap<Wme, u64> = HashMap::new();
        for ((_, w), t) in keyed.into_iter().zip(tts) {
            m.insert(w, t);
        }
        for (w, t) in self.tt.iter_mut() {
            if *t >= pre_t_next {
                if let Some(x) = m.get(w) {
                    *t = *x;
                }
            }
        }
    }

    /// `St.pushOrder`: the elements a working-memory phase adds and removes, in Soar's order.
    pub fn push_order(&self, pre: &Pre) -> (Vec<Wme>, Vec<Wme>) {
        let ptm = &pre.tt_map;
        let so: HashSet<&Wme> = self.slots.iter().map(|e| &e.w).collect();
        let gone_e: Vec<&WEnt> = pre.slots.iter().filter(|e| !so.contains(&e.w)).collect();
        let marked: HashSet<&(u64, Sym)> = self.marks.iter().chain(self.cmarks.iter()).collect();
        let mut by_slot: HashMap<(u64, Sym), Vec<&PRec>> = HashMap::new();
        for p in &self.prefs {
            let k = (p.id, p.attr.clone());
            if marked.contains(&k) {
                by_slot.entry(k).or_default().push(p);
            }
        }
        let mut slot_of: HashMap<&Wme, &WEnt> = HashMap::new();
        for e in &pre.slots {
            slot_of.entry(&e.w).or_insert(e);
        }
        let mut pref_of: HashMap<u64, &PRec> = HashMap::new();
        for p in &pre.prefs {
            pref_of.entry(p.pid).or_insert(p);
        }
        let now_p: HashSet<u64> = self.prefs.iter().map(|p| p.pid).collect();
        let gone_s: HashSet<&Wme> = gone_e.iter().map(|e| &e.w).collect();
        let gcd = |w: &Wme| -> bool {
            gone_s.contains(w)
                && match slot_of.get(w).and_then(|e| pref_of.get(&e.pref)) {
                    Some(p) => !self.goals.iter().any(|g| g.id == p.goal) || now_p.contains(&p.pid),
                    None => false,
                }
        };
        let pss = pre.slot_set();
        let new: Vec<&Wme> = self.slots.iter().filter(|e| !pss.contains(&e.w)).map(|e| &e.w).collect();
        let mut gone: Vec<&Wme> = gone_e.iter().map(|e| &e.w).collect();
        gone.sort_by(|a, b| ptm.get(*b).copied().unwrap_or(0).cmp(&ptm.get(*a).copied().unwrap_or(0)));
        let order = |ps: Vec<&PRec>| -> Vec<Sym> {
            merge_sort(ps, &|a: &&PRec, b: &&PRec| a.level < b.level || (a.level == b.level && a.aseq > b.aseq))
                .into_iter()
                .map(|p| p.val.clone())
                .collect()
        };
        let empty: Vec<&PRec> = vec![];
        let mut adds: Vec<Wme> = vec![];
        let mut rems0: Vec<Wme> = vec![];
        let mut cadds: Vec<Wme> = vec![];
        let mut crems: Vec<Wme> = vec![];
        for k in self.marks.iter().rev() {
            let ps = by_slot.get(k).unwrap_or(&empty);
            let rej: Vec<&Sym> = ps.iter().filter(|p| p.kind == PrefKind::Reject).map(|p| &p.val).collect();
            let vals: Vec<Sym> = erase_dups(&order(ps.iter().filter(|p| p.kind == PrefKind::Acceptable).copied().collect()))
                .into_iter()
                .filter(|v| !rej.contains(&v))
                .collect();
            for v in vals.iter().rev() {
                if let Some(w) = new.iter().find(|w| !w.acc && w.id == k.0 && w.attr == k.1 && w.val == *v) {
                    adds.push((*w).clone());
                }
            }
            rems0.extend(gone.iter().filter(|w| !w.acc && w.id == k.0 && w.attr == k.1).map(|w| (*w).clone()));
        }
        for k in self.cmarks.iter().rev() {
            let ps = by_slot.get(k).unwrap_or(&empty);
            let mut vals = order(ps.iter().filter(|p| p.kind == PrefKind::Require).copied().collect());
            vals.extend(order(ps.iter().filter(|p| p.kind == PrefKind::Acceptable).copied().collect()));
            for v in erase_dups(&vals) {
                if let Some(w) = new.iter().find(|w| w.acc && w.id == k.0 && w.attr == k.1 && w.val == v) {
                    cadds.push((*w).clone());
                }
            }
            crems.extend(gone.iter().filter(|w| w.acc && w.id == k.0 && w.attr == k.1).map(|w| (*w).clone()));
        }
        adds.extend(cadds);
        rems0.extend(crems);
        let mut rems: Vec<Wme> = rems0.into_iter().filter(|w| !gcd(w)).collect();
        let rems_s: HashSet<Wme> = rems.iter().cloned().collect();
        rems.extend(gone.iter().filter(|w| !gcd(w) && !rems_s.contains(**w)).map(|w| (*w).clone()));
        let pre_arch: HashSet<&Wme> = self.arch.iter().collect();
        let mut arch_gone: Vec<&Wme> = pre.arch.iter().filter(|w| !pre_arch.contains(w) && pre.wm.contains(*w)).collect();
        arch_gone.sort_by(|a, b| ptm.get(*b).copied().unwrap_or(0).cmp(&ptm.get(*a).copied().unwrap_or(0)));
        rems.extend(arch_gone.into_iter().cloned());
        rems.extend(gone.iter().filter(|w| gcd(w)).map(|w| (*w).clone()));
        let adds_s: HashSet<Wme> = adds.iter().cloned().collect();
        adds.extend(new.iter().filter(|w| !adds_s.contains(**w)).map(|w| (*w).clone()));
        (adds, rems)
    }

    /// `St.notePush`.
    pub fn note_push(&mut self, pre: &Pre) {
        if !self.rete_on {
            self.marks.clear();
            self.cmarks.clear();
            return;
        }
        let (adds, rems) = self.push_order(pre);
        self.marks.clear();
        self.cmarks.clear();
        self.soar_retag(pre.t_next, &adds);
        self.wm_ev0 = self.events.len();
        if self.tr_on(super::trace::TR_WMES) {
            // (with the architecture's own additions: a selected operator, a new state)
            let mut all = adds.clone();
            let seen: HashSet<Wme> = adds.iter().cloned().collect();
            let pa: HashSet<&Wme> = pre.arch.iter().collect();
            let wm: HashSet<Wme> = self.wm().into_iter().collect();
            all.extend(self.arch.iter().filter(|w| !pa.contains(w) && !seen.contains(*w) && wm.contains(*w) && !pre.wm.contains(*w)).cloned());
            // (and whatever else left memory: the structure of a removed state)
            let mut rems = rems.clone();
            let rs: HashSet<Wme> = rems.iter().cloned().collect();
            rems.extend(pre.wm.iter().filter(|w| !wm.contains(*w) && !rs.contains(*w)).cloned());
            self.tr_wm(&all, &rems, &pre.tt_map);
        }
        self.push_rem.extend(rems);
    }

    /// `St.wmPhase`: the working-memory phase after an elaboration cycle.
    pub fn wm_phase(&mut self, pre: &Pre) {
        self.in_wmp = true;
        self.sync(4);
        let pss = pre.slot_set();
        let new: Vec<WEnt> = self.slots.iter().filter(|e| !pss.contains(&e.w)).cloned().collect();
        let mut by_slot: HashMap<(u64, Sym), Vec<PRec>> = HashMap::new();
        for p in self.prefs.iter().filter(|p| p.kind == PrefKind::Acceptable) {
            by_slot.entry((p.id, p.attr.clone())).or_default().push(p.clone());
        }
        for e in new {
            let Some(p) = self.prefs.iter().find(|p| p.pid == e.pref) else { continue };
            if self.id_level(e.w.id) <= 1 || p.level <= 1 {
                continue;
            }
            let pid = p.pid;
            let ps = merge_sort(by_slot.get(&(e.w.id, e.w.attr.clone())).cloned().unwrap_or_default(), &|a, b| pref_before(a, b));
            let ps: Vec<PRec> = ps.into_iter().skip_while(|q| q.pid != pid).collect();
            let mut lv: Option<u64> = None;
            for q in &ps {
                if q.osup && q.level >= 2 && lv.is_none_or(|x| q.level < x) {
                    lv = Some(q.level);
                }
            }
            if let Some(l) = lv {
                for q in ps.iter().filter(|q| q.level == l) {
                    if let Some(i) = self.inst_by_id(q.inst) {
                        let ws = i.ws.clone();
                        self.add_gds(l, &ws);
                    }
                }
            }
        }
        self.gc();
        self.gds_check();
        self.note_push(pre);
        self.in_wmp = false;
    }
}
