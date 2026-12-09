//! Preference memory and backtracing (Lean `Soar/Cycle.lean`, "Preference memory" and
//! "Backtracing").

use super::wm::{dedup_w, is_op_attr, Effects};
use super::*;
use std::collections::VecDeque;

/// `prefBefore`: slot order (highest state first, then most recently added first).
pub fn pref_before(a: &PRec, b: &PRec) -> bool {
    a.level < b.level || (a.level == b.level && (if a.aseq > 0 && b.aseq > 0 { a.aseq > b.aseq } else { a.pid > b.pid }))
}

/// `firstPref`.
pub fn first_pref<'a>(ps: impl IntoIterator<Item = &'a PRec>) -> Option<&'a PRec> {
    let mut acc: Option<&PRec> = None;
    for q in ps {
        acc = match acc {
            None => Some(q),
            Some(b) => {
                if pref_before(q, b) { Some(q) } else { Some(b) }
            }
        };
    }
    acc
}

/// One preference to make: (identifier, attribute, value, kind, referent, number).
pub type PrefRow = (u64, Sym, Sym, PrefKind, Option<Sym>, Option<Sym>);

/// `mkPRecs`.
pub fn mk_precs(pid: u64, iid: u64, level: u64, goal: u64, osup: bool, xs: Vec<PrefRow>) -> Vec<PRec> {
    xs.into_iter()
        .enumerate()
        .map(|(j, (i, a, v, k, r, n))| PRec {
            pid: pid + j as u64,
            id: i,
            attr: a,
            val: v,
            kind: k,
            r#ref: r,
            num: n,
            osup,
            inst: iid,
            level,
            goal,
            pass: 0,
            aseq: 0,
        })
        .collect()
}

/// `effPrefs`.
pub fn eff_prefs(e: &Effects, pid: u64, iid: u64, level: u64, goal: u64, osup: bool) -> Vec<PRec> {
    let mut rows: Vec<PrefRow> = vec![];
    rows.extend(e.adds.iter().map(|w| (w.id, w.attr.clone(), w.val.clone(), PrefKind::Acceptable, None, None)));
    rows.extend(e.rems.iter().map(|w| (w.id, w.attr.clone(), w.val.clone(), PrefKind::Reject, None, None)));
    rows.extend(
        e.prefs
            .iter()
            .filter(|p| p.kind != PrefKind::Acceptable)
            .map(|p| (p.state, Sym::str("operator"), p.op.clone(), p.kind, p.other.clone(), p.num.clone())),
    );
    mk_precs(pid, iid, level, goal, osup, rows)
}

/// `isModuleAttr`.
pub fn is_module_attr(a: &Sym) -> bool {
    matches!(a, Sym::Str(s) if matches!(s.as_str(), "smem" | "epmem" | "reward-link" | "command" | "result" | "present-id"))
}

/// `DAgg`: first made, rejected, first acceptable, first require.
type DAgg = (u64, bool, Option<PRec>, Option<PRec>);

fn d_better(p: &PRec, o: Option<PRec>) -> Option<PRec> {
    match o {
        None => Some(p.clone()),
        Some(q) => {
            if pref_before(p, &q) { Some(p.clone()) } else { Some(q) }
        }
    }
}

impl St {
    /// `St.isCtx`.
    pub fn is_ctx(&self, id: u64, attr: &Sym) -> bool {
        is_op_attr(attr) && self.is_goal(id)
    }

    /// `St.markCtx`.
    pub fn mark_ctx(&mut self, id: u64, attr: &Sym) {
        if !self.is_ctx(id, attr) {
            return;
        }
        let lvl = self.goal_level(id).unwrap_or(0);
        if !self.ctx_changed.contains(&id) {
            self.ctx_changed.push(id);
        }
        self.ctx_top = Some(match self.ctx_top {
            Some(t) => t.min(lvl),
            None => lvl,
        });
    }

