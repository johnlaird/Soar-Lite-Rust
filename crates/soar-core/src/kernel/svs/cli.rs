//! The `svs` command's inspection tree (Soar 9.6.6 `cliproxy.cpp`: `svs::proxy_get_children`,
//! `svs_state`, `scene`, `sgnode`, `filter_table`, `command_table`), `svs_query`
//! (`scene::parse_query`) and the viewer connection (`drawer.cpp`).

use super::geom::*;
use super::scene::*;
use super::tables::{Entry, COMMANDS, FILTERS};
use super::*;
use std::io::Write;

// ------------------------------------------------------------------ table_printer

/// SVS's `table_printer`: left-aligned columns (unless set otherwise), one space after each.
#[derive(Default)]
pub(super) struct Tp {
    rows: Vec<Vec<String>>,
    align: Vec<(usize, i32)>,
}

impl Tp {
    pub fn row(&mut self) -> &mut Self {
        self.rows.push(vec![]);
        self
    }
    pub fn s(&mut self, x: &str) -> &mut Self {
        self.rows.last_mut().unwrap().push(x.to_string());
        self
    }
    /// `operator<<(double)`: integers without a fraction.
    pub fn d(&mut self, x: f64) -> &mut Self {
        let t = if x.floor() == x {
            // (C's conversion of an out-of-range double gives the smallest long long)
            let i = if x.is_finite() && x.abs() < 9.2e18 { x as i64 } else { i64::MIN };
            i.to_string()
        } else {
            g_str(x)
        };
        self.s(&t)
    }
    pub fn print(&self, os: &mut String) {
        let mut w: Vec<usize> = vec![];
        for r in &self.rows {
            if r.len() > w.len() {
                w.resize(r.len(), 0);
            }
            for (j, c) in r.iter().enumerate() {
                w[j] = w[j].max(c.len());
            }
        }
        for r in &self.rows {
            for (j, c) in r.iter().enumerate() {
                let a = self.align.iter().find(|x| x.0 == j).map(|x| x.1).unwrap_or(-1);
                match a {
                    0 => {
                        let pad = (w[j] - c.len()) / 2;
                        os.push_str(&" ".repeat(pad.max(1)));
                        os.push_str(&format!("{:<p$}", c, p = w[j] - pad));
                    }
                    1 => os.push_str(&format!("{:>p$}", c, p = w[j])),
                    _ => os.push_str(&format!("{:<p$}", c, p = w[j])),
                }
                os.push(' ');
            }
            os.push('\n');
        }
    }
}

// ------------------------------------------------------------------ transforms as SVS prints them

type A3 = [[f64; 3]; 3];

fn m3_arr(m: &M3) -> A3 {
    let mut a = [[0.0; 3]; 3];
    for (i, row) in a.iter_mut().enumerate() {
        for (j, x) in row.iter_mut().enumerate() {
            *x = m.r[i].get(j);
        }
    }
    a
}

fn mmul(a: &A3, b: &A3) -> A3 {
    let mut c = [[0.0; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            c[i][j] = a[i][0] * b[0][j] + a[i][1] * b[1][j] + a[i][2] * b[2][j];
        }
    }
    c
}

fn mt(a: &A3) -> A3 {
    let mut c = [[0.0; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            c[i][j] = a[j][i];
        }
    }
    c
}

fn det(a: &A3) -> f64 {
    a[0][0] * (a[1][1] * a[2][2] - a[1][2] * a[2][1]) - a[0][1] * (a[1][0] * a[2][2] - a[1][2] * a[2][0]) + a[0][2] * (a[1][0] * a[2][1] - a[1][1] * a[2][0])
}

