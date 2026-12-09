//! Results and justifications (Lean `Cycle.lean`, "Results and justifications"), and the goal
//! dependency set (`St.addGds`).

use super::prefmem::{is_module_attr, mk_precs, PrefRow};
use super::wm::is_op_attr;
use super::{Inst, InstKind, PRec, St};
use crate::matching::{pat_id_key, Binding};
use crate::prefs::Pref;
use crate::sym::{Sym, Wme};
use crate::syntax::*;
use std::collections::{HashMap, HashSet};

impl PRec {
    /// `PRec.sameResult`.
    pub fn same_result(&self, q: &PRec) -> bool {
        self.id == q.id
            && self.attr == q.attr
            && self.val == q.val
            && self.kind == q.kind
            && self.r#ref == q.r#ref
            && (self.kind != PrefKind::NumericIndiff || self.num == q.num)
    }
}

enum Item {
    P(PRec),
    N(u64),
}

impl St {
    /// `St.resultPrefs`.
    pub fn result_prefs(&self, j: &Inst, rw: &[Wme], rp: &[Pref], rr: &[Wme]) -> Vec<PRec> {
        let mut rows: Vec<PrefRow> = vec![];
        rows.extend(rw.iter().map(|w| (w.id, w.attr.clone(), w.val.clone(), PrefKind::Acceptable, None, None)));
        rows.extend(
            rp.iter()
                .filter(|p| !(p.kind == PrefKind::Acceptable && rw.iter().any(|w| w.id == p.state && is_op_attr(&w.attr) && w.val == p.op)))
                .map(|p| (p.state, Sym::str("operator"), p.op.clone(), p.kind, p.other.clone(), p.num.clone())),
        );
        rows.extend(rr.iter().map(|w| (w.id, w.attr.clone(), w.val.clone(), PrefKind::Reject, None, None)));
        mk_precs(self.p_next, j.iid, j.level, j.goal, j.osup, rows)
    }

    /// `St.supportResults`.
    pub fn support_results(&mut self, mut j: Inst, rw: &[Wme], rp: &[Pref], rr: &[Wme]) {
        j.iid = self.i_next;
        if j.tts.is_empty() {
            j.tts = j.ws.iter().map(|w| self.tt_of(w)).collect();
        }
        let ps = self.result_prefs(&j, rw, rp, rr);
        self.insts.push(j);
        self.i_next += 1;
        self.p_next += ps.len() as u64;
        self.fresh.extend(ps);
    }