    /// `St.markSlot`.
    pub fn mark_slot(&mut self, id: u64, attr: &Sym, k: PrefKind) {
        let key = (id, attr.clone());
        if self.is_ctx(id, attr) {
            if (k == PrefKind::Acceptable || k == PrefKind::Require) && !self.cmarks.contains(&key) {
                self.cmarks.push(key);
            }
        } else if !self.marks.contains(&key) {
            self.marks.push(key);
        }
    }

    /// `St.addPref`.
    pub fn add_pref(&mut self, mark: bool, p: PRec) {
        let dup_top = !self.keep_top_oprefs
            && p.level == 1
            && p.osup
            && p.kind == PrefKind::Acceptable
            && !self.is_ctx(p.id, &p.attr)
            && self.prefs.iter().any(|q| q.id == p.id && q.attr == p.attr && q.val == p.val && q.osup && q.level == 1);
        if dup_top {
            return;
        }
        let mut q = p;
        if q.aseq == 0 {
            q.aseq = self.a_next;
            self.a_next += 1;
        }
        for i in q.link_ids() {
            self.ever_linked.insert(i);
        }
        let (id, attr, kind) = (q.id, q.attr.clone(), q.kind);
        self.prefs.push(q);
        self.mark_ctx(id, &attr);
        if mark {
            self.mark_slot(id, &attr, kind);
        }
    }

    /// `St.dropPrefs`.
    pub fn drop_prefs(&mut self, f: impl Fn(&PRec) -> bool, mark: bool) {
        let (gone, keep): (Vec<PRec>, Vec<PRec>) = std::mem::take(&mut self.prefs).into_iter().partition(|p| f(p));
        self.prefs = keep;
        if !self.tr_mute && self.tr_on(super::trace::TR_PREFS) {
            self.tr_prefs("- ", &gone);
        }
        for p in gone {
            self.mark_ctx(p.id, &p.attr);
            if mark {
                self.mark_slot(p.id, &p.attr, p.kind);
            }
        }
    }

    /// `St.assertPrefs`.
    pub fn assert_prefs(&mut self, ps: Vec<PRec>, mark: bool) {
        for r in ps.iter().filter(|p| p.kind == PrefKind::Reject && p.osup) {
            let (i, a, v) = (r.id, r.attr.clone(), r.val.clone());
            self.drop_prefs(|q| q.id == i && q.attr == a && q.val == v, true);
        }
        for p in ps {
            if !(p.kind == PrefKind::Reject && p.osup) {
                self.add_pref(mark, p);
            }
        }
    }

    /// `St.desired`: the elements preference memory makes, in the order first made.
    pub fn desired(&self) -> Vec<WEnt> {
        let mut m: HashMap<(u64, Sym, Sym), DAgg> = HashMap::new();
        for p in &self.prefs {
            let k = (p.id, p.attr.clone(), p.val.clone());
            let (f, rj, a, r) = m.remove(&k).unwrap_or((1000000000000, false, None, None));
            let v = match p.kind {
                PrefKind::Reject => (f, true, a, r),
                PrefKind::Acceptable => (f.min(p.pid), rj, d_better(p, a), r),
                PrefKind::Require => (f.min(p.pid), rj, a, d_better(p, r)),
                _ => (f, rj, a, r),
            };
            m.insert(k, v);
        }
        let others: HashSet<&Wme> = self.arch.iter().chain(self.input.iter()).collect();
        let prot: HashSet<(u64, &Sym)> = self.arch.iter().filter(|w| is_module_attr(&w.attr)).map(|w| (w.id, &w.attr)).collect();
        let mut out: Vec<(u64, WEnt)> = vec![];
        for ((i, att, v), (f, rj, a, r)) in m {
            let ctx = self.is_ctx(i, &att);
            let sup = if ctx {
                r.or(a)
            } else if rj || prot.contains(&(i, &att)) {
                None
            } else {
                a
            };
            if let Some(q) = sup {
                let mut w = Wme { id: i, attr: att, val: v, acc: ctx, dup: 0 };
                if others.contains(&w) {
                    w.dup = 1;
                }
                out.push((f, WEnt { w, pref: q.pid }));
            }
        }
        out.sort_by_key(|x| x.0);
        out.into_iter().map(|x| x.1).collect()
    }

