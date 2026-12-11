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

## 2026-12-09 — session 4, phase 3 (matching)

Done:
- soar-core `matching`: bindings (`Binding`, letters, long-term-identifier marks), the tests
  (`RelOp.holdsL`, `STest.run`, `Pat.run`), the nested-loop matcher `matchConds` and its indexed
  form `matchCondsIx` (one function over `Wm::All` / `Wm::Ix`), negated conjunctions as trees
  (`NegNodes.tree`, `NegTree.holds`), the join order (`joinOrder`, with `moveRel` for cycles of
  relational tests), Soar's condition reorderer (`soarCondOrder`: simplify, cost-ordered choice
  with Soar 9.6.6's tie-breaks, restore of saved tests), and the condition helpers from
  Cycle.lean (`reteConds`, `reteAssign`, `usesLti`, `usesOrd`).
- soar-core `rete`: the model of Soar's Rete order (Rete.lean, function by function): alpha
  memories filled newest first, beta memories, MP nodes merged and split, negative nodes, CN and
  partner nodes, left and right unlinking and relinking, token trees removed leftmost leaf first,
  and the step records of each match (`live`, `gone`).
- Reference dumps: the loader and printers moved to tools/lean/SLCommon.lean (a `lean_lib`),
  shared by `parse-dump` and `unit-dump`; Rust printers in crates/soar-cli/src/dump.rs.

Acceptance check (PLAN.md phase 3: match sets match across the fuzz suites), as a differential
test of `unit-dump match PROG CASE` (tools/matchcmp.py): each program's rules with their join
order, Soar's order and the Rete's order, then its final working memory plus random elements,
with states, long-term links and letters, driven through a script of Rete additions, removals and
rule loading, dumping after each step every rule's matches (`matchConds` and `matchCondsIx`, with
bindings and elements) and the Rete's records: **passed**.
- All 3,391 in-scope programs with a working-memory file: identical (35,829 matches).
- The fuzz suites again with another seed, 40 extra elements and 6 rounds: 2,100/2,100 identical.
- Random rules (relational tests, disjunctions, negations, conjunctive negations nested three
  deep, `@` tests, acceptable-preference tests, multi-attributes) on random working memories
  (tools/matchfuzz.py): 2,300/2,300 programs identical (about 11,600 rules, 22,000 matches).
- Phases 1 and 2 rechecked after the refactoring: 5,362/5,362 files parse identically; unit
  comparison passes.

Not covered yet: the state-level glue (`St.matches` reading goals, letters and links from the
agent's state; `St.reteOrder` ordering new matches by the Rete's records) belongs to the decision
cycle and is checked by phase 4's traces. The matcher computes all matches from scratch as the
specification does; making it incremental is phase 7 work.

Open issues: none new.

## 2026-12-09 — session 5, phase 4 (decision cycle)

Done:
- soar-core `agent` (Cycle.lean without RL, episodic memory, WMA, chunking and SVS):
  - `mod.rs`: the state `St`, instantiations, preference records, goals, `St::init`.
  - `wm.rs`: working memory and links, `retag`, promotion (`relevel`), support, `instantiate`.
  - `prefmem.rs`: preference memory (`addPref`, `assertPrefs`, `desired`), backtracing.
  - `goals.rs`: goal removal, the slots' synchronisation (`sync`), garbage collection, the GDS check.
  - `matchglue.rs`: `St.matches`, the Rete's order (`reteSync`, `reteCache`, `curMatches`,
    `pending`, `reteOrder`), `placeGoals`, letters and long-term-identifier bindings.
  - `results.rs`: result sets, justifications, `addGds`.
  - `wmphase.rs`: the working-memory phase, Soar's order of its changes (`pushOrder`),
    `candOrder`, `creationKey`, `soarRetag`.
  - `elab.rs`: the right-hand-side context, `deep-copy`, `newInst`, firing, assertion,
    retraction, the waterfall test, `elabCycle`.
  - `decide.rs`: substates and impasses, the decision procedure, consistency checks,
    `determine`, the phases and the cycle.
- soar-core `explore` (Explore.lean) and Lean-exact `qsort` and `mergeSort` in `lean` (the
  specification sorts with both; `qsort` is not stable and `mergeSort` with a strict order is not
  either, so ties come out in their exact orders).
- `soar-lite` CLI (crates/soar-cli/src/bin/soar-lite.rs): soar-lean's options and output
  (`-d`, `--settings`, `--hints`, `--input`, `--trace-file`, `--wm-file`, `--all-wm`, `--wm`,
  `--watch`, `--no-rete`, `--check-match`).
- tools/run_inscope.sh takes `SKIP=REGEX` to leave out sets by their options.

Acceptance check (PLAN.md phase 4): every in-scope program of the sets that run without semantic
memory, three ways (Soar 9.6.6, soar-lean, soar-lite; `SKIP=smem tools/run_inscope.sh`):
**1,695 / 1,695 identical traces and working memory** (docs/phase4-results.txt; fuzz 300/300,
fuzz2 100/100, justfuzz 300/300, idorder/idattr/dupwme and their B sets 800/800, rhsfuzz,
explore, test, real, parser, rhslib, settings, input, mapdiff). About 10 minutes on 4 cores.
- Scope correction: `chunk enabled` turns chunking on (soar-lean's `chunkConfig` also takes
  `alw…`, `o`, `onl`, `exc…`); tools/scope.py now matches these and
  `mapdiff/chunk/chunkcfg_enabled` is out of scope (3,390 in scope).

Open issues:
- PLAN.md named agentlib and bwbook traces for phase 4. bwbook/world is wholly out of scope (its
  set runs with RL), and `tests/agentlib/runs` is not in the release zip. John chose to pass
  phase 4 on the in-scope programs (2026-12-09); the check in PLAN.md is reworded. **Phase 4
  passed.**
- The sets run with `--smem` (smemfuzz, ltifuzz, batchfuzz, dbfile, …) wait for phase 5;
  `St.smemPass` stops with "not yet ported" if semantic memory is enabled.
- The matcher still computes all matches from scratch each elaboration cycle (as the
  specification does); speed is phase 7.

## Session 6 — 2026-12-09 — phase 5 (semantic memory)

- `crates/soar-core/src/smem.rs` ports SMem.lean: the store and `LTM_to_DB` writing, base-level
  activation (naive, stable and incremental updates, inhibition, frequency), cue-based queries
  with libstdc++'s heap order, math queries, prohibits, spreading activation (trajectories,
  fingerprints, `spSync`), and the command-line operations (`smem --add/--remove/--query/--clear`,
  `reopen`).
- `crates/soar-core/src/store.rs` ports Store.lean (file-backed stores, soar-lean's token format).
- `crates/soar-core/src/agent/smem.rs` ports Cycle.lean's semantic-memory section: Soar's
  augmentation order, LTI links, store/retrieve/query commands, architectural instantiations
  for the results, `smemPass` with `noteLti`, and `spSync` after each working-memory phase.
  `St.withDelta` discards the slot marks, `aNext` and `everLinked` changes made inside a state's
  processing; the port restores them the same way.
- soar-lite: `--smem-file`, `--db-dir`, load-time smem settings and commands, `smem --backup`,
  and the store written back at the end.
- tools/run_inscope.sh: `OPTS=REGEX` (only sets whose options match) and `KEEP=DIR`.

Acceptance check (PLAN.md phase 5): every in-scope program of the sets run with `--smem`, three
ways (`OPTS=smem tools/run_inscope.sh`): **1,695 / 1,695 identical traces, working memory and
semantic stores** (docs/phase5-results.txt: smemfuzz 300, smemfuzz2 200, smembl 200, ltifuzz
200, ltifuzzB 200, batchfuzz/batchfuzz2 150 each, batchfuzz4s 100, smemspread 84, dbfile 42,
realsmem 37, smemextra 14, mapdiff/smem 6, smemcli 4, kerneldefects 4, smem 3, lti 1). No
results were within tolerance only: every number was identical. About 6 minutes on 4 cores.
The non-smem sets were re-run after the change: still 1,695 / 1,695.

Open issues:
- `smem_pass` clones the agent state when a command changes (to compute `noteLti`'s pre-pass
  sync); fine for now, a target for phase 7 (speed).
- Phase 5 passed. Next: phase 6a (user commands).

## Session 7 — 2026-12-09 — phase 6a (user commands), in progress

John chose the full command set with every default alias (excluded-feature commands parse and
warn; C++-internal ones report unsupported).

Done so far (all compared with Soar 9.6.6 through SML):
- `print` of productions as Soar rebuilds them from the rete (condition order, grouping,
  parser gensyms, NCC reorder, RHS order, flags, doc strings); `print -f/-n/-D/-u/-T/-c/-j/-a/-r`.
- `source` output: `*`/`#` markers, duplicate notices, parse errors with file and line (and
  the load stops there), parser and connectivity warnings, the messages of the file's other
  commands, `smem --add/--remove/--query` messages worked out on a copy of the store that
  follows the file.
- `run` output: write output (identifiers named as Soar names them, `(cmd …)` inside write runs
  the command), halt/interrupt/goal-depth messages and the run result line, max-elaborations
  warnings, `@` markers for smem stores, RHS function error messages.
- `decide` (all sub-commands), `init-soar`, `smem` (settings with Soar's checks, summary and
  help screens, live add/remove/query/history/clear/init/stats/timers/backup), `print @`,
  `soar` (settings, summary, help), `output` (settings, agent-logs, log, command-to-file),
  `sp`, `gp`, `alias`, `help` (pages generated from Soar's cli_help.cpp by
  tools/gen/gen_help.py), `cd/pwd/dirs/pushd/popd/ls`.

Checks:
- tools/clicmp.py (scripted sessions tools/cli/s01–s15): **226 / 226 commands match**.
- `SRC=1 tools/prodcmp.py` (source, `print -f`, `print -f -i` on every in-scope program):
  **3,388 / 3,390**; the 2 are information the Lean parser drops (`$` shorthand, `state` on a
  lone negated condition).
- tools/runcmp.py . 3 (source + run on 99 programs; run with stdin from /dev/null): **93 / 99**.

Open issues (to classify with John):
- St.rank (soar-lean) omits the integers 0..100 Soar creates at startup, which flips reorder
  tie-breaks; only printing uses the corrected rank.
- dupwme sets: soar-lean (and the port, which matches it) fires more rules than Soar 9.6.6 when
  duplicate WMEs meet max-elaborations (dw000: 4,159 vs 3,900 firings in 7 decisions);
  decisions and working memory match. Phase 4's traces never compared firings.
- soar-lean names identifiers made by RHS dot paths with the variable's letter (`_r1` → I);
  Soar uses the attribute's letter. Printing uses Soar's letters (`St.name_letters`); the
  spec's letters still order identifier comparisons.
- `(accept)` at end of input: Soar's write prints nothing, soar-lean writes the prompt.
- RL templates (ChunkingTests_RL_Variablization): Soar fires template instances; RL is excluded.
- Not yet done: run -e/-p/-o, trace levels 2–5, load/save sub-commands, excluded-feature
  commands' messages, stats details.

### 2026-12-09 (later), phase 6a: trace levels 2–5

John decided: trace levels 2–3 must match Soar line for line; level 4–5 lines (`=>WM:`, `<=WM:`,
`+`/`-` preferences) are compared as sets within each run of them (clicmp/runcmp `setrun`).
Later he decided that smem retrieval order need not match as long as it is functionally the
same and checked: `IDNORM=1` blanks identifiers inside those sets.

Done: `trace` levels and Soar's level messages (agent/trace.rs); phase headers, firing and
retraction lines, the waterfall, consistency and GDS messages, `=>WM`/`<=WM` lines, preference
lines (smem results as `|Memory System Recall|`, `ALREADY SUPPORTED ON TOP LEVEL`, o-reject
clones Soar never adds), Soar's nil-goal retraction cycle (stats and trace only, including the
removals Soar makes in it), justification names (`justify1`, `justify3`, …: Soar's counter
moves twice per name), `smem --query`/`--remove` side effects on identifier names, `L` letters
for smem-made identifiers, `D` and the original's letter for deep-copy, goal-depth message
order. Fixed: `smem --set` applied activation-mode after spreading (spreading was lost).

