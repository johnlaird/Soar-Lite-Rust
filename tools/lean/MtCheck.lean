import Soar.Rand
open Soar
def main : IO Unit := do
  for s in [0, 42, 5489, 4294967295] do
    let mut m := MT.seed (UInt32.ofNat s)
    for _ in [0:1300] do
      let (i, m') := m.randInt; m := m'
      IO.println s!"{i}"
    for k in [0:300] do
      let (i, m') := m.randIntN (UInt32.ofNat (k % 17)); m := m'
      IO.println s!"{i}"
    for _ in [0:300] do
      let (f, m') := m.rand; m := m'
      IO.println s!"{f.toBits}"
