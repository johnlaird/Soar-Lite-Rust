//! Productions and instantiations (production.cpp, instantiation.cpp, rhs.cpp): compiling a
//! rule's actions against its network, firing (`create_instantiation`, `execute_action`,
//! `instantiate_rhs_value`), o-support, retraction and deallocation, and the architectural
//! instantiations for impasse items.

use super::core::*;
use super::fx::{self, FxMap};
use super::list::{self as dl, Head, NIL};
use super::rete::Kind;
use super::sym::Sym;
use super::wm::{PrefAG, PrefI};
use crate::rhs::{self, RState, RhsCtx};
use crate::sym::Sym as SSym;
use crate::syntax::*;

/// Where each variable of a rule is first bound: (condition index in network order, field).
/// `reorder_action_list`: repeatedly take the first remaining action whose identifier (and
/// function calls' arguments) are bound by the LHS or by actions already taken.
fn rhs_action_order(acts: &[Action], mut bound: crate::kernel::fx::FxSet<String>) -> Vec<usize> {
    use crate::rhs::rval_vars;
    let call_ok = |bound: &crate::kernel::fx::FxSet<String>, r: &RVal| match r {
        RVal::Call(..) => rval_vars(r).iter().all(|v| bound.contains(v)),
        _ => true,
    };
    let mut left: Vec<usize> = (0..acts.len()).collect();
    let mut out = vec![];
    while !left.is_empty() {
        let legal = |k: &usize| match &acts[*k] {
            Action::Make(i, a, v) | Action::Remove(i, a, v) => bound.contains(i) && call_ok(&bound, a) && call_ok(&bound, v),
            Action::Pref(i, o, _, o2, _) => bound.contains(i) && call_ok(&bound, o) && o2.as_ref().is_none_or(|q| call_ok(&bound, q)),
            Action::Write(vs) => vs.iter().all(|r| rval_vars(r).iter().all(|v| bound.contains(v))),
            Action::Halt | Action::Cmd(_) => true,
        };
        let Some(j) = left.iter().position(legal) else {
            out.extend(left.iter().copied());
            break;
        };
        let k = left.remove(j);
        bound.extend(crate::rhs::action_vars(&acts[k]));
        out.push(k);
    }
    out
}

