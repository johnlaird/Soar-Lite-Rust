//! The SML wire protocol (Soar 9.6.6 `KernelSML`, `ConnectionSML`): a kernel that clients such
//! as the Soar Java Debugger or Soar's own SML client libraries connect to over a socket
//! (`Kernel::CreateRemoteConnection`), with the Rust agents of `soar_core`.
//!
//! Messages are XML (`soar_core::xml`), each sent as a 4-byte big-endian length and the text
//! (`sock::DataSender`). A call is answered by a response that acknowledges its id; the kernel's
//! own calls are events, and while it waits for a client to acknowledge one it handles the
//! client's calls (a debugger asks for the run state, or stops the run, from inside an event).
//!
//! The kernel runs on one thread; a thread per connection only reads messages. Each agent is a
//! `soar_core::cli::Agent` with the embedding interface's input and output (`soar_core::embed`);
//! its run reports to the kernel through `run_hook`, which sends the events.

use soar_core::cli::run::RunEv;
use soar_core::cli::Agent as Cli;
use soar_core::embed::{Cid, Io, IoCell, IoRef, Op, Val};
use soar_core::sym::Sym;
use soar_core::xml::{parse, XEl};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::rc::Rc;
use std::sync::mpsc::{channel, Receiver, Sender};

pub const SML_VERSION: &str = "9.6.50";

/// What the reader threads tell the kernel.
pub enum Inc {
    Conn(usize, TcpStream),
    Msg(usize, String),
    Closed(usize),
}

/// `DataSender::SendString`.
pub fn write_frame(w: &mut TcpStream, s: &str) -> std::io::Result<()> {
    let b = s.as_bytes();
    let mut v = (b.len() as u32).to_be_bytes().to_vec();
    v.extend_from_slice(b);
    w.write_all(&v)
}

/// `DataSender::ReceiveString`.
pub fn read_frame(r: &mut TcpStream) -> std::io::Result<String> {
    let mut h = [0u8; 4];
    r.read_exact(&mut h)?;
    let n = u32::from_be_bytes(h) as usize;
    let mut b = vec![0u8; n];
    r.read_exact(&mut b)?;
    Ok(String::from_utf8_lossy(&b).into_owned())
}

struct Conn {
    w: TcpStream,
    /// (agent name, or "" for a kernel event; event name)
    events: HashSet<(String, String)>,
    name: String,
    status: String,
    agent_status: String,
    next_id: u64,
    tt_start: i64,
    seq: usize,
}

struct Slot {
    name: String,
    cli: Option<Box<Cli>>,
    io: IoRef,
    /// Client identifiers (`e134217730`) and client timetags, as the input knows them.
    ids: HashMap<String, Cid>,
    tags: HashMap<String, u64>,
    /// `OutputListener::m_TimeTags`: the output elements the client has been sent.
    out_tags: BTreeMap<u64, bool>,
    last_run_result: i64,
    on_run_list: bool,
}

#[derive(Default)]
struct Core {
    conns: BTreeMap<usize, Conn>,
    agents: Vec<Slot>,
    port: u16,
    running: bool,
    /// `smlRunFlags` of the current run: 1 for `run --self`, 2 for all agents.
    run_flags: u32,
    shutdown: bool,
    next_seq: usize,
    interrupt_rate: u64,
}

/// The kernel: shared state, the message queue, and messages put back while waiting.
#[derive(Clone)]
pub struct Kernel {
    core: Rc<RefCell<Core>>,
    rx: Rc<Receiver<Inc>>,
    pending: Rc<RefCell<VecDeque<Inc>>>,
    /// The last command's structured objects (`print`'s identifiers).
    objs: Rc<RefCell<Vec<XEl>>>,
}

/// The agent being run, lent to the kernel's event handling.
pub struct Act<'a> {
    pub name: String,
    pub cli: &'a mut Cli,
}

fn arg<'a>(cmd: &'a XEl, p: &str) -> Option<&'a str> {
    cmd.kids.iter().find(|k| k.tag == "arg" && k.get("param") == Some(p)).map(|k| k.text.as_deref().unwrap_or(""))
}

fn arg_el(p: &str, v: &str) -> XEl {
    XEl::new("arg").att("param", p).with_text(v)
}

fn raw(v: &str) -> XEl {
    XEl::new("result").att("output", "raw").with_text(v)
}

/// Soar's phase numbers and run-event names.
fn phase_name(p: u8) -> &'static str {
    ["input", "propose", "decide", "apply", "output"][p as usize % 5]
}

/// `AgentSML::GetValueType` as `TagWme::SetValue` writes it: no type for a string.
fn val_type(v: &Sym) -> Option<&'static str> {
    match v {
        Sym::Id(_) => Some("id"),
        Sym::Int(_) => Some("int"),
        Sym::Float(_) => Some("double"),
        _ => None,
    }
}

impl Kernel {
    /// Listen on `port` (`Kernel::CreateKernelInNewThread`'s listener).
    pub fn listen(port: u16) -> std::io::Result<Kernel> {
        let l = TcpListener::bind(("0.0.0.0", port))?;
        let port = l.local_addr()?.port();
        let (tx, rx) = channel();
        std::thread::spawn(move || accept_loop(l, tx));
        let core = Core { port, interrupt_rate: 10, ..Default::default() };
        Ok(Kernel { core: Rc::new(RefCell::new(core)), rx: Rc::new(rx), pending: Rc::new(RefCell::new(VecDeque::new())), objs: Rc::new(RefCell::new(vec![])) })
    }

