import SLCommon
import Soar.Rhs
import Soar.Prefs
import Soar.WmIx
import Soar.Rete
import Soar.Cycle
/-!
# `unit-dump`: unit-level reference output for Soar-Lite phase 2

`unit-dump rhs FILE.soar`  evaluates every right-hand-side value of every production, with and
  without the agent's state (`RVal.evalR` under a fixed synthetic `RhsCtx`, one `RState` carried
  through the file; `RVal.eval`).
`unit-dump prefs FILE`     one preference set per line: the candidate filters, `resolve` (choose
  first and choose last) and `oskSelect`.
`unit-dump wix FILE`       one add/remove sequence per line: the `WIx` index afterwards.
`unit-dump match PROG CASE` the program's rules (loaded as soar-lean loads them): their join
  order, Soar's condition order and the Rete's; then the commands of CASE: elements, states,
  long-term links and letters, the matches of every rule (`matchConds` and `matchCondsIx` from
  the join order, as `St.matches` calls them), and a script for the Rete (`Rete.addWme`,
  `removeWme`, `addProd`) with dumps of its matches' steps.

soar-lite-rust's `unit-dump` prints the same lines (tools/unitcmp.py compares them).
-/
open Soar

namespace U
def hex (n : Nat) : String := String.ofList (Nat.toDigits 16 n)
def q (s : String) : String :=
  "\"" ++ String.join (s.toList.map fun c =>
    if c == '"' || c == '\\' then "\\" ++ c.toString
    else if c.toNat < 0x20 || c.toNat ≥ 0x7f then "\\u{" ++ hex c.toNat ++ "}"
    else c.toString) ++ "\""
def sym : Sym → String
  | .id n => s!"(id {n})" | .str s => s!"(str {q s})" | .int i => s!"(int {i})"
  | .float x => s!"(float 0x{hex x.toNat})"
def osym : Option Sym → String | none => "none" | some s => sym s
def lst {α} (f : α → String) (l : List α) : String := "(" ++ " ".intercalate (l.map f) ++ ")"

/-- The synthetic agent state the RHS cases see. -/
def slots : Nat → List (Sym × List Sym)
  | 1 => [(.str "items", [.id 2, .id 3, .int 5]), (.str "x", [.float (1.5 : Float).toBits, .int 2]), (.str "pts", [.id 4])]
  | 2 => [(.str "v", [.int 4]), (.str "next", [.id 3]), (.str "x", [.int 10]), (.str "y", [.int 3]), (.str "id", [.str "two"])]
  | 3 => [(.str "v", [.float (2.25 : Float).toBits, .int (-1)]), (.str "next", [.id 2]), (.str "name", [.str "c"]),
          (.str "x", [.int (-4)]), (.str "y", [.int 8]), (.str "id", [.int 3])]
  | 4 => [(.str "p", [.id 2, .id 3, .id 5])]
  | 5 => [(.str "x", [.int 0]), (.str "y", [.int 0]), (.str "id", [.str "origin"])]
  | 6 => [(.str "w", [.str "word"]), (.str "n", [.int 9223372036854775807, .int 2])]
  | 7 => [(.str "p", [.id 2, .id 6])]
  | _ => []
def ctx : RhsCtx :=
  { slots := slots, dc := 42, known := fun t => ["constant", "foo1", "foo2", "x5", "a3"].contains t,
    lti := fun n => if n % 2 == 0 then some (n + 100) else none }
def binding : Binding :=
  [("s", .id 1), ("a", .int 3), ("b", .float (2.5 : Float).toBits), ("c", .str "abc"), ("n", .int (-7)),
   ("z", .float (0 : Float).toBits), ("big", .int 9223372036854775807), ("p", .id 4), ("q", .id 7), ("w", .id 6)]
def fresh : List (String × Nat) := [("new", 99)]

def rvalsOf : Action → List RVal
  | .make _ a v => [a, v]
  | .remove _ a v => [a, v]
  | .pref _ o _ o₂ _ => o :: o₂.toList
  | .write vs => vs
  | _ => []

