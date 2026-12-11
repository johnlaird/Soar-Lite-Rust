//! Matching and the Rete's order (Lean `Cycle.lean`, "Matching" and "The Rete's order").

use super::wm::{dedup_w, var_letter};
use super::{Inst, OrdEntry, St};
use crate::matching::{self, Binding, Wm, WmIndex};
use crate::rete::MatchKey;
use crate::sym::{Sym, Wme};
use crate::syntax::*;
use std::collections::{HashMap, HashSet};

/// `Match`: a current match of a production.
#[derive(Clone, Debug)]
pub struct Match {
    pub prod: Production,
    pub b: Binding,
    pub ws: Vec<Wme>,
    pub level: u64,
    pub osup: bool,
    pub tts: Vec<u64>,
}

impl Match {
    /// `Match.key`.
    pub fn key(&self) -> (String, Vec<u64>) {
        (self.prod.name.clone(), self.tts.clone())
    }
}

impl Inst {
    /// `Inst.key`.
    pub fn key(&self) -> (String, Vec<u64>) {
        (self.name.clone(), self.tts.clone())
    }
}

/// `Pend`: the match set's pending changes.
#[derive(Clone, Debug, Default)]
pub struct Pend {
    pub i_ass: Vec<Match>,
    pub o_ass: Vec<Match>,
    pub retr: Vec<Inst>,
}

impl Pend {
    /// `Pend.iAct`.
    pub fn i_act(&self, l: u64) -> bool {
        self.i_ass.iter().any(|m| m.level == l) || self.retr.iter().any(|i| i.level == l)
    }
    /// `Pend.oAct`.
    pub fn o_act(&self, l: u64) -> bool {
        self.o_ass.iter().any(|m| m.level == l)
    }
}

/// `reteTokenLimit`.
pub const RETE_TOKEN_LIMIT: usize = 400000;

/// `initOrder`.
pub const INIT_ORDER: [(u64, &str); 13] = [
    (8, "result"),
    (8, "command"),
    (1, "smem"),
    (5, "present-id"),
    (5, "result"),
    (5, "command"),
    (1, "epmem"),
    (1, "reward-link"),
    (1, "superstate"),
    (1, "type"),
    (2, "output-link"),
    (2, "input-link"),
    (1, "io"),
];

/// `placeGoals`.
pub fn place_goals(cs: Vec<(Option<usize>, Cond)>) -> Vec<(Option<usize>, Cond)> {
    fn id_var(p: &Pat) -> Option<String> {
        p.id.iter().find_map(|t| match t {
            STest::Var(v) => Some(v.to_string()),
            _ => None,
        })
    }
    let gv: Vec<String> = cs
        .iter()
        .filter_map(|(_, c)| match c {
            Cond::Pos(p) if p.goal => id_var(p),
            _ => None,
        })
        .collect();
    let mut done: Vec<String> = vec![];
    cs.into_iter()
        .map(|(i, c)| match c {
            Cond::Pos(mut p) => {
                let v = id_var(&p);
                let put = match &v {
                    Some(v) => gv.contains(v) && !done.contains(v),
                    None => false,
                };
                p.goal = put;
                if put {
                    done.push(v.unwrap());
                }
                (i, Cond::Pos(p))
            }
            c => (i, c),
        })
        .collect()
}

impl OrdEntry {
    /// `OrdEntry.ofProd`.
    pub fn of_prod(rank: &dyn Fn(&Sym) -> u64, multi: &[(String, u64)], p: &Production) -> OrdEntry {
        let join = matching::join_order(&p.conds, multi);
        let rc = matching::rete_conds(&p.conds);
        OrdEntry {
            conds: p.conds.clone(),
            multi: multi.to_vec(),
            sord: matching::soar_order(rank, multi, &p.conds),
            rord: matching::soar_cond_order(rank, multi, &rc),
            rassign: matching::rete_assign(&matching::positives(&rc), &matching::positives(&join)),
            join,
        }
    }
}