    pub fn port(&self) -> u16 {
        self.core.borrow().port
    }

    /// Serve until a client shuts the kernel down.
    pub fn serve(&self) {
        while !self.core.borrow().shutdown {
            let Some(inc) = self.next() else { break };
            self.handle(inc, None);
        }
    }

    fn next(&self) -> Option<Inc> {
        if let Some(i) = self.pending.borrow_mut().pop_front() {
            return Some(i);
        }
        self.rx.recv().ok()
    }

    fn handle(&self, inc: Inc, act: Option<&mut Act>) {
        match inc {
            Inc::Conn(c, s) => {
                let mut core = self.core.borrow_mut();
                let seq = core.next_seq;
                core.next_seq += 1;
                core.conns.insert(
                    c,
                    Conn {
                        w: s,
                        events: HashSet::new(),
                        name: "unknown".into(),
                        status: "created".into(),
                        agent_status: String::new(),
                        next_id: 0,
                        tt_start: 0,
                        seq,
                    },
                );
            }
            Inc::Closed(c) => {
                self.core.borrow_mut().conns.remove(&c);
            }
            Inc::Msg(c, s) => {
                let Ok(el) = parse(&s) else { return };
                if el.get("doctype") != Some("call") {
                    return;
                }
                let id = el.get("id").unwrap_or("0").to_string();
                let resp = self.dispatch(c, &el, act);
                let mut r = self.new_msg(c, "response");
                r.attrs.insert("ack".into(), id);
                r.kids.extend(resp);
                self.send(c, &r);
            }
        }
    }

    fn new_msg(&self, c: usize, doctype: &str) -> XEl {
        let mut core = self.core.borrow_mut();
        let id = match core.conns.get_mut(&c) {
            Some(cn) => {
                let i = cn.next_id;
                cn.next_id += 1;
                i
            }
            None => 0,
        };
        XEl::new("sml").att("doctype", doctype).att("id", &id.to_string()).att("smlversion", SML_VERSION)
    }

    fn send(&self, c: usize, m: &XEl) {
        let mut core = self.core.borrow_mut();
        if let Some(cn) = core.conns.get_mut(&c) {
            if write_frame(&mut cn.w, &m.to_xml()).is_err() {
                core.conns.remove(&c);
            }
        }
    }

    /// Send a call to a client and wait for its acknowledgement, handling the calls that come
    /// meanwhile (`Connection::SendMessageGetResponse`).
    fn call(&self, c: usize, cmd: XEl, mut act: Option<&mut Act>) {
        let mut m = self.new_msg(c, "call");
        let id = m.get("id").unwrap_or("0").to_string();
        m.kids.push(cmd);
        self.send(c, &m);
        loop {
            if !self.core.borrow().conns.contains_key(&c) {
                return;
            }
            let Some(inc) = self.next() else { return };
            match inc {
                Inc::Msg(c2, s) => {
                    let is_ack = c2 == c && s.contains(&format!("ack=\"{}\"", id)) && s.contains("doctype=\"response\"");
                    if is_ack {
                        return;
                    }
                    if s.contains("doctype=\"response\"") {
                        continue;
                    }
                    self.handle(Inc::Msg(c2, s), act.as_deref_mut());
                }
                Inc::Closed(c2) => {
                    self.core.borrow_mut().conns.remove(&c2);
                    if c2 == c {
                        return;
                    }
                }
                other => self.handle(other, act.as_deref_mut()),
            }
        }
    }

    /// The connections listening for an event (of an agent, or of the kernel with "").
    fn listeners(&self, agent: &str, ev: &str) -> Vec<usize> {
        let core = self.core.borrow();
        let mut v: Vec<(usize, usize)> = core.conns.iter().filter(|(_, cn)| cn.events.contains(&(agent.to_string(), ev.to_string()))).map(|(k, cn)| (cn.seq, *k)).collect();
        v.sort();
        v.into_iter().map(|x| x.1).collect()
    }

    fn listening(&self, agent: &str, ev: &str) -> bool {
        !self.listeners(agent, ev).is_empty()
    }

    /// Run `f` on an agent: the one being run if it is that agent, else the agent's own.
    fn with_cli<R>(&self, name: &str, act: Option<&mut Act>, f: impl FnOnce(&Kernel, &mut Cli, Option<&mut Act>) -> R) -> Option<R> {
        if let Some(a) = act {
            if a.name == name {
                let cli: &mut Cli = a.cli;
                return Some(f(self, cli, None));
            }
            return self.with_slot_cli(name, |k, cli| f(k, cli, Some(a)));
        }
        self.with_slot_cli(name, |k, cli| f(k, cli, None))
    }

    fn with_slot_cli<R>(&self, name: &str, f: impl FnOnce(&Kernel, &mut Cli) -> R) -> Option<R> {
        let taken = {
            let mut core = self.core.borrow_mut();
            core.agents.iter_mut().find(|s| s.name == name).and_then(|s| s.cli.take())
        };
        let mut cli = taken?;
        let r = f(self, &mut cli);
        let mut core = self.core.borrow_mut();
        if let Some(s) = core.agents.iter_mut().find(|s| s.name == name) {
            s.cli = Some(cli);
        }
        Some(r)
    }

