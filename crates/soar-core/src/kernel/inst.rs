//! Productions and instantiations (production.cpp, instantiation.cpp, rhs.cpp): compiling a
//! rule's actions against its network, firing (`create_instantiation`, `execute_action`,
//! `instantiate_rhs_value`), o-support, retraction and deallocation, and the architectural
//! instantiations for impasse items.

use super::core::*;
use super::list::{self as dl, Head, NIL};
use super::rete::Kind;
use super::sym::Sym;
use super::wm::{PrefAG, PrefI};
use crate::rhs::{self, RState, RhsCtx};
use crate::sym::Sym as SSym;
use crate::syntax::*;

/// Where each variable of a rule is first bound: (condition index in network order, field).
fn var_locations(conds: &[(Option<usize>, Cond)]) -> Vec<(String, usize, u8)> {
    let mut out: Vec<(String, usize, u8)> = vec![];
    for (k, (_, c)) in conds.iter().enumerate() {
        if let Cond::Pos(p) = c {
            for (f, t) in [(0u8, &p.id), (1, &p.attr), (2, &p.val)] {
                for st in t {
                    if let STest::Var(v) = st {
                        if !out.iter().any(|x| x.0 == *v) {
                            out.push((v.clone(), k, f));
                        }
                    }
                }
            }
        }
    }
    out
}

fn var_letter(v: &str) -> u8 {
    v.bytes().find(|c| c.is_ascii_alphabetic()).unwrap_or(b'I')
}

impl Kernel {
    fn compile_rv(&mut self, r: &RVal, locs: &[(String, usize, u8)], n: usize, unbound: &mut Vec<String>) -> RhsV {
        match r {
            RVal::Sym(s) => RhsV::Sym(self.syms.intern(s)),
            RVal::Var(v) => match locs.iter().find(|x| x.0 == *v) {
                Some((_, k, f)) => RhsV::Loc((n - 1 - k) as u32, *f),
                None => {
                    let i = match unbound.iter().position(|x| x == v) {
                        Some(i) => i,
                        None => {
                            unbound.push(v.clone());
                            unbound.len() - 1
                        }
                    };
                    RhsV::Unbound(i as u32, var_letter(v))
                }
            },
            RVal::Call(f, args) => RhsV::Call(f.clone(), args.iter().map(|a| self.compile_rv(a, locs, n, unbound)).collect()),
        }
    }