impl St {
    /// `St.goalOfWs`.
    pub fn goal_of_ws(&self, ws: &[Wme]) -> u64 {
        self.deepest_goal(ws).unwrap_or(0)
    }

    /// `St.rank`.
    pub fn rank(&self, y: &Sym) -> u64 {
        self.sym_ix.get(y).map(|n| n + 1).unwrap_or(1000000)
    }

    /// The multi-attribute declarations a rule is ordered with.
    pub fn multi_of(&self, name: &str) -> &Vec<(String, u64)> {
        self.pmulti.get(name).map(|v| &**v).unwrap_or(&self.multi)
    }

    /// `St.ordEntry`.
    pub fn ord_entry(&self, p: &Production) -> Option<&OrdEntry> {
        self.ord_cache.get(&p.name).filter(|e| &e.multi == self.multi_of(&p.name) && e.conds == p.conds)
    }

    /// `St.condOrder`.
    pub fn cond_order(&self, p: &Production) -> Vec<Cond> {
        match self.ord_entry(p) {
            Some(e) => e.join.clone(),
            None => matching::join_order(&p.conds, self.multi_of(&p.name)),
        }
    }

    /// `St.soarOrderOf`.
    pub fn soar_order_of(&self, p: &Production) -> Vec<(usize, Pat)> {
        match self.ord_entry(p) {
            Some(e) => e.sord.clone(),
            None => matching::soar_order(&|y| self.rank(y), self.multi_of(&p.name), &p.conds),
        }
    }

    /// `St.reteOrderOf`.
    pub fn rete_order_of(&self, p: &Production) -> Vec<(Option<usize>, Cond)> {
        match self.ord_entry(p) {
            Some(e) => e.rord.clone(),
            None => matching::soar_cond_order(&|y| self.rank(y), self.multi_of(&p.name), &matching::rete_conds(&p.conds)),
        }
    }

    /// `St.fillOrd` (no learned rules or templates here).
    pub fn fill_ord(&mut self, pm: &[Production]) {
        if self.rete.inited {
            return;
        }
        for p in pm {
            if !self.ord_cache.contains_key(&p.name) {
                let e = OrdEntry::of_prod(&|y| self.rank(y), self.multi_of(&p.name), p);
                self.ord_cache.insert(p.name.clone(), e);
            }
        }
    }

    /// `St.letterTable`.
    pub fn letter_table(&self) -> HashMap<u64, u64> {
        let mut m = self.letters.clone();
        for g in &self.goals {
            m.insert(g.id, 'S' as u64);
        }
        let mut oldest: HashMap<u64, (u64, &Sym)> = HashMap::new();
        for (w, t) in &self.tt {
            if let Sym::Id(n) = w.val {
                match oldest.get(&n) {
                    Some((t2, _)) if !(*t < *t2) => {}
                    _ => {
                        oldest.insert(n, (*t, &w.attr));
                    }
                }
            }
        }
        for (n, (_, a)) in oldest {
            m.entry(n).or_insert_with(|| match a {
                Sym::Str(a) => var_letter(a),
                Sym::Float(_) => 'F' as u64,
                _ => 'I' as u64,
            });
        }
        m
    }

    /// `St.netLetters`.
    pub fn net_letters(&self, ps: &[Production]) -> HashMap<u64, u64> {
        if ps.iter().any(matching::uses_ord) {
            self.letter_table()
        } else {
            HashMap::new()
        }
    }

    /// The initial bindings of a production: `St.ltiBindings` then `St.letterBindings`.
    pub fn init_bindings(&self, p: &Production) -> Binding {
        let mut b = vec![];
        if matching::uses_lti(p) {
            b.extend(self.lti_of.iter().map(|(n, l)| (format!("@{}", n), Sym::int(*l as i128))));
        }
        if matching::uses_ord(p) {
            let mut lt: Vec<(u64, u64)> = self.letter_table().into_iter().collect();
            lt.sort();
            b.extend(lt.into_iter().map(|(n, c)| (format!("#{}", n), Sym::int(c as i128))));
        }
        Binding::from_list(b)
    }