    fn slot_io(&self, name: &str) -> Option<IoRef> {
        self.core.borrow().agents.iter().find(|s| s.name == name).map(|s| s.io.clone())
    }

    /// A command line on an agent, from the host (its result).
    pub fn execute(&self, agent: &str, line: &str) -> String {
        self.cmdline(agent, line, None).0
    }

    /// Create an agent (`HandleCreateAgent`).
    pub fn create_agent(&self, name: &str) {
        let io = IoCell::shared();
        let mut cli = Box::new(Cli::new());
        cli.attach_io(io.clone());
        let k = self.clone();
        let nm = name.to_string();
        cli.run_hook = Some(Box::new(move |cli: &mut Cli, e: RunEv| {
            let mut a = Act { name: nm.clone(), cli };
            k.on_run(&mut a, e);
        }));
        cli.interrupt_rate = self.core.borrow().interrupt_rate;
        self.core.borrow_mut().agents.push(Slot {
            name: name.to_string(),
            cli: Some(cli),
            io,
            ids: HashMap::new(),
            tags: HashMap::new(),
            out_tags: BTreeMap::new(),
            last_run_result: 3,
            on_run_list: false,
        });
        self.agent_event(name, "after-agent-created", None);
    }

    fn agent_event(&self, name: &str, ev: &str, mut act: Option<&mut Act>) {
        for c in self.listeners("", ev) {
            let cmd = XEl::new("command").att("name", "event").kid(arg_el("name", name)).kid(arg_el("eventid", ev));
            self.call(c, cmd, act.as_deref_mut());
        }
    }

    fn system_event(&self, ev: &str, mut act: Option<&mut Act>) {
        for c in self.listeners("", ev) {
            let cmd = XEl::new("command").att("name", "event").kid(arg_el("eventid", ev));
            self.call(c, cmd, act.as_deref_mut());
        }
    }

    fn update_event(&self, ev: &str, mut act: Option<&mut Act>) {
        let flags = self.core.borrow().run_flags;
        for c in self.listeners("", ev) {
            let cmd = XEl::new("command").att("name", "event").kid(arg_el("eventid", ev)).kid(arg_el("value", &flags.to_string()));
            self.call(c, cmd, act.as_deref_mut());
        }
    }

    fn run_event(&self, a: &mut Act, ev: &str, phase: u8) {
        let ls = self.listeners(&a.name, ev);
        if ls.is_empty() {
            return;
        }
        self.flush_prints(a);
        for c in ls {
            let cmd = XEl::new("command").att("name", "event").kid(arg_el("agent", &a.name)).kid(arg_el("eventid", ev)).kid(arg_el("phase", &phase.to_string()));
            self.call(c, cmd, Some(a));
        }
    }

    /// `PrintListener::FlushOutput`: what the agent printed, as one print event.
    fn flush_prints(&self, a: &mut Act) {
        let mut text = String::new();
        if let Some(io) = &a.cli.io {
            for p in std::mem::take(&mut io.borrow_mut().prints) {
                text.push_str(&p);
            }
        }
        text.push_str(&std::mem::take(&mut a.cli.out));
        if text.is_empty() {
            return;
        }
        for c in self.listeners(&a.name, "print") {
            let cmd = XEl::new("command").att("name", "event").kid(arg_el("agent", &a.name)).kid(arg_el("eventid", "print")).kid(arg_el("message", &text));
            self.call(c, cmd, Some(a));
        }
    }

    /// `XMLListener::OnKernelEvent`: the XML trace messages flushed so far.
    fn flush_xml(&self, a: &mut Act) {
        let msgs = std::mem::take(&mut a.cli.xml_msgs);
        if msgs.is_empty() {
            return;
        }
        let ls = self.listeners(&a.name, "xml-trace-output");
        for m in msgs {
            let Ok(t) = parse(&m) else { continue };
            for c in &ls {
                self.flush_prints(a);
                let cmd = XEl::new("command").att("name", "event").kid(arg_el("agent", &a.name)).kid(arg_el("eventid", "xml-trace-output"));
                // (`<sml><command/><trace/></sml>`: the trace goes beside the command)
                self.call_with(*c, cmd, Some(t.clone()), Some(a));
            }
        }
    }

    /// A call whose message carries a second child after the command (the XML trace).
    fn call_with(&self, c: usize, cmd: XEl, extra: Option<XEl>, act: Option<&mut Act>) {
        match extra {
            None => self.call(c, cmd, act),
            Some(t) => {
                let mut m = self.new_msg(c, "call");
                let id = m.get("id").unwrap_or("0").to_string();
                m.kids.push(cmd);
                m.kids.push(t);
                self.send(c, &m);
                self.wait_ack(c, &id, act);
            }
        }
    }

