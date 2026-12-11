# Soar-Lite-Rust: plan

Approach: Claude ports the Lean specification in staged sessions under John Laird's supervision.
Each phase ends with an acceptance check; the next phase starts only after it passes.

## Scope

| Component | Source | Approx. size |
|---|---|---|
| Parser, core types, RNG (MT19937) | Lean: Syntax, Store, Graph, Rand, Parse | ~2,300 Lean lines |
| Working memory, preferences, all RHS functions (no WMA) | Lean: WmIx, Prefs, Rhs | ~1,500 |
| Matching and Rete | Lean: Match, JoinOrder, Rete | ~2,700 |
| Decision cycle (without RL, epmem, chunking, SVS, WMA) | Lean: Cycle | ~5,400 |
| Semantic memory, including its activation | Lean: SMem | ~1,200 |
| Command line, exploration, release | Lean: Main, Explore | ~750 |
| Full user command set | New, from the Soar manual and source | ~4,000–6,000 Rust lines |
| Embedding API and Python bindings | New | ~2,000–3,000 Rust lines |
| SML protocol, events and XML trace for the Soar Java Debugger | New, from the Soar source | 3–5 sessions |

Excluded from Soar-Lite: episodic memory, reinforcement learning, working-memory activation, chunking, SVS. They are added in Soar-Rust (phases 8–15 below).

## Assumptions

1. Semantic memory keeps its own base-level and spreading activation. It is held in memory, and
   can also be kept in a file between agents (`smem --set database file`, `path`, `append`), as
   in the Lean spec's `Store.lean` (decided by John, 2026-12-09).
2. Commands that enable excluded features (learning, rl, epmem, wma, svs) are parsed and give a
   warning, so existing agents still load.
3. Interface: an in-process Rust API modelled on SML's Kernel/Agent/WME calls, Python bindings,
   and the SML network protocol subset needed by the Soar Java Debugger.
4. Matching criterion: symbols and decision order must match exactly; numbers within a relative
   tolerance (initially 1e-9). Where a tolerance-sized difference flips a choice between
   near-equal values, the case is flagged for review rather than failed.

## Phases

