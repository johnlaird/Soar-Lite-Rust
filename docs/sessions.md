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