    fn wait_ack(&self, c: usize, id: &str, mut act: Option<&mut Act>) {
        loop {
            if !self.core.borrow().conns.contains_key(&c) {
                return;
            }
            let Some(inc) = self.next() else { return };
            match inc {
                Inc::Msg(c2, s) => {
                    if c2 == c && s.contains(&format!("ack=\"{}\"", id)) && s.contains("doctype=\"response\"") {
                        return;
                    }
                    if s.contains("doctype=\"response\"") {
                        continue;
                    }
                    self.handle(Inc::Msg(c2, s), act.as_deref_mut());
                }
                Inc::Closed(c2) => {
                    self.core.borrow_mut().conns.remove(&c2);
                    if c2 == c {
                        return;
                    }
                }
                other => self.handle(other, act.as_deref_mut()),
            }
        }
    }

    /// The agent's run, event by event.
    fn on_run(&self, a: &mut Act, e: RunEv) {
        // (the XML trace only when someone listens)
        a.cli.xml_on = self.listening(&a.name, "xml-trace-output");
        match e {
            RunEv::Start => {
                self.core.borrow_mut().running = true;
                if let Some(s) = self.core.borrow_mut().agents.iter_mut().find(|s| s.name == a.name) {
                    s.on_run_list = true;
                }
                self.system_event("system-start", Some(a));
                self.run_event(a, "before-run-starts", a.cli.pos() as u8);
                self.run_event(a, "before-running", a.cli.pos() as u8);
            }
            RunEv::Interrupt => {
                self.system_event("interrupt-check", Some(a));
            }
            RunEv::BeforePhase(p) => {
                self.run_event(a, &format!("before-{}-phase", phase_name(p)), p);
                if p == 0 {
                    self.run_event(a, "before-decision-cycle", p);
                }
            }
            RunEv::AfterPhase(p) => {
                self.run_event(a, &format!("after-{}-phase", phase_name(p)), p);
            }
            RunEv::AfterOutput => {
                let changed = self.send_output(a);
                self.flush_xml(a);
                self.flush_prints(a);
                self.run_event(a, "after-decision-cycle", 4);
                self.update_event("after-all-output-phases", Some(a));
                if changed {
                    self.update_event("after-all-generated-output", Some(a));
                }
            }
            RunEv::End => {
                self.flush_xml(a);
                self.flush_prints(a);
                self.run_event(a, "after-running", a.cli.pos() as u8);
                self.run_event(a, "after-run-ends", a.cli.pos() as u8);
            }
            RunEv::PropertyChanged => {
                self.system_event("system-property-changed", Some(a));
            }
            RunEv::BeforeReinit => {
                self.agent_event(&a.name.clone(), "before-agent-reinitialized", Some(a));
                // (`OutputListener::SendOutputInitEvent`: output-link listeners forget the
                // output link, whose identifiers can change)
                let name = a.name.clone();
                if let Some(s) = self.core.borrow_mut().agents.iter_mut().find(|s| s.name == name) {
                    s.out_tags.clear();
                }
                for c in self.listeners(&name, "output-phase") {
                    let cmd = XEl::new("command").att("name", "output_init").kid(arg_el("agent", &name));
                    self.call(c, cmd, Some(a));
                }
            }
            RunEv::Reinit => {
                // (the client's identifiers are gone: its refresh adds them again)
                let name = a.name.clone();
                if let Some(s) = self.core.borrow_mut().agents.iter_mut().find(|s| s.name == name) {
                    s.ids.clear();
                }
                self.agent_event(&a.name.clone(), "after-agent-reinitialized", Some(a));
                // (the new top state's trace: `xml_invoke_callback`, then `FlushPrintOutput`)
                a.cli.xml_flush();
                self.flush_xml(a);
                self.flush_prints(a);
            }
            RunEv::Stop => {
                self.core.borrow_mut().running = false;
                self.system_event("system-stop", Some(a));
            }
        }
        if self.core.borrow().shutdown {
            a.cli.k.stop_soar = true;
        }
    }

    /// `OutputListener::SendOutput`: the output link's elements the client has not been sent,
    /// and the removal of those gone. Returns whether the output link changed.
    fn send_output(&self, a: &mut Act) -> bool {
        let cli = &mut *a.cli;
        let Some((link_el, link_tt, order)) = out_elems(cli) else { return false };
        let name = a.name.clone();
        let ls = self.listeners(&name, "output-phase");
        let mut core = self.core.borrow_mut();
        let Some(slot) = core.agents.iter_mut().find(|s| s.name == name) else { return false };
        let first = slot.out_tags.is_empty();
        let now: HashSet<u64> = order.iter().map(|w| w.0).chain(std::iter::once(link_tt)).collect();
        let known: HashSet<u64> = slot.out_tags.keys().copied().collect();
        if !first && now == known {
            return false;
        }
        let mut cmd = XEl::new("command").att("name", "output").kid(arg_el("agent", &name));
        cmd.kids.push(link_el.clone());
        for v in slot.out_tags.values_mut() {
            *v = false;
        }
        let add = |tt: u64, el: XEl, cmd: &mut XEl, tags: &mut BTreeMap<u64, bool>| {
            if let Some(v) = tags.get_mut(&tt) {
                *v = true;
            } else {
                tags.insert(tt, true);
                cmd.kids.push(el);
            }
        };
        for (tt, el) in order {
            add(tt, el, &mut cmd, &mut slot.out_tags);
        }
        add(link_tt, link_el, &mut cmd, &mut slot.out_tags);
        let gone: Vec<u64> = slot.out_tags.iter().filter(|(_, v)| !**v).map(|(k, _)| *k).collect();
        for t in gone {
            slot.out_tags.remove(&t);
            cmd.kids.push(XEl::new("wme").att("action", "remove").att("tag", &t.to_string()));
        }
        drop(core);
        if ls.is_empty() {
            return true;
        }
        self.flush_prints(a);
        for c in ls {
            self.call(c, cmd.clone(), Some(a));
        }
        true
    }