    /// `St.matches`.
    pub fn matches(&self, pm: &[Production]) -> Vec<Match> {
        if pm.is_empty() {
            return vec![];
        }
        let wm = self.wm();
        let ix = WmIndex::of_list(&wm);
        let tm = self.tt_map();
        let mut out = vec![];
        for p in pm {
            let cs = self.cond_order(p);
            let pos = matching::positives(&cs);
            for (b, ws) in matching::match_conds(&Wm::Ix(&ix), &cs, &self.init_bindings(p)) {
                if !pos.iter().zip(ws.iter()).all(|(pt, w)| !pt.goal || self.is_goal(w.id)) {
                    continue;
                }
                let osup = self.rete_support(p, &b, &ws);
                out.push(Match {
                    prod: p.clone(),
                    level: self.inst_level(&ws),
                    tts: ws.iter().map(|w| tm.get(w).copied().unwrap_or(0)).collect(),
                    osup,
                    b,
                    ws,
                });
            }
        }
        out
    }

    /// `St.matchesWithin`.
    pub fn matches_within(&self, p: &Production, ws0: &[Wme]) -> Vec<Match> {
        let wm = self.wm();
        let ix = WmIndex::of_list(&wm);
        let tm = self.tt_map();
        let cs = self.cond_order(p);
        let pos = matching::positives(&cs);
        let neg_ok = |b: &Binding, c: &Cond| -> bool {
            match c {
                Cond::Pos(_) => true,
                Cond::Neg(ps) => !matching::any_match(&Wm::Ix(&ix), ps, b),
                Cond::Ncc(ps, ns) => {
                    let mut bs = vec![];
                    matching::match_pats(&Wm::Ix(&ix), ps, b, &mut bs);
                    !bs.iter().any(|b2| ns.iter().all(|n| !matching::any_match(&Wm::Ix(&ix), n, b2)))
                }
                Cond::Nccg(ns) => !matching::neg_holds(&wm, &matching::neg_tree(ns), b),
            }
        };
        let pcs: Vec<Cond> = pos.iter().cloned().map(Cond::Pos).collect();
        matching::match_conds(&Wm::All(ws0), &pcs, &Binding::new())
            .into_iter()
            .filter(|(b, ws)| cs.iter().all(|c| neg_ok(b, c)) && pos.iter().zip(ws.iter()).all(|(pt, w)| !pt.goal || self.is_goal(w.id)))
            .map(|(b, ws)| Match {
                prod: p.clone(),
                level: self.inst_level(&ws),
                osup: self.o_supported(p, &b, &ws),
                tts: ws.iter().map(|w| tm.get(w).copied().unwrap_or(0)).collect(),
                b,
                ws,
            })
            .collect()
    }

    fn rassign_of(&self, p: &Production) -> Vec<Option<usize>> {
        match self.ord_entry(p) {
            Some(e) => e.rassign.clone(),
            None => {
                let rc = matching::rete_conds(&p.conds);
                matching::rete_assign(&matching::positives(&rc), &matching::positives(&self.cond_order(p)))
            }
        }
    }

    /// `St.reteKey`.
    pub fn rete_key(&self, tm: &HashMap<Wme, u64>, p: &Production, ws: &[Wme]) -> MatchKey {
        let asg = self.rassign_of(p);
        (p.name.clone(), asg.iter().map(|i| i.and_then(|i| ws.get(i)).and_then(|w| tm.get(w).copied()).unwrap_or(0)).collect())
    }