/// Eigenvalues (descending) and eigenvectors (columns) of a symmetric matrix (Jacobi).
fn sym_eig(mut a: A3) -> ([f64; 3], A3) {
    let mut v: A3 = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for _ in 0..64 {
        let off = a[0][1].abs() + a[0][2].abs() + a[1][2].abs();
        if off == 0.0 {
            break;
        }
        for (p, q) in [(0usize, 1usize), (0, 2), (1, 2)] {
            if a[p][q] == 0.0 {
                continue;
            }
            let theta = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
            let t = theta.signum() / (theta.abs() + (theta * theta + 1.0).sqrt());
            let t = if theta == 0.0 { 1.0 } else { t };
            let c = 1.0 / (t * t + 1.0).sqrt();
            let s = t * c;
            let mut j: A3 = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
            j[p][p] = c;
            j[q][q] = c;
            j[p][q] = s;
            j[q][p] = -s;
            a = mmul(&mmul(&mt(&j), &a), &j);
            a[p][q] = 0.0;
            a[q][p] = 0.0;
            v = mmul(&v, &j);
        }
    }
    let mut ix = [0usize, 1, 2];
    ix.sort_by(|&x, &y| a[y][y].partial_cmp(&a[x][x]).unwrap_or(std::cmp::Ordering::Equal));
    let ev = [a[ix[0]][ix[0]], a[ix[1]][ix[1]], a[ix[2]][ix[2]]];
    let mut vs = [[0.0; 3]; 3];
    for (k, &c) in ix.iter().enumerate() {
        for r in 0..3 {
            vs[r][k] = v[r][c];
        }
    }
    (ev, vs)
}

/// `transform3::to_prs`: position, rotation (quaternion x y z w) and scaling (the diagonal
/// of Eigen's `computeRotationScaling`, a polar decomposition).
pub(super) fn to_prs(x: &Xf) -> (V3, [f64; 4], V3) {
    let m = m3_arr(&x.lin);
    let (ev, v) = sym_eig(mmul(&mt(&m), &m));
    let mut sv = [ev[0].max(0.0).sqrt(), ev[1].max(0.0).sqrt(), ev[2].max(0.0).sqrt()];
    let sgn = if det(&m) < 0.0 { -1.0 } else { 1.0 };
    // U = M V diag(1/sv); the last column takes the sign
    let mv = mmul(&m, &v);
    let mut u = [[0.0; 3]; 3];
    for c in 0..3 {
        for r in 0..3 {
            u[r][c] = if sv[c] != 0.0 { mv[r][c] / sv[c] } else { v[r][c] };
        }
    }
    for row in u.iter_mut() {
        row[2] *= sgn;
    }
    sv[2] *= sgn;
    let rot = mmul(&u, &mt(&v));
    let mut sm = [[0.0; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            sm[i][j] = (0..3).map(|k| v[i][k] * sv[k] * v[j][k]).sum();
        }
    }
    (x.tr, quat(&rot), V3::new(sm[0][0], sm[1][1], sm[2][2]))
}

/// Eigen's quaternion from a rotation matrix (x y z w).
fn quat(m: &A3) -> [f64; 4] {
    let t = m[0][0] + m[1][1] + m[2][2];
    let mut q = [0.0; 4];
    if t > 0.0 {
        let t = (t + 1.0).sqrt();
        q[3] = 0.5 * t;
        let t = 0.5 / t;
        q[0] = (m[2][1] - m[1][2]) * t;
        q[1] = (m[0][2] - m[2][0]) * t;
        q[2] = (m[1][0] - m[0][1]) * t;
    } else {
        let mut i = 0;
        if m[1][1] > m[0][0] {
            i = 1;
        }
        if m[2][2] > m[i][i] {
            i = 2;
        }
        let j = (i + 1) % 3;
        let k = (j + 1) % 3;
        let t = (m[i][i] - m[j][j] - m[k][k] + 1.0).sqrt();
        q[i] = 0.5 * t;
        let t = 0.5 / t;
        q[3] = (m[k][j] - m[j][k]) * t;
        q[j] = (m[j][i] + m[i][j]) * t;
        q[k] = (m[k][i] + m[i][k]) * t;
    }
    q
}

// ------------------------------------------------------------------ the viewer (drawer)