    /// One call from a client: the response's children.
    fn dispatch(&self, c: usize, el: &XEl, mut act: Option<&mut Act>) -> Vec<XEl> {
        let Some(cmd) = el.child("command") else { return vec![] };
        let name = cmd.get("name").unwrap_or("");
        let agent = arg(cmd, "agent").map(|s| s.to_string());
        let needs_agent = !matches!(
            name,
            "create_agent"
                | "get_agent_list"
                | "register_for_event"
                | "unregister_for_event"
                | "set_interrupt_check_rate"
                | "version"
                | "shutdown"
                | "is_running"
                | "get_connections"
                | "set_connection_info"
                | "initial_time_tag"
                | "get_listener_port"
                | "fire_event"
                | "suppress_event"
                | "check_for_incoming_commands"
                | "send_client_message"
        );
        if let Some(an) = &agent {
            if needs_agent && !self.core.borrow().agents.iter().any(|s| &s.name == an) {
                let m = format!("Could not find an agent with name: {}", an);
                return vec![raw(&m), XEl::new("error").with_text(&m)];
            }
        }
        let ok = || -> Vec<XEl> { vec![] };
        match name {
            "create_agent" => {
                let Some(n) = arg(cmd, "name") else { return invalid("Agent name missing") };
                self.create_agent(n);
                ok()
            }
            "destroy_agent" => {
                let an = agent.unwrap_or_default();
                self.agent_event(&an, "before-agent-destroyed", act.as_deref_mut());
                let mut core = self.core.borrow_mut();
                core.agents.retain(|s| s.name != an);
                for cn in core.conns.values_mut() {
                    cn.events.retain(|(a, _)| a != &an);
                }
                ok()
            }
            "get_agent_list" => {
                let core = self.core.borrow();
                let mut r = XEl::new("result").att("output", "structured");
                let mut names: Vec<&str> = core.agents.iter().map(|s| s.name.as_str()).collect();
                names.sort();
                for n in names {
                    r.kids.push(XEl::new("name").with_text(n));
                }
                vec![r]
            }
            "get_input_link" => {
                let an = agent.unwrap_or_default();
                let n = self
                    .with_cli(&an, act, |_, cli, _| {
                        cli.k.gname(soar_core::agent::INPUT_LINK)
                    })
                    .unwrap_or_default();
                vec![raw(&n)]
            }
            "input" => {
                self.input(&agent.unwrap_or_default(), cmd, act);
                ok()
            }
            // `Agent::SendSVSInput` (`KernelSML::HandleSVSInput`): SGEL for the next input
            // phase (dropped there when SVS is off)
            "svs_input" => {
                let Some(line) = arg(cmd, "line") else { return invalid("Command line missing") };
                if let Some(io) = self.slot_io(&agent.unwrap_or_default()) {
                    io.borrow_mut().svs.push(line.to_string());
                }
                ok()
            }
            "svs_output" => vec![raw("")],
            // `KernelSML::HandleSVSQuery`
            "svs_query" => {
                let Some(line) = arg(cmd, "line") else { return invalid("Command line missing") };
                let an = agent.unwrap_or_default();
                let r = self.with_cli(&an, act, |_, cli, _| if cli.k.svs_on() { cli.k.svs_query(line) } else { String::new() }).unwrap_or_default();
                vec![raw(&r)]
            }
            "cmdline" => {
                let an = agent.unwrap_or_default();
                let Some(line) = arg(cmd, "line") else { return invalid("Command line missing") };
                let echo = arg(cmd, "echo") == Some("true");
                if echo {
                    self.echo(c, &an, line, act.as_deref_mut());
                }
                let is_raw = cmd.get("output") == Some("raw");
                let (r, err) = self.cmdline(&an, line, act);
                let mut v = vec![if is_raw || err {
                    raw(&r)
                } else {
                    // (structured output: the text as the message argument; Soar's per-command
                    // XML objects are left out, apart from the stop phase)
                    let toks: Vec<&str> = line.split_whitespace().collect();
                    let phase = ["input", "propose", "decide", "apply", "output"].iter().position(|p| r.trim_end().replace("decision", "decide") == format!("Stop before {}", p));
                    match (toks.as_slice(), phase) {
                        (["soar", "stop-phase"], Some(k)) => XEl::new("result").kid(XEl::new("arg").att("param", "phase").att("type", "int").with_text(&k.to_string())),
                        _ if is_run_line(line) => {
                            // (`DoRun`'s structured result: the run's summary, whether it was
                            // interrupted, and a halt)
                            let mut res = XEl::new("result");
                            let mut body = r.strip_prefix('\n').unwrap_or(&r).to_string();
                            let halted = body.ends_with("\nAn agent halted during the run.");
                            if halted {
                                body.truncate(body.len() - "\nAn agent halted during the run.".len());
                            }
                            let stopped = body.ends_with("\nRun stopped (interrupted).");
                            if stopped {
                                body.truncate(body.len() - "\nRun stopped (interrupted).".len());
                            }
                            let msg = |t: &str| XEl::new("arg").att("param", "message").att("type", "string").with_text(t);
                            res = res.kid(msg(&body));
                            if stopped {
                                res = res.kid(XEl::new("arg").att("param", "runresult").att("type", "int").with_text("2"));
                            }
                            if halted {
                                res = res.kid(msg("\nAn agent halted during the run."));
                            }
                            res
                        }
                        _ if r.is_empty() => raw("true"),
                        _ => {
                            let mut res = XEl::new("result");
                            res.kids.extend(self.objs.borrow_mut().drain(..));
                            // (`matches` answers with its XML alone)
                            if res.kids.first().is_some_and(|k| k.tag == "matches") {
                                return vec![res];
                            }
                            res.kid(XEl::new("arg").att("param", "message").att("type", "string").with_text(&r))
                        }
                    }
                }];
                if err {
                    v.push(XEl::new("error").att("code", "1").with_text(&r));
                }
                v
            }
            "register_for_event" | "unregister_for_event" => {
                let Some(ev) = arg(cmd, "eventid") else { return invalid("Event id is missing") };
                let key = (agent.clone().unwrap_or_default(), ev.to_string());
                let mut core = self.core.borrow_mut();
                if let Some(cn) = core.conns.get_mut(&c) {
                    if name == "register_for_event" {
                        cn.events.insert(key);
                    } else {
                        cn.events.remove(&key);
                    }
                }
                ok()
            }
            "set_interrupt_check_rate" => {
                let r: u64 = arg(cmd, "value").and_then(|v| v.parse().ok()).unwrap_or(1).max(1);
                let mut core = self.core.borrow_mut();
                core.interrupt_rate = r;
                for s in core.agents.iter_mut() {
                    if let Some(cli) = s.cli.as_mut() {
                        cli.interrupt_rate = r;
                    }
                }
                if let Some(a) = act {
                    a.cli.interrupt_rate = r;
                }
                ok()
            }
            "version" => vec![raw(SML_VERSION)],
            "shutdown" => {
                self.system_event("before-shutdown", act);
                let mut core = self.core.borrow_mut();
                core.agents.clear();
                core.shutdown = true;
                ok()
            }
            "is_running" => vec![raw(if self.core.borrow().running { "true" } else { "false" })],
            "get_connections" => {
                let core = self.core.borrow();
                let mut r = XEl::new("result").att("output", "structured");
                let mut cs: Vec<&Conn> = core.conns.values().collect();
                cs.sort_by_key(|x| x.seq);
                for (i, cn) in cs.into_iter().enumerate() {
                    r.kids.push(XEl::new("connection").att("id", &format!("id_{}", i)).att("name", &cn.name).att("status", &cn.status).att("agent-status", &cn.agent_status));
                }
                vec![r]
            }
            "set_connection_info" => {
                let (Some(n), Some(s), Some(a)) = (arg(cmd, "name"), arg(cmd, "status"), arg(cmd, "agent-status")) else {
                    return invalid("Connection name is missing");
                };
                let mut core = self.core.borrow_mut();
                if let Some(cn) = core.conns.get_mut(&c) {
                    cn.name = n.into();
                    cn.status = s.into();
                    cn.agent_status = a.into();
                }
                ok()
            }
            "initial_time_tag" => {
                // (`HandleGetInitialTimeTag`: each connection a block of 2^27 client
                // timetags; the kernel's own embedded connection has the first)
                let mut core = self.core.borrow_mut();
                let used: HashSet<i64> = core.conns.iter().filter(|(k, _)| **k != c).map(|(_, cn)| cn.tt_start).collect();
                let mut t: i64 = -1 - (1 << 27);
                while used.contains(&t) {
                    t -= 1 << 27;
                }
                if let Some(cn) = core.conns.get_mut(&c) {
                    cn.tt_start = t;
                }
                vec![raw(&t.to_string())]
            }
            "get_run_state" => {
                let an = agent.unwrap_or_default();
                let v = arg(cmd, "value").unwrap_or("").to_string();
                let r = self.with_cli(&an, act, |_, cli, _| match v.as_str() {
                    "phase" => Some((cli.pos() as u8).to_string()),
                    // (`GetNumDecisionsExecuted`: decide phases run)
                    "decision" => Some(cli.dec_phases.to_string()),
                    "runstate" => Some(if cli.k.system_halted { "3" } else if cli.running { "1" } else { "0" }.to_string()),
                    _ => None,
                });
                match r.flatten() {
                    Some(x) => vec![raw(&x)],
                    None => invalid("Didn't recognize the type of information requested in GetRunState()."),
                }
            }
            "is_production_loaded" => {
                let an = agent.unwrap_or_default();
                let n = arg(cmd, "name").unwrap_or("").to_string();
                let f = self.with_cli(&an, act, |_, cli, _| cli.pm.iter().any(|p| p.name == n)).unwrap_or(false);
                vec![raw(if f { "true" } else { "false" })]
            }
            "on_run_list" => {
                let an = agent.unwrap_or_default();
                let f = self.core.borrow().agents.iter().any(|s| s.name == an && s.on_run_list);
                vec![raw(if f { "true" } else { "false" })]
            }
            "last_run_result" => {
                let an = agent.unwrap_or_default();
                let r = self.core.borrow().agents.iter().find(|s| s.name == an).map(|s| s.last_run_result).unwrap_or(0);
                vec![raw(&r.to_string())]
            }
            "get_listener_port" => vec![raw(&self.port().to_string())],
            "convert_identifier" => {
                let an = agent.unwrap_or_default();
                let n = arg(cmd, "name").unwrap_or("").to_string();
                let io = self.slot_io(&an);
                let cid = self.core.borrow().agents.iter().find(|s| s.name == an).and_then(|s| s.ids.get(&n).copied());
                let r = match (cid, io) {
                    (Some(cid), Some(io)) => {
                        let k = io.borrow().resolve(cid);
                        match k {
                            Some(k) => self.with_cli(&an, act, |_, cli, _| cli.k.gname(k)).unwrap_or_default(),
                            None => String::new(),
                        }
                    }
                    _ => String::new(),
                };
                vec![raw(&r)]
            }
            "fire_event" => {
                if let Some(ev) = arg(cmd, "eventid") {
                    if ev == "system-start" || ev == "system-stop" {
                        self.system_event(ev, act);
                    }
                }
                ok()
            }
            "check_for_incoming_commands" => vec![raw("false")],
            "get_all_output" => {
                // (`HandleGetAllOutput`: the link, then every element of the output link's
                // closure, the link again among them)
                let an = agent.unwrap_or_default();
                let els = self.with_cli(&an, act, |_, cli, _| out_elems(cli)).flatten();
                let mut cmd = XEl::new("command").att("name", "output");
                if let Some((link_el, _, order)) = els {
                    cmd.kids.push(link_el.clone());
                    cmd.kids.extend(order.into_iter().map(|x| x.1));
                    cmd.kids.push(link_el);
                }
                vec![cmd]
            }
            "suppress_event" | "send_client_message" | "get_all_input" => ok(),
            _ => {
                let m = format!("Command {} is not recognized by the kernel", name);
                vec![raw(&m), XEl::new("error").with_text(&m)]
            }
        }
    }

