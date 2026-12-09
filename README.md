# Soar-Lite-Rust

Soar-Lite is a Rust implementation of a subset of the Soar cognitive architecture, ported from the
Lean specification of Soar (cmcsoar, locked release 2026-11-14) and checked against both the Lean
executable (`soar-lean`) and Soar 9.6.6.

Status: phase 0 (setup). See [PLAN.md](PLAN.md) for scope, phases and acceptance checks.

## Scope in brief

Included: parser, working memory and preferences (no working-memory activation), all RHS functions,
matching and the Rete, the decision cycle, semantic memory (with its own activation), the full
user command set, an embedding API with Python bindings, and the SML protocol needed by the Soar
Java Debugger.

Excluded: episodic memory, reinforcement learning, working-memory activation, chunking, SVS.

## Layout

| Crate | Purpose |
|---|---|
| `crates/soar-core` | Kernel: symbols, working memory, preferences, matching, decision cycle, semantic memory |
| `crates/soar-cli` | Command-line shell and the full user command set |
| `crates/soar-sml` | SML wire protocol, events and XML trace for the Soar Java Debugger; embedding API |

## Reference inputs

See [docs/inputs.md](docs/inputs.md). Reference material is not committed; it is placed in
`reference/` (ignored by git) at the start of each session.

---
Built by Claude, supervised by John E. Laird.