    /// Add a production with its conditions in network order (`add_production_to_rete`).
    pub fn add_production(&mut self, p: &Production, conds: Vec<(Option<usize>, Cond)>, ty: ProdType) -> u32 {
        let locs = var_locations(&conds);
        let n = conds.len();
        let mut unbound: Vec<String> = vec![];
        let mut actions = vec![];
        let op = self.pre.operator;
        let pk = |k: &PrefKind| -> u8 {
            match k {
                PrefKind::Acceptable => ACCEPTABLE,
                PrefKind::Reject => REJECT,
                PrefKind::Require => REQUIRE,
                PrefKind::Prohibit => PROHIBIT,
                PrefKind::Best => BEST,
                PrefKind::Worst => WORST,
                PrefKind::Better => BETTER,
                PrefKind::Worse => WORSE,
                PrefKind::UnaryIndiff => UNARY_INDIFFERENT,
                PrefKind::BinaryIndiff => BINARY_INDIFFERENT,
                PrefKind::NumericIndiff => BINARY_INDIFFERENT,
            }
        };
        let calls: Vec<RVal> = if p.acts.iter().any(|a| matches!(a, Action::Cmd(ws) if ws.is_empty())) {
            crate::parse::prod_meta(&p.name).calls
        } else {
            vec![]
        };
        let mut ci = 0;
        for a in &p.acts {
            match a {
                Action::Make(i, at, v) | Action::Remove(i, at, v) => {
                    let id = self.compile_rv(&RVal::Var(i.clone()), &locs, n, &mut unbound);
                    let attr = self.compile_rv(at, &locs, n, &mut unbound);
                    let value = self.compile_rv(v, &locs, n, &mut unbound);
                    let ty = if matches!(a, Action::Remove(..)) { REJECT } else { ACCEPTABLE };
                    actions.push(RAction::Make { id, attr, value, ty, referent: None, support: 0 });
                }
                Action::Pref(sv, o, k, o2, num) => {
                    let id = self.compile_rv(&RVal::Var(sv.clone()), &locs, n, &mut unbound);
                    let value = self.compile_rv(o, &locs, n, &mut unbound);
                    let referent = match (o2, num) {
                        (Some(q), _) => Some(self.compile_rv(q, &locs, n, &mut unbound)),
                        (None, Some(c)) => Some(RhsV::Sym(self.syms.intern(c))),
                        _ => None,
                    };
                    actions.push(RAction::Make { id, attr: RhsV::Sym(op), value, ty: pk(k), referent, support: 0 });
                }
                Action::Halt => {
                    ci += 1;
                    actions.push(RAction::Call(RhsV::Call("halt".into(), vec![])));
                }
                Action::Write(vs) => {
                    ci += 1;
                    let args = vs.iter().map(|x| self.compile_rv(x, &locs, n, &mut unbound)).collect();
                    actions.push(RAction::Call(RhsV::Call("write".into(), args)));
                }
                Action::Cmd(ws) if ws.is_empty() => {
                    ci += 1;
                    if let Some(c) = calls.get(ci - 1) {
                        let c = self.compile_rv(c, &locs, n, &mut unbound);
                        actions.push(RAction::Call(c));
                    }
                }
                Action::Cmd(_) => {
                    ci += 1;
                }
            }
        }
        let sname = self.syms.intern(&SSym::Str(p.name.clone()));
        let declared_support = match p.support {
            Some(true) => 1,
            Some(false) => 2,
            None => 0,
        };
        let pi = self.prods.len() as u32;
        self.prods.push(Prod {
            name: p.name.clone(),
            sname,
            ty,
            declared_support,
            src: p.clone(),
            conds: conds.clone(),
            actions,
            n_unbound: unbound.len() as u32,
            p_node: NIL,
            insts: Head::default(),
            firing_count: 0,
            interrupt: 0,
            already_fired: false,
            which_list: 0,
            tentative_assertions: Head::default(),
            tentative_retractions: Head::default(),
            excised: false,
        });
        self.add_prod_node(&p.name, &conds, pi);
        pi
    }

    /// The instantiated conditions of a match, in network order (`p_node_to_conditions`).
    fn inst_conds(&self, pnode: u32, tok: u32, w: u32) -> Vec<ICond> {
        let mut out = vec![];
        let mut node = self.nodes[pnode as usize].parent;
        let mut ct = tok;
        let mut cw = w;
        while self.nodes[node as usize].kind != Kind::Dummy {
            let kind = match self.nodes[node as usize].kind {
                Kind::Pos | Kind::Mp => 0,
                Kind::Neg => 1,
                _ => 2,
            };
            let (id, attr, val, acc) = if kind == 0 && cw != NIL {
                let x = self.wmes.get(cw);
                (x.id, x.attr, x.val, x.acc)
            } else {
                (NIL, NIL, NIL, false)
            };
            out.push(ICond { kind, w: if kind == 0 { cw } else { NIL }, trace: NIL, id, attr, val, acc, level: 0 });
            node = self.real_parent(node);
            let t = self.toks.get(ct);
            cw = t.w;
            ct = t.parent;
        }
        out.reverse();
        out
    }

    /// `instantiate_rhs_value`.
    fn instantiate_rhs_value(&mut self, rv: &RhsV, new_id_level: i32, letter: u8, tok: u32, w: u32, binds: &mut Vec<Sym>) -> Sym {
        match rv {
            RhsV::Sym(s) => *s,
            RhsV::Unbound(i, vl) => {
                let i = *i as usize;
                if binds[i] == NIL {
                    let l = if *vl != 0 { *vl } else { letter };
                    let s = self.make_id(l, new_id_level);
                    binds[i] = s;
                }
                binds[i]
            }
            RhsV::Loc(up, f) => self.sym_from_rete_loc(*up, *f, tok, w),
            RhsV::Call(f, args) => {
                let mut vs = Vec::with_capacity(args.len());
                let mut nil = false;
                for a in args {
                    let v = self.instantiate_rhs_value(a, new_id_level, letter, tok, w, binds);
                    if v == NIL {
                        nil = true;
                    }
                    vs.push(v);
                }
                if nil {
                    return NIL;
                }
                self.rhs_call(f, &vs)
            }
        }
    }