    /// `St.reteMatchOf`.
    pub fn rete_match_of(&self, p: &Production, key: &MatchKey, tm: &HashMap<Wme, u64>) -> Vec<(Binding, Vec<Wme>)> {
        let cs = self.cond_order(p);
        let pos = matching::positives(&cs);
        let mut small: Vec<Wme> = key.1.iter().filter_map(|t| self.rete.wm.get(t).cloned()).collect();
        small.extend(self.goals.iter().map(|g| Wme { id: g.id, attr: Sym::str("type"), val: Sym::str("state"), acc: false, dup: 0 }));
        let small = dedup_w(&small);
        let pcs: Vec<Cond> = pos.iter().map(|q| Cond::Pos(matching::drop_lti(q))).collect();
        matching::match_conds(&Wm::All(&small), &pcs, &self.init_bindings(p))
            .into_iter()
            .filter(|(_, ws)| pos.iter().zip(ws.iter()).all(|(pt, w)| !pt.goal || self.is_goal(w.id)) && self.rete_key(tm, p, ws) == *key)
            .collect()
    }

    /// `St.reteCache`.
    pub fn rete_cache(&mut self, pm: &[Production]) {
        if self.rete.step == self.rete.cached {
            return;
        }
        let by_name: HashMap<&str, &Production> = pm.iter().map(|p| (p.name.as_str(), p)).collect();
        let live = &self.rete.live;
        self.mcache.retain(|k, _| live.contains_key(k));
        let added: Vec<MatchKey> = self.rete.live.keys().filter(|k| !self.mcache.contains_key(*k)).cloned().collect();
        let tm = self.tt_map();
        let mut adds = vec![];
        for k in added {
            if let Some(p) = by_name.get(k.0.as_str()) {
                // Departure from soar-lean (John, 2026-12-10): Soar's `state` keyword tests the
                // identifier, not an element, so a rule-made copy of a goal's `^type state` gives
                // one token and one instantiation. `reteMatchOf` lets the goal test take either
                // copy, giving two matches with the same bindings; keep one, the one using the
                // architecture's element (lowest `dup`).
                let mut ms = self.rete_match_of(p, &k, &tm);
                if ms.len() > 1 {
                    let dups = |ws: &[Wme]| ws.iter().map(|w| w.dup).sum::<u64>();
                    let mut keep: Vec<(Binding, Vec<Wme>)> = vec![];
                    for (b, ws) in ms {
                        match keep.iter_mut().find(|(b2, _)| *b2 == b) {
                            Some(e) => {
                                if dups(&ws) < dups(&e.1) {
                                    e.1 = ws;
                                }
                            }
                            None => keep.push((b, ws)),
                        }
                    }
                    ms = keep;
                }
                let l: Vec<(Binding, Vec<Wme>, bool)> = ms
                    .into_iter()
                    .map(|(b, ws)| {
                        let o = self.rete_support(p, &b, &ws);
                        (b, ws, o)
                    })
                    .collect();
                adds.push((k, l));
            }
        }
        self.mcache.extend(adds);
        self.rete.cached = self.rete.step;
        if !self.check_match {
            return;
        }
        let ms = self.matches(pm);
        let key = |m: &Match| self.rete_key(&tm, &m.prod, &m.ws);
        let mk: HashSet<MatchKey> = ms.iter().map(key).collect();
        let mut cnt: HashMap<MatchKey, usize> = HashMap::new();
        for m in &ms {
            *cnt.entry(key(m)).or_insert(0) += 1;
        }
        let mut ex = vec![];
        let mut n = 0;
        let mut keys: Vec<&MatchKey> = self.mcache.keys().collect();
        keys.sort();
        for k in &keys {
            let l = &self.mcache[*k];
            if let Some(c) = cnt.get(*k) {
                if *c != l.len() {
                    n += 1;
                    ex.push(format!("d{} count differs {:?}: matcher {} rete {}", self.dc, k, c, l.len()));
                }
            }
        }
        for m in &ms {
            if !self.mcache.contains_key(&key(m)) {
                n += 1;
                ex.push(format!("d{} matcher-only {:?}", self.dc, key(m)));
            }
        }
        for k in &keys {
            if !mk.contains(*k) {
                n += 1;
                ex.push(format!("d{} rete-only {:?}", self.dc, k));
            }
        }
        for m in &ms {
            if let Some(l) = self.mcache.get(&key(m)) {
                if l.iter().any(|(_, ws, o)| *ws == m.ws && *o != m.osup) || !l.iter().any(|(b, ws, _)| *ws == m.ws && *b == m.b) {
                    ex.push(format!("d{} support or bindings differ {:?}", self.dc, key(m)));
                }
            }
        }
        if !ex.is_empty() {
            self.rete.misses += n as u64;
            self.rete.miss_ex.extend(ex);
            self.rete.miss_ex.truncate(40);
        }
    }