    /// `St.selected`.
    pub fn selected(&self, g: u64) -> Option<Sym> {
        self.arch.iter().find(|w| w.id == g && is_op_attr(&w.attr) && !w.acc).map(|w| w.val.clone())
    }

    /// `St.wentOf`.
    pub fn went_of(&self, w: &Wme) -> Option<&PRec> {
        let e = self.slots.iter().find(|e| e.w == *w)?;
        self.prefs.iter().find(|p| p.pid == e.pref)
    }

    /// `St.instById`.
    pub fn inst_by_id(&self, n: u64) -> Option<&Inst> {
        self.insts.iter().find(|i| i.iid == n)
    }

    /// `St.supportOf`.
    pub fn support_of(&self, w: &Wme) -> Option<(&Inst, bool)> {
        match self.went_of(w) {
            Some(p) => self.inst_by_id(p.inst).map(|i| (i, p.osup)),
            None => {
                let mut acc: Option<&Inst> = None;
                for i in self.insts.iter().filter(|i| i.made.contains(w)) {
                    acc = match acc {
                        None => Some(i),
                        Some(j) => {
                            if i.iid > j.iid { Some(i) } else { Some(j) }
                        }
                    };
                }
                acc.map(|i| (i, i.osup))
            }
        }
    }

    /// `St.backtrace`.
    pub fn backtrace(&self, lvl: u64, stop_at_local_o: bool, fuel: u64, ws: &[Wme]) -> Vec<Wme> {
        let mut front: VecDeque<Wme> = ws.iter().cloned().collect();
        let mut back: Vec<Vec<Wme>> = vec![];
        let mut seen: HashSet<Wme> = HashSet::new();
        let mut out: Vec<Wme> = vec![];
        let mut n = fuel * 10000;
        while n > 0 {
            n -= 1;
            let w = match front.pop_front() {
                None => {
                    if back.is_empty() {
                        break;
                    }
                    front = back.drain(..).flatten().collect();
                    continue;
                }
                Some(w) => w,
            };
            if seen.contains(&w) {
                continue;
            }
            seen.insert(w.clone());
            let il = self.id_level(w.id);
            if il != 0 && il < lvl {
                out.push(w);
                continue;
            }
            match self.support_of(&w) {
                Some((i, os)) => {
                    if !(stop_at_local_o && os) {
                        back.push(i.ws.clone());
                    }
                }
                None => {
                    if w.attr == Sym::str("item") {
                        if let Some(g) = self.goals.iter().find(|g| g.id == w.id) {
                            if let Some(sup) = self.goals.iter().find(|g2| g2.level + 1 == g.level) {
                                front.push_front(Wme { id: sup.id, attr: Sym::str("operator"), val: w.val.clone(), acc: true, dup: 0 });
                            }
                        }
                    }
                }
            }
        }
        dedup_w(&out)
    }

    /// `St.backtraceInsts`.
    pub fn backtrace_insts(&self, lvl: u64, fuel: u64, ws: &[Wme]) -> Vec<Inst> {
        let mut q: VecDeque<Wme> = ws.iter().cloned().collect();
        let mut seen: HashSet<Wme> = HashSet::new();
        let mut iseen: HashSet<u64> = HashSet::new();
        let mut out: Vec<Inst> = vec![];
        let mut n = fuel * 10000;
        while n > 0 {
            let w = match q.pop_front() {
                None => break,
                Some(w) => w,
            };
            n -= 1;
            if seen.contains(&w) {
                continue;
            }
            seen.insert(w.clone());
            let il = self.id_level(w.id);
            if il != 0 && il < lvl {
                continue;
            }
            if let Some((i, _)) = self.support_of(&w) {
                if !iseen.contains(&i.iid) {
                    iseen.insert(i.iid);
                    q.extend(i.ws.iter().cloned());
                    out.push(i.clone());
                }
            }
        }
        out
    }
}