    /// `PrintListener` for `smlEVENT_ECHO`: the command line, to every listener, telling the
    /// one that sent it so.
    fn echo(&self, src: usize, agent: &str, line: &str, mut act: Option<&mut Act>) {
        for c in self.listeners(agent, "echo") {
            let cmd = XEl::new("command")
                .att("name", "event")
                .kid(arg_el("agent", agent))
                .kid(arg_el("eventid", "echo"))
                .kid(arg_el("message", line))
                .kid(arg_el("self", if c == src { "true" } else { "false" }));
            self.call(c, cmd, act.as_deref_mut());
        }
    }

    /// `HandleCommandLine`: the result text and whether it failed.
    fn cmdline(&self, agent: &str, line: &str, act: Option<&mut Act>) -> (String, bool) {
        let toks: Vec<&str> = line.split_whitespace().collect();
        let is_run = is_run_line(line);
        if is_run {
            if self.core.borrow().running {
                return ("Soar is already running\n".into(), true);
            }
            // (`run --self` runs this agent; a plain run is the kernel's for every agent,
            // which here is the one agent the command names)
            let me = toks.iter().skip(1).any(|t| *t == "--self" || (t.starts_with('-') && !t.starts_with("--") && t.contains('s')));
            self.core.borrow_mut().run_flags = if me { 1 } else { 2 };
        }
        let r = self.with_cli(agent, act, |k, cli, _| {
            cli.xml_on = k.listening(agent, "xml-trace-output");
            let was_halted = cli.k.system_halted;
            let (printed, r, err) = cli.execute_sml(line);
            *k.objs.borrow_mut() = std::mem::take(&mut cli.print_xml);
            // (a run's printing went out through the print event; what is left goes now)
            if !printed.is_empty() {
                cli.out.insert_str(0, &printed);
            }
            // (`smlRunResult`: a halted agent's run is an error; an interrupted run is
            // interrupted; any other run, a halt included, completed)
            let res = if was_halted {
                0
            } else if r.contains("Run stopped (interrupted).") {
                2
            } else {
                3
            };
            ((r, err), res)
        });
        let r = r.map(|((r, err), res)| {
            if is_run {
                if let Some(s) = self.core.borrow_mut().agents.iter_mut().find(|s| s.name == agent) {
                    s.last_run_result = res;
                }
            }
            (r, err)
        });
        r.unwrap_or_else(|| (format!("Could not find an agent with name: {}", agent), true))
    }