Checks:
- tools/clicmp.py (s01–s16): **247 / 247**.
- `PRE='trace 3' tools/runcmp.py . 3 </dev/null`: **93 / 99** (the known findings below).
- `PRE='trace 5'`: 78 / 99; with `IDNORM=1`: **89 / 99**.
- `OPTS=smem tools/run_inscope.sh`: 1,695 / 1,695 (no regression).

Open findings:
- smem retrieval order: Soar orders a retrieval by SQLite symbol hash ids, assigned while
  walking a `std::map` keyed by `Symbol*` (memory-pool addresses). Names of retrieved and
  derived identifiers and the timetags of retrieved elements differ; John accepted this.
- dc3_smem_linkleak: Soar builds an intermediate justification at each level a result passes
  through (justify1 at level 2, justify3 at the top); soar-lean builds one.
- Still not done: run -e/-p/-o, trace flags (-p, -w, …) and summary screen, init-soar WM lines
  at trace ≥ 4, load/save, excluded-feature messages, stats details.

### 2026-12-09/10, phase 6a: remaining commands

Done since the trace-level entry:
- `run -e/-p/-o` (phase stepping, Soar's decision and output counting, per-step WM statistics);
  SML's `RunScheduledAgents` counts a decision-run one short when it starts past the stop phase.
- `trace` options, settings screen and firing detail (`-t`, `--fullwmes`); init-soar lists the
  new top state at trace ≥ 4; preference trace in Soar's order.
- load/save, `save agent`, `smem --export`, excluded-feature screens, stats options, debug and
  visualize.
- `wm watch` filters (all applicable filters must pass; `*` wildcard), `wm` help and errors.
- `production` sub-commands: summary, matches (`-t`/`-w`, partial-match counts via the rete
  `emerging` walk), firing-counts and memory-usage (libstdc++ `std::sort` emulated, since tie
  order follows it), excise (all type options), optimize-attribute (per-rule snapshot, so it
  only affects rules loaded later), break, watch (pwatch traces firings and retractions),
  find (`-l`/`-r`/`-s`/`-c`, Soar's greedy binding match over the reconstructed conditions).
  Options are first checked against the union table, as Soar does, so `--enable`/`--disable`
  are rejected and `production -x` prints the summary.
- `:interrupt` and `production break`: a new match prints Soar's match-time interrupt message
  and stops at the end of the phase. soar-lean marks this NOT MODELED; Rust adds it in the CLI.

New scripted sessions: s24–s32 (production break/matches/summary/interrupt runs), s33 (wm
watch), s34 (production find/watch/excise/optimize-attribute/option errors).

Soar 9.6.6 defects found (not reproduced):
- `wm watch` filters on identifiers keep a freed `Symbol*`; after init-soar Soar prints the
  filter with a reused symbol (`I1`) and garbage timetags in init-soar's `=>WM` lines.
- Retraction trace prints timetags of freed WMEs in some cases.
- `production find --rhs` searches the LHS; `-s` without `-l` searches nothing.
- `wm watch -R` lists filters incorrectly; `load library` with no arguments segfaults.
- `smem --export` order follows pointer order.

Known gaps: `optimize-attribute` inside a file uses the spec's prescan; a second sourced file's
multi-attributes are ignored; re-sourcing a rule of the same name keeps the old Net structure.

Checks (2026-12-10):
- tools/clicmp.py, all scripted sessions s01–s34: **646 / 646** commands match Soar 9.6.6.
- `tools/runcmp.py . 3 </dev/null`: **93 / 99**; `PRE='trace 3'`: **93 / 99**;
  `IDNORM=1 PRE='trace 5'`: **89 / 99**. Same programs as before, no regressions: dupwme
  (dw000/dw001/dwB000 firing counts; dw002/dwB002 at trace 5), testDollarSyntax (RHS dot-path
  identifier letters), accept (prompt), ChunkingTests_RL_Variablization (RL templates),
  dc3_smem_linkleak and status-removal-uaf at trace 5.
- `OPTS=smem tools/run_inscope.sh`: 1,695 / 1,695 (no regression).

Waiting on John: classification of the six runcmp mismatches, then phase 6a passes.

### 2026-12-10, phase 6a: classifying run-output mismatches with John

1. dupwme extra firings — **soar-lean bug, fixed in Rust** (John). `reteMatchOf` lets a `state`
   test take either the architecture's `(S ^type state)` or a rule-made copy, so one Rete token
   gives two instantiations with the same bindings and both fire (dw000: 4,159 firings vs Soar's
   3,900). Soar's `state` tests the identifier: one token, one firing. Rust now keeps one match
   per bindings for a token, the one using the architecture's element (`rete_cache`). The
   rete-off matcher (`--no-rete`/`check_match`) still follows the spec.
   After: runcmp 96/99 (trace 1 and 3), IDNORM trace 5 91/99; run_inscope 1,695/1,695.
   Remaining trace-5 dupwme diffs are Soar printing freed WMEs' timetags (`<=WM: 15`).
   Also fixed (Rust bug): `write` output, kernel warnings and smem `@` markers now print at
   trace 0, as Soar prints them unconditionally (session s35).
2. `$` / `$$` — **soar-lean bug, modelled in Rust** (John: "Model $$ fully"). In Soar 9.6.6 `$$ x`
   is a Rete test (`RELATIONAL_CONSTANT_MATCH_TEST`: the value is `x` and is not an
   identifier) and `$ x` is `{ x $$ x }`; soar-lean reads both as `x`. Rust adds
   `RelOp::ConstMatch` (parse, matching, Rete, printing `$ x` / `$$ x`). Effects: rules
   differing only by `$$` are no longer duplicates; `^v $ <x>` no longer matches identifiers;
   `{ $$ foo <x> }` keeps `<x>`. Not reproduced (Soar defects): `{ $$ <y> > 2 }` with `<y>` bound
   elsewhere is an internal error in Soar; a lone `$$ <z>` leaves the field untested and prints a
   made-up variable (Rust reads it as `$ <z>`); a `|...|` string later in a rule after `$` broke
   Soar's sp in one probe. parsecmp: 3,432/3,433 (testDollarSyntax differs by design).
   Also: `sp` rejects a rule name that lexes as an identifier (`m1`), as Soar does.
   Checks: clicmp s01–s36 674/674; runcmp 97/99 (trace 1, 3), IDNORM trace 5 92/99;
   run_inscope 1,695/1,695.
3. accept — **soar-lean bug, fixed in Rust** (John). Soar's `instantiate_rhs_value` does not
   call a function when an argument has no value, so `(write |read: | (accept) (crlf))` prints
   nothing at end of input; soar-lean prints the other arguments. Rust drops the write (its
   arguments are still evaluated). runcmp 98/99 (trace 1, 3), IDNORM trace 5 93/99;
   run_inscope 1,695/1,695; clicmp 674/674.
4. ChunkingTests_RL_Variablization — **out of scope (RL)** (John). Soar fires `:template`
   rules and adds the RL rules they make even with RL off; templates are RL, excluded.
5. Trace-5 timetags in dupwme dw002/dwB000/dwB002 and status-removal-uaf — **accepted**
   (John): Soar numbers a batch of new elements in an order of its own (already accepted for
   the set comparison), which shows when one element of a batch is removed later. runcmp now
   names a timetag by the element it was given to (`ttmap`). IDNORM trace 5: 97/99.
6. dc3_smem_linkleak — **soar-lean simplification, not ported** (John). Soar justifies a
   justification whose goal is still below the results' level again (bottom-up,
   `learn_rule_from_instance`), one per level; soar-lean makes only the top one. The extra one
   is a second support that adds nothing except in a rare case (a level-2 condition that is
   o-supported or architectural while the level-1 element backtraced through it changes).
   Only a trace-5 preference line differs.

**Phase 6a passed (2026-12-10).** Final checks: clicmp s01–s36 674/674; runcmp 98/99 at trace
1 and 3 (RL_Variablization, out of scope); IDNORM trace 5 97/99 (plus dc3_smem_linkleak);
run_inscope 1,695/1,695; parsecmp 3,432/3,433 (testDollarSyntax, by design).
Rust departures from soar-lean: one firing per Rete token; `$$` constant-match test; `write`
skipped when an argument has no value; `:interrupt`/production break; trace-0 writes.

### 2026-12-10, phase 6b: embedding interface

John chose the agent-world task: a small deterministic Python grid world written for the check
(an Eaters port may follow in phase 7).

Done:
- `soar_core::embed`: `Agent` (Rust API) over the command-driven agent and the state shared
  with the host (`Io`). Input follows `AgentSML`: buffered and made at the next input phase in
  the client's order, timetags given then, new identifiers named by the attribute's first
  letter (`S` → `I`, as `make_new_identifier` prohibits `S`), updates as remove + add, input
  structures cut off from the top state removed (and traced) at the input phase, the input's
  `=>WM`/`<=WM` lines traced in the input phase. Output: the output link read after each
  output phase; commands = identifiers just added on the output link, cleared after each apply
  phase (SML's automatic change tracking). Update event after every output phase.
  `execute_parts`: `run`'s trace goes to the print event, every other command's output is its
  result (as Soar's `ExecuteCommandLine`).
- crates/soar-py (pyo3, `_soarlite`) and python/soarlite/sml.py with SML's Python names
  (Kernel, Agent, Identifier, WMElement, event ids, callback signatures); tools/build_py.sh.
- tools/py: kernelsel.py (KERNEL=soar|rust), pycmp.py (compare transcripts, WM lines as sets via
  tools/tracenorm.py, now shared with runcmp), waterjug.py, gridworld/ (gridworld.py, eater.soar).
- Test: crates/soar-core/tests/embed.rs.

Checks: Water Jug (simple, look-ahead, hierarchy; chunking off, as it is out of scope), 5 seeds
each: 15/15 identical. Grid world, 10 seeds × sizes 7 and 10 × trace 1, 3, 5: 60/60 identical
(trace 5 with WM lines as sets). Phase 6a checks unchanged (clicmp 674/674, runcmp 98/99,
IDNORM trace 5 97/99, run_inscope 1,695/1,695).

**Phase 6b passed (2026-12-10).**

Not provided (noted in python/README.md): remote connections/threads, XML events, run events
other than the update event, production events, client input kept across init-soar.

### 2026-12-10, phase 6c: SML wire protocol and the Java debugger

Done:
- XML trace (`soar_core::xml`, the trace's XML parts beside its text): phases, firings and
  retractions with their matched elements, WM changes, preferences, decisions and states,
  `write` output, warnings, messages; flushed where Soar flushes it (after each output phase
  before its END line, at the end of a run, at init-soar). `soar-lite --xml FILE` writes it.
- `soar-sml` (crates/soar-sml): a kernel server clients reach over a socket as they reach
  `Kernel::CreateKernelInNewThread(port)`: framing, nested calls while waiting for an event's
  ack, agent/system/run/update/print/XML/output events, input (client identifiers and tags),
  the output link (TC order, adds and removes), cmdline (raw and structured results),
  init-soar events and `output_init`, stop-phase property event, get_run_state,
  get_all_output, last run result, the small kernel queries.
- Run scheduling as `RunScheduler`: interrupt-check every N steps, after-all-output-phases
  after each scheduler step (after the run's end for runs by phases, elaborations or outputs).
- CLI fixes the replays found: `step` (`run -d` with no count) runs one decision, run takes
  the long option names (`--self`, …), each run counts nil output cycles afresh (`run -o`),
  `print`/`preferences` take context variables (`<s> <o> <ss> <so> <sss> <sso> <ts> <to>`),
  `preferences --names/--timetags/--wmes` (and `-N` means names), a fresh agent's print column
  (18, so the first wide print wraps as Soar's does; sourcing leaves it), stats before the
  first run count the top state's elements, `print S99` says "There is no identifier S99.",
  `learn --off`/`chunk never` print Soar's messages.

Checks: xmlcmp (IDNORM, trace 5, 3 per set) 95/99 before the fixes, the rest accepted
(RL template, per-level justifications) or fixed; smlcmp w5 16/16, dbg 305/305, misc 16/16,
nonraw 8/8; the Java debugger against both servers with the same clicks gives pixel-identical
screenshots (tools/sml/dbgshot.sh); remote Python drivers through soar-sml
(tools/sml/remotecmp.py: the same driver against a Soar 9.6.6 kernel server and against
soar-sml) gridworld size 8, 60 steps, seeds 1–4 × trace 1/3/5: every completed run identical
(the loop reached its time limit in seed 4; remote runs are bound by the client's round trips).
Phase 6a checks unchanged: clicmp 674/674, runcmp 98/99, trace 3 98/99.

Open findings:
- Firing order after init-soar that follows a run of 2+ decisions differs from Soar 9.6.6
  (Soar's order after such an init-soar differs from its own fresh order; soar-lean rebuilds
  the Rete at init-soar). Decisions and working memory are the same. Asked John to classify.
- Structured (non-raw) results carry Soar's XML objects for print, print --stack, matches and
  soar stop-phase; other commands send their text as the message (production XML is not made).
- Earlier note: with 100 decisions instead of the 3-per-set sample, IDNORM trace 5 runcmp shows
  6 mismatches in 'real$|rhslib' (blocks-world look-ahead and operator subgoaling, eight puzzle,
  water jug, rhslib review/strings); the XML trace mismatches the same ones. To classify.

#### Full trace-3 sweep (every in-scope program with a decision count, not 3 per set)

`PRE='trace 3' tools/runcmp.py SETS 100000` in three shards: 3,103 / 3,194 at first. Rust bugs
found and fixed:
- `wait-snc`: Soar prints the waiting top state's decision line (`2: ==>S: S1 `,
  `print_lowest_slot_in_context_stack`); soar-lean logs nothing there (trace only; the decision
  log for the Lean comparison is unchanged).
- `(write (cmd print …))`: Soar runs the command during the firing, before working memory
  changes; Rust ran it when the trace was printed. A `print` inside `cmd` now sees the state
  as it was at the firing (a snapshot, `St.cmd_snaps`); identifiers are passed by their names.
- `print` shows an identifier's long-term link (`F2 (@2)`), as Soar's
  `neatly_print_wme_augmentation_of_id` does.
- smem settings set from a file: the CLI re-derived the store's settings in an order where
  `spreading on` came before the spreading parameters (which then cannot change) and wrote
  reals as `1e-2`, which the settings reader does not take; spreading ran with the defaults.
  (soar-lean's own loader was right; only the CLI path was wrong.)

Diagnosis aid: `FIRESET=1` (tracenorm) compares each elaboration's firings and retractions as a
set. With it, what remains besides the known cases is firing/retraction order within an
elaboration (dupwme, smemfuzz2, eight puzzle, blocks world look-ahead).

John (2026-12-10): the firing/retraction order within an elaboration and the firing order after
init-soar are **to match Soar, in phase 7** with an efficient Rete replicating Soar's (Soar keeps
its Rete across init-soar; within-elaboration order follows the order working-memory changes
reach the Rete). PLAN.md phase 7 check updated.

Still to classify with John:
- (decided) RHS messages: John chose to print them like Soar. Rust now prints, at firing time,
  the messages of Soar 9.6.6's right-hand-side functions (rhs_functions_math.cpp,
  rhs_functions.cpp: wrong argument types, division by zero, bad `int`/`float` strings,
  `compute-dice-probability` predicates, `capitalize-symbol`/`trim`, …) and runs `(log N …)` and
  `(trace N …)` actions (agent-log channels, trace settings, their channel errors) and the
  arguments of `count`/`wait`. soar-lean evaluates none of this (`St.out` is unchanged, so the
  Lean comparison is not affected). Probe (/tmp/probe kind, tools: runcmp rhslib) matches Soar;
  `select-point-closest-to-vector`'s per-point messages are left out, since the 9.6.6 release
  printed none of them in probes although its source has them. rhslib 9/9 at trace 3.
- Parser differences seen while probing (not in the in-scope tests, to look at later): Soar's
  `source` rejects a production named like an identifier (`t1`) and a value function used as a
  stand-alone action (`(+ 1 2)`); soar-lean and Rust accept both.
- testNegQuery: in a long-lived kernel Soar names an operator O4 where a fresh kernel names it
  O7 (smem retrieval order, accepted category); matches when run alone.
- BW OperatorSubgoaling: one REMOVING line's timetag (146 vs 143); BW LookAhead: justification
  numbers (per-level justifications, accepted).

Checks after these changes (2026-12-10): clicmp 674/674; runcmp . 3 98/99 (trace 1 and 3);
IDNORM trace 5 97/99; xmlcmp 97/99; smlcmp w5 16/16, dbg 305/305, misc 16/16, nonraw 8/8;
run_inscope 1,695/1,695 (no smem) and 1,695/1,695 (smem); full trace-3 sweep 3,112/3,194
before the RHS-message change (remaining: firing/retraction order, which John moved to phase 7;
RL template; testNegQuery in a long-lived kernel; per-level justification numbers; one
retraction timetag in blocks-world operator subgoaling).

**Phase 6c passed (2026-12-10).** Next: phase 7 (an efficient Rete replicating Soar's C implementation, benchmarks, release).

## 2026-12-10 — Phase 7, M1 (new kernel: symbols, WM arena, Rete)

John chose to rewrite the kernel Soar-style (docs/kernel-design.md). M1 adds
`soar_core::kernel` (`fx`, `list`, `sym`, `wmem`, `rete`): interned `u32` symbols, a WME arena,
and the Rete from rete.cpp over arenas and index lists with Soar's insertion points (alpha
memories in table order, per-(alpha memory, id) right-memory buckets and per-(node, referent)
token buckets with head insertion, left/right unlinking, MP/CN/CN-partner nodes).

Check (`unit-dump kmatch`, `KERNEL=1` for matchcmp/matchfuzz): the new Rete against the Rete
model (`crate::rete`, itself checked against Lean) — same live and removed matches with the same
step numbers, same node, alpha-memory and token counts after every step.
`KERNEL=1 tools/matchcmp.py` 3,390/3,390 (also `--seed 7 --rounds 6 --extra 30`);
`KERNEL=1 tools/matchfuzz.py 500 S` for S = 1, 2, 3: 500/500 each. **M1 passed.** Next: M2.

## 2026-12-10 — Phase 7, M2 (new kernel: decision cycle)

`soar_core::kernel` gains `core`, `wm`, `ms`, `inst`, `hooks`, `decide`, `consistency`, `cycle`
and `ebc`: ports of Soar's decide.cpp, consistency.cpp, instantiation.cpp, preference/slot/working
memory code, run loop and io link, the p-node match-set-change code from rete.cpp, and
justifications (EBC with learning off: backtrace, grounds, negations, goal tests, `justify{N}`,
duplicate excise). Also from Soar: `reorder_action_list` (RHS actions run in Soar's order, which
sets new identifiers' levels and so their garbage collection), `deep-copy` (rhs_functions.cpp and
`add_deep_copy_prefs_to_inst`), identifier ordering tests by name letter then number, and the
`(interrupt)` command. In spec-compatible mode identifiers keep the specification's numbers
(states take eight in a row; a firing's deep-copy copies are numbered first, breadth first).
`soar-lite` runs the new kernel with `SOAR_KERNEL=new` (`KTRACE=1` prints firings/retractions).

Check: `run_inscope.sh` with `SOAR_RUST` (records `NAME.rargs`), then `tools/kcmp.py`: all 1,695
in-scope programs without semantic memory give the same decision trace and working memory as
soar-lean (about 4 s on 4 cores for all of them; the spec port takes about 10 min). M1 re-check
`KERNEL=1 tools/matchcmp.py` 3,390/3,390. **M2 passed.** Next: M3 (semantic memory on the kernel).

## 2026-12-10 — Phase 7, M3 (new kernel: semantic memory)

`kernel::smem` ports Soar's `respond_to_cmd` (commands found from the command identifier's
elements, new-cue test by timetag and count per store-only pass, `clear_result`), the two
architectural instantiations of a result (status elements kept for `clear_result`, retrieved
structure), `install_memory`, `process_query`, `STM_to_LTM` and `link-stm-to-ltm` over the
existing store and query engine (`crate::smem`, which models Soar's SQL queries). Spreading
uses the engine's `sp_sync` after each pass, as soar-lean does. `spec_compat` (set by the
`soar-lite` file runner) adds a memory's elements in the store's insertion order as soar-lean
does; otherwise Soar's `web_expand` row order. kcmp now clears the stores before the pre-run.

Check: `OPTS=smem run_inscope.sh` with `SOAR_RUST` (records), then `tools/kcmp.py` on those
sets: 1,577/1,695 exact and 1,695/1,695 with `NORM=1`. The 118 differ only in identifier
numbers that come from the order rules fire within an elaboration after a retrieval (the
smem-order category John accepted on 2026-12-09: functionally the same). The 1,695
non-smem programs still match exactly (kcmp on all sets: 3,272/3,390). **M3 passed.**
Next: M4 (CLI, SML, embedding on the new kernel).

## 2026-12-10 (phase 7 M4 finish + families benchmark)
- M4: run sweeps on the kernel default/trace 3/IDNORM trace 5 all 98/99 (RL program only); clicmp 674/674; kcmp 3272/3390 exact, 3390 NORM.
- Memory: freed retracted justifications' Rete nodes, alpha memories (refcounted), rules; Python DestroyAgent frees agents; print XML not kept outside SML.
- Families benchmark (John's request): 68 variants x original/world-lean, run2.py seeds 1-3, chunk never. 117/126 same behaviour (rest RL, one within-elaboration retraction order case in mac-look-ahead world-lean). Kernel time Rust/Soar geo-mean 1.35. Report docs/bench-families-2026-12-10.md, raw tools/bench/results-families-2026-12-10.jsonl.
- Open: identifier/symbol GC (long runs grow), malloc-heavy hot paths, slow CLI load path (M6); within-elaboration order (M5).

## 2026-12-10 (phase 7 M5: firing and retraction order)
Found with an instrumented Soar 9.6.6 build (alpha-memory visit order, right relink/unlink
events, retractions with the element that caused them) on mac-look-ahead world-lean seed 2:
1. The CLI built each rule's Rete in the spec's condition order. Now `Agent::soar_net_order`
   uses Soar's reorderer with Soar's symbol ranks, reorders the inside of each conjunctive
   negation as `reorder_condition_list` does, and turns `(state <s> ...)` inside one into a
   goal test (soar-lean kept a `^type state` condition). Also per-rule multi-attributes
   (`production optimize-attribute` applies to rules loaded after it) and the LTI cost path.
2. Alpha memories keyed on a constant identifier (Soar's 8 tables): justifications no longer
   share (and reorder) the general memories.
3. Operator selection knowledge (Soar 9.6.6 `chunk add-osk` is on by default): slots keep
   OSK prefs in `run_preference_semantics`, instantiations copy them (`copy_OSK`, proposal
   OSK), justifications backtrace through them, so they retract when that knowledge goes.
mac-look-ahead seed 2 now fires 1,883,657 rules like Soar (was +2); its trace-3 tail matches.
Checks: clicmp 674/674; kcmp 3272 exact / 3390 NORM; runcmp trace 3, IDNORM trace 5, and
init-soar + rerun at trace 3: 98/99 each (RL program only). Commit 01d46eb.
Debug env (Rust and /tmp/soarsrc Soar build): KMSC=DC, DBGTT=tt, DBGAM, KORD=prod.
- Full trace-3 sweep (`PRE='trace 3' tools/runcmp.py . 100000`): 3,190/3,194, then two fixed:
  the kernel now prints RHS function error messages (`soar_fn_msg`, rhslib review), and
  module-WME protection is off as in the 9.6.6 release binary (checked through SML: a rule's
  `^epmem`/`^smem`/`^reward-link` preference replaces the architectural element on the top
  state and on substates; the 2b8dae987 source and soar-lean protect them, so spec_compat
  keeps the protection). This closes the old BW OperatorSubgoaling timetag (146 vs 143).
  Left: RL template (out of scope) and testNegQuery in a long-lived kernel (accepted).
- Families rerun (tools/bench/results-families-2026-12-10-m5.jsonl): 118/126 same; the 8
  differences are all RL variants (blocks-world-rl/-hrl, water-jug-rl, left-right). Kernel
  time Rust/Soar geo-mean 1.39 (run alongside the sweep, so timings are noisy).

## 2026-12-10 (M5 continued: release agents, init-soar sweep)
- Full init-soar sweep (PRE='trace 3' CMDS='init-soar;run 50'): 3,191/3,194. Diffs: RL_Variablization (RL), testNegQuery (accepted smem order), smemcli/remove2 (Soar prints "1 identifiers still exist. Forcing deletion." on init-soar: Soar id refcount leak; model with id refcounts in M6).
- New tools/bench/agentscmp.py + release-agents.txt: 36 agents in the 9.6.6 release Agents/ folder, trace 3 at 5000 DCs vs release CLI. All in-scope agents same; differences only in RL (BW-Op-Subgoal-RL, rl-unit) and epmem agents (count-epmem, epmem-tutorial, kb). CLI-path kernel time 2-3x Soar (M6).
- parse_file made linear (BW-RL 5,131 rules: load 28 s -> 13 s; still M6 work). parsecmp 3432/3433 (the $$ const-match difference John classified), clicmp 674/674, kcmp 3272/3390 exact (unchanged).

## 2026-12-10 (M6 tuning, part 1)
- CLI run path: output-link check walks the output-link closure (was all of WM per output phase); no RNG reseed per RHS call; alloc-free link walks; justification conditions moved not cloned; mimalloc v2 (no THP). water-jug-look-ahead 5000 DCs kernel ~0.42 s vs Soar ~0.37-0.47 s.
- Loading: linear duplicate checks (parse_file, source), compiled condition reorder (KORDCHK=1 checks against order_ref), parse cache per load, kprod via Rete name index (KPRODCHK=1). BW-RL 5,131 rules: 28 s -> 0.98 s (Soar ~0.25 s). print -f/-i + run 20 identical to the previous binary on 5,341 programs.
- SML regressions from M4 found by smlcmp (never rerun in M4): XML trace flush before after-all-output-phases (kernel Ev::XFlush), preferences --names, stats msec columns fixed 3 decimals. smlcmp 16/305/16/8 all match again; xmlcmp IDNORM sample 98/99.
- XML trace not built without a listener (XmlTrace.off).
- kernel::idgc frees unreferenced identifiers (KIDGC=0 off, KIDGC=stress every input phase). water-jug-look-ahead peak 41 -> 21 MB (Soar 17). Stress sweeps: trace 3 3,391/3,394, init-soar 3,390/3,394 (known three).
- Open: load still ~4x Soar on huge rule sets (spec AST with String variables, three passes); remove2 leak message needs Soar-style refcounts.

### 2026-12-10 — Phase 7 M6: symbol freeing (commit 447c305)
- mac-look-ahead world-lean outlier (164k DCs, 2.6x Soar time, 2.9x memory) came from the symbol table growing without bound: freed identifier entries never reused, justification names interned forever, make-constant-symbol strings never freed, and the RHS `made` list growing (quadratic).
- Fix: GC (kernel::idgc) now also frees unreferenced constants above `SymTab::base`; freed handles are reused; justifications get no interned name (`str_constant_in_use` checks `prod_ix`); kernel clears `RState.made` per call.
- 43,413 DCs: 36.7 s / 85 MB -> 24.1 s / 67 MB (Soar 31.9 s / 50 MB). Families rerun: mac-look-ahead world-lean 113 s / 74.5 MB vs Soar 128 s / 54.5 MB; geo-mean kernel time original 0.76, world-lean 0.90; 118/126 same (RL only).
- Checks at baseline: clicmp 674/674, kcmp 3272 (NORM 3390/3390), parsecmp 3432/3433, smlcmp all, pycmp SAME, xmlcmp 98/99, runcmp trace 3 98/99; KIDGC=stress sweeps trace 3 3192/3194, init-soar 3191/3194.
- Open: world-lean Python process baseline ~49 MB vs Soar ~26 MB and load CPU 2.5x; remove2 leak message; huge-ruleset load ~4x Soar.
- Load memory (follow-up commit): kernel `Prod` no longer keeps `src`/`conds` copies (CLI looks rules up in `pm`), parse cache keyed by String, per-rule multi-attribute lists shared (`St.pmulti` values are Arc), built rules moved into `pm`. water-jug world-lean Python process 48 -> 39 MB (Soar 27), CLI load 33 -> 24 MB. pfcmp (print -f, print -f -i, run 20) vs previous binary on 5,560 programs (+ all family variants): 0 differ. Regression set at baseline. Load time still ~2x Soar: parse runs in loader, session::build and the source-output pass; a single-pass loader is the next step.
- Load time (next commit): loader hands its parsed rules to `session::build_with` (no second parse), config scanners skip lines whose first word cannot match, `symbol_order` dedups as it goes (Fx set), debug env switches read once. CLI load of water-jug world-lean 87 -> 76 ms; Python `source` ~85 -> ~70 ms vs Soar ~18 ms. Remaining cost is spread thin (parse ~25%, ordering ~20%, Rete build ~20%, config scans, source output); a 4x gain needs one tokenization shared by all passes.
- init-soar leak message (next commit): Soar's `smem --remove` takes an instance of each `@` value (`get_current_iSTI_for_LTI`) and never releases it, so `init-soar` prints "N identifiers still exist.  Forcing deletion." (found with instrumented Soar: leaked L5 = @p in smemcli/remove2). Kernel keeps `smem_leaked` (LTIs), `remove_leaks` also counts the `L` identifiers made (install instances unless a leaked one exists, value instances). init-soar sweep on smem sets 62/63 (testNegQuery only), clicmp 674/674. Not modelled: a later retrieval of a leaked LTI reuses the leaked identifier's name in Soar (no test does this).

### 2026-12-10 (night) — M6: load path round 2, Windows debugger release
- Load path (957bd3a, 2c44672, 627dc14, then the tokenizer and parser commits): Fx maps in condition ordering, retest classes built once per rule, rete conditions and condition ordering take their input (no AST copies), Rete build borrows variable names, conditions move into the Rete's form, parse cache entries move out on the second parse and are keyed by the block's characters, operator tokens are static, the tokenizer hands out borrowed token texts (symbol order builds no token strings), the parser takes tokens instead of copying them, brace_scan copies runs (unit test vs the old scan). Instructions per CLI load of water-jug world-lean (879 rules) 704M -> 492M; CLI load ~87 -> ~50 ms; Python `source` 70 -> 46 ms (Soar 15.5 ms). LOADPROF=1 prints phase times (load ~18 ms, build 6, multi 2, kadd 17, output 7).
- Checks: /tmp/pfcmp2-style print -f / print -f -i / run 20 on 5,560 programs (in-scope, release Agents, all family variants) identical to the previous binary after each step; parsecmp 3432/3433; clicmp 674/674; kcmp 3272 (NORM 3390); smlcmp 16/305/16/8; pycmp gridworld and waterjug SAME; xmlcmp IDNORM 98/99; runcmp trace 3 98/99; KIDGC=stress sweeps trace 3 and init-soar both 3,192/3,194 (RL_Variablization, testNegQuery).
- Windows release (fa509ec): tools/release/build-win.sh cross-builds soar-sml.exe and soar-lite.exe (x86_64-pc-windows-gnu, mingw-w64) and zips them with SoarLiteDebugger.bat (Soar's setup.bat, soar-sml on port 12121 with agent soar1, then the 9.6.6 Java Debugger with -remote) and README.txt. Windows paths in source/pushd/cd (drive letters, backslashes; cfg(windows) only). soar-lite with no arguments, --cli or -s FILE is an interactive prompt. Not run on Windows here (wine crashes in the container); CRLF sources checked on Linux (same output).
- Open: load still ~3x Soar; the rest is spread over the String-based AST (parse ~30%, ordering ~20%, Rete build ~7%, symbol order ~7%, source output ~10%). Next: share one tokenization between the passes, then a symbol-interned AST.

### 2026-12-10 (evening) — Phase 7 M6 end: run-time gap, loader round 3, release 0.0.1. PHASE 7 PASSED
- John chose the order: close the run-time gap on the release agents, then loader round 3, then docs, Linux build and the v0.0.1 tag.
- Stats header (John): `stats` prints "Soar-Lite (Rust) 0.0.1 on HOST at <ctime> UTC", the `soar` summary banner and help header use Soar-Lite's version; comparers skip these lines. SML protocol version stays 9.6.50. John ran the Windows zip with the Java Debugger: works.
- Run path (279b23e): tokens and right-memory entries in fixed 2^14-bucket tables like Soar's left_ht/right_ht (was a hash map keyed by (node, referent)); equality join tests inline; branch-free WME field access; list links and node/alpha-memory tables indexed without bounds checks (debug_assert in debug builds); fewer copies when instantiations are made and freed. fifteen-puzzle 5000 DCs: 6.65G -> 4.86G instructions, kernel 0.54 -> 0.45 s (Soar ~0.44-0.50).
- aab41f0: walk_and_update_levels visits each identifier once (the stack walk re-walked identifiers pushed twice; levels do not depend on the order). arithmetic 0.070 -> 0.061 s (Soar 0.054).
- Release agents (36, 5000 DCs): kernel time geo-mean 1.29x -> 1.11x Soar (fifteen-puzzle 0.97x, water-jug-look-ahead 0.84x, towers-of-hanoi-recursive 1.12x, short runs up to 1.35x).
- Loader round 3 (cac3327): configuration scans share one index of command lines; 486M -> 464M instructions (CLI load ~46 ms vs Soar ~16 ms). The rest is structural: rule ASTs with String symbols are cloned for the Rete order and for the source-output pass. Next step, if wanted: a symbol-interned rule AST.
- Release (c4ab5fa): tools/release/build-linux.sh (soar-lite, soar-sml, Python module, soar-lite-debugger.sh; glibc 2.34+), tested here: CLI, Python import, debugger connects under Xvfb. Windows zip rebuilt. Both in project files soar-lite/release/. README rewritten (install, command line, debugger, Python, scope, speed, checks).
- Checks on the release build: parsecmp 3432/3433; clicmp 674/674; kcmp 3272 (normal and KIDGC=stress); pfcmp2 0/5,560 differ; smlcmp 16/305/16/8; pycmp gridworld and waterjug SAME; xmlcmp IDNORM 98/99; runcmp trace 3 98/99; KIDGC=stress sweeps trace 3 and init-soar both 3,192/3,194 (RL_Variablization, testNegQuery).
- Phase 7 passed; tag v0.0.1.

### 2026-12-10 (night) — release 0.0.1 with PGO; Soar-Rust plan
- Families rerun on the 0.0.1 build: kernel 0.67x Soar (original), 0.78x (world-lean). SML split (tools/bench/smlov.py): Rust/Soar 0.72 on the command line, so SML is not why families beat the release agents; decisions per second: release agents ~14,500 (Soar) / 14,300 (Rust), families CLI 7,300 / 9,200.
- PGO in the release scripts (0fdaf6c); release archives rebuilt with PGO (Linux tested: clicmp, kcmp, smlcmp dbg, Python, debugger under Xvfb). Tag v0.0.1 must be made on GitHub by John (tag pushes refused here).
- John agreed the Soar-Rust plan (PLAN.md section): one codebase with Cargo features; RL, WMA, episodic memory, evaluation, chunking, evaluation, SVS. The Lean spec covers all of them (my earlier note that it excluded them was wrong). Next: phase 8 (product split), then RL.

### 2026-12-11 — Phase 9: reinforcement learning (Soar-Rust)
- Ported from Soar 9.6.6 (reinforcement_learning.cpp, exploration.cpp, decide.cpp hooks) into the kernel behind the `rl` feature: kernel/rl.rs (parameters, statistics, per-goal data, eligibility traces, Q-learning/SARSA, on/off-policy GQ(lambda), delta-bar-delta and the other decay modes, hierarchical RL with gaps, apoptosis threshold, update log, the RL trace), kernel/rltmpl.rs (`:template` rules: the new rule is built from the instantiation as `rl_build_template_instantiation` does, ordered like a sourced rule, duplicates dropped as with `ignore_rhs`), the selection functions' rho updates for off-policy GQ, rl updates at every exit of `run_preference_semantics`, at goal removal and at halt; cli/rlcmd.rs (`rl` summary, -g, -s, -S, -t); `print --rl` and rule printing with RL values; template firings in the trace.
- Template speed: a template firing whose match is the same as an earlier one (template, conditions with identifiers by first place and variable class) is a known duplicate and is dropped before the rule is built (cache cleared when any rule is excised). blocks-world-rl CLI: 0.39 s -> 0.14 s kernel time (Soar 0.156 s).
- Fixes that also change Soar-Lite (all now as Soar 9.6.6): the kernel prints "Error: RHS of action ... makes a preference for X (not an identifier)" (with Soar's ten-space prefix and no newline before it); `warnings --off` and `excise` inside a sourced file; `output -e/-d` aliases.
- Checks (Soar-Rust build): tools/runcmp.py with RL=1 (rl --set learning on, epsilon-greedy 0.3, srand 42, then print --rl) on every RL program in the spec tests: 151/151 vs Soar 9.6.6. tools/rlleancmp.py vs soar-lean (Soar's choices replayed from hints, run N -d + run 2 -p): RL counts and values 151/151 (six printed decimals). RL release agents (BW-Op-Subgoal-RL, BW-RL, left-right, rl-unit, water-jug-rl) same as Soar; RL family runs (blocks-world-hrl, blocks-world-rl, left-right, water-jug-rl, original and world-lean) 8/8 same; kernel time 0.73-1.50x Soar (blocks-world-hrl original 1.50x, the rest <= 1.01x except tiny runs).
- Soar-Lite (features off) standing checks: clicmp 674/674, kcmp 3272 (of 3390, as before), parsecmp 3432/3433, smlcmp 16/305/16/8, pycmp gridworld and waterjug SAME, xmlcmp IDNORM 98/99, runcmp trace 3 98/99.
- Soar-Lite stress sweeps (KIDGC=stress): trace 3 3,192/3,194 and init-soar 3,192/3,194 (RL_Variablization, testNegQuery). pfcmp2 vs the 0.0.1 binary: 56/5,560 differ, all now as Soar 9.6.6 prints them (checked on fifteen-puzzle with Soar's CLI): `output warnings off` in the default rules now hides the "not connected to any goal" warnings and `output warnings on/off` prints "warnings is now on/off"; "N productions excised" after an excise in a sourced file; the RHS "not an identifier" error.
- PHASE 9 PASSED. Next: phase 10, working-memory activation (FEAT=wma runcmp with CMDS='print -i (* ^* *)' shows activations: 0/429 before the port).
- Noted, not RL: BW-RL (5,131 rules) peak memory 195 MB vs Soar 20 MB in both builds (load path); a tuning item.

### 2026-12-11 — Phase 10: working-memory activation (Soar-Rust), paused for John
- Ported Soar 9.6.6 working_memory_activation.cpp into the kernel behind the `wma` feature: kernel/wma.rs (decay elements with reference histories, petrov approximation, base-level decay, forgetting (naive, bsearch, approx) with Soar's priority queue, o-set support for i-supported WMEs, slot value references, `trace --wma`, activation suffixes in print and the trace, spreading's WMA sources for smem), kept in side tables so Soar-Lite's WME/preference records do not grow; cli/wmacmd.rs (`wm activation` / `wma`: summary, -g, -s with Soar's protection while on, -S, -t, -h); `soar` summary lists WMA/RL as enabled.
- Fixes found on the way (Soar-Lite too): `soar wait-snc --on/-e/--off/-d` and the old set-stop-phase options parse as Soar's SoarCommand does; `sp "..."`/`gp "..."` (quoted rule bodies) load as Soar's tokenizer reads them.
- Bug found: deallocate_instantiation freed condition preferences without dropping their o-sets, so a reused preference handle inherited a stale o-set (WMEs kept alive too long).
- Checks (Soar-Rust build): runcmp FEAT=wma PRE='trace 3' 428/429 vs Soar 9.6.6 (the one: two `WMA @2: activate` trace lines in another order: Soar orders the touched set by pointer, Rust by timetag). With CMDS='print -i (* ^* *)' (prints activations) 387/429: the 42 others differ only in the timetags of WMEs from smem retrievals (smemspread 33, smemwma 6, realwma/realsmem 3): the same retrieval order difference happens with WMA off (d059 checked), decisions and firings are identical at trace 3. Soar numbers smem symbols in an order Rust does not reproduce yet (DBGHASH-instrumented Soar: `smem --add` hashes attributes in a different order than written). RL rerun 151/151.
- Soar-Lite standing checks: clicmp 674/674, kcmp 3272/3390 (as before), parsecmp 3432/3433, runcmp trace 3 98/99, xmlcmp IDNORM 98/99, smlcmp 16/305/16/8; pfcmp2 vs 0.0.1: 57/5,560 differ (the 56 from phase 9 plus testSimpleActivation, which now loads its quoted rules).
- Open for John: classify (1) smem retrieval WME order (accepted category "functionally equivalent" or make exact), (2) `trace --wma` activate-line order (pointer order). Not done yet: WMA speed check. John asked to pause after this commit.
- John 2026-12-10 9:20 PM: smem retrieval order does not have to match exactly; 9:21 PM: the activate-line order difference is acceptable. PHASE 10 PASSED. Paused at John's request. On resume: WMA speed check, then phase 11 (episodic memory).
- WMA speed (2026-12-11, tools/bench/agentscmp.py with new PRE= option, release agents 5000 DCs, Soar-Rust build): trace 3 identical to Soar on all 33 non-epmem agents with WMA off, with `wma --set activation on`, and with forgetting on too. Kernel time geo-mean (agents with >5 ms in Soar): WMA off 1.17x, WMA on 0.69x, WMA + forgetting 0.67x Soar.

### 2026-12-11 — Phase 11: episodic memory (Soar-Rust)
- Ported Soar 9.6.6 episodic_memory.cpp behind the `epmem` feature. crate::epmem: the store (nodes, constant and identifier edges with their intervals, the symbol hash with `operator*` as string 1), the cue-based interval walk with Soar's scoring, balance with WMA, graph match (dfs/mcv/undefined orders), prohibit/before/after, and the file format of a file database. kernel/epmem.rs: the encoding hooks in the Rete's add/remove (ref sets, id pools for re-used nodes), episode recording (trigger dc/output/none, force, exclusions), `^present-id` on every state, the `^epmem` link's commands (retrieve, next, previous, query, neg-query, prohibit, before, after), reconstruction through architectural instantiations, epmem_reset/reinit at goal removal and init-soar, phase output/selection. cli/epmemcmd.rs: `epmem` summary, -g, -s (with Soar's protection rules), -e/-d, -i, -c, -S, -t, -p; `(cmd epmem ...)` on a rule's RHS acts during the firing as in Soar; `trace --epmem` (Soar sends the "New episodic memory"/"Considering episode" lines as XML warnings only, NEW KING is printed).
- File database: written when the agent ends (and at epmem --close / init-soar), read back with `append on`, reopened as soar-lean's `EpDB.reopen` does (intervals closed at the last episode, pools rebuilt). The file is Soar-Rust's own token format, not Soar's SQLite.
- Kernel fixes that also change Soar-Lite (both now as Soar 9.6.6): the "WARNING: Operator elaborations mixed with operator applications" message (rete support calculation and justifications); `timers --off` inside a sourced file prints "Timers are now disabled.".
- Checks (Soar-Rust build): runcmp FEAT=epmem,wma,smem-db-file PRE='trace 3': epfuzz 300/300, epfuzz2 300/300, the other 819 (epsettings, epwma, realep, epltichange, epsem, batchfuzz3/4e, mapdiff, ...) 818 (the accepted realwma activate-line order). New tools/epdbcmp.py (tests/dbfile programs with NAME.pre.soar, two agents sharing the file): 25/25 at trace 3. With CMDS='print -i (* ^* *)' and epmem stats: every difference left has the same WME contents (ids renamed or timetags in another order: Soar orders epmem_wme_adds and the cue literals by memory address); John 2026-12-10 10:14 PM: retrieval order need not match when it has no functional effect. Release agents count-epmem, epmem-tutorial, kb identical at trace 3 (faster than Soar). GC stress (KIDGC=stress) on the epmem sets: same, except one realep program that differs only when run after the others in the shared Soar kernel (matches alone).
- Reruns: RL 151/151, WMA trace 3 428/429. Soar-Lite: clicmp 674/674, kcmp 3272/3390, parsecmp 3432/3433, runcmp trace 3 98/99, xmlcmp 98/99, smlcmp 16/305/16/8; pfcmp2 vs 0.0.1 59/5,560 (phase 10's 57 plus testCountEpMem and count-epmem: the timers message).
- PHASE 11 PASSED. Next is phase 12: PAUSE for John's evaluation before chunking.

### 2026-12-11 — Phase 13: explanation-based chunking (Soar-Rust)
- Ported Soar 9.6.6's EBC (explanation_based_chunking/*.cpp) behind the `chunking` feature: kernel/chunk.rs (identities and identity sets, backtracing through results with OSK, grounds/locals/negations, transitive constraints, variablization by identity with Soar's literalization rules for RHS functions, condition merging, NCCs at any depth, rule reordering and validation with Soar's messages, LHS/RHS repair (superstate links and paths to the goal), duplicate detection and refraction against the chunk's own instantiation, max-chunks/max-dupes, bottom-up chunking, rule naming with naming depth, justifications in their built order, `link-stm-to-ltm` for add-ltm-links); cli/chunkcmd.rs (`chunk` summary, settings with Soar's unique-prefix matching, stats, singleton); `trace --learning`, `trace --chunks`; `print --chunks`, `print --justifications` (the live justifications, newest first) and chunk printing as Soar's Rete rebuilds it (gensym names, goal tests per variable, negation-local names, the equality test's place).
- Found and fixed on the way (Soar-Lite too, all now as Soar 9.6.6): the release binary makes SVS's symbols at agent creation (svs, spatial-scene, child, id), which changes print and reorder ranks (`^id` conditions print where Soar prints them); `smem --add` prints one `@` per identifier stored; `stats` counts chunks.
- Speed: backtracing kept locals/grounds as vectors with head insertion (quadratic): count-in-substate (75,000-step chain) 93 s -> 1.8 s (Soar 0.9 s).
- Bug found: the chunk trace flags shared bits with the WMA and epmem traces (trace 3 turned on `trace --wma` output); moved.
- Checks (Soar-Rust build): runcmp FEAT=chunk PRE='trace 3' 151/152; with CMDS='print --chunks -f;print --justifications;stats' 150/152. The two: rest_repair_unrooted (Soar's Output_Manager prefix is process-wide; an earlier program in the same Soar process cleared it, so one error line is indented differently; the program alone matches) and ChunkingDemoTests_Demo_ToH_Recursive (several `<>` tests in one field print in another order; same tests, same matches). Reruns: RL 151/151, WMA 428/429, epmem 1,418/1,419 and epdbcmp 25/25 (the accepted realwma line).
- Soar-Lite standing checks: full trace-3 sweep 3,192/3,194 (as before), clicmp 674/674, kcmp 3272/3390, parsecmp 3432/3433, smlcmp 16/305/16/8, pycmp gridworld and waterjug SAME, xmlcmp IDNORM 98/99; pfcmp2 vs the phase 11 build: 84/5,560 differ, all closer to Soar 9.6.6 (the SVS-rank `^id` print order, smem `@` marks).
- Later the same day, families with chunking (CHUNK=always EPISODES=2): 117/124 same at first; all fixed, now 124/124 same as Soar 9.6.6 (kernel time 1.08x geo-mean). Causes:
  - Soar-Lite too: Soar's tokenizer starts a comment at `#` inside a line (`wma -s activation off # on` in the soar-library settings aborted sourcing, so `chunk allow-local-negations off` never ran; kenken-6-2 then built a 2,137-condition rule).
  - Transitive constraints: the reorderer's saved tests (`simplify_condition_list` / `restore_and_deallocate_saved_tests`) are now applied to the chunk's own condition list too, so the chunk instance's conditions (and the constraints cached from them later) match Soar's (blocks-world-operator-subgoaling-relevant).
  - The 9.6.6 release binary (libSoar.so dated 2026-11-06) predates source commits 21e339126/eb8dcb442 (Nov 13) that the port had followed in two places; now as the release: the GDS loop in decide_non_context_slot (no level guard, reads the WME's first preference) and chunk repair marking only id/value fields (towers-of-hanoi-mea). This is also why the release has no module-WME protection.
  - Negated conditions: each field without an equality test gets the parser's own placeholder variable (`<d*1>`, `<p*1>`), not one shared name (arithmetic-solve-problem).
  - Learned rules with one numeric-indifferent action are RL rules, and with `rl chunk-stop` on a chunk differing only in that value is a duplicate (water-jug-look-ahead-rl).
  - RHS functions in a chunk's instance preferences are reinstantiated (`reinstantiate_rhs_symbol`), so their arguments are literalized when backtraced (arithmetic-smem-learn).
  - `chunk ?` column alignment as Soar's `%-` (1-based printer column).
- Checks: FEAT=chunk trace 3 151/152, print chunks/justifications/stats 151/152 (ToH_Recursive now matches); RL 151/151, rlleancmp 151/151, WMA 428/429, epmem 1,418/1,419. Soar-Lite: full trace-3 sweep 3,193/3,194 (only RL_Variablization, out of scope), clicmp 674/674, kcmp 3272/3390, parsecmp 3432/3433, smlcmp 16/305/16/8, xmlcmp IDNORM 98/99, pycmp gridworld and waterjug SAME.
- PHASE 13 PASSED. Phase 14 skipped (John: continue on). Next: phase 15, SVS.

### 2026-12-11 — Phase 15: SVS (Soar-Rust)
- Ported the spatial visual system behind the `svs` feature, from Soar 9.6.6's SVS/src and the specification's model (Soar/SVS/*.lean), which reproduces SVS's bookkeeping and defects: kernel/svs/geom.rs (vectors, transforms and boxes with Eigen 3.4's order of floating-point operations; `%g` through C's snprintf; `parse_double`), kernel/svs/scene.rs (the scene graph and its change events, bounds and projections, libccd's GJK distance, placement, occlusion, overlap with glibc's `rand()` from its default seed, `^adjust`), kernel/svs/mod.rs (change-tracking lists, the 34 filters with input combination, extract records and parameters, the seven scene commands and their statuses, the working-memory mirror of the scene graph, SGEL, the state callbacks with the top scene kept over init-soar, the input and output callbacks). SVS's elements are module elements read back from the kernel's slots in Soar's order.
- Kernel hooks as Soar's: state creation at the end of create_new_context, deletion in remove_existing_context_and_descendents, the input callback before do_input_cycle and the output callback before do_output_cycle. `svs` command: on/off, in substates, `<state>.scene.sgel` (other paths print that they are not implemented yet).
- Environment input: `Agent::SendSVSInput` in the Python interface (soarlite.sml, with the before-input-phase run event) and in the soar-sml server (`svs_input`; `svs_output`/`svs_query` answer empty). The host's input is now made inside the input phase through a kernel hook (`pre_input`): its SGEL before SVS's callback, its element changes after it (as `ProcessPendingInput` in `do_input_cycle`).
- Checks (Soar-Rust build): runcmp FEAT=svs PRE='trace 3' CMDS='print -i (* ^* *)' with new FRESH=1 (each program's Soar run in a process of its own: SVS's `rand()` and dirty bit are process-wide) 127/131: svs 2/2, svsextra 9/9, svsgen 40/40, svsfuzz 76/80; svschunk (FEAT=svs,chunk, chunks printed too) 1/1; CMDS='init-soar;run 6;print -i (* ^* *)' on svs, svsgen, svsextra 51/51. New tools/svsenvcmp.py (cmcsoar simenv driver, both kernels in fresh processes): svsenv 7/8 embedded and 7/8 through soar-sml. The differences are all ties in `closest`/`smallest`/`largest` that SVS breaks by the parameter set's heap address (s013, s055, s074, s076, env_cmds; the specification's doc/DIFFERENCES.md lists the svsfuzz ones); flipping the model's tie order makes env_cmds and env_errors match, confirming it.
- Reruns: chunk 151/152, RL 151/151, WMA 428/429, epmem 1,418/1,419; families (Soar-Rust Python) towers-of-hanoi-mea, arithmetic-solve-problem, water-jug-look-ahead-rl same. Soar-Lite: full trace-3 sweep 3,193/3,194, clicmp 674/674, kcmp 3272/3390, parsecmp 3432/3433, smlcmp 16/305/16/8, xmlcmp IDNORM 98/99, pycmp gridworld and waterjug SAME, remotecmp waterjug SAME.
- PHASE 15 PASSED. Not done: the `svs` inspection paths (`S1.scene.world`, `properties`, `filters`, `dir`, `help`), the viewer, `svs_query`.

### 2026-12-11 — Tuning round after phase 15 (John: items 1-4 in order)
- (1) Features vs Soar. Release agents (tools/bench/agentscmp.py, new CHUNK env) finish in milliseconds, so the task families were run with CHUNK=always EPISODES=2 on the Soar-Rust build: 124/124 same, kernel 1.11x Soar (results-families-chunk-2026-12-11-before.jsonl). Outliers were chunks with up to 2,800 conditions (mac-look-ahead world-lean 10.6x, kenken-6 2.1x, water-jug-look-ahead 2.5x). Fixed, same chunks and results:
  - reorder::order_fast: a tie list built by inserting at the front (quadratic memmove); the lookahead now stops at cost 1 as Soar's find_lowest_cost_lookahead does; each condition's cost is kept until one of its variables becomes bound (conditions in cost buckets; the lookahead re-costs only the conditions that test the candidate's new variables); has_multiple_same_attr_conds by counts.
  - EBC backtrace: instantiation conditions lent out instead of cloned (add_to_grounds, add_to_locals, constraint caching).
  - print: augmented WMEs sorted with cached keys.
  - mac-look-ahead world-lean seed 1: 93 G -> 7.6 G instructions; outlier rerun (results-families-chunk-2026-12-11-outliers-after.jsonl): kenken-6-2 0.69-0.77x, kenken-6-3 0.65-0.89x, mac-look-ahead world-lean 3.3x (before the backtrace and print changes; now about 2x), all same.
- (2)+(3) Load memory (BW-RL: 5,131 rules from one gp): kept heap 132 -> 90 MB, glibc live peak 200 -> 136 MB (Soar 20 MB process). Variable names and symbolic constants are now shared strings (sym::IStr, Arc<str>, interned by the parser while a file loads); a field's tests are a SmallVec (one test inline). LOADPROF=1 prints live heap MB (glibc builds), LOADPROF=2 also the heap without the rule store and kernel. Left: the CLI's rule store (pm) and the kernel's per-rule condition copies (rcs) are separate full syntax trees; the parse cache holds a third copy until the sourcing output is made. Load time unchanged (0.47 s vs Soar 0.14 s).
- Justifications (John asked): with learning on, Soar 9.6.6 keeps every condition that matches an already-grounded WME (ebc_backtrace.cpp add_to_grounds) and merges duplicates only for chunks (ebc_build.cpp merge_conditions), so justifications carry repeated tests of one WME; the port does the same. KJDUP=1 counts them: families with chunk always, seed 1: 1,402 justifications, 1,101 with duplicates, 210,038 of 294,649 conditions (mac-look-ahead world-lean 90%, kenken-6 world-lean 54-58%). KJMERGE=1 (experiment) drops them: same results, run instructions mac-look-ahead -45%, kenken-4-5 -11%, water-jug-look-ahead -8%.
- Checks: Soar-Lite full trace-3 sweep 3,192/3,194 (RL_Variablization, testNegQuery as before), clicmp 674/674, kcmp 3272/3390, parsecmp 3432/3433, smlcmp 16/305/16/8, xmlcmp IDNORM 98/99, pycmp gridworld and waterjug SAME; Soar-Rust chunk trace 3 and print 151/152, RL 151/151, WMA 428/429, epmem 1,418/1,419, svs FRESH 127/131.
- Action order (John asked: does reversing the order of a rule's WME adds help or hurt?). Reversing the action list outright is not legal (an action on a new identifier must follow the action that links it: reorder_action_list), so KREVACT=1 makes reorder_action_list take the last legal action each time instead of the first. tools/bench/actionorder.py, all 126 family runs (chunk never, seed 1, best of 3): behaviour changed in 83 (operator ties are broken in candidate order, which follows preference order; one run, water-jug-look-ahead-failure-states original, then hit the cap), so most time differences are different search paths (blocks-world-hrl 447 -> 31 decisions). Runs with identical behaviour: knights-8 world-lean 22.7 -> 20.1 s, count-in-substate 0.98/1.02, mac-look-ahead-numeric 1.13 (0.06 s). Geo-mean over runs >= 0.02 s: 0.89, driven by the path changes. Results: results-action-order-2026-12-11.jsonl.
- (4) Release agents: the remaining kernel-time gaps are 1.1-1.35x on runs under 0.1 s (arithmetic, mac-planning, towers-of-hanoi-simple); long runs are at or below Soar.

### 2026-12-11 ~9 AM ET: merge-justifications setting, version 0.0.2
- John chose (card) a setting for dropping duplicate justification conditions, then (8:53 AM) asked for it ON by default and listed in `chunk ?`. `chunk merge-justifications on|off` (Soar-Rust only; shown in `chunk ?` under EBC Mechanisms). Env KJMERGE=0 makes the default off; every comparison tool (runcmp, clicmp, kcmp, families, agentscmp, smlcmp, ...) sets KJMERGE=0 so it compares with Soar.
- Checks: chunk sets with it off 151/152 (trace 3) and 151/152 (print); with it on 145/152 (trace 3), and the 6 new diffs are only printed justifications that lose a repeated condition (e.g. `^operator O1` twice in Soar).
- KREVACT experiment code removed (John 8:54 AM: forget action reordering).
- Version 0.0.2 (John 8:56 AM). `version` now prints a fourth line "Mirrors Soar 9.6.6 (C version)"; product name stays build-dependent (Soar-Lite (Rust) / Soar-Rust) in `version`, `stats` and help headers. clicmp 674/674.

### 2026-12-11 ~10 AM ET: load memory round 2 (John: memory footprint matters for embedded use)
- Sym::Int holds an `I128` (i128 stored with 8-byte alignment): Sym 32 -> 24 bytes, so STest, Pat, Cond and RC shrink (Pat 208 -> 128 bytes). Hash/order/print unchanged.
- The load's output pass no longer holds copies of the rules: the parse cache maps a 128-bit key of each block's text to a `SrcInfo` (name, 128-bit body key, connectivity warnings), the duplicate check compares body keys, and blocks are scanned one at a time. `load file` no longer clones pm; `sp` no longer clones pm.
- BW-RL (5,131 rules): glibc heap kept 90 -> 65 MB, heap peak 136 -> ~66 MB; process peak (mimalloc) 195 -> 102 MB (Soar 20). Load 0.47 -> ~0.45 s.
- After `run 5000` the other release agents use about Soar's memory or less (BW-Hierarchical-LA 19 vs 11 and mac-planning 18 vs 12 are mimalloc retention: glibc heap peak 11 MB). MIMALLOC_PURGE_DELAY=0 cuts 1-4 MB but costs 10-15% time, so it is left as an environment knob.
- Remaining per-rule cost: two syntax copies of each rule (pm and the kernel's rcs, ~4 KB each for BW-RL) plus Rete ~3 KB.
- Checks: trace-3 sweep 858/860+1167+1167, clicmp 674, kcmp 3272/3390, parsecmp 3432/3433, smlcmp 16/305/16/8, xmlcmp 98/99, pycmp gridworld/waterjug SAME, chunk 151/152 (x2), RL 151/151, WMA 428/429, epmem 1418/1419, svs 127/131: all baseline.

### 2026-12-11 ~11 AM ET: load memory round 3
- Production memory (`Agent::pm`) is now `Vec<PmRule>`: a rule parsed from text keeps its name, flags, body key and source text (`Production::src`), and `full()` parses the text again for print, production-find, etc. KPMCHK=1 asserts the reparse equals the original; KPMFULL=1 keeps whole rules.
- The kernel's copy of each rule's conditions (`Prod::rcs`) is packed (`kernel::rccodec`: bytes + the rule's strings, ~10x smaller) after the Rete is built; it is unpacked to explain instantiations through a small cache (`Kernel::rc_cache`, 256 rules), so chunking costs +0.25% instructions (water-jug-look-ahead chunk always 3000 DCs: 510.3M vs 509.0M unpacked). KRCCHK=1 asserts round trips; KRCFULL=1 keeps them unpacked.
- `sp` blocks are scanned as UTF-8 bytes (`parse::Ch`), one block at a time; first-load smem symbol scan keeps whole rules only when the file has smem commands.
- BW-RL: heap kept 90 -> 28 MB, heap peak 136 -> 36 MB, process peak (mimalloc) 195 -> 50 MB (Soar 9.6.6: 20 MB).
- Checks with KRCCHK=1 KPMCHK=1: trace-3 sweep 858/860+1167+1167, kcmp 3272/3390, parsecmp 3432/3433, xmlcmp 98/99, smlcmp 16/305/16/8, chunk 151/152 x2, RL 151/151, WMA 428/429, epmem 1418/1419, svs 127/131 (all baseline).
- Run-time memory with chunking: `EField` (an explained condition's field tests) is a SmallVec with one test inline (was a Vec: 3 heap blocks of capacity 4 per condition). kenken-4-5 original, CLI `chunk always; run 3000`: heap peak 27 -> 15.6 MB, process peak 36 -> 24 MB. Chunk sets 151/152 x2, RL 151/151.
- Families, chunk always, merge-justifications on (results-families-chunk-2026-12-11-mem.jsonl, build 1d7eb80): 124/124 same behaviour; kernel time 0.90x Soar (original 0.85, world-lean 0.94), process CPU 0.61x, peak memory 1.18x (original 1.05, world-lean 1.33). Outliers rerun on 4b0eb19 (…-mem-outliers.jsonl): kenken-6-2 world-lean 268 -> 192 MB (Soar 170), kenken-6-1 249 -> 185 (152). World-lean's extra ~8 MB: the 876-rule library load (heap peak 7 MB; the rest is allocator/code pages; MIMALLOC_PURGE_DELAY=0 gives -2 MB at a time cost).
- Release 0.0.2 built with PGO (Dec 11 ~15:40 UTC): soar-lite-0.0.2-{linux-x86_64.tar.gz,windows-x86_64.zip} and soar-rust-0.0.2-{…} in /mnt/project-files/soar-lite/release/. pgo.sh takes PGO_FEAT/PGO_CHUNK; Soar-Rust trains its own build with learning on (skipping towers-of-hanoi-recursive and graph-search, which run for many minutes with learning on, Soar 9.6.6 included). Smoke: release Linux soar-lite runcmp '^(rhs|explore)' 126/126; release soar-rust chunk 151/152, RL 151/151; Python modules report their versions. Windows binaries untested here (Wine crashes in the container).

## 2026-12-11 (follow-ups 1: docs)
- README.md describes both products (features, builds, the merge-justifications setting,
  Soar-Rust speed/memory numbers and check rows). PLAN.md: phase 16 (tuning + 0.0.2) and the
  follow-up list (docs, load speed, memory, SVS).
- Release READMEs: the scope paragraph is per product (`#L `/`#R ` line markers, picked by the
  build scripts' sed); the 0.0.2 archives were built before this fix.

## 2026-12-11 (follow-ups 2-4: load speed, memory, SVS)
- Load speed (da59121): content keys by a folded-multiply 128-bit hasher (`fx::Key128`, was
  SipHash per char: 14% of BW-RL load), `order_fast` scans costs for rules of <= 48 conditions
  instead of keeping BTree buckets (KORDCHK=1 clean on chunk, justfuzz, fuzz, rhs, explore sets),
  one body key per parsed rule, byte-wise brace scan. BW-RL load 5.30G -> 3.97G instructions
  (Soar 1.88G); world-lean water-jug 414M -> 393M (Soar 151M). The rest is spread over the
  loader's passes (expand, symbol_order, parse, Soar-order reorder + kernel build, output pass);
  closing it needs the single-pass loader. Check set, trace-3 sweep (3,192/3,194) at baseline.
- Memory: chunking leaked explanation identities (`Ebc::ids` grew by two per substate and one per
  explained identity; Soar frees them by reference count). `ebc_maybe_gc_identities` (between
  decisions, when the live count doubles): marks identities referenced by live WMEs
  (`ss_ident`), live prefs (`PrefEbc` idents and RHS funcs), live insts (`ec`, NCCs), the
  identity map and the dirty list, plus joined/merged closure; the rest go on `free_ids`.
  KEBCGC=0 off, KEBCGC=stress every decision (chunk3/chunkp 151/152, RL 151/151 stressed).
  blocks-world-operator-subgoaling-relevant original: 171 MB -> 33 MB (Soar 31); flat 11.6 MB
  over 500-3000 CLI decisions. Families chunk always rerun (/tmp/fam-gc.jsonl, machine busy so
  times noisy): 124/124 same, peak memory 1.12x (original 0.98, world-lean 1.27).
- SVS: kernel/svs/cli.rs: the `svs` proxy tree (root, states, scene, world/nodes, properties,
  sgel, draw, clear, filters/commands tables from kernel/svs/tables.rs, connect/disconnect
  viewer; `help`/`dir`), table_printer, world transforms as `to_prs` (polar decomposition +
  Eigen's quaternion), svs_query (`scene::parse_query`) for SML (`svs_query` in soar-sml) and
  Python (`Agent.SVSQuery`), and the viewer (`drawer`: TCP port or Unix socket, the same lines
  as Soar's, node changes before a node is attached unannounced). tools/svscli/svsclicmp.py:
  80/80 svs commands, the viewer stream (66 lines) and query replies identical.
- Found: in Soar-Rust (and Soar-Lite) a `run` inside a sourced file is not executed (the output
  pass replays command output; soar-lean semantics). John chose to match Soar (next entry).

## 2026-12-11 (source runs a file's commands in order)
- John (12:27 PM ET): a sourced file's `run`/`print` must execute, as in Soar. A file (or a file
  it sources) holding a command that acts on the agent (run and its aliases, print, init-soar,
  stats, preferences, matches/firing-counts, wm add/remove, a `soar` setting query, ...) is now
  sourced command by command (`seq_file`): the rules and settings between two such commands load
  as one part through the whole-file loader (`loader::with_override` gives the part's lines,
  line numbers kept, earlier pushd/cd kept), then the command runs (trace to the print stream,
  result after the marks so far, as Soar's CLI). Files without such commands load as before.
- Fixed on the way (also for a plain second `source`): its settings (`srand`, `decide ...`,
  `soar max-elaborations` etc.) now act as typed; `excise` of a rule an earlier source loaded
  removes it; a rule duplicating one already loaded under another name is ignored (it was added);
  the newline after a file follows Soar's single counter (`m_NumProductionsSourced`, cleared as
  each file ends); `run`/`smem` unknown options say "No such option: x".
- Reproduced Soar 9.6.6 defect: `init-soar` inside a sourced file restores the result so far with
  `ostringstream::str(old)`, so its message and what follows overwrite that result from the
  start (leftover tail shown after the summary).
- tools/srccmp/srccmp.py: 20 cases (nested, pushd, errors, init-soar, settings, aliases, smem,
  multi-attributes, duplicates) identical to Soar 9.6.6 in both builds.
- Soar rejects production names its lexer does not read as symbols (identifiers such as `p1`,
  numbers, variables): "Expected symbol for production name". John (12:52 PM ET) chose to match
  Soar: `parse::soar_name_ok` in parse_block (soar-lean accepts them; no test file uses one:
  parsecmp unchanged). srccmp 23/23; check set, clicmp, trace-3 sweep at baseline.
- John (1:09 PM ET): a sourced file's multi-attributes declarations should apply to all its rules
  (on by default in a release, off for comparisons). `production optimize-attribute
  --whole-file on|off` (alias `multi-attributes --whole-file`), Agent::ma_first, env KMAFIRST=0
  default off; comparers set KMAFIRST=0 next to KJMERGE=0, benchmarks keep it on. In a file
  sourced in parts (run/print...), it covers each part; the switch itself acts where it stands.
- Sourced settings lines that fail in Soar now fail here too and stop the source where they stand
  (rules after them are not loaded): unknown commands, bad `decide`/`soar`/`smem`/
  `multi-attributes` options and values (and `chunk`/`epmem`/`rl`/`wm activation` in Soar-Rust).
  `src_executes` tries such a line on a scratch agent; an error there sends the file down the
  command-by-command path, where the line runs on the real agent and reports Soar's message.
  Also: `soar max-*` values read with atoi as Soar does ("5x" = 5, "x"/-3 = 0 for
  max-elaborations), `srand x` = seed 0, decide's unknown options say "No such option: x" plus
  Soar's usage line, and `soar max-elaborations -3` no longer recurses forever (stack overflow:
  a negative number was taken for an option). srccmp 37/37 both builds; check set, clicmp,
  trace-3 sweep at baseline; load cost +0.3%.
- Load speed round 2 (BW-RL load 3.96G -> 3.65G instructions, world-lean water-jug 405M ->
  375M; Soar 1.88G / 151M; BW-RL 0.35 s CPU vs Soar 0.14 s): the output pass finds each parsed
  rule by a key of its raw bytes (no char conversion), the parser's body key travels with the
  rule (`SrcText.1`, used by PmRule and the duplicate check), Fx hashing for the symbol interner
  and rule metadata, sized token and block buffers. Remaining: parse ~33% (char-based tokenizer,
  String tokens), Soar condition order ~35% (spec-style strip/order/restore on Pat values), Rete
  build ~17%.

- 2026-12-11 (load speed 2b): parser tokens Tok::Var/Sym hold interned IStr (const_of_i); BW-RL load 3.65G -> 3.50G instr, world-lean water-jug 368M. All standing checks at baseline (sweep 858/860, 1167, 1167; clicmp 674 both builds; srccmp 37/37).
- 2026-12-11 (load speed 2c): IStr equality compares short names in line (sym::str_eq, also kernel compile/var_locations/unconnected_roots); reorder Ctx maps names by text address and scans short lists; restore filters saved tests by term hash; gp expansion and fresh variables without format!; env_flag without a SipHash map; kadd_with hands a text-kept rule's conditions to the kernel (no clone). BW-RL load 3.50G -> 3.05G instr (Soar 1.88G), world-lean water-jug 368M -> 352M (Soar 151M). All standing checks at baseline (chunkp 150 once under load, 151 on rerun).
- 2026-12-11 (load speed 2d): order_fast keeps each variable's conditions in one flat list and reuses its step buffer; parse_attr_group appends to the caller's list (SmallVec attrs/values); parse_simple returns a Test (no Vec per test); kernel var_locations holds IStr, rhs_action_order an FxSet. BW-RL load 3.05G -> 2.74G instr (Soar 1.88G), world-lean water-jug 352M -> 334M (Soar 151M). Checks at baseline; chunkp's ltm-links can differ only when run beside other smem programs (passes alone, 6/6).
- 2026-12-11 (memory, John chose "move to memory gaps"): count-in-substate gap is gone on the current build (families: Rust 0.44x/0.53x Soar peak); kenken world-lean gap = fixed ~9 MB from load + allocator. BW-RL load peak 56.6 -> 45.4 MB (Soar 20): gp expansion streamed (each_block: gp-only text scanned per generated sp; mixed text scanned in pieces when that gives the whole expansion's block keys), parsed rules' cond/action vectors shrunk, kernel actions shrunk, PInfo depths as Box<[u32]>. Checks at baseline (srccmp 36/37 once, 37/37 on 5 reruns).
- 2026-12-11 (memory 2): John chose to leave held parsed rules unpacked (packing: -5.5 MB peak, +15% load time; patch in project files soar-lite/pack-held-conds.patch). After a source: kernel nodes/prods/pinfo and pm shrink to fit; source pass's duplicate index freed. BW-RL live heap after load 23.4 -> 18.5 MB (glibc DHAT; Soar process 20 MB total). Checks at baseline.
- 2026-12-11 (THOR-Soar, John: "I want to be able run this with Thor-Soar"): THOR-Soar's repo (Center-for-Integrated-Cognition/THOR-Soar) is private and not reachable from the session yet; it drives Soar through pysoarlib (public), so the Python module now covers what pysoarlib uses. soar-py: the agent can run in another Python thread (pyclass no longer unsendable; a run releases the GIL; the kernel is entered by one thread at a time, reentrant for handlers; embed::Io is behind a Mutex (IoCell) so input, output reads and stops work from other threads). sml.py: AddOutputHandler/RemoveOutputHandler, output notification, UnregisterForRunEvent, agent events (created/destroyed/before+after init-soar), input-link Refresh after init-soar (Io::reinit clears client ids; the client re-adds its tree), Kernel.AddRhsFunction for (exec ...) (kernel ext_rhs), GetLastCommandLineResult (Cli::last_err), Identifier.Create*WME, element Update/DestroyWME/Convert*, SetAutoCommit, CreateRemoteConnection gives HadError, python/Python_sml_ClientInterface.py shim (also in the Linux release). Kernel/CLI fixes found on the way, both builds: `soar stop`/StopSelf stops at the end of the run's step (Soar's sml_STOP_AFTER_DECISION_CYCLE; was after the phase) and such a run ends "completed" (no "Run stopped (interrupted)."); a standalone (cmd ...) action now runs its command (was ignored); init-soar's new top-state trace goes to a host's print event. soar-sml clears the client's id map on init-soar. Check: tools/thor/thorcmp.py (thor-mini.soar via thordrive.py: connector, run in pysoarlib's thread, stop from the connector, full_init, SVS distance): Soar-Rust in-process, soar-sml remote and Soar remote all identical to Soar 9.6.6 in-process (139 lines). Standing checks at baseline (sweep 858/860, 1167, 1167; clicmp 674 both; srccmp 37/37; pycmp SAME; chunkp/srccmp dip only when run under load).
- 2026-12-11 (comparison vs Soar 9.6.6, John asked for correctness, timing and memory): write-up in a Claude Doc. All check sets at baseline; families 126/126 (learning off) and 124/124 (on) same, release agents 36/36 same. Kernel time 0.80x (families off), 0.95x (on), 0.86x (release agents >= 50 ms); run memory 0.88x-1.12x; load of large rule sets still behind (BW-RL 0.26 s / 46 MB vs 0.14 s / 20 MB). agentscmp.py: PEAK=helper measures peak RSS with tools/bench/peak.c (fork/exec/wait4 ru_maxrss), memory = max over reps. The Windows Python module change (pyo3 generate-import-lib) is held while John paused that work (patch in project files soar-lite/windows-pyo3-importlib.patch).
- 2026-12-11 (release 0.0.3, John: "Generate all four Rust versions"): version 0.0.3; Windows zips now hold the Python module (python\soarlite\_soarlite.pyd built with pyo3 generate-import-lib, needs 64-bit Python 3.8+; plus sml.py and Python_sml_ClientInterface.py), both READMEs say how to use it with pysoarlib. Four PGO archives built by the /tmp/rel.sh sequence, copied to project files soar-lite/release/.