| Phase | Work | Sessions | Acceptance check |
|---|---|---|---|
| 0. Setup | Workspace; differential tool with tolerances; Soar 9.6.6 configured with excluded features off; test suites sorted into in scope / out of scope; SML protocol and debugger event survey | 1 | In-scope tests run on soar-lean and Soar 9.6.6 with agreeing results; in-scope list approved |
| 1. Parser, types, RNG | Syntax, Store, Graph, Rand, Parse | 2 | All in-scope .soar files parse identically to soar-lean |
| 2. Working memory, preferences, RHS | WmIx, Prefs, Rhs (all RHS functions) | 2 | RHS function tests and unit traces match (passed 2026-12-09) |
| 3. Matching | Match, JoinOrder, Rete | 3–4 | Match sets match across the fuzz suites (passed 2026-12-09) |
| 4. Decision cycle | Cycle without excluded features | 3–4 | In-scope programs run without semantic memory (fuzz suites included) match soar-lean and Soar 9.6.6 (passed 2026-12-09, 1,695/1,695; agentlib and bwbook dropped by John: bwbook is RL, agentlib runs are not in the release) |
| 5. Semantic memory | SMem, smem commands, activation | 2–3 | smem and smem-activation suites match (passed 2026-12-09: every in-scope `--smem` set, 1,695/1,695, file-database programs included) |
| 6a. User commands | Full command set | 2–3 | Output matches Soar 9.6.6 in content on scripted sessions (passed 2026-12-10: 674/674 scripted commands; program runs 98/99, the other out of scope) |
| 6b. Embedding interface | Rust API, I/O links, events, Python bindings | 2–3 | Python driver runs Water Jug and one agent-world task as SML on Soar 9.6.6 does (passed 2026-12-10: Water Jug 15/15, grid world 60/60 identical) |
| 6c. Java debugger | SML wire protocol, events, XML trace | 3–5 | Java debugger connects, runs and steps an agent, shows the same trace, working memory and matches as with Soar 9.6.6 (passed 2026-12-10: debugger screenshots identical after the same clicks; SML sessions 345/345 messages; XML trace 97/99, the other two accepted; remote Python drivers identical) |
| 7. Speed and release | A new kernel copying Soar's C design (John, 2026-12-10: rete, working memory, slots, preference memory, link-count garbage collection, decider), with the current spec port kept as the test oracle; profiling, tuning, an efficient Rete replicating Soar's C implementation (rete.cpp: alpha/beta memories, hashing, unlinking, token lists) with the aim of matching Soar 9.6.6's speed, packaging, documentation | 2 | Benchmarks against Soar 9.6.6; the full trace-3 sweep (`PRE='trace 3' tools/runcmp.py`) matches Soar's firing and retraction order, including after init-soar; release tag (passed 2026-12-10: release agents 1.11x Soar's kernel time, geometric mean, all in-scope agents identical; trace-3 sweep 3,192/3,194 with and without init-soar, the other two RL and the accepted smem-order case; Linux and Windows releases; tag v0.0.1) |
| Total | | 21–29 | |

## Soar-Rust: the missing components (agreed with John, 2026-12-10)

Soar-Lite and Soar-Rust are one codebase. The new components are Cargo features of `soar-core`
(`rl`, `wma`, `epmem`, `chunking`, `svs`), chosen at compile time: Soar-Lite is built with all
of them off, so it has no run-time cost for them, and Soar-Rust with them on. Both products
come from the same release scripts, with their own names and version strings.

The Lean spec models all of these components (Soar/Cycle.lean for RL, Soar/WMA.lean,
Soar/EpMem.lean, Soar/Chunk.lean, Soar/SVS/), with test suites under its `tests/`. Each
component is ported into the Soar-style kernel following Soar 9.6.6's C, and is checked
against both soar-lean and Soar 9.6.6 with the existing differential tools. The test sets
that were out of scope for Soar-Lite become in scope as their component lands.

Standing checks at every phase: Soar-Lite built with every feature off gives the same output
as before on the whole check set (clicmp, kcmp, pfcmp, smlcmp, pycmp, xmlcmp, runcmp and the
trace-3 sweeps); Soar-Rust passes the same checks.

| Phase | Work | Acceptance check |
|---|---|---|
| 8. Product split | Cargo features; `soar-rust` product name, version and binaries; both builds in the release scripts and the check set | Soar-Lite unchanged on the whole check set; Soar-Rust with features on but unused identical to Soar-Lite (passed 2026-12-11: both builds clicmp 674/674, kcmp 3272, smlcmp dbg 305/305, pfcmp 0/5,560 differ, runcmp trace 3 98/99) |
| 9. Reinforcement learning | RL rules and values, Q-learning/SARSA, eligibility traces, GQ(lambda), hierarchical RL, templates, the `rl` command, exploration with numeric preferences | Spec RL sets (rl, rlfuzz, rlhier, rlsettings, rltemplates, rltests, rlvariants, bwbook) match soar-lean and Soar 9.6.6 at trace 3, RL value tables within 1e-9; RL release agents and the 8 RL family runs behave as in Soar (passed 2026-12-11: runcmp RL 151/151 vs Soar, rlleancmp 151/151 vs soar-lean, RL agents 5/5, RL families 8/8; Soar-Lite check set at baseline) |
| 10. Working-memory activation | Activation, decay, forgetting, the `wma` command, the smem and epmem options that use it | wma, wmadup, wmafuzz, realwma, smemwma sets match (passed 2026-12-11: every WMA program 429/429 at trace 3 apart from the order of two `trace --wma` activate lines (Soar orders by pointer; John accepted); activations printed 387/429, the rest only smem retrieval WME order, which John accepted as not needing to match exactly; Soar-Lite check set at baseline, RL 151/151) |
| 11. Episodic memory | Storage, cue matching, retrieval and queries, the file database, the `epmem` command | epfuzz, epfuzz2, epltichange, epsem, epsettings, epwma, realep sets match; epmem release agents behave as in Soar (passed 2026-12-11: all 1,419 epmem-related programs match Soar 9.6.6 at trace 3 apart from the accepted WMA activate-line order; the 25 two-agent file-database programs match (tools/epdbcmp.py); final working memory has the same contents everywhere, differing only in the timetag order of retrieved elements, which John accepted (no functional effect); count-epmem, epmem-tutorial, kb identical at trace 3) |
| 12. Evaluation | John's evaluation of Soar-Rust with RL, WMA and episodic memory (speed, memory, the families and release agents) | John's decision to go on |
| 13. Chunking | Soar 9.6.6's explanation-based chunking (identities, variablization, constraints, duplicate detection, the `chunk` command); the justification path switches to it in Soar-Rust | chunkall, chunkdeep, chunkdemo, chunkextra, chunkmem and the chunking families match, learned rules printed identically (passed 2026-12-11: chunk sets 151/152 at trace 3 and 151/152 with learned rules, justifications and stats printed (the one: a Soar harness artifact, matches alone); all 124 chunking family runs (chunk always, 2 episodes) behave as in Soar, kernel time 1.08x; RL/WMA/epmem rechecks and the Soar-Lite check set at baseline or better) |
| 14. Evaluation | John's evaluation after chunking | Skipped: John 2026-12-11 4:33 AM ET, "no need to pause for my evaluation, continue on" |
| 15. SVS | Scenes, SGEL, the scene graph and filters, as far as Thor-Soar needs them first | svs, svschunk, svsenv, svsextra, svsgen (svsfuzz where Soar's results do not depend on heap addresses) (passed 2026-12-11: trace 3 and all of working memory (`print -i`) match Soar 9.6.6 on svs 2/2, svschunk 1/1, svsextra 9/9, svsgen 40/40, svsfuzz 76/80, and after init-soar 51/51; svsenv 7/8 through the Python interface and through the soar-sml server; every difference left is a tie in `closest`/`smallest`/`largest` that SVS breaks by heap address (env_cmds matches when the tie order is flipped); the RL/WMA/epmem/chunk sets and the Soar-Lite check set unchanged) |
| 16. Tuning and release 0.0.2 | Benchmarks of the new components against Soar 9.6.6 and tuning of the gaps; load memory; the `chunk merge-justifications` setting (on by default; John 2026-12-11); product names and version 0.0.2 in `version` and `stats`; Linux and Windows archives of both products | Done 2026-12-11: chunking families 124/124 same as Soar, kernel time 0.90x, peak memory 1.18x (with merge-justifications on); BW-Op-Subgoal-RL load peak 195 to 50 MB (Soar 20); every check at its baseline; four 0.0.2 archives, the Windows ones tested by John |

### Follow-ups (John, 2026-12-11)

1. Documentation of Soar-Rust and 0.0.2 (this README and plan). Done.
2. Load speed: a symbol-interned syntax tree shared by the loader passes (BW-Op-Subgoal-RL
   loads in 0.45 s against Soar's 0.14 s; the world-lean libraries use 1.5x Soar's load CPU).
   First round done 2026-12-11 (BW-RL load -25% instructions, world-lean -5%); the rest of
   the gap is the loader's separate passes over the text.
3. Memory: chunking runs at 1.1–1.3x Soar; world-lean agents carry a few MB more than Soar.
   2026-12-11: a chunking leak fixed (explanation identities were never freed; one family run
   reached 171 MB against Soar's 31); families with chunking now 1.12x Soar.
4. SVS: the inspection paths other than `S.scene.sgel`, `svs_query`, then the viewer. Done
   2026-12-11 (tools/svscli/svsclicmp.py: identical to Soar 9.6.6).
5. `source` runs a file's commands in order, as Soar does (John, 2026-12-11: a `run` or
   `print` in a sourced file executes; rules after it load after it). Done 2026-12-11
   (tools/srccmp/srccmp.py: 20/20 cases identical to Soar 9.6.6).

Each follow-up keeps the standing checks at their baseline.

## Decisions needed from John

- Phase 0: approve the in-scope test list (approved 2026-12-09, file-database smem programs kept in).
- Phase 6a: confirm the command list, including legacy aliases (2026-12-09: John chose the full set — all 32 top-level commands of Soar 9.6.6 and every default alias in cli_Aliases.h; excluded-feature commands parse and warn, C++-internal ones such as `debug allocate` and rete-network files report unsupported).
- Phase 6b: choose the agent-world acceptance task (2026-12-10: John chose a small deterministic Python grid world, Eaters-like, written for the check; an Eaters port may follow in phase 7).
- Throughout: classify mismatches (Rust bug, soar-lean bug, or reproduced Soar 9.6.6 defect).

## Main risks

- Exact candidate and firing order (including the reverse-load-order rule) inside a fast Rete.
- The command set and SML protocol have no formal specification; details come from the Soar
  source.

## Estimates

| Item | Estimate |
|---|---|
| Supervision | 28–45 hours |
| Claude usage at API rates | ~$300–$750 expected; budget $500–$1,800 |
| Calendar time | 5–6 weeks at 1–2 sessions per working day |

---
Plan prepared 2026-12-09 by Claude, supervised by John E. Laird.