    /// Run a right-hand-side function on interned arguments.
    pub fn rhs_call(&mut self, f: &str, args: &[Sym]) -> Sym {
        match f {
            "write" => {
                let mut s = String::new();
                for a in args {
                    match self.syms.sym(*a) {
                        SSym::Str(t) => s.push_str(t),
                        x => s.push_str(&x.to_soar()),
                    }
                }
                self.out.push(s);
                return NIL;
            }
            "halt" => {
                self.system_halted = true;
                self.stop_soar = true;
                self.reason_for_stopping = "System halted.".into();
                return NIL;
            }
            _ => {}
        }
        let vs: Vec<SSym> = args.iter().map(|a| self.syms.sym(*a).clone()).collect();
        let mut st = std::mem::replace(&mut self.rstate, RState::new(crate::rand::Mt::seed(0)));
        let r = {
            let ctx: &dyn RhsCtx = self;
            let v = match rhs::apply_rand_fn(f, &vs, &mut st.rng) {
                Some(v) => v,
                None => match rhs::apply_ctx_fn(ctx, f, &vs, &mut st) {
                    Some(v) => v,
                    None => rhs::apply_fn(f, &vs).or_else(|| rhs::apply_fn2(f, &vs)),
                },
            };
            rhs::canon(v)
        };
        self.rstate = st;
        match r {
            Some(v) => self.syms.intern(&v),
            None => NIL,
        }
    }

    /// `execute_action`.
    fn execute_action(&mut self, a: &RAction, tok: u32, w: u32, binds: &mut Vec<Sym>) -> u32 {
        match a {
            RAction::Call(v) => {
                self.instantiate_rhs_value(v, -1, b'v', tok, w, binds);
                NIL
            }
            RAction::Make { id, attr, value, ty, referent, .. } => {
                let l_id = self.instantiate_rhs_value(id, -1, b's', tok, w, binds);
                if l_id == NIL || !self.is_id(l_id) {
                    return NIL;
                }
                let lvl = self.level(l_id);
                let l_attr = self.instantiate_rhs_value(attr, lvl, b'a', tok, w, binds);
                if l_attr == NIL {
                    return NIL;
                }
                let first = self.first_letter(l_attr);
                let l_value = self.instantiate_rhs_value(value, lvl, first, tok, w, binds);
                if l_value == NIL {
                    return NIL;
                }
                let mut l_ref = NIL;
                if pref_is_binary(*ty) {
                    if let Some(r) = referent {
                        l_ref = self.instantiate_rhs_value(r, lvl, first, tok, w, binds);
                    }
                    if l_ref == NIL {
                        return NIL;
                    }
                }
                if *ty != ACCEPTABLE && *ty != REJECT && !(self.isa_goal(l_id) && l_attr == self.pre.operator) {
                    return NIL;
                }
                self.make_pref(*ty, l_id, l_attr, l_value, l_ref)
            }
        }
    }

    /// `first_letter_from_symbol`.
    fn first_letter(&self, s: Sym) -> u8 {
        let d = self.syms.get(s);
        if d.is_id {
            return self.idd(s).letter;
        }
        match &d.s {
            SSym::Str(t) => t.bytes().next().map(|c| c.to_ascii_lowercase()).unwrap_or(b'*'),
            SSym::Int(_) => b'i',
            SSym::Float(_) => b'f',
            _ => b'*',
        }
    }

    fn new_inst(&mut self, prod: u32, tok: u32, w: u32) -> u32 {
        self.instantiation_count += 1;
        let i_id = self.instantiation_count;
        self.insts.alloc(Inst {
            prod,
            plink: Default::default(),
            rete_tok: tok,
            rete_wme: w,
            conds: vec![],
            prefs: Head::default(),
            i_id,
            match_goal: NIL,
            match_goal_level: 0,
            in_ms: false,
            in_newly_created: false,
            in_newly_deleted: false,
            gds_evaluated: false,
            tested_quiescence: false,
            tested_local_negation: false,
            backtrace_number: 0,
            freed: false,
        })
    }