enum Sock {
    Tcp(std::net::TcpStream),
    #[cfg(unix)]
    Unix(std::os::unix::net::UnixStream),
}

/// `drawer`: a connection to an SVS viewer, sent scene changes as text lines.
pub struct Viewer {
    sock: Option<Sock>,
}

impl std::fmt::Debug for Viewer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Viewer({})", self.sock.is_some())
    }
}

impl Viewer {
    /// `get_tcp_socket`: a port number is a TCP port on the loopback address, anything else
    /// a Unix socket path.
    fn connect(path: &str) -> Option<Viewer> {
        let s = match parse_int(path) {
            Some(p) => Sock::Tcp(std::net::TcpStream::connect(("127.0.0.1", p as u16)).ok()?),
            None => {
                #[cfg(unix)]
                {
                    Sock::Unix(std::os::unix::net::UnixStream::connect(path).ok()?)
                }
                #[cfg(not(unix))]
                {
                    return None;
                }
            }
        };
        Some(Viewer { sock: Some(s) })
    }
    fn send(&mut self, s: &str) {
        let mut t = s.to_string();
        if !t.ends_with('\n') {
            t.push('\n');
        }
        let ok = match self.sock.as_mut() {
            Some(Sock::Tcp(x)) => x.write_all(t.as_bytes()).is_ok(),
            #[cfg(unix)]
            Some(Sock::Unix(x)) => x.write_all(t.as_bytes()).is_ok(),
            None => false,
        };
        if !ok {
            self.sock = None;
        }
    }
    fn connected(&self) -> bool {
        self.sock.is_some()
    }
}

/// The shared viewer connection (in `Glob`, which is cloned with the kernel).
pub type ViewerRef = Option<std::sync::Arc<std::sync::Mutex<Viewer>>>;

fn shape_sgel(n: &Node) -> String {
    match &n.shape {
        Shape::Convex(vs) => {
            let mut s = "v ".to_string();
            for v in vs {
                s.push_str(&format!("{} {} {} ", g_str(v.x), g_str(v.y), g_str(v.z)));
            }
            s
        }
        Shape::Ball(r) => format!("b {}", g_str(*r)),
        Shape::Group => String::new(),
    }
}

const D_SHAPE: u8 = 1;
const D_PRS: u8 = 2;

/// `drawer::change`.
fn draw_change(v: &mut Viewer, scn: &str, sc: &Scene, u: u64, props: u8) {
    if !v.connected() {
        return;
    }
    let (p, q, s) = to_prs(&sc.world(u));
    let n = sc.node(u);
    let mut o = format!("+{} +{} ", scn, n.name);
    if props & D_SHAPE != 0 {
        o.push_str(&format!(" {} ", shape_sgel(n)));
    }
    if props & D_PRS != 0 {
        o.push_str(&format!(" p {} {} {}", g_str(p.x), g_str(p.y), g_str(p.z)));
        o.push_str(&format!(" r {} {} {} {} ", g_str(q[0]), g_str(q[1]), g_str(q[2]), g_str(q[3])));
        o.push_str(&format!(" s {} {} {}", g_str(s.x), g_str(s.y), g_str(s.z)));
    }
    o.push('\n');
    v.send(&o);
}