    /// `St.resultSet`.
    pub fn result_set(&self, l: u64, own: &[PRec]) -> Vec<PRec> {
        let pool_len = self.prefs.len() + self.fresh.len() + own.len();
        let at_l = |p: &PRec| -> Option<PRec> {
            if p.level == l {
                Some(p.clone())
            } else {
                self.prefs.iter().chain(self.fresh.iter()).chain(own.iter()).find(|q| q.same_result(p) && q.level == l).cloned()
            }
        };
        let wm = self.raw();
        let arch: HashSet<&Wme> = self.arch.iter().collect();
        let id_of = |y: &Sym| -> Option<u64> {
            match y {
                Sym::Id(n) if self.id_level(*n) >= l => Some(*n),
                _ => None,
            }
        };
        let mut walked_by: HashMap<u64, Vec<u64>> = HashMap::new();
        for w in wm.iter().filter(|w| !arch.contains(w) || (is_op_attr(&w.attr) && !w.acc) || is_module_attr(&w.attr)) {
            let vs: Vec<u64> = id_of(&w.attr).into_iter().chain(id_of(&w.val)).collect();
            if !vs.is_empty() {
                walked_by.entry(w.id).or_default().extend(vs);
            }
        }
        let mut queue: std::collections::VecDeque<Item> =
            own.iter().filter(|p| self.id_level(p.id) < l).map(|p| Item::P(p.clone())).collect();
        let mut rs: Vec<PRec> = vec![];
        let mut seen: HashSet<u64> = HashSet::new();
        let mut fuel = 4 * (pool_len + wm.len()) + 8;
        while fuel > 0 {
            let Some(it) = queue.pop_front() else { break };
            fuel -= 1;
            match it {
                Item::P(p) => {
                    if rs.iter().any(|r| r.same_result(&p)) {
                        continue;
                    }
                    if let Some(p) = at_l(&p) {
                        let nxt: Vec<u64> = id_of(&p.val).into_iter().chain(p.r#ref.as_ref().and_then(|r| id_of(r))).collect();
                        rs.push(p);
                        for n in nxt.into_iter().rev() {
                            queue.push_front(Item::N(n));
                        }
                    }
                }
                Item::N(n) => {
                    if !seen.insert(n) {
                        continue;
                    }
                    let mut add: Vec<Item> = vec![];
                    add.extend(self.prefs.iter().filter(|p| p.id == n).map(|p| Item::P(p.clone())));
                    add.extend(own.iter().filter(|p| p.id == n).map(|p| Item::P(p.clone())));
                    if let Some(vs) = walked_by.get(&n) {
                        add.extend(vs.iter().map(|v| Item::N(*v)));
                    }
                    for x in add.into_iter().rev() {
                        queue.push_front(x);
                    }
                }
            }
        }
        rs
    }

    /// `St.resultParts`.
    pub fn result_parts(&self, rs: &[PRec]) -> (Vec<Wme>, Vec<Pref>, Vec<Wme>) {
        let rw = rs
            .iter()
            .filter(|p| p.kind == PrefKind::Acceptable)
            .map(|p| Wme { id: p.id, attr: p.attr.clone(), val: p.val.clone(), acc: is_op_attr(&p.attr) && self.is_goal(p.id), dup: 0 })
            .collect();
        let rp = rs.iter().filter(|p| is_op_attr(&p.attr) && (p.kind != PrefKind::Acceptable || self.is_goal(p.id))).map(|p| p.to_pref()).collect();
        let rr = rs
            .iter()
            .filter(|p| p.kind == PrefKind::Reject && !is_op_attr(&p.attr))
            .map(|p| Wme { id: p.id, attr: p.attr.clone(), val: p.val.clone(), acc: false, dup: 0 })
            .collect();
        (rw, rp, rr)
    }

    /// `St.justifyResults`.
    #[allow(clippy::too_many_arguments)]
    pub fn justify_results(&mut self, l: u64, i: &Inst, rw: Vec<Wme>, rp: Vec<Pref>, rr: Vec<Wme>, more: &[Wme]) {
        let r_level = rw
            .iter()
            .map(|w| self.id_level(w.id))
            .chain(rp.iter().map(|p| self.id_level(p.state)))
            .chain(rr.iter().map(|w| self.id_level(w.id)))
            .fold(l, std::cmp::min);
        let mut ws: Vec<Wme> = i.ws.clone();
        ws.extend(more.iter().cloned());
        let conds = self.backtrace(r_level + 1, false, 20, &ws);
        self.just_tried += 1;
        if conds.is_empty() {
            use super::trace::{l, TP, TR_CHUNKW};
            self.tr(
                TR_CHUNKW,
                vec![
                    l("\nWarning: Soar has created a chunk or justification with no conditions.  Ignoring.\n\n         Any results created will lose support when the sub-state disappears.\n         To avoid this issue, the problem-solving in the sub-state must\n         positively test at least one item in the super-state.\n"),
                    l("\nRule firing that led to invalid chunk: "),
                    TP::Prod(i.name.clone()),
                    l("\n"),
                ],
            );
            return;
        }
        let j_level = self.inst_level(&conds);
        let j_goal = self.goal_of_ws(&conds);
        let tests_op = conds.iter().any(|w| w.id == j_goal && is_op_attr(&w.attr) && !w.acc);
        let orig = self.inst_by_id(i.iid).cloned().unwrap_or_else(|| i.clone());
        let proposes = orig.prefs.iter().any(|p| p.kind == PrefKind::Acceptable && self.is_goal(p.state))
            || orig.made.iter().any(|w| w.acc && is_op_attr(&w.attr) && self.is_goal(w.id));
        let mut srcs = vec![orig.clone()];
        srcs.extend(self.backtrace_insts(r_level + 1, 20, &ws));
        let negs: Vec<(Vec<Pat>, Binding)> = srcs
            .iter()
            .flat_map(|x| x.negs.iter().cloned())
            .filter(|(ps, b)| {
                ps.iter().all(|p| match pat_id_key(b, p) {
                    Some(n) => {
                        let lv = self.id_level(n);
                        lv != 0 && lv < r_level + 1
                    }
                    None => false,
                })
            })
            .collect();
        let mut j = Inst::new(format!("justification-{}", self.i_next), conds, j_level);
        // (Soar names justifications `justify1`, `justify3`, ... in the order made: its
        // `generate_name_for_new_rule` increments the counter and `generate_new_str_constant`
        // increments it again after using it)
        self.just_no += 1;
        let jn = format!("justify{}", self.just_no);
        self.just_no += 1;
        self.just_names.insert(j.name.clone(), jn);
        j.goal = j_goal;
        j.osup = tests_op && !proposes;
        j.kind = InstKind::Justification;
        j.made = rw.clone();
        j.prefs = rp.clone();
        j.rems = rr.clone();
        j.negs = negs;
        self.support_results(j, &rw, &rp, &rr);
    }

    /// `St.makeResults`.
    pub fn make_results(&mut self, l: u64, new_insts: &[Inst]) {
        for i in new_insts {
            let own: Vec<PRec> = self.prefs.iter().filter(|p| p.inst == i.iid).cloned().collect();
            let rs = self.result_set(l, &own);
            if rs.is_empty() {
                continue;
            }
            let (rw, rp, rr) = self.result_parts(&rs);
            let more: Vec<Wme> = rs
                .iter()
                .filter(|p| p.inst != i.iid)
                .filter_map(|p| self.inst_by_id(p.inst))
                .flat_map(|x| x.ws.iter().cloned())
                .collect();
            self.justify_results(l, i, rw, rp, rr, &more);
        }
    }

    /// `St.addGds`.
    pub fn add_gds(&mut self, l: u64, ws: &[Wme]) {
        if !(l >= 2 && self.goals.iter().any(|g| g.level == l)) {
            return;
        }
        let bt = self.backtrace(l, true, 20, ws);
        let need_wm = bt.iter().any(|w| !ws.contains(w));
        let wmset: HashSet<Wme> = if need_wm { self.wm().into_iter().collect() } else { HashSet::new() };
        let deps: Vec<(Wme, u64)> = bt.into_iter().filter(|w| ws.contains(w) || wmset.contains(w)).map(|w| {
            let t = self.tt_of(&w);
            (w, t)
        }).collect();
        for g in self.goals.iter_mut().filter(|g| g.level == l) {
            let add: Vec<(Wme, u64)> = deps.iter().filter(|d| !g.gds.contains(d)).cloned().collect();
            g.gds.extend(add);
            g.gds_made = true;
        }
    }
}