    /// `create_instantiation`.
    pub fn create_instantiation(&mut self, prod: u32, tok: u32, w: u32) {
        let inst = self.new_inst(prod, tok, w);
        self.newly_created_insts.push(inst);
        {
            let (ag, al) = (self.active_goal, self.active_level);
            let x = self.insts.get_mut(inst);
            x.in_newly_created = true;
            x.in_ms = true;
            x.match_goal_level = al;
            x.match_goal = ag;
        }
        self.prods[prod as usize].firing_count += 1;
        self.production_firing_count += 1;
        let pnode = self.prods[prod as usize].p_node;
        let mut conds = self.inst_conds(pnode, tok, w);
        for c in conds.iter_mut() {
            if c.kind == 0 {
                c.level = self.level(self.wmes.get(c.w).id);
                c.trace = self.wmes.get(c.w).pref;
            }
        }
        self.insts.get_mut(inst).conds = conds;
        self.on_firing(inst);
        let mut binds = vec![NIL; self.prods[prod as usize].n_unbound as usize];
        let actions = std::mem::take(&mut self.prods[prod as usize].actions);
        for a in &actions {
            let p = self.execute_action(a, tok, w, &mut binds);
            if p != NIL {
                let (v, id) = (self.prefs.get(p).value, self.prefs.get(p).id);
                if self.is_id(v) && self.level(v) == NO_WME_LEVEL {
                    let l = self.level(id);
                    let d = self.idm(v);
                    d.level = l;
                    d.promotion_level = l;
                }
                self.add_pref_to_inst(p, inst);
            }
        }
        self.prods[prod as usize].actions = actions;
        self.finalize_instantiation(inst, true);
        if self.insts.get(inst).match_goal_level > TOP_GOAL_LEVEL {
            self.learn_rule_from_instance(inst);
        }
    }

    /// `add_pref_to_inst`.
    pub fn add_pref_to_inst(&mut self, p: u32, inst: u32) {
        let mgl = self.insts.get(inst).match_goal_level;
        let prod = self.insts.get(inst).prod;
        let ds = if prod != NIL { self.prods[prod as usize].declared_support } else { 0 };
        let pe = self.firing_type == PE_PRODS;
        let referent = self.prefs.get(p).referent;
        let numeric = referent != NIL && matches!(self.syms.sym(referent), SSym::Int(_) | SSym::Float(_));
        {
            let x = self.prefs.get_mut(p);
            x.inst = inst;
            x.level = mgl;
            if x.ty == BINARY_INDIFFERENT && numeric {
                x.ty = NUMERIC_INDIFFERENT;
            }
            x.o_supported = match ds {
                1 => true,
                2 => false,
                _ => pe,
            };
        }
        let mut h = self.insts.get(inst).prefs;
        dl::push_front::<Pref, PrefI>(&mut self.prefs.items, &mut h, p);
        self.insts.get_mut(inst).prefs = h;
    }

    /// `finalize_instantiation` (no identities).
    pub fn finalize_instantiation(&mut self, inst: u32, add_to_goal: bool) {
        let mgl = self.insts.get(inst).match_goal_level;
        let sub = mgl > TOP_GOAL_LEVEL;
        let n = self.insts.get(inst).conds.len();
        for k in 0..n {
            let c = self.insts.get(inst).conds[k].clone();
            if c.kind != 0 {
                continue;
            }
            if sub {
                self.wme_add_ref(c.w);
            }
            if sub && c.trace != NIL {
                let mut tr = c.trace;
                if self.prefs.get(tr).level > mgl {
                    tr = self.find_clone_for_level(tr, mgl);
                    self.insts.get_mut(inst).conds[k].trace = tr;
                }
                if tr != NIL {
                    self.pref_add_ref(tr);
                }
            }
        }
        if add_to_goal {
            let g = self.insts.get(inst).match_goal;
            for p in self.inst_prefs(inst) {
                let mut h = self.idd(g).prefs_from_goal;
                dl::push_front::<Pref, PrefAG>(&mut self.prefs.items, &mut h, p);
                self.idm(g).prefs_from_goal = h;
                self.prefs.get_mut(p).on_goal_list = true;
            }
        }
    }

