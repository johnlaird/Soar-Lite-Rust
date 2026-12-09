import Soar.Parse
/-!
# `parse-dump`: what soar-lean reads from a Soar source file (Soar-Lite phase 1 reference)

Loads a file exactly as `soar-lean` does (Main.lean, release 2026-11-14: `readSource`,
`expandSource`, `applyExcise`, `normalizeSetOption`, the cut at the first production that does
not parse, `Parse.parseFile`) and prints, in a plain S-expression form that soar-lite-rust's
`parse-dump` reproduces: the productions, the semantic-memory settings and commands, the agent
settings, the exploration settings and seed, `multi-attributes`, and the symbol order.

The loader functions below are copied verbatim from Main.lean (lines 33–157), which cannot be
imported because it defines `main`.
-/
open Soar
/-- The change in brace depth of a line of Soar source (ignoring `|…|` constants and
comments). -/
def braceDelta (l : String) : Int := Id.run do
  let mut d : Int := 0
  let mut inBar := false
  let mut prev := ' '
  for c in l.toList do
    if inBar then
      if c == '|' && prev != '\\' then inBar := false
    else if c == '|' then inBar := true
    else if c == '#' && (prev == ' ' || prev == '\t' || prev == ' ') && d == 0 then break
    else if c == '{' then d := d + 1
    else if c == '}' then d := d - 1
    prev := c
  return d

/-- Read a source file. Soar reads bytes: a file that is not valid UTF-8 (for example one with
Windows-1252 quotation marks in a comment) is read byte by byte as Latin-1. -/
def readSource (path : System.FilePath) : IO String := do
  let bs ← IO.FS.readBinFile path
  match String.fromUTF8? bs with
  | some t => pure t
  | none => pure (String.ofList (bs.toList.map fun b => Char.ofNat b.toNat))

/-- The name of the production a line starts, if it starts one (`sp {name`). -/
def prodNameOf (l : String) : Option String :=
  let t := l.trimAscii.toString
  if t.startsWith "sp" then
    let rest := (t.drop 2).trimAscii.toString
    let rest := if rest.startsWith "{" then (rest.drop 1).toString else rest
    match (rest.splitOn " ").filter (· != "") with
    | n :: _ => some ((n.splitOn "\n").headD n |>.trimAscii.toString)
    | [] => none
  else none

