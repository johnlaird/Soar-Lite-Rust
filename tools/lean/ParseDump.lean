import SLCommon
/-!
# `parse-dump`: what soar-lean reads from a Soar source file (Soar-Lite phase 1 reference)

Loads a file exactly as `soar-lean` does (`loadSrc`, SLCommon.lean) and prints, in a plain
S-expression form that soar-lite-rust's `parse-dump` reproduces: the productions, the
semantic-memory settings and commands, the agent settings, the exploration settings and seed,
`multi-attributes`, and the symbol order.
-/
open Soar
def main (args : List String) : IO UInt32 := do
  let some file := args.head? | do IO.eprintln "usage: parse-dump FILE.soar"; return 2
  let (src, cutName) ← loadSrc file
  if let some n := cutName then IO.println s!"cut {Dump.q n}"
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