    /// `find_clone_for_level`.
    pub fn find_clone_for_level(&self, p: u32, level: i32) -> u32 {
        let mut c = self.prefs.get(p).next_clone;
        while c != NIL {
            if self.insts.get(self.prefs.get(c).inst).match_goal_level == level {
                return c;
            }
            c = self.prefs.get(c).next_clone;
        }
        let mut c = self.prefs.get(p).prev_clone;
        while c != NIL {
            if self.insts.get(self.prefs.get(c).inst).match_goal_level == level {
                return c;
            }
            c = self.prefs.get(c).prev_clone;
        }
        NIL
    }

    /// `possibly_deallocate_instantiation`.
    pub fn possibly_deallocate_inst(&mut self, i: u32) {
        let x = self.insts.get(i);
        if x.prefs.is_empty() && !x.in_ms {
            self.deallocate_instantiation(i);
        }
    }

    /// `deallocate_instantiation`.
    pub fn deallocate_instantiation(&mut self, inst: u32) {
        if self.insts.get(inst).in_newly_created {
            if !self.insts.get(inst).in_newly_deleted {
                self.insts.get_mut(inst).in_newly_deleted = true;
                self.newly_deleted_insts.push(inst);
            }
            return;
        }
        let mut list = vec![inst];
        let mut cond_prefs: Vec<u32> = vec![];
        let mut k = 0;
        while k < list.len() {
            let l = list[k];
            k += 1;
            let mgl = self.insts.get(l).match_goal_level;
            let conds = self.insts.get(l).conds.clone();
            for c in conds.iter() {
                if c.kind != 0 {
                    continue;
                }
                if mgl > TOP_GOAL_LEVEL {
                    self.wme_remove_ref(c.w);
                }
                if c.trace != NIL && mgl > TOP_GOAL_LEVEL {
                    let lp = c.trace;
                    let x = self.prefs.get_mut(lp);
                    if x.refs != 0 {
                        x.refs -= 1;
                    }
                    if x.refs == 0 {
                        let mut active = false;
                        let mut cl = self.prefs.get(lp).next_clone;
                        while cl != NIL {
                            if self.prefs.get(cl).refs != 0 {
                                active = true;
                            }
                            cl = self.prefs.get(cl).next_clone;
                        }
                        let mut cl = self.prefs.get(lp).prev_clone;
                        while cl != NIL {
                            if self.prefs.get(cl).refs != 0 {
                                active = true;
                            }
                            cl = self.prefs.get(cl).prev_clone;
                        }
                        if active {
                            continue;
                        }
                        let mut cl = self.prefs.get(lp).next_clone;
                        while cl != NIL {
                            let nx = self.prefs.get(cl).next_clone;
                            self.deallocate_pref(cl);
                            cl = nx;
                        }
                        let mut cl = self.prefs.get(lp).prev_clone;
                        while cl != NIL {
                            let nx = self.prefs.get(cl).prev_clone;
                            self.deallocate_pref(cl);
                            cl = nx;
                        }
                        if self.prefs.get(lp).in_tm {
                            self.remove_pref_from_tm(lp);
                        }
                        let pinst = self.prefs.get(lp).inst;
                        if self.prefs.get(lp).on_goal_list {
                            let g = self.insts.get(pinst).match_goal;
                            let mut h = self.idd(g).prefs_from_goal;
                            dl::remove::<Pref, PrefAG>(&mut self.prefs.items, &mut h, lp);
                            self.idm(g).prefs_from_goal = h;
                            self.prefs.get_mut(lp).on_goal_list = false;
                        }
                        let mut h = self.insts.get(pinst).prefs;
                        dl::remove::<Pref, PrefI>(&mut self.prefs.items, &mut h, lp);
                        self.insts.get_mut(pinst).prefs = h;
                        if h.is_empty() && !self.insts.get(pinst).in_ms {
                            list.insert(k, pinst);
                        }
                        cond_prefs.push(lp);
                    }
                }
            }
        }
        while let Some(p) = cond_prefs.pop() {
            self.prefs.free(p);
        }
        for &l in list.iter().rev() {
            let prod = self.insts.get(l).prod;
            if prod != NIL && self.prods[prod as usize].ty == ProdType::Justification {
                self.justification_inst_freed(prod);
            }
            self.insts.get_mut(l).freed = true;
            self.insts.free(l);
        }
    }