    /// `St.curMatches`. The Lean list follows its hash map's order; every use sorts it by the
    /// Rete's sequence numbers (`St.reteOrder`), which tell keys apart, so here keys are taken in
    /// sequence order and each key's matches in the order the Lean fold leaves them (reversed).
    pub fn cur_matches(&self, pm: &[Production]) -> Vec<Match> {
        if !(self.rete_on && self.rete.inited) {
            return self.matches(pm);
        }
        let by_name: HashMap<&str, &Production> = pm.iter().map(|p| (p.name.as_str(), p)).collect();
        let tm = self.tt_map();
        let mut keys: Vec<(&MatchKey, u64)> = self.mcache.keys().map(|k| (k, self.rete.live.get(k).copied().unwrap_or(0))).collect();
        keys.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
        let mut out = vec![];
        for (k, _) in keys {
            if let Some(p) = by_name.get(k.0.as_str()) {
                for (b, ws, o) in self.mcache[k].iter().rev() {
                    out.push(Match {
                        prod: (*p).clone(),
                        b: b.clone(),
                        ws: ws.clone(),
                        level: self.inst_level(ws),
                        osup: *o,
                        tts: ws.iter().map(|w| tm.get(w).copied().unwrap_or(0)).collect(),
                    });
                }
            }
        }
        out
    }

    /// `St.pending`.
    pub fn pending(&self, pm: &[Production]) -> Pend {
        let ms = self.cur_matches(pm);
        let keys: HashSet<(String, Vec<u64>)> = self.insts.iter().filter(|i| i.in_ms).map(|i| i.key()).collect();
        let mkeys: HashSet<(String, Vec<u64>)> = ms.iter().map(|m| m.key()).collect();
        let any_just = self.insts.iter().any(|i| i.in_ms && i.just());
        let (wmset, tm, wm): (HashSet<Wme>, HashMap<Wme, u64>, Vec<Wme>) = if any_just {
            let wm = self.wm();
            (wm.iter().cloned().collect(), self.tt_map(), wm)
        } else {
            (HashSet::new(), HashMap::new(), vec![])
        };
        let ix = WmIndex::of_list(&wm);
        let mut pd = Pend::default();
        for m in ms {
            if keys.contains(&m.key()) {
                continue;
            }
            if m.osup {
                pd.o_ass.push(m);
            } else {
                pd.i_ass.push(m);
            }
        }
        for i in self.insts.iter().filter(|i| i.in_ms) {
            let gone = if i.just() {
                self.just_excised.contains(&i.name)
                    || !i.ws.iter().zip(i.tts.iter()).all(|(w, t)| wmset.contains(w) && tm.get(w).copied().unwrap_or(0) == *t)
                    || i.negs.iter().any(|(ps, b)| matching::any_match(&Wm::Ix(&ix), ps, b))
            } else {
                !mkeys.contains(&i.key())
            };
            if gone {
                pd.retr.push(i.clone());
            }
        }
        pd
    }