    /// `HandleInput` (buffered to the next input phase, as `AgentSML::AddToPendingInputList`).
    fn input(&self, agent: &str, cmd: &XEl, act: Option<&mut Act>) {
        let Some(io) = self.slot_io(agent) else { return };
        let wmes: Vec<XEl> = cmd.kids.iter().filter(|k| k.tag == "wme").cloned().collect();
        // kernel identifiers the client names (the input link, shared kernel ids)
        let names: Vec<String> = wmes.iter().flat_map(|w| [w.get("id").map(|s| s.to_string()), if w.get("valtype") == Some("id") { w.get("value").map(|s| s.to_string()) } else { None }]).flatten().collect();
        let looked: HashMap<String, u64> = self
            .with_cli(agent, act, |_, cli, _| {
                names.iter().filter_map(|n| cli.k.find_id_name(n).map(|k| (n.clone(), k))).collect()
            })
            .unwrap_or_default();
        let mut core = self.core.borrow_mut();
        let Some(slot) = core.agents.iter_mut().find(|s| s.name == agent) else { return };
        let mut b = io.borrow_mut();
        let cid = |s: &str, slot: &mut Slot, b: &mut Io| -> Cid {
            if let Some(c) = slot.ids.get(s) {
                return *c;
            }
            let c = match looked.get(s) {
                Some(k) => Cid::K(*k),
                None => b.new_id(),
            };
            slot.ids.insert(s.to_string(), c);
            c
        };
        for w in wmes {
            match w.get("action") {
                Some("add") => {
                    let (Some(id), Some(attr), Some(v)) = (w.get("id"), w.get("attr"), w.get("value")) else { continue };
                    let idc = cid(id, slot, &mut b);
                    let val = match w.get("valtype") {
                        Some("id") => Val::Id(cid(v, slot, &mut b)),
                        Some("int") => Val::Int(v.parse().unwrap_or(0)),
                        Some("double") => Val::Float(v.parse().unwrap_or(0.0)),
                        _ => Val::Str(v.to_string()),
                    };
                    let h = b.handle();
                    if let Some(t) = w.get("tag") {
                        slot.tags.insert(t.to_string(), h);
                    }
                    b.pending.push(Op::Add { h, id: idc, attr: attr.to_string(), val });
                }
                Some("remove") => {
                    if let Some(h) = w.get("tag").and_then(|t| slot.tags.remove(t)) {
                        b.pending.push(Op::Remove { h });
                    }
                }
                _ => {}
            }
        }
    }
}