    /// `retract_instantiation`.
    pub fn retract_instantiation(&mut self, inst: u32) {
        let mut retracted = false;
        let mut p = self.insts.get(inst).prefs.first;
        while p != NIL {
            let next = self.prefs.get(p).ilink.next;
            let x = self.prefs.get(p);
            if x.in_tm && !x.o_supported {
                if !retracted {
                    self.on_retraction(inst);
                }
                self.remove_pref_from_tm(p);
                retracted = true;
            }
            p = next;
        }
        let prod = self.insts.get(inst).prod;
        if prod != NIL {
            self.prod_insts_remove(prod, inst);
        }
        self.insts.get_mut(inst).in_ms = false;
        self.possibly_deallocate_inst(inst);
    }

    /// `make_architectural_instantiation_for_impasse_item`.
    pub fn make_arch_inst_for_impasse_item(&mut self, goal: Sym, cand: u32) -> u32 {
        let (s, cv) = (self.prefs.get(cand).slot, self.prefs.get(cand).value);
        let mut ap = self.slots.get(s).acc_wmes.first;
        while ap != NIL && self.wmes.get(ap).val != cv {
            ap = self.wmes.get(ap).slink.next;
        }
        let mut ss = self.idd(goal).impasse_wmes.first;
        while ss != NIL && self.wmes.get(ss).attr != self.pre.superstate {
            ss = self.wmes.get(ss).slink.next;
        }
        let inst = self.new_inst(NIL, NIL, NIL);
        let gl = self.level(goal);
        {
            let x = self.insts.get_mut(inst);
            x.match_goal = goal;
            x.match_goal_level = gl;
        }
        let mut conds = vec![];
        for w in [ap, ss] {
            if w == NIL {
                continue;
            }
            let x = self.wmes.get(w);
            conds.push(ICond { kind: 0, w, trace: NIL, id: x.id, attr: x.attr, val: x.val, acc: x.acc, level: self.level(x.id) });
        }
        self.insts.get_mut(inst).conds = conds;
        let item = self.pre.item;
        let p = self.make_pref(ACCEPTABLE, goal, item, cv, NIL);
        self.add_pref_to_inst(p, inst);
        self.prefs.get_mut(p).o_supported = false;
        self.pref_add_ref(p);
        self.finalize_instantiation(inst, true);
        p
    }

    /// `remove_preference_from_clones_and_deallocate`.
    pub fn remove_pref_from_clones_and_deallocate(&mut self, p: u32) -> bool {
        let (nc, pc) = (self.prefs.get(p).next_clone, self.prefs.get(p).prev_clone);
        let mut any = NIL;
        if nc != NIL {
            any = nc;
            self.prefs.get_mut(nc).prev_clone = pc;
        }
        if pc != NIL {
            any = pc;
            self.prefs.get_mut(pc).next_clone = nc;
        }
        {
            let x = self.prefs.get_mut(p);
            x.next_clone = NIL;
            x.prev_clone = NIL;
        }
        if any != NIL {
            self.possibly_deallocate_pref_and_clones(any);
        }
        if self.prefs.get(p).refs == 0 {
            self.deallocate_pref(p);
            true
        } else {
            false
        }
    }
}

impl RhsCtx for Kernel {
    fn slots(&self, n: u64) -> Vec<(SSym, Vec<SSym>)> {
        let s = self.syms.find(&SSym::Id(n));
        if s == NIL || !self.is_id(s) {
            return vec![];
        }
        let mut out = vec![];
        for sl in self.id_slots(s) {
            let a = self.syms.sym(self.slots.get(sl).attr).clone();
            let vs: Vec<SSym> = self.wl_vec(&self.slots.get(sl).wmes).iter().map(|w| self.syms.sym(self.wmes.get(*w).val).clone()).collect();
            out.push((a, vs));
        }
        out
    }
    fn dc(&self) -> u64 {
        self.d_cycle_count
    }
    fn known(&self, t: &str) -> bool {
        self.syms.find(&SSym::Str(t.to_string())) != NIL
    }
    fn lti(&self, n: u64) -> Option<u64> {
        let s = self.syms.find(&SSym::Id(n));
        if s == NIL {
            None
        } else {
            let l = self.syms.get(s).lti;
            if l == 0 {
                None
            } else {
                Some(l)
            }
        }
    }
}

#[allow(dead_code)]
fn _unused(_: &Head) {}