    /// `St.reteSync` (no learned rules or templates here).
    pub fn rete_sync(&mut self, pm: &[Production]) {
        if !self.rete_on {
            return;
        }
        self.fill_ord(pm);
        let mut net = std::mem::take(&mut self.rete);
        net.goals = self.goals.iter().map(|g| g.id).collect();
        net.ltis = self.lti_of.clone();
        net.letters = self.net_letters(pm);
        if !net.inited {
            for (i, a) in INIT_ORDER {
                if let Some((w, t)) = self.tt.iter().find(|(w, _)| w.id == i && w.attr == Sym::str(a) && !w.acc) {
                    net.add_wme(*t, w.clone());
                }
            }
            for p in pm {
                net.add_prod(&p.name, &place_goals(self.rete_order_of(p)));
            }
            net.inited = true;
        }
        let cur: HashSet<u64> = self.tt.iter().map(|(_, t)| *t).collect();
        let mut adds: Vec<(Wme, u64)> = self.tt.iter().filter(|(_, t)| !net.wm.contains_key(t)).cloned().collect();
        adds.sort_by(|a, b| b.1.cmp(&a.1));
        let hold: HashSet<&Wme> = self.lti_hold.iter().collect();
        for (w, t) in adds {
            net.ltis = if hold.contains(&w) { self.lti_pre.clone() } else { self.lti_of.clone() };
            net.add_wme(t, w);
        }
        net.ltis = self.lti_of.clone();
        let mut rank_r: HashMap<&Wme, usize> = HashMap::new();
        for (k, w) in self.push_rem.iter().enumerate() {
            rank_r.insert(w, k);
        }
        let mut rems: Vec<(u64, Wme)> = net.wm.iter().filter(|(t, _)| !cur.contains(t)).map(|(t, w)| (*t, w.clone())).collect();
        rems.sort_by_key(|x| x.0);
        let mut ranked: Vec<(u64, Wme)> = rems.iter().filter(|x| rank_r.contains_key(&x.1)).cloned().collect();
        ranked.sort_by(|a, b| rank_r[&b.1].cmp(&rank_r[&a.1]));
        let others: Vec<(u64, Wme)> = rems.iter().filter(|x| !rank_r.contains_key(&x.1)).cloned().collect();
        for (t, _) in others.into_iter().chain(ranked) {
            net.remove_wme(t);
        }
        if net.toks.len() > RETE_TOKEN_LIMIT {
            self.rete = Default::default();
            self.rete_on = false;
            self.push_rem.clear();
            self.marks.clear();
            self.cmarks.clear();
            self.mcache.clear();
            return;
        }
        if net.gone.len() as u64 >= net.gone_cap {
            let live: HashSet<(String, Vec<u64>)> = self.insts.iter().map(|i| (i.name.clone(), i.rkey.clone())).collect();
            net.gone.retain(|k, _| live.contains(k));
            net.gone_cap = std::cmp::max(4096, 2 * net.gone.len() as u64);
        }
        self.rete = net;
        self.push_rem.clear();
        self.rete_cache(pm);
    }

    /// `St.reteNote`.
    pub fn rete_note(&mut self, pd: &Pend) {
        if !self.rete_on {
            return;
        }
        let tm = self.tt_map();
        let miss: Vec<MatchKey> = pd
            .i_ass
            .iter()
            .chain(pd.o_ass.iter())
            .map(|m| self.rete_key(&tm, &m.prod, &m.ws))
            .filter(|k| !self.rete.live.contains_key(k))
            .collect();
        if miss.is_empty() {
            return;
        }
        self.rete.misses += miss.len() as u64;
        let dc = self.dc;
        self.rete.miss_ex.extend(miss.iter().map(|k| format!("d{} {:?}", dc, k)));
        self.rete.miss_ex.truncate(20);
    }

    /// `St.reteOrder`.
    pub fn rete_order(&self, mut pd: Pend) -> Pend {
        if !self.rete_on {
            return pd;
        }
        let tm = self.tt_map();
        let seq = |m: &Match| self.rete.live.get(&self.rete_key(&tm, &m.prod, &m.ws)).copied().unwrap_or(0);
        pd.i_ass.sort_by_cached_key(|m| std::cmp::Reverse(seq(m)));
        pd.o_ass.sort_by_cached_key(|m| std::cmp::Reverse(seq(m)));
        let gone = |i: &Inst| self.rete.gone.get(&(i.name.clone(), i.rkey.clone())).copied().unwrap_or(0);
        pd.retr.sort_by_cached_key(|i| std::cmp::Reverse(gone(i)));
        pd
    }
}