/-- Soar 9.6.5 `excise NAME…` at the top level removes the named productions loaded so far (a later
`sp` of the same name loads it again). The text is one expanded source file; each production is
from its `sp` line to the line where the braces close. -/
def applyExcise (text : String) : String := Id.run do
  -- items: a production (name, its lines) or another line
  let mut items : Array (Option String × Array String) := #[]
  let mut cur : Option (String × Array String) := none
  let mut depth : Int := 0
  for l in text.splitOn "\n" do
    match cur with
    | some (n, ls) =>
      let ls := ls.push l
      depth := depth + braceDelta l
      if depth ≤ 0 then items := items.push (some n, ls); cur := none; depth := 0
      else cur := some (n, ls)
    | none =>
      let ws := (l.trimAscii.toString.splitOn " ").filter (· != "")
      match ws with
      | "excise" :: names =>
        if names.all (fun n => !n.startsWith "-") then
          items := items.filter fun (n?, _) => match n? with
            | some n => !names.contains n
            | none => true
        else items := items.push (none, #[l])
      | _ =>
        match prodNameOf l with
        | some n =>
          depth := braceDelta l
          if depth ≤ 0 then items := items.push (some n, #[l]); depth := 0
          else cur := some (n, #[l])
        | none => items := items.push (none, #[l])
  if let some (n, ls) := cur then items := items.push (some n, ls)
  return "\n".intercalate (items.toList.flatMap fun (_, ls) => ls.toList)

/-- Soar 9.6.5's short option `-s` for `--set` (`epmem -s trigger dc`, `smem -s learning on`,
`rl -s learning on`, `wma -s activation on`): the text is rewritten to the long form the settings
readers take. -/
def normalizeSetOption (text : String) : String :=
  "\n".intercalate ((text.splitOn "\n").map fun l =>
    match (l.trimAscii.toString.splitOn " ").filter (· != "") with
    | c :: "-s" :: rest =>
      if ["epmem", "smem", "rl", "wma"].contains c then " ".intercalate (c :: "--set" :: rest) else l
    | _ => l)

/-- Follow `source`, `pushd`, `popd` and `cd` commands (outside productions), as Soar 9.6.5's
command line does: a sourced file is read from the current directory, and while it is read
the current directory is the file's own (checked 2026-10-30). The argument is the rest of the
line, without the braces or quotes around it (a path may contain spaces). A file that cannot
be read stops all loading, as in Soar ("Failed to open file for reading"; the rules read until
then are kept): the result's last component is then true. The result is one text, in loading
order. -/
partial def expandSource (dir : System.FilePath) (text : String) (stack : List System.FilePath := [])
    (fuel : Nat := 64) : IO (String × System.FilePath × List System.FilePath × Bool) := do
  let mut out : Array String := #[]
  let mut dir := dir
  let mut stack := stack
  let mut depth : Int := 0
  for l in text.splitOn "\n" do
    let line := l.trimAscii.toString
    let ws := (line.splitOn " ").filter (· != "")
    -- the argument: the rest of the line after the command word
    let rest : String := match ws with
      | c :: _ :: _ => ((line.drop c.length).trimAscii).toString
      | _ => ""
    let arg : String :=
      if (rest.startsWith "\"" && rest.endsWith "\"") || (rest.startsWith "{" && rest.endsWith "}") then ((rest.drop 1).dropEnd 1).toString
      else (ws.drop 1).headD ""
    if depth == 0 then
      match ws with
      | "source" :: _ :: _ =>
        let path := dir / arg
        if fuel == 0 then throw (IO.userError s!"source nested too deeply at {path}")
        match ← (readSource path).toBaseIO with
        | .error _ =>
          IO.eprintln s!"Failed to open file for reading: {arg} (loading stops there, as in Soar)"
          return ("\n".intercalate out.toList, dir, stack, true)
        | .ok t =>
          let fdir := path.parent.getD dir
          let (t', _, _, stop) ← expandSource fdir t [] (fuel - 1)
          out := out.push t'
          if stop then return ("\n".intercalate out.toList, dir, stack, true)
      | "pushd" :: _ :: _ => stack := dir :: stack; dir := dir / arg
      | ["popd"] => match stack with
        | d :: r => dir := d; stack := r
        | [] => pure ()
      | "cd" :: _ :: _ => dir := dir / arg
      | _ => out := out.push l
    else out := out.push l
    depth := depth + braceDelta l
  return ("\n".intercalate out.toList, dir, stack, false)

namespace Dump
def hex (n : Nat) : String := String.ofList (Nat.toDigits 16 n)
def q (s : String) : String :=
  "\"" ++ String.join (s.toList.map fun c =>
    if c == '"' || c == '\\' then "\\" ++ c.toString
    else if c.toNat < 0x20 || c.toNat ≥ 0x7f then "\\u{" ++ hex c.toNat ++ "}"
    else c.toString) ++ "\""
def fl (f : Float) : String := "0x" ++ hex f.toBits.toNat
def b (x : Bool) : String := if x then "true" else "false"
def lst {α} (f : α → String) (l : List α) : String := "(" ++ " ".intercalate (l.map f) ++ ")"
def opt {α} (f : α → String) : Option α → String
  | none => "none" | some x => "(some " ++ f x ++ ")"
def sym : Sym → String
  | .id n => s!"(id {n})" | .str s => s!"(str {q s})" | .int i => s!"(int {i})"
  | .float x => s!"(float 0x{hex x.toNat})"
def rel : RelOp → String
  | .ne => "ne" | .sameType => "same-type" | .lt => "lt" | .le => "le" | .ge => "ge" | .gt => "gt"
def term : Term → String
  | .var v => s!"(var {q v})" | .sym s => sym s
def stest : STest → String
  | .var v => s!"(var {q v})" | .const c => s!"(const {sym c})"
  | .rel r t => s!"(rel {rel r} {term t})" | .disj cs => s!"(disj {lst sym cs})"
  | .lti x => s!"(lti {b x})" | .ltiRel x t => s!"(lti-rel {b x} {term t})"
def test (t : Test) : String := lst stest t
def pat (p : Pat) : String :=
  s!"(pat {test p.id} {test p.attr} {test p.val} {b p.acc} {b p.goal})"
def cond : Cond → String
  | .pos p => s!"(pos {pat p})"
  | .neg ps => s!"(neg {lst pat ps})"
  | .ncc ps ns => s!"(ncc {lst pat ps} {lst (lst pat) ns})"
  | .nccg ns => s!"(nccg {lst (fun (d, ps) => s!"({d} {lst pat ps})") ns})"
def pk : PrefKind → String
  | .acceptable => "acceptable" | .reject => "reject" | .require => "require" | .prohibit => "prohibit"
  | .best => "best" | .worst => "worst" | .better => "better" | .worse => "worse"
  | .unaryIndiff => "unary-indiff" | .binaryIndiff => "binary-indiff" | .numericIndiff => "numeric-indiff"
partial def rval : RVal → String
  | .var v => s!"(var {q v})" | .sym s => sym s
  | .call f args => s!"(call {q f} {lst rval args})"
def action : Action → String
  | .make i a v => s!"(make {q i} {rval a} {rval v})"
  | .remove i a v => s!"(remove {q i} {rval a} {rval v})"
  | .pref s o k other num => s!"(pref {q s} {rval o} {pk k} {opt rval other} {opt sym num})"
  | .halt => "(halt)"
  | .write vs => s!"(write {lst rval vs})"
  | .cmd ws => s!"(cmd {lst q ws})"
def prod (p : Production) : String :=
  s!"(prod {q p.name} {lst cond p.conds} {lst action p.acts} {lst q p.lits} {opt b p.support} {b p.template})"
def addRef : AddRef → String
  | .var v => s!"(var {q v})" | .lti n => s!"(lti {n})" | .alias a => s!"(alias {q a})" | .const c => s!"(const {sym c})"
def cliVal : CliVal → String
  | .any => "any" | .const c => s!"(const {sym c})" | .lti n => s!"(lti {n})" | .alias a => s!"(alias {q a})"
def smemOp : SMemOp → String
  | .add cls => s!"(add {lst (fun (c : AddClause) => s!"({addRef c.id} {lst (fun (p, a, v) => s!"({addRef p} {sym a} {addRef v})") c.augs})") cls})"
  | .remove l as => s!"(remove {cliVal l} {lst (fun (a, vs) => s!"({sym a} {lst cliVal vs})") as})"
  | .query els => s!"(query {lst (fun (a, v, p) => s!"({sym a} {cliVal v} {b p})") els})"
  | .clear => "(clear)" | .backup f => s!"(backup {q f})" | .init => "(init)"
def bu : BaseUpdate → String | .stable => "stable" | .naive => "naive" | .incremental => "incremental"
def smemCfg (c : Parse.SMemConfig) : List String :=
  [s!"enabled {b c.enabled}", s!"activate-on-query {b c.activateOnQuery}", s!"frequency {b c.frequency}",
   s!"base-level {b c.baseLevel}", s!"base-decay {fl c.baseDecay}", s!"base-update {bu c.baseUpdate}",
   s!"base-threshes {lst toString c.baseThreshes}", s!"base-offset {c.baseOffset}",
   s!"base-inhibition {b c.baseInhibition}", s!"thresh {c.thresh}", s!"activate-on-add {b c.activateOnAdd}",
   s!"spreading {b c.spreading}", s!"sp-baseline {fl c.spBaseline}", s!"sp-continue {fl c.spContinue}",
   s!"sp-limit {c.spLimit}", s!"sp-depth {c.spDepth}", s!"sp-loop {b c.spLoop}", s!"sp-wma-source {b c.spWmaSource}",
   s!"sp-edge-upd {b c.spEdgeUpd}", s!"sp-edge-factor {fl c.spEdgeFactor}", s!"database {q c.database}",
   s!"path {q c.path}", s!"append {b c.append}"] ++ c.ops.map (fun o => "op " ++ smemOp o)
def agentCfg (c : Parse.AgentCfg) : List String :=
  [s!"max-elab {c.maxElab}", s!"max-goal-depth {c.maxGoalDepth}", s!"wait-snc {b c.waitSnc}",
   s!"keep-top-oprefs {b c.keepTopOprefs}", s!"rl-learning {opt b c.rlLearning}", s!"alpha {fl c.alpha}",
   s!"gamma {fl c.gamma}", s!"temporal-extension {b c.temporalExtension}", s!"hrl-discount {b c.hrlDiscount}",
   s!"policy {q c.policy}", s!"lambda {fl c.lambda}", s!"et-tolerance {fl c.etTolerance}", s!"decay {q c.decay}",
   s!"eta {fl c.eta}", s!"theta {fl c.theta}", s!"temporal-discount {b c.temporalDiscount}"]
def pol : Policy → String
  | .first => "first" | .last => "last" | .softmax => "softmax" | .epsilonGreedy => "epsilon-greedy" | .boltzmann => "boltzmann"
def red (r : Reducible) : String :=
  s!"({fl r.value} {match r.policy with | .exponential => "exponential" | .linear => "linear"} {fl r.expRate} {fl r.linRate})"
def explore (c : ExploreCfg) (seed : Option UInt32) : List String :=
  [s!"policy {pol c.policy}", s!"epsilon {red c.epsilon}", s!"temperature {red c.temperature}",
   s!"auto-reduce {b c.autoReduce}", s!"avg {b c.avg}", s!"seed {opt (fun (x : UInt32) => toString x) seed}"]
end Dump

def main (args : List String) : IO UInt32 := do
  let some file := args.head? | do IO.eprintln "usage: parse-dump FILE.soar"; return 2
  let src ← readSource file
  let (src, _, _, _) ← expandSource ((System.FilePath.mk file).parent.getD ".") src
  let src := normalizeSetOption (applyExcise src)
  -- the cut at the first production that does not parse (Main.lean, verbatim)
  let src ← match Parse.parseFile src with
    | .error e =>
      match (e.splitOn "in production ").getLast?.map (fun r => (r.splitOn ":").headD "") with
      | some n =>
        let sep := "sp {" ++ n
        let pieces := src.splitOn sep
        let ok (x : String) : Bool := match Parse.parseFile x with | .ok _ => true | .error _ => false
        let cut := (List.range pieces.length).drop 1 |>.find? fun k =>
          let pre := sep.intercalate (pieces.take k)
          let body := ((pieces.getD k "").splitOn "sp {").headD ""
          ok pre && !ok (pre ++ sep ++ body)
        match cut with
        | some k => do
          IO.println s!"cut {Dump.q n}"
          pure (applyExcise (sep.intercalate (pieces.take k) ++ s!"\nexcise {n}\n"))
        | none => pure src
      | none => pure src
    | .ok _ => pure src
  match Parse.parseFile src with
  | .error e => IO.println s!"parse-error {Dump.q e}"
  | .ok pm =>
    IO.println s!"productions {pm.length}"
    for p in pm do IO.println ("prod " ++ Dump.prod p)
    for p in pm do IO.println ("print " ++ Dump.q p.toSoar)
  match Parse.smemConfig src with
  | .error e => IO.println s!"smem-error {Dump.q e}"
  | .ok c => for l in Dump.smemCfg c do IO.println ("smem " ++ l)
  for l in Dump.agentCfg (Parse.agentConfig src) do IO.println ("agent " ++ l)
  let (xc, seed) := Parse.exploreConfig src
  for l in Dump.explore xc seed do IO.println ("explore " ++ l)
  for (a, n) in Parse.multiAttributes src do IO.println s!"multi {Dump.q a} {n}"
  for y in Parse.symbolOrder src do IO.println ("sym " ++ Dump.sym y ++ " " ++ Dump.q y.toSoar ++ " " ++ Dump.q (match y with | .float b => fixedStrBits b 17 | _ => ""))
  return 0