fn var_locations(conds: &[(Option<usize>, Cond)]) -> Vec<(crate::sym::IStr, usize, u8)> {
    let mut out: Vec<(crate::sym::IStr, usize, u8)> = vec![];
    for (k, (_, c)) in conds.iter().enumerate() {
        if let Cond::Pos(p) = c {
            for (f, t) in [(0u8, &p.id), (1, &p.attr), (2, &p.val)] {
                for st in t {
                    if let STest::Var(v) = st {
                        if !out.iter().any(|x| crate::sym::str_eq(&x.0, v)) {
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
    fn compile_rv(&mut self, r: &RVal, locs: &[(crate::sym::IStr, usize, u8)], n: usize, unbound: &mut Vec<String>) -> RhsV {
        match r {
            RVal::Sym(s) => RhsV::Sym(self.syms.intern(s)),
            RVal::Var(v) => match locs.iter().find(|x| crate::sym::str_eq(&x.0, v)) {
                Some((_, k, f)) => RhsV::Loc((n - 1 - k) as u32, *f),
                None => {
                    let i = match unbound.iter().position(|x| x == v) {
                        Some(i) => i,
                        None => {
                            unbound.push(v.clone());
                            unbound.len() - 1
                        }
                    };
                    // (a dot path's placeholder variable makes its identifier with the
                    // attribute's first letter: `make_placeholder_var`)
                    let l = match crate::parse::prod_meta_dot_letter(v) {
                        Some(c) => c,
                        None => var_letter(v),
                    };
                    RhsV::Unbound(i as u32, l)
                }
            },
            RVal::Call(f, args) => RhsV::Call(f.clone(), args.iter().map(|a| self.compile_rv(a, locs, n, unbound)).collect()),
        }
    }

    /// Add a production with its conditions in network order (`add_production_to_rete`).
    pub fn add_production(&mut self, p: &Production, conds: Vec<(Option<usize>, Cond)>, ty: ProdType) -> u32 {
        self.add_production_inner(p, conds, ty, false, true).unwrap()
    }

    /// A learned rule's production, its Rete nodes not yet made (`make_production`).
    pub fn add_production_unlinked(&mut self, p: &Production, conds: Vec<(Option<usize>, Cond)>, ty: ProdType) -> u32 {
        self.add_production_inner(p, conds, ty, false, false).unwrap()
    }

    /// `add_production_to_rete` with its duplicate check: None (and nothing added) when a
    /// rule with the same conditions and actions is already there.
    pub fn add_production_dup_checked(&mut self, p: &Production, conds: Vec<(Option<usize>, Cond)>, ty: ProdType) -> Option<u32> {
        self.add_production_inner(p, conds, ty, true, true)
    }

    fn add_production_inner(&mut self, p: &Production, conds: Vec<(Option<usize>, Cond)>, ty: ProdType, dup_check: bool, link: bool) -> Option<u32> {
        crate::parse::set_dot_letters(&crate::parse::prod_meta(&p.name).dot_letters);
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
        let special = |w: &str| ["interrupt", "force-learn", "dont-learn", "link-stm-to-ltm"].contains(&w);
        let calls: Vec<RVal> = if p.acts.iter().any(|a| matches!(a, Action::Cmd(ws) if ws.is_empty() || (cfg!(feature = "epmem") && ws[0] == "epmem") || !ws.iter().find(|w| !w.is_empty()).is_some_and(|w| special(w)))) {
            crate::parse::prod_meta(&p.name).calls
        } else {
            vec![]
        };
        // call index of each action in source order (the `calls` list is in source order)
        let mut cis = vec![0usize; p.acts.len()];
        let mut ci = 0;
        for (k, a) in p.acts.iter().enumerate() {
            if matches!(a, Action::Halt | Action::Write(_) | Action::Cmd(_)) {
                ci += 1;
            }
            cis[k] = ci;
        }
        let lhs_bound: crate::kernel::fx::FxSet<String> = locs.iter().map(|x| x.0.to_string()).collect();
        for k in rhs_action_order(&p.acts, lhs_bound) {
            let a = &p.acts[k];
            let ci = cis[k];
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
                    actions.push(RAction::Call(RhsV::Call("halt".into(), vec![])));
                }
                Action::Write(vs) => {
                    let args = vs.iter().map(|x| self.compile_rv(x, &locs, n, &mut unbound)).collect();
                    actions.push(RAction::Call(RhsV::Call("write".into(), args)));
                }
                Action::Cmd(ws) if ws.is_empty() => {
                    if let Some(c) = calls.get(ci - 1) {
                        let c = self.compile_rv(c, &locs, n, &mut unbound);
                        actions.push(RAction::Call(c));
                    }
                }
                Action::Cmd(ws) if cfg!(feature = "epmem") && ws.first().map(|w| w.as_str()) == Some("epmem") => {
                    if let Some(c) = calls.get(ci - 1) {
                        let c = self.compile_rv(c, &locs, n, &mut unbound);
                        actions.push(RAction::Call(c));
                    }
                }
                Action::Cmd(ws) => {
                    // `(interrupt)` (SML's InterruptRhsFunction: stop after this phase); the
                    // other commands are learning and episodic-memory settings (excluded)
                    if cfg!(feature = "chunking") && ws.len() == 2 && (ws[0] == "force-learn" || ws[0] == "dont-learn") {
                        let v = ws[1].trim_start_matches('<').trim_end_matches('>').to_string();
                        let a = self.compile_rv(&RVal::Var(v), &locs, n, &mut unbound);
                        actions.push(RAction::Call(RhsV::Call(ws[0].clone(), vec![a])));
                    } else if ws.iter().find(|w| !w.is_empty()).map(|w| w.as_str()) == Some("interrupt") {
                        actions.push(RAction::Call(RhsV::Call("interrupt".into(), vec![])));
                    } else if let Some(c @ RVal::Call(f, _)) = calls.get(ci - 1).filter(|c| matches!(c, RVal::Call(f, _) if f == "cmd")) {
                        // (a command run for its effect: `CmdRhsFunction`, its result dropped)
                        let _ = f;
                        let c = self.compile_rv(c, &locs, n, &mut unbound);
                        let quiet = RhsV::Sym(self.syms.intern(&SSym::Str("\u{6}".into())));
                        actions.push(RAction::Call(RhsV::Call("write".into(), vec![quiet, c])));
                    } else if ws.len() == 3 && ws[0] == "link-stm-to-ltm" {
                        let v = ws[1].trim_start_matches('<').trim_end_matches('>').to_string();
                        if let Some(k) = crate::lean::to_nat(&ws[2]) {
                            let a = self.compile_rv(&RVal::Var(v), &locs, n, &mut unbound);
                            let b = RhsV::Sym(self.syms.intern(&SSym::int(k as i128)));
                            actions.push(RAction::Call(RhsV::Call("link-stm-to-ltm".into(), vec![a, b])));
                        }
                    }
                }
            }
        }
        let sname = self.syms.intern(&SSym::Str(crate::sym::IStr::from(p.name.clone())));
        actions.shrink_to_fit();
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
            seq: 0,
            naming_depth: 0,
            declared_support,
            actions,
            n_unbound: unbound.len() as u32,
            p_node: NIL,
            insts: Head::default(),
            firing_count: 0,
            trace_firings: false,
            interrupt: 0,
            already_fired: false,
            which_list: 0,
            tentative_assertions: Head::default(),
            tentative_retractions: Head::default(),
            excised: false,
            rcs: Default::default(),
            last_duplicate_dc: 0,
            duplicate_chunks_this_cycle: 0,
            rl: Default::default(),
            original_name: None,
            depths: vec![],
        });
        let depths: Vec<Option<usize>> = conds.iter().map(|c| c.0).collect();
        let rcs: Vec<super::rete::RC> = conds.into_iter().map(|c| super::rete::into_rc(c.1)).collect();
        if dup_check {
            let (_, existing) = self.build_for_rcs(&rcs);
            // (`ignore_rhs`: any rule there but a template is the same rule)
            for ch in existing {
                let q = self.pinfo[self.nodes[ch as usize].prod as usize].prod;
                if q != NIL && self.prods[q as usize].ty != ProdType::Template {
                    self.prods.pop();
                    return None;
                }
            }
        }
        if !link {
            self.prods[pi as usize].rcs = super::rccodec::Rcs::new(rcs);
            self.prods[pi as usize].depths = depths;
            return Some(pi);
        }
        self.add_prod_node_rcs(&p.name, depths, &rcs, pi);
        self.prods[pi as usize].rcs = super::rccodec::Rcs::new(rcs);
        // (a rule's conditions are read again only to explain its instantiations: kept packed)
        static FULL: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        if !*FULL.get_or_init(|| std::env::var_os("KRCFULL").is_some()) {
            self.prods[pi as usize].rcs.pack();
        }
        // (`make_production`: Soar-RL rule data, the template counter)
        self.mark_rl_rule(p, pi, ty);
        self.rl_update_template_tracking(&p.name);
        if ty == ProdType::Template {
            self.n_templates += 1;
        }
        Some(pi)
    }

    /// `make_production`'s Soar-RL rule data: a rule (or chunk) whose one action is a
    /// numeric-indifferent preference.
    pub fn mark_rl_rule(&mut self, p: &Production, pi: u32, ty: ProdType) {
        if ty != ProdType::Justification && ty != ProdType::Template {
            let rule = p.acts.len() == 1 && matches!(p.acts[0], Action::Pref(_, _, PrefKind::NumericIndiff, _, _));
            if rule {
                let efr = match &self.prods[pi as usize].actions[0] {
                    RAction::Make { referent: Some(RhsV::Sym(c)), .. } => self.sym_number(*c),
                    _ => 0.0,
                };
                let r = &mut self.prods[pi as usize].rl;
                r.rule = true;
                r.efr = efr;
            }
        }
    }

    /// The instantiated conditions of a match, in network order (`p_node_to_conditions`).
    fn inst_conds(&self, pnode: u32, tok: u32, w: u32) -> Vec<ICond> {
        let pr = self.nodes[pnode as usize].prod;
        let n = if (pr as usize) < self.prods.len() { self.prods[pr as usize].rcs.len() } else { 0 };
        let mut out = Vec::with_capacity(n.max(4));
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
                    // (Soar calls no function with an argument without a value; a `cmd` among
                    // `write`'s arguments has run all the same)
                    if f == "write" {
                        let mut parts = vec![SSym::Str("\u{3}".into())];
                        for &v in &vs {
                            if v != NIL {
                                if let SSym::Str(t) = self.syms.sym(v) {
                                    if t.starts_with('\u{2}') {
                                        parts.push(SSym::Str(t.clone()));
                                    }
                                }
                            }
                        }
                        self.push_write(parts);
                    }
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
                let mut parts = Vec::with_capacity(args.len());
                for a in args {
                    parts.push(self.syms.sym(*a).clone());
                }
                if self.spec_compat {
                    let mut s = String::new();
                    for a in args {
                        match self.syms.sym(*a) {
                            SSym::Str(t) if t.starts_with('\u{2}') => {}
                            SSym::Str(t) => s.push_str(t),
                            x => s.push_str(&x.to_soar()),
                        }
                    }
                    self.out.push(s);
                }
                self.push_write(parts);
                return NIL;
            }
            // (`cmd` runs a command line; the command line, which the kernel cannot run, prints
            // its result where `write` puts it)
            "cmd" if cfg!(feature = "epmem") && !args.is_empty() && matches!(self.syms.sym(args[0]), SSym::Str(t) if t == "epmem") => {
                let ws: Vec<String> = args
                    .iter()
                    .map(|a| match self.syms.sym(*a) {
                        SSym::Str(t) => t.to_string(),
                        x => x.to_soar(),
                    })
                    .collect();
                let m = self.ep_rhs_cmd(&ws);
                return self.syms.intern(&SSym::Str(crate::sym::IStr::from(format!("\u{5}{}", m))));
            }
            "cmd" => {
                let ws: Vec<String> = args
                    .iter()
                    .map(|a| match self.syms.sym(*a) {
                        SSym::Str(t) => t.to_string(),
                        x => x.to_soar(),
                    })
                    .collect();
                return self.syms.intern(&SSym::Str(crate::sym::IStr::from(format!("\u{2}{}", ws.join(" ")))));
            }
            "log" | "trace" if !args.is_empty() => {
                let mut parts = vec![SSym::Str(crate::sym::IStr::from(format!("\u{4}{}", f)))];
                parts.extend(args.iter().map(|a| self.syms.sym(*a).clone()));
                self.push_write(parts);
                return NIL;
            }
            "deep-copy" if args.len() == 1 => return self.deep_copy(args[0]),
            "force-learn" | "dont-learn" if cfg!(feature = "chunking") && args.len() == 1 => {
                // (`force_learn_rhs_function_code`, `dont_learn_rhs_function_code`)
                let s = args[0];
                if !self.is_id(s) {
                    let y = self.ssym(s);
                    self.push_write(vec![SSym::Str(crate::sym::IStr::from(format!("\u{1}Error: non-identifier ("))), y, SSym::Str(crate::sym::IStr::from(format!(") passed to {} function.\n", f)))]);
                    return NIL;
                }
                if !self.isa_goal(s) {
                    let y = self.ssym(s);
                    self.push_write(vec![SSym::Str(crate::sym::IStr::from(format!("\u{1}Error: identifier passed to {} is not a state: ", f))), y, SSym::Str(".\n".into())]);
                }
                let l = if f == "force-learn" { &mut self.ebc.chunky } else { &mut self.ebc.chunk_free };
                if !l.contains(&s) {
                    l.insert(0, s);
                }
                return NIL;
            }
            "link-stm-to-ltm" if args.len() == 2 => {
                // `set_lti_id_rhs_function_code`
                if let Some(k) = self.syms.sym(args[1]).as_int() {
                    let exists = self.smem_db.as_ref().map(|d| d.ltis.contains(&(k as u64))).unwrap_or(false);
                    if self.is_id(args[0]) && exists {
                        self.syms.get_mut(args[0]).lti = k as u64;
                    } else if self.is_id(args[0]) {
                        let id = self.ssym(args[0]);
                        self.push_write(vec![SSym::Str(crate::sym::IStr::from(format!("\u{1}Warning: Long-term memory @{} does not exist.  Could not link short-term memory ", k))), id, SSym::Str(".\n".into())]);
                    }
                }
                return NIL;
            }
            "interrupt" if args.is_empty() => {
                // (SML's `InterruptRhsFunction`: `InterruptAllAgents(sml_STOP_AFTER_SMALLEST_STEP)`,
                // a stop after the current phase, without a kernel reason)
                self.sml_interrupt = true;
                return NIL;
            }
            // `ExecRhsFunction`: the host's function, given the other arguments run together
            "exec" if !args.is_empty() => {
                let text = |k: &Self, a: Sym| match k.syms.sym(a) {
                    SSym::Str(t) => t.to_string(),
                    x => x.to_soar(),
                };
                let name = text(self, args[0]);
                let arg: String = args[1..].iter().map(|a| text(self, *a)).collect();
                let r = self.ext_rhs.clone().and_then(|h| (h.borrow_mut())(&name, &arg));
                let r = r.unwrap_or_else(|| format!("Error: Nobody was registered to implement rhs function {}", name));
                return self.syms.intern(&SSym::Str(crate::sym::IStr::from(r)));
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
        let mut st = std::mem::replace(&mut self.rstate, RState::new(crate::rand::Mt::empty()));
        let r = {
            let ctx: &dyn RhsCtx = self;
            // (the messages Soar's RHS functions print: errors, as `soar_fn_msg` gives them)
            if let Some(m) = rhs::soar_fn_msg(ctx, f, &vs) {
                st.msgs.push(m);
            }
            let v = match rhs::apply_rand_fn(f, &vs, &mut st.rng) {
                Some(v) => v,
                None => match rhs::apply_ctx_fn(ctx, f, &vs, &mut st) {
                    Some(v) => v,
                    None => rhs::apply_fn(f, &vs).or_else(|| rhs::apply_fn2(f, &vs)),
                },
            };
            rhs::canon(v)
        };
        for m in std::mem::take(&mut st.msgs) {
            self.push_write(m);
        }
        if !self.spec_compat {
            // (a made constant is interned below, so the table already knows it)
            st.made.clear();
        }
        self.rstate = st;
        match r {
            Some(v) => self.syms.intern(&v),
            None => NIL,
        }
    }

    /// What a right-hand-side function prints (`crate::agent::Ev::Write`). A `cmd` in it
    /// gets a copy of the kernel as it is now, for a `print` to see.
    pub fn push_write(&mut self, parts: Vec<SSym>) {
        if parts.iter().any(|x| matches!(x, SSym::Str(t) if t.starts_with('\u{2}'))) {
            let ev = std::mem::take(&mut self.events);
            let sn = std::mem::take(&mut self.cmd_snaps);
            let snap = self.clone();
            self.events = ev;
            self.cmd_snaps = sn;
            self.cmd_snaps.push(snap);
        }
        self.events.push(crate::agent::Ev::Write(parts));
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
                if l_id == NIL {
                    return NIL;
                }
                if !self.is_id(l_id) {
                    let txt = format!("\u{5}Error: RHS of action {} makes a preference for ", self.action_str(a));
                    let y = match self.ssym(l_id) {
                        x @ SSym::Id(_) => x,
                        x => SSym::Str(crate::sym::IStr::from(x.to_soar())),
                    };
                    self.push_write(vec![SSym::Str(crate::sym::IStr::from(txt)), y, SSym::Str(" (not an identifier)\n".into())]);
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

    /// `Output_Manager::action_to_string` without a token (`%a`).
    fn action_str(&self, a: &RAction) -> String {
        // (Soar's `m_pre_string`: ten spaces, unless a reorder error or `explain` changed it)
        let mut d = String::from(if self.pre_string_cleared { "" } else { "          " });
        match a {
            RAction::Call(v) => self.rhsv_str(v, &mut d),
            RAction::Make { id, attr, value, ty, referent, .. } => {
                d.push('(');
                self.rhsv_str(id, &mut d);
                d.push_str(" ^");
                self.rhsv_str(attr, &mut d);
                d.push(' ');
                self.rhsv_str(value, &mut d);
                d.push(' ');
                d.push(super::trace::pref_char(*ty));
                if let Some(r) = referent {
                    d.push(' ');
                    self.rhsv_str(r, &mut d);
                }
                d.push(')');
            }
        }
        d
    }

    /// `Output_Manager::rhs_value_to_string` without a token.
    fn rhsv_str(&self, v: &RhsV, d: &mut String) {
        match v {
            RhsV::Sym(s) => d.push_str(&self.ssym(*s).to_soar()),
            RhsV::Loc(..) => d.push_str("[RETE-loc]"),
            RhsV::Unbound(..) => d.push_str("<unbound-variable>"),
            RhsV::Call(f, args) => {
                d.push('(');
                if f == "+" || f == "-" {
                    d.push_str(f);
                } else {
                    d.push_str(&SSym::Str(crate::sym::IStr::from(f.clone())).to_soar());
                }
                for x in args {
                    d.push(' ');
                    self.rhsv_str(x, d);
                }
                d.push(')');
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

    pub(crate) fn new_inst(&mut self, prod: u32, tok: u32, w: u32) -> u32 {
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
            osk_prefs: vec![],
            osk_proposal_prefs: vec![],
            osk_proposal_slot: NIL,
            ec: vec![],
            naming_depth: if prod != NIL { self.prods[prod as usize].naming_depth } else { 0 },
            tested_ltm: false,
            creates_deep_copy: false,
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
        self.tr_firing_start(inst);
        let mut binds = vec![NIL; self.prods[prod as usize].n_unbound as usize];
        let actions = std::mem::take(&mut self.prods[prod as usize].actions);
        self.reserve_deep_copy_gnums(&actions, tok, w);
        let is_template = self.prods[prod as usize].ty == ProdType::Template;
        // (chunking: the conditions' explanation, for an instantiation in a substate)
        let explain = self.ebc_ids_on() && !is_template && self.insts.get(inst).match_goal_level > TOP_GOAL_LEVEL;
        let ebinds = if explain { Some(self.ebc_explain_inst(inst)) } else { None };
        let mut eunb: super::fx::FxMap<u32, u64> = Default::default();
        if is_template {
            if let Some(np) = self.rl_template_rule(inst, tok, w, actions.first().cloned()) {
                self.rl_add_template_rule(&np);
            }
        }
        for a in actions.iter().filter(|_| !is_template) {
            self.dc_wmes.clear();
            let p = self.execute_action(a, tok, w, &mut binds);
            if p != NIL {
                if let Some(b) = &ebinds {
                    self.ebc_action_identities(p, a, inst, b, &mut eunb);
                }
                let (v, id) = (self.prefs.get(p).value, self.prefs.get(p).id);
                if self.is_id(v) && self.level(v) == NO_WME_LEVEL {
                    let l = self.level(id);
                    let d = self.idm(v);
                    d.level = l;
                    d.promotion_level = l;
                }
                self.add_pref_to_inst(p, inst);
                if !self.dc_wmes.is_empty() {
                    if ebinds.is_some() {
                        self.ebc_deep_copy_root(p);
                    }
                    self.add_deep_copy_prefs_to_inst(p, inst, ebinds.is_some());
                }
            }
        }
        self.dc_wmes.clear();
        self.dc_gnums.clear();
        self.prods[prod as usize].actions = actions;
        self.finalize_instantiation(inst, true);
        if explain {
            self.ebc_finalize_identities(inst, false);
        }
        self.tr_firing_prefs(inst);
        if self.insts.get(inst).match_goal_level > TOP_GOAL_LEVEL {
            if explain {
                self.ebc.inst_map.clear();
            }
            #[cfg(feature = "chunking")]
            self.ebc.sym_ids.clear();
            self.copy_osk(inst);
            self.set_learning_for_instantiation(inst);
            self.learn_rule_from_instance(inst);
        }
    }

    /// The specification numbers a firing's `deep-copy` copies before its other new
    /// identifiers: for each copying action, the copied identifiers breadth first (each
    /// identifier's elements in time order, attribute before value).
    fn reserve_deep_copy_gnums(&mut self, actions: &[RAction], tok: u32, w: u32) {
        self.dc_gnums.clear();
        for a in actions {
            let RAction::Make { value: RhsV::Call(f, args), .. } = a else { continue };
            if f != "deep-copy" || args.len() != 1 {
                continue;
            }
            let root = match &args[0] {
                RhsV::Sym(s) => *s,
                RhsV::Loc(up, fl) => self.sym_from_rete_loc(*up, *fl, tok, w),
                _ => NIL,
            };
            if root == NIL || !self.is_id(root) {
                continue;
            }
            let mut ids = vec![root];
            let mut front = vec![root];
            while !front.is_empty() {
                let mut nx = vec![];
                for &n in &front {
                    let mut ws = self.copyable_wmes(n);
                    // (the specification lists the io link elements first)
                    let io = self.io_header;
                    ws.sort_by_key(|&x| {
                        let y = self.wmes.get(x);
                        if (y.id == self.top_state && y.attr == self.pre.io) || (y.id == io && io != NIL) {
                            (0, y.tt)
                        } else if y.module && self.is_id(y.val) {
                            (1, self.idd(y.val).gnum)
                        } else {
                            (2, y.tt)
                        }
                    });
                    for x in ws {
                        let (at, v) = (self.wmes.get(x).attr, self.wmes.get(x).val);
                        for m in [at, v] {
                            if self.is_id(m) && !ids.contains(&m) {
                                ids.push(m);
                                nx.push(m);
                            }
                        }
                    }
                }
                front = nx;
            }
            for m in ids {
                self.dc_gnums.insert(m, self.next_gnum);
                self.next_gnum += 1;
            }
        }
    }

    /// The elements `deep-copy` copies from an identifier: its slots' elements, then its
    /// input elements.
    fn copyable_wmes(&self, id: Sym) -> Vec<u32> {
        let mut out = vec![];
        for s in self.id_slots(id) {
            out.extend(self.wl_vec(&self.slots.get(s).wmes));
        }
        out.extend(self.wl_vec(&self.idd(id).input_wmes));
        out
    }

    /// A copy made by `deep-copy` (letter of the original, level fixed later), numbered as
    /// the specification numbers it.
    fn make_dc_id(&mut self, letter: u8, orig: Sym) -> Sym {
        if let Some(g) = self.dc_gnums.get(&orig) {
            self.forced_gnum = *g;
        }
        self.make_id(letter, NO_WME_LEVEL)
    }

    /// `deep_copy_rhs_function_code`.
    pub fn deep_copy(&mut self, base: Sym) -> Sym {
        if !self.is_id(base) {
            return self.syms.intern(&SSym::Str("*symbol not id*".into()));
        }
        let root = self.make_dc_id(b'D', base);
        let mut processed: FxMap<Sym, Sym> = fx::map();
        self.dc_wmes.clear();
        self.deep_copy_helper(base, root, &mut processed);
        root
    }

    /// `recursive_deep_copy_helper`.
    fn deep_copy_helper(&mut self, id: Sym, parent: Sym, processed: &mut FxMap<Sym, Sym>) {
        if processed.contains_key(&id) {
            return;
        }
        processed.insert(id, parent);
        for x in self.copyable_wmes(id) {
            self.deep_copy_wme(parent, x, processed);
        }
    }

    /// `recursive_wme_copy`.
    fn deep_copy_wme(&mut self, parent: Sym, x: u32, processed: &mut FxMap<Sym, Sym>) {
        let (at, v) = (self.wmes.get(x).attr, self.wmes.get(x).val);
        let mut new_attr = at;
        let mut new_val = v;
        if self.is_id(at) {
            new_attr = match processed.get(&at) {
                Some(&c) => c,
                None => self.make_dc_id(self.idd(at).letter, at),
            };
            self.deep_copy_helper(at, new_attr, processed);
        }
        if self.is_id(v) {
            new_val = match processed.get(&v) {
                Some(&c) => c,
                None => self.make_dc_id(self.idd(v).letter, v),
            };
            self.deep_copy_helper(v, new_val, processed);
        }
        self.dc_wmes.push((parent, new_attr, new_val, x));
    }

    /// `add_deep_copy_prefs_to_inst`.
    fn add_deep_copy_prefs_to_inst(&mut self, pref: u32, inst: u32, explain: bool) {
        let lvl = self.level(self.prefs.get(pref).id);
        let dcs = std::mem::take(&mut self.dc_wmes);
        for &(id, attr, val, orig) in &dcs {
            for m in [id, attr, val] {
                if self.is_id(m) && self.level(m) == NO_WME_LEVEL {
                    let d = self.idm(m);
                    d.level = lvl;
                    d.promotion_level = lvl;
                }
            }
            // add_cond_to_arch_inst
            let ow = self.wmes.get(orig);
            let c = ICond { kind: 0, w: orig, trace: ow.pref, id: ow.id, attr: ow.attr, val: ow.val, acc: ow.acc, level: self.level(ow.id) };
            self.insts.get_mut(inst).conds.push(c);
            let p = self.make_pref(ACCEPTABLE, id, attr, val, NIL);
            if explain {
                self.ebc_deep_copy_pref(p, orig, inst);
            }
            self.add_pref_to_inst(p, inst);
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
            let conds = std::mem::take(&mut self.insts.get_mut(l).conds);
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
            self.insts.get_mut(l).conds = conds;
        }
        while let Some(p) = cond_prefs.pop() {
            if cfg!(feature = "wma") && !self.wma.oset.is_empty() {
                self.wma_remove_pref_o_set(p);
            }
            self.prefs.free(p);
        }
        for &l in list.iter().rev() {
            // (operator selection knowledge)
            let ok = std::mem::take(&mut self.insts.get_mut(l).osk_prefs);
            for p in ok {
                self.pref_remove_ref(p);
            }
            self.insts.get_mut(l).osk_proposal_prefs.clear();
            let os = self.insts.get(l).osk_proposal_slot;
            if os != NIL {
                self.slots.get_mut(os).inst_with_temp_osk = NIL;
            }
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
                    if self.trace_firings_of(inst) {
                        self.tr_retracting(inst);
                    }
                }
                self.tr_retracted_pref(inst, p);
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
        #[cfg(feature = "chunking")]
        self.ebc_arch_identities(inst);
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
        self.syms.find(&SSym::Str(crate::sym::IStr::from(t.to_string()))) != NIL || self.str_constant_in_use(t)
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