/// Scene events reaching the viewer (`scene::node_update`), when the scene is drawn.
pub(super) fn draw_evs(vr: &ViewerRef, scn: &str, sc: &Scene, evs: &[Ev]) {
    let Some(vr) = vr else { return };
    if !sc.draw {
        return;
    }
    let mut v = vr.lock().unwrap();
    // (a node being attached is not yet listened to: its own changes before it is added go
    // unannounced)
    let added_later = |k: usize, u: u64| evs[k + 1..].iter().any(|e| matches!(e, Ev::ChildAdded(_, c) if *c == u));
    for (k, e) in evs.iter().enumerate() {
        match e {
            Ev::ChildAdded(_, c) => {
                if sc.get(*c).is_some_and(|n| n.parent.is_some()) {
                    draw_change(&mut v, scn, sc, *c, D_SHAPE | D_PRS);
                }
            }
            Ev::Deleted(u) => {
                if *u != sc.root && v.connected() {
                    if let Some(n) = sc.get(*u) {
                        let name = n.name.clone();
                        v.send(&format!("{} -{}\n", scn, name));
                    } else if let Some(name) = sc.deleted_name(*u) {
                        v.send(&format!("{} -{}\n", scn, name));
                    }
                }
            }
            Ev::Shape(u) => {
                if *u != sc.root && !added_later(k, *u) && sc.get(*u).is_some_and(|n| !n.is_group()) {
                    draw_change(&mut v, scn, sc, *u, D_SHAPE);
                }
            }
            Ev::Trans(u) => {
                if *u != sc.root && !added_later(k, *u) && sc.get(*u).is_some() {
                    draw_change(&mut v, scn, sc, *u, D_PRS);
                }
            }
            _ => {}
        }
    }
}

/// `scene::refresh_draw`.
pub(super) fn refresh_draw(vr: &ViewerRef, scn: &str, sc: &Scene) {
    let Some(vr) = vr else { return };
    if !sc.draw {
        return;
    }
    let mut v = vr.lock().unwrap();
    if !v.connected() {
        return;
    }
    v.send(&format!("-{}\n", scn));
    for &u in sc.order.iter().skip(1) {
        draw_change(&mut v, scn, sc, u, D_SHAPE | D_PRS);
    }
}

/// `drawer::delete_scene`.
pub(super) fn delete_scene(vr: &ViewerRef, scn: &str) {
    if let Some(vr) = vr {
        let mut v = vr.lock().unwrap();
        if v.connected() {
            v.send(&format!("-{}\n", scn));
        }
    }
}

// ------------------------------------------------------------------ the proxy tree