def rhs (src : String) : IO Unit := do
  match Parse.parseFile src with
  | .error e => IO.println s!"parse-error {q e}"
  | .ok ps =>
    let mut st : RState := { rng := MT.seed 7 }
    for p in ps do
      let mut k := 0
      for a in p.acts do
        for r in rvalsOf a do
          let e := RVal.eval binding fresh r
          let (v, st') := RVal.evalR ctx binding fresh r st
          st := st'
          IO.println s!"{q p.name} {k} {osym e} {osym v} {st.mcs} {st.made.length} {q (st.made.headD "")}"
          k := k + 1
    -- the generator's state after the file
    let (i, _) := st.rng.randInt
    IO.println s!"rng {i}"

def decSym (t : String) : Option Sym :=
  match t.toList with
  | '-' :: [] => none
  | 'i' :: r => some (.int (String.ofList r).toInt!)
  | '#' :: r => some (.id (String.ofList r).toNat!)
  | 's' :: r => some (.str (String.ofList r))
  | 'f' :: r => some (.float (UInt64.ofNat (String.ofList r).toNat!))
  | _ => none
def decKind : String → PrefKind
  | "acceptable" => .acceptable | "reject" => .reject | "require" => .require
  | "prohibit" => .prohibit | "best" => .best | "worst" => .worst | "better" => .better
  | "worse" => .worse | "unary" => .unaryIndiff | "binary" => .binaryIndiff | _ => .numericIndiff
def imp : Impasse → String
  | .tie => "tie" | .conflict => "conflict" | .constraintFailure => "constraint-failure"
  | .stateNoChange => "state-no-change" | .operatorNoChange => "operator-no-change"
def dec : Decision → String
  | .winner o => s!"(winner {sym o})" | .impasse i l => s!"(impasse {imp i} {lst sym l})"

def prefs (src : String) : IO Unit := do
  let mut n := 0
  for line in src.splitOn "\n" do
    if line.trimAscii.isEmpty then continue
    let ps : List Pref := (line.splitOn " ; ").filterMap fun g =>
      match g.trimAscii.toString.splitOn " " with
      | [k, o, ot, nm] => (decSym o).map fun o => { state := 1, op := o, kind := decKind k, other := decSym ot, num := decSym nm }
      | _ => none
    let ar := afterReject ps
    let bw := afterBetterWorse ps ar
    let r1 := resolve (fun l => l.headD (.str "?")) ps
    let r2 := resolve (fun l => l.getLastD (.str "?")) ps
    let objs : List (Pref × Nat) := ps.zipIdx.map fun (p, i) => (p, i / 2)
    let w := match r1 with | .winner o => o | _ => (acceptables ps).headD (.str "none")
    let osk := oskSelect objs w
    let idx := osk.map fun x => (objs.findIdx? (· == x)).getD 999
    IO.println s!"case {n} req {lst sym (required ps)} acc {lst sym (acceptables ps)} ar {lst sym ar} bw {lst sym bw} best {lst sym (afterBest ps bw)} worst {lst sym (afterWorst ps bw)} mi {mutuallyIndifferent ps ar} dd {lst sym (dedup (ps.map (·.op)))}"
    IO.println s!"case {n} r1 {dec r1} r2 {dec r2} osk {sym w} {lst toString idx} {lst toString (osk.map (·.2))}"
    n := n + 1

def wme (w : WME) : String := s!"{w.id} {sym w.attr} {sym w.val} {w.acc} {w.dup}"

def wix (src : String) : IO Unit := do
  let mut n := 0
  for line in src.splitOn "\n" do
    if line.trimAscii.isEmpty then continue
    let mut x : WIx := {}
    let mut adds : List WME := []
    for g in line.splitOn " ; " do
      match g.trimAscii.toString.splitOn " " with
      | [op, i, a, v, acc, dup] =>
        match decSym a, decSym v with
        | some a, some v =>
          let w : WME := { id := i.toNat!, attr := a, val := v, acc := acc == "1", dup := dup.toNat! }
          if op == "+" then x := x.add w; adds := adds ++ [w] else x := x.rem w
        | _, _ => pure ()
      | _ => pure ()
    let mut out : List String := []
    for (w, c) in x.cnt.toList do out := s!"c {wme w} {c}" :: out
    for (i, c) in x.nid.toList do out := s!"n {i} {c}" :: out
    for (i, m) in x.lk.toList do
      for (j, c) in m.toList do out := s!"l {i} {j} {c}" :: out
    for i in x.lk.keys do out := s!"s {i} {lst toString ((x.succ i).mergeSort)}" :: out
    let bx := WIx.build adds
    out := s!"nd {x.nd} build-nd {bx.nd} build-size {bx.cnt.size} {bx.nid.size} {bx.lk.size}" :: out
    for l in out.mergeSort (fun a b => a ≤ b) do IO.println s!"case {n} {l}"
    n := n + 1

/-- A symbol token of a case file (`decSym`), with `%20`, `%09`, `%0A` and `%25` decoded in
strings. -/
def decTok (t : String) : Option Sym :=
  match decSym t with
  | some (.str s) => some (.str ((((s.replace "%20" " ").replace "%09" "\t").replace "%0A" "\n").replace "%25" "%"))
  | x => x

def bnd (b : Binding) : String := lst (fun (v, s) => s!"({q v} {sym s})") b

structure MCase where
  ws      : List (Nat × WME) := []
  cur     : List (Nat × WME) := []
  goals   : List Nat := []
  ltis    : List (Nat × Nat) := []
  letters : List (Nat × Nat) := []

def matchMode (prog caseFile : String) : IO Unit := do
  let (src, _) ← loadSrc prog
  let pm ← match Parse.parseFile src with
    | .error e => IO.println s!"parse-error {q e}"; return
    | .ok pm => pure pm
  let multi := Parse.multiAttributes src
  let order := Parse.symbolOrder src
  let rank (y : Sym) : Nat := (order.idxOf? y).map (· + 1) |>.getD 1000000
  for p in pm do
    let jo := joinOrder p.conds multi
    IO.println s!"order {q p.name} join {lst Dump.cond jo}"
    IO.println s!"order {q p.name} soar {lst (fun (i, c) => s!"({Dump.opt toString i} {Dump.cond c})") (soarCondOrder rank multi p.conds)}"
    IO.println s!"order {q p.name} rete {lst (fun (i, c) => s!"({Dump.opt toString i} {Dump.cond c})") (soarCondOrder rank multi (reteConds p.conds))}"
    IO.println s!"order {q p.name} assign {lst (Dump.opt toString) (reteAssign (positives (reteConds p.conds)) (positives jo))} {Production.usesLti p} {Production.usesOrd p}"
  let mut c : MCase := {}
  let mut net : Rete.Net := {}
  let src2 ← IO.FS.readFile caseFile
  for line in src2.splitOn "\n" do
    match (line.splitOn " ").filter (· != "") with
    | ["w", tt, i, a, v, acc, dup] =>
      match decTok a, decTok v with
      | some a, some v => c := { c with ws := c.ws ++ [(tt.toNat!, { id := i.toNat!, attr := a, val := v, acc := acc == "1", dup := dup.toNat! })] }
      | _, _ => pure ()
    | ["goal", n] => c := { c with goals := c.goals ++ [n.toNat!] }
    | ["lti", n, l] => c := { c with ltis := c.ltis ++ [(n.toNat!, l.toNat!)] }
    | ["letter", n, l] => c := { c with letters := c.letters ++ [(n.toNat!, l.toNat!)] }
    | ["rinit"] =>
      net := { goals := c.goals, ltis := c.ltis,
               letters := if pm.any Production.usesOrd then Std.HashMap.ofList c.letters else {} }
    | ["r+", tt] =>
      match c.ws.find? (·.1 == tt.toNat!) with
      | some (t, w) =>
        c := { c with cur := c.cur ++ [(t, w)] }
        net := (Rete.addWme t w).run net |>.2
      | none => pure ()
    | ["r-", tt] =>
      c := { c with cur := c.cur.filter (·.1 != tt.toNat!) }
      net := (Rete.removeWme tt.toNat!).run net |>.2
    | ["rp"] =>
      for p in pm do
        net := (Rete.addProd p.name (soarCondOrder rank multi (reteConds p.conds))).run net |>.2
    | ["rd"] =>
      let live := net.live.toList.map (fun ((n, ts), k) => s!"live {q n} {lst toString ts} {k}")
      let gone := net.gone.toList.map (fun ((n, ts), k) => s!"gone {q n} {lst toString ts} {k}")
      IO.println s!"rete step {net.step} nodes {net.nodes.size} ams {net.ams.size} toks {net.toks.size} tnext {net.tNext}"
      for l in (live ++ gone).mergeSort (fun a b => a ≤ b) do IO.println l
    | ["m"] =>
      let wm := c.cur.map (·.2)
      let ix := WmIndex.ofList wm
      let ltiB : Binding := c.ltis.map fun (n, l) => (s!"@{n}", Sym.int l)
      let letB : Binding := c.letters.map fun (n, l) => (s!"#{n}", Sym.int l)
      let tt (w : WME) : Nat := (c.cur.find? (·.2 == w)).map (·.1) |>.getD 0
      for p in pm do
        let cs := joinOrder p.conds multi
        let b0 := (if p.usesLti then ltiB else []) ++ (if p.usesOrd then letB else [])
        let ok (r : Binding × List WME) : Bool :=
          ((positives cs).zip r.2).all fun (pt, w) => !pt.goal || c.goals.contains w.id
        let a := (matchConds wm cs b0).filter ok
        let bix := (matchCondsIx ix cs b0).filter ok
        IO.println s!"matches {q p.name} {a.length} {bix.length}"
        for (b, ws) in a do IO.println s!"m {q p.name} {bnd b} {lst toString (ws.map tt)}"
        for (b, ws) in bix do IO.println s!"x {q p.name} {bnd b} {lst toString (ws.map tt)}"
    | _ => pure ()
end U

def main (args : List String) : IO UInt32 := do
  match args with
  | ["match", prog, cs] => U.matchMode prog cs; return 0
  | [mode, file] =>
    let src ← IO.FS.readFile file
    match mode with
    | "rhs" => U.rhs src
    | "prefs" => U.prefs src
    | "wix" => U.wix src
    | _ => IO.eprintln "unknown mode"; return 1
    return 0
  | _ => IO.eprintln "usage: unit-dump rhs|prefs|wix FILE | match PROG CASE"; return 1
