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