#[derive(Clone, Debug, PartialEq)]
enum P {
    Root,
    State(usize),
    Scene(usize),
    Node(usize, u64),
    Props(usize),
    Sgel(usize),
    Draw(usize),
    Clear(usize),
    Filters,
    Filter(&'static Entry),
    Commands,
    Command(&'static Entry),
    Connect,
    Disconnect,
}

fn help(p: &P) -> (&'static str, &'static [(&'static str, &'static str)]) {
    match p {
        P::Node(..) => ("Reports information about this node.", &[]),
        P::Props(_) => ("Get scene properties.", &[]),
        P::Sgel(_) => ("Modify scene graph with SGEL.", &[("SGEL", "SGEL std::string (spaces are okay).")]),
        P::Draw(_) => ("Draw this scene in the viewer.", &[("[VALUE]", "New value. Must be (0|1|on|off|true|false).")]),
        P::Clear(_) => ("Delete all objects in scene except world", &[]),
        P::Filters => ("Prints out a list of all filter types.", &[]),
        P::Filter(_) => ("Reports information about this filter type.", &[]),
        P::Commands => ("Prints out a list of all soar commands", &[]),
        P::Command(_) => ("Reports information about this command", &[]),
        P::Connect => ("Connect to a running viewer.", &[("PORT", "TCP port (or file socket path in Linux) to connect to.")]),
        P::Disconnect => ("Disconnect from viewer.", &[]),
        _ => ("", &[]),
    }
}

fn print_help(p: &P, os: &mut String) {
    let (h, args) = help(p);
    if !h.is_empty() {
        os.push_str(h);
        os.push('\n');
    }
    if !args.is_empty() {
        os.push_str("\nARGUMENTS\n");
        let mut t = Tp::default();
        for (a, d) in args {
            t.row().s(a).s("-").s(d);
        }
        t.align = vec![(0, -1), (2, -1)];
        t.print(os);
    }
}

impl Svs {
    fn state_name(&self, cx: &Cx, i: usize) -> String {
        cx.id_name(self.states[i].goal).to_uppercase()
    }

    /// `proxy_get_children`, sorted by name (`std::map`).
    fn children(&self, cx: &Cx, p: &P) -> Vec<(String, P)> {
        let mut c: Vec<(String, P)> = match p {
            P::Root => {
                let mut v = vec![
                    ("connect_viewer".to_string(), P::Connect),
                    ("disconnect_viewer".to_string(), P::Disconnect),
                    ("filters".to_string(), P::Filters),
                    ("commands".to_string(), P::Commands),
                ];
                for i in 0..self.states.len() {
                    v.push((self.state_name(cx, i), P::State(i)));
                }
                v
            }
            P::State(i) => vec![("scene".into(), P::Scene(*i))],
            P::Scene(i) => vec![
                ("world".into(), P::Node(*i, self.states[*i].scene.root)),
                ("properties".into(), P::Props(*i)),
                ("sgel".into(), P::Sgel(*i)),
                ("draw".into(), P::Draw(*i)),
                ("clear".into(), P::Clear(*i)),
            ],
            P::Node(i, u) => {
                let sc = &self.states[*i].scene;
                sc.node(*u).kids.iter().map(|&k| (sc.node(k).name.clone(), P::Node(*i, k))).collect()
            }
            P::Filters => FILTERS.iter().map(|e| (e.0.to_string(), P::Filter(e))).collect(),
            P::Commands => COMMANDS.iter().map(|e| (e.0.to_string(), P::Command(e))).collect(),
            _ => vec![],
        };
        // (a map keeps the last of equal names)
        c.reverse();
        c.sort_by(|a, b| a.0.cmp(&b.0));
        c.dedup_by(|a, b| a.0 == b.0);
        c
    }

    fn list_children(&self, cx: &Cx, p: &P, level: usize, os: &mut String) {
        for (n, q) in self.children(cx, p) {
            os.push_str(&"  ".repeat(level));
            os.push_str(&n);
            os.push('\n');
            self.list_children(cx, &q, level + 1, os);
        }
    }

    /// `cliproxy::proxy_use`.
    fn proxy_use(&mut self, cx: &mut Cx, p: P, path: &str, args: &[String], os: &mut String) {
        if path.is_empty() || path == "." {
            match args.first().map(|s| s.as_str()) {
                Some("help") => print_help(&p, os),
                Some("dir") => self.list_children(cx, &p, 0, os),
                _ => self.use_sub(cx, &p, args, os),
            }
            return;
        }
        let (child, rest) = match path.find('.') {
            Some(i) => (&path[..i], &path[i + 1..]),
            None => (path, ""),
        };
        let c = self.children(cx, &p);
        let hit = c.iter().find(|x| x.0 == child).or_else(|| {
            let up = child.to_uppercase();
            c.iter().find(|x| x.0 == up)
        });
        match hit {
            Some((_, q)) => {
                let q = q.clone();
                self.proxy_use(cx, q, rest, args, os)
            }
            None => os.push_str("path not found\n"),
        }
    }

    /// `proxy_use_sub`.
    fn use_sub(&mut self, cx: &mut Cx, p: &P, args: &[String], os: &mut String) {
        match p {
            P::Node(i, u) => node_info(&self.states[*i].scene, *u, os),
            P::Props(i) => {
                let sc = &self.states[*i].scene;
                let mut t = Tp::default();
                for &u in &sc.order {
                    let n = sc.node(u);
                    for (pc, v) in [('p', n.pos), ('r', n.rot), ('s', n.scl)] {
                        for (d, ax) in ['x', 'y', 'z'].iter().enumerate() {
                            t.row().s(&format!("{}:{}{}", n.name, pc, ax)).d(v.get(d));
                        }
                    }
                    for (k, v) in &n.tags {
                        t.row().s(&format!("{}:{}", n.name, k)).s(v);
                    }
                }
                t.print(os);
            }
            P::Sgel(i) => {
                let text: String = args.iter().map(|a| format!("{} ", a)).collect();
                self.states[*i].sgel(cx, &text);
            }
            P::Draw(i) => {
                let old = self.states[*i].scene.draw;
                match args.first().map(|s| s.as_str()) {
                    None => os.push_str(if old { "true\n" } else { "false\n" }),
                    Some("help") => {
                        // (a bool_proxy with no help text)
                        os.push_str("\nARGUMENTS\n");
                        let mut t = Tp::default();
                        t.row().s("[VALUE]").s("-").s("New value. Must be (0|1|true|false|on|off)");
                        t.align = vec![(0, -1), (2, -1)];
                        t.print(os);
                    }
                    Some("dir") => {}
                    Some("true" | "on" | "1") => self.states[*i].scene.draw = true,
                    Some("false" | "off" | "0") => self.states[*i].scene.draw = false,
                    Some(_) => os.push_str("invalid boolean\n"),
                }
                let st = &self.states[*i];
                let name = cx.id_name(st.goal);
                if !old && st.scene.draw {
                    refresh_draw(&cx.g.viewer, &name, &st.scene);
                } else if old && !st.scene.draw {
                    delete_scene(&cx.g.viewer, &name);
                }
            }
            P::Clear(i) => {
                let sc = &self.states[*i].scene;
                let kids: Vec<String> = sc.node(sc.root).kids.iter().rev().map(|&k| sc.node(k).name.clone()).collect();
                for n in kids {
                    self.states[*i].sgel_line(cx, &format!("d {}", n));
                }
            }
            P::Filters => table(os, "FILTER", "filter", FILTERS),
            P::Commands => table(os, "COMMAND", "command", COMMANDS),
            P::Filter(e) => entry(os, "Filter", e),
            P::Command(e) => entry(os, "Command", e),
            P::Connect => match args.first() {
                None => os.push_str("specify socket path\n"),
                Some(a) => match Viewer::connect(a) {
                    Some(v) => {
                        cx.g.viewer = Some(std::sync::Arc::new(std::sync::Mutex::new(v)));
                        os.push_str("connection successful\n");
                        for st in &self.states {
                            refresh_draw(&cx.g.viewer, &cx.id_name(st.goal), &st.scene);
                        }
                    }
                    None => {
                        cx.g.viewer = None;
                        os.push_str("connection failed\n");
                    }
                },
            },
            P::Disconnect => cx.g.viewer = None,
            P::Root | P::State(_) | P::Scene(_) => self.list_children(cx, p, 0, os),
        }
    }
}

fn table(os: &mut String, big: &str, small: &str, t: &[Entry]) {
    os.push_str(&format!("====================== {} TABLE =======================\n", big));
    for e in t {
        os.push_str(&format!("  {:<22} | {}\n", e.0, e.1));
    }
    os.push_str("===========================================================\n");
    os.push_str(&format!("For specific {} info, use the command 'svs {}s.{}_name'\n", small, small, small));
}

fn entry(os: &mut String, kind: &str, e: &Entry) {
    os.push_str(&format!("{}: {}\n  {}\n  Parameters:\n", kind, e.0, e.1));
    for (k, v) in e.2.iter() {
        os.push_str(&format!("    {:<15} | {}\n", k, v));
    }
}

/// `sgnode::proxy_use_sub` (and the ball's and convex node's additions).
fn node_info(sc: &Scene, u: u64, os: &mut String) {
    let n = sc.node(u);
    let mut t = Tp::default();
    t.row().s("id:").s(&n.name);
    t.row().s("parent:").s(&n.parent.map(|p| sc.node(p).name.clone()).unwrap_or_else(|| "none".into()));
    t.print(os);
    os.push_str("\nLocal transform:\n");
    let mut t1 = Tp::default();
    for (l, v) in [("pos:", n.pos), ("rot:", n.rot), ("scale:", n.scl)] {
        t1.row().s(l).d(v.x).d(v.y).d(v.z);
    }
    t1.print(os);
    let (wp, wr, ws) = to_prs(&sc.world(u));
    os.push_str("\nWorld transform:\n");
    let mut t2 = Tp::default();
    t2.row().s("pos:").d(wp.x).d(wp.y).d(wp.z);
    t2.row().s("rot (quaternion):").d(wr[0]).d(wr[1]).d(wr[2]).d(wr[3]);
    t2.row().s("scale:").d(ws.x).d(ws.y).d(ws.z);
    t2.print(os);
    os.push_str("\nTags:\n");
    let mut t3 = Tp::default();
    for (k, v) in &n.tags {
        t3.row().s(k).s(v);
    }
    t3.print(os);
    match &n.shape {
        Shape::Ball(r) => os.push_str(&format!("\nradius: {}\n", g_str(*r))),
        Shape::Convex(vs) => {
            let mut t = Tp::default();
            for v in vs {
                t.row().d(v.x).d(v.y).d(v.z);
            }
            os.push_str("\nvertices\n");
            t.print(os);
        }
        Shape::Group => {}
    }
}

// ------------------------------------------------------------------ svs_query

/// `scene::parse_query`.
fn parse_query(sc: &Scene, query: &str) -> String {
    let mut out = String::new();
    for line in query.split('\n') {
        let mut f = split_ws(line);
        if f.is_empty() {
            continue;
        }
        let cmd = f.remove(0);
        let r: Result<String, (usize, &str)> = match cmd.as_str() {
            "obj-info" => match f.first() {
                None => Err((1, "Expecting id argument")),
                Some(id) => match sc.order.iter().find(|&&u| &sc.node(u).name == id) {
                    None => Err((1, "Node not found")),
                    Some(&u) => {
                        let n = sc.node(u);
                        let mut s = format!("o {}", id);
                        s.push_str(&format!(" p {} {} {}", g_str(n.pos.x), g_str(n.pos.y), g_str(n.pos.z)));
                        s.push_str(&format!(" r {} {} {}", g_str(n.rot.x), g_str(n.rot.y), g_str(n.rot.z)));
                        s.push_str(&format!(" s {} {} {}", g_str(n.scl.x), g_str(n.scl.y), g_str(n.scl.z)));
                        s.push_str(&format!(" t {}", n.tags.len()));
                        for (k, v) in &n.tags {
                            s.push_str(&format!(" {} {}", k, v));
                        }
                        Ok(s)
                    }
                },
            },
            "list-all-objs" => {
                let mut s = format!("objs {}", sc.order.len());
                for &u in &sc.order {
                    s.push(' ');
                    s.push_str(&sc.node(u).name);
                }
                Ok(s)
            }
            "objs-with-flag" => {
                if f.len() < 2 {
                    Err((1, "Expecting 2 arguments"))
                } else {
                    let ids: Vec<&str> = sc.order.iter().map(|&u| sc.node(u)).filter(|n| n.tag(&f[0]) == Some(f[1].as_str())).map(|n| n.name.as_str()).collect();
                    let mut s = format!("objs {}", ids.len());
                    for i in ids {
                        s.push(' ');
                        s.push_str(i);
                    }
                    Ok(s)
                }
            }
            _ => Err((0, "Unknown command")),
        };
        match r {
            Ok(s) => {
                out.push_str(&s);
                out.push('\n');
            }
            Err((ef, e)) => out.push_str(&format!("Error in F[{}] of line [{}]: {}\n", ef + 1, line, e)),
        }
    }
    out
}

impl Kernel {
    /// `svs::do_cli_command`: `svs PATH ARGS…` once SVS is on.
    pub fn svs_cli(&mut self, args: &[String]) -> String {
        if args.len() < 2 {
            return "specify path\n".into();
        }
        let mut out = String::new();
        self.svs_with(|sv, cx| sv.proxy_use(cx, P::Root, &args[1], &args[2..], &mut out));
        out
    }

    /// `svs::svs_query`: a query on the top state's scene.
    pub fn svs_query(&self, q: &str) -> String {
        match self.svs.as_ref().and_then(|sv| sv.states.first()) {
            Some(st) => parse_query(&st.scene, q),
            None => String::new(),
        }
    }
}