fn invalid(m: &str) -> Vec<XEl> {
    vec![XEl::new("error").att("code", "2").with_text(m)]
}

fn accept_loop(l: TcpListener, tx: Sender<Inc>) {
    let mut n = 0usize;
    for s in l.incoming() {
        let Ok(s) = s else { continue };
        let _ = s.set_nodelay(true);
        let c = n;
        n += 1;
        let Ok(w) = s.try_clone() else { continue };
        if tx.send(Inc::Conn(c, w)).is_err() {
            return;
        }
        let tx2 = tx.clone();
        std::thread::spawn(move || {
            let mut r = s;
            loop {
                match read_frame(&mut r) {
                    Ok(m) => {
                        if tx2.send(Inc::Msg(c, m)).is_err() {
                            return;
                        }
                    }
                    Err(_) => {
                        let _ = tx2.send(Inc::Closed(c));
                        return;
                    }
                }
            }
        });
    }
}

/// The output link's elements: the link's own element, its timetag, and (`get_io_wmes_for_
/// output_link`, in the order the client gets them) identifier by identifier from the output
/// link, each one's elements oldest first.
fn out_elems(cli: &mut Cli) -> Option<(XEl, u64, Vec<(u64, XEl)>)> {
    let io = cli.io.clone()?;
    let out = io.borrow().output.clone();
    let ol = soar_core::agent::OUTPUT_LINK;
    let (link, link_tt, _) = cli.k.wm_view().into_iter().find(|(w, _, _)| matches!(w.val, Sym::Id(n) if n == ol) && w.attr == Sym::str("output-link"))?;
    let mut order: Vec<&soar_core::embed::OutWme> = vec![];
    let mut seen_ids: HashSet<u64> = HashSet::new();
    let mut queue = vec![ol];
    while let Some(id) = queue.pop() {
        if !seen_ids.insert(id) {
            continue;
        }
        let mut ws: Vec<&soar_core::embed::OutWme> = out.iter().filter(|w| w.id == id).collect();
        ws.sort_by_key(|w| w.timetag);
        let mut kids = vec![];
        for w in ws {
            order.push(w);
            if let Sym::Id(n) = w.val {
                kids.push(n);
            }
        }
        for n in kids.into_iter().rev() {
            queue.push(n);
        }
    }
    let wme_el = |id: &str, attr: &str, val: &Sym, vtext: &str, tt: u64| -> XEl {
        let mut e = XEl::new("wme").att("action", "add").att("id", id).att("attr", attr).att("value", vtext).att("tag", &tt.to_string());
        if let Some(t) = val_type(val) {
            e.attrs.insert("valtype".into(), t.into());
        }
        e
    };
    let link_el = wme_el(&cli.k.gname(link.id), "output-link", &link.val, &cli.k.gname(ol), link_tt);
    let els = order.iter().map(|w| (w.timetag, wme_el(&w.id_name, &w.attr, &w.val, &w.val_text, w.timetag))).collect();
    Some((link_el, link_tt, els))
}

/// Whether a command line runs the agent (`run` and its default aliases).
fn is_run_line(line: &str) -> bool {
    line.split_whitespace().next().is_some_and(|t| matches!(t, "run" | "r" | "step" | "s" | "d") || t.starts_with("run"))
}
