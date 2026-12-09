# Session log

## 2026-12-09, session 1: phase 0 (setup)

Done:
- Reference inputs copied from John's PC into `reference/` (the Soar 9.6.6 zip is in
  Soar-Lean-Agents/Soar/OLD, not Soar/). soar-lean built with Lean 4.35.0; Soar 9.6.6 runs through
  its own Python bindings (`bin/linux_x86-64`). Soar source pinned to `2b8dae987` (docs/inputs.md).
- Soar 9.6.6 configured with excluded features off: chunking is set to `never` for every agent
  by the harness; RL, episodic memory, WMA and SVS are off by default and stay off because every
  program that turns one on is out of scope.
- `tools/scope.py`: 5,293 regression programs sorted, 3,391 in scope, 1,902 out
  (docs/test-scope.md, tools/inscope.tsv).
- `tools/difft.py`, `tools/tolcmp.py`, `tools/run_inscope.sh`: three-way differential tool
  (Soar 9.6.6, soar-lean, soar-lite-rust) with relative tolerance 1e-9 and near-tie flagging;
  self-checked with soar-lean standing in for the Rust engine.
- In-scope run: **3,391 / 3,391 programs agree between soar-lean and Soar 9.6.6**
  (docs/phase0-inscope-results.txt; about 10 minutes on 4 cores).
- SML protocol and debugger event survey: docs/sml-survey.md.

Acceptance check (PLAN.md phase 0): in-scope tests agree on soar-lean and Soar 9.6.6 — passed.
In-scope list approved by John — pending.

Open issues:
- Approve the in-scope list; decide whether the 43 in-scope programs that keep semantic memory in
  a file (`smem --set database file`) stay in scope (PLAN.md assumption 1 says in memory only).
- `tests/agentlib/runs` is not in the release zip (only its catalog), but phase 4's check names
  agentlib traces; the agents would have to come from John's PC.
- The debugger's local-kernel mode loads libSoar through JNI; Soar-Lite will serve it with
  `-remote` (docs/sml-survey.md). Phase 6c's check should say so.

## 2026-12-09, session 1 (continued): phase 1 (parser, types, RNG)

John said "next" with the phase 0 card unanswered; taken as approval of the in-scope list, with the
question of the 43 file-database smem programs left open on the card (it does not affect parsing).

Done:
- soar-core: `sym` (symbols, quoting, exact `std::fixed` printing), `syntax` (conditions, actions,
  productions, `toSoar` printer), `rand` (MT19937), `graph` (closure), `rhsfns` (function table),
  `parse` (tokenizer, constants, productions, `gp`, `parseFile`, smem clauses), `config` (smem,
  agent, exploration settings, multi-attributes, symbol order), `loader` (soar-lean's `source`,
  `excise`, `-s` and cut-at-bad-production handling).
- Reference `parse-dump` built from the Lean specification (tools/lean) and the Rust one
  (crates/soar-cli/src/bin/parse-dump.rs) print the same S-expression dump.

Acceptance check (PLAN.md phase 1: all in-scope .soar files parse identically to soar-lean):
**passed** — 3,434 / 3,434 in-scope files (programs and their .pre.soar) identical; also 5,362 /
5,362 files including out-of-scope programs, and 38,000 mutated programs from mutation fuzzing
(after fixing Lean `Repr` line-breaking in two error messages). MT19937 sequences identical to
the Lean `MT` for four seeds (7,600 values).

Deferred:
- `Store.lean` (writing and reading semantic/episodic stores in files) moves to phase 5: its types
  are semantic memory's, and whether file-backed smem is in scope is John's open decision.
- Configs of excluded features (epmem, WMA, chunking, SVS) are not read; RL settings are read
  (they are in `agentConfig`) but unused.

Open issues: as in session 1, plus integers beyond 64 bits saturate (the Lean `Int` is unbounded;
no test has one).

Decision (2026-12-09): John approved the in-scope list and kept the 43 file-database smem programs
in scope (option "approve, keep file-db programs in"). PLAN.md assumption 1 updated; file-backed
semantic memory (`Store.lean`) is part of phase 5.

## 2026-12-09 — session 3, phase 2 (working memory, preferences, RHS)

Done:
- soar-core: `rhs` (every right-hand-side function of Rhs.lean: arithmetic with 64-bit wrapping,
  `/`, trig, headings, `round-off`, extrapolation, haversine, dice probabilities, string functions,
  C `strtoll`/`strtod` reading including hex floats, `min`/`max`, the state-reading functions
  (`dc`, `@`, `size`, `sum`, `product`, the `set-` family, `select-point-closest-to-vector`,
  `make-constant-symbol`, `timestamp`, `accept`), `rand-int`/`rand-float`, `RVal.eval`,
  `RVal.evalR` with `RState.canon`); `prefs` (preference resolution in its stages, `resolve`,
  `oskEquiv`/`oskAdd`/`oskSelect`); `wmix` (the working-memory index `WIx`: add, remove, build,
  links).
- `Sym::Int` is now `i128`, so integer arithmetic follows Lean's unbounded `Int` (closes the
  session 2 open issue on integers beyond 64 bits).
- Lean's `Float.toBits` gives every NaN as `0x7ff8000000000000`; `Sym::of_float` now does the same
  (`lean::float_to_bits`). Found by the unit comparison (a NaN inside `concat`/`strlen` evaluated
  without the agent state).

Acceptance check (PLAN.md phase 2: RHS function tests and unit traces match), read as a unit
differential test against the specification — reference `unit-dump` built from Lean
(tools/lean/UnitDump.lean) against the Rust `unit-dump`, compared exactly by tools/unitcmp.py:
**passed**.
- Every RHS value of every production in the 3,391 in-scope test programs (50,196 productions,
  305,425 results, including tests/rhslib and tests/rhsfuzz), evaluated with and without a
  synthetic agent state, with one random-number generator carried through each file: identical.
- Generated cases, 20 seeds: 60,000 random RHS productions (typed numeric trees and untyped
  trees over all functions), 60,000 preference sets (filters, `resolve` choosing first and last,
  OSK sets), 60,000 add/remove sequences on the index: identical.
- Phase 1 rechecked after the changes: 5,362 / 5,362 files parse identically.

Not covered yet: RHS behaviour inside full runs (tests/rhslib traces) needs the decision cycle and
is checked with phase 4's trace comparison.

Open issues: none new.
