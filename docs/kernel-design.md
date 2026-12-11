# Phase 7 design: a Soar-style kernel in Rust

Decision (John, 2026-12-10): reach Soar 9.6.6's speed by writing a new kernel that copies the
design of Soar's C++ kernel, rather than tuning the current port of the Lean specification. The
current port stays in the tree as the **oracle**: every check that passes today must still pass
with the new kernel, and the two kernels are compared run by run.

## Why a rewrite

Baseline (tools/bench/bench.py, 2026-12-10): Rust is 90–570 times slower than Soar 9.6.6
(water-jug look-ahead, 200 decisions: Soar 0.02 s, Rust 11.3 s). A callgrind profile of that run
shows the time spread over whole-state recomputation, which follows the Lean specification's
functional style:

| Share of instructions | Where |
|---|---|
| ~40% | `determine` / `phase_advance`: slot sync, GDS check, goal bookkeeping recomputed from all of WM |
| ~30% | `wm_phase`: rebuilding WM views, `linked_ids`, `reach`/closure for garbage collection, `tt_map` |
| ~25% | SipHash over `Sym`/`Wme` keys; ~20% allocation and `String` clones |
| ~22% | `pending` / `rete_sync` / `cur_matches`: matches recomputed from scratch, then ordered by the Rete model |

Soar does each of these incrementally: the Rete keeps matches as WM changes; slots hold their
preferences and WMEs; identifiers carry link counts and goal levels, and garbage collection only
walks what changed. Replacing only the matcher would leave most of the cost.

## What is copied from Soar (sources: SoarGroup/Soar 2b8dae987)

| Soar file | Rust module | Notes |
|---|---|---|
| symbol_manager.cpp, symbol.cpp | `kernel::sym` | interned symbols in an arena; `Sym` handles are `u32`; reference counts where Soar frees (identifier reuse matters for names) |
| working_memory.cpp | `kernel::wmem` | WMEs in an arena with timetags; `wmes_to_add` / `wmes_to_remove` buffers in Soar's list order |
| rete.cpp (without chunking, rete save/load, partial-match printing reused from the CLI) | `kernel::rete` | alpha memories (8 pattern tables), beta nodes (mem, pos, MP, neg, CN, CN-partner, P), tokens, left/right unlinking, `ms_assertions` / `ms_retractions` per goal and the NIL-goal list, `postpone_assertion` |
| production.cpp, production_reorder.cpp | `kernel::prod` | the reorderer is already ported (`matching::soar_cond_order`); the Rete is built from its output |
| instantiation.cpp (no chunking/explanation) | `kernel::inst` | `create_instantiation`, RHS execution, o-support, `retract_instantiation`, justifications at each level (Soar's behaviour; the spec has one) |
| preference.cpp, slot.cpp | `kernel::pref` | preference lists by type per slot, clones, reference counts |
| decide.cpp | `kernel::decide` | preference semantics, context and non-context slots, impasses, goal stack, link counts with promotion/demotion and `garbage_collect_id`, GDS |
| consistency.cpp | `kernel::consistency` | i-support consistency, `highest_active_goal_*`, the waterfall |
| run_soar.cpp | `kernel::cycle` | phases, `do_one_top_level_phase`, run counters, stop conditions |
| semantic_memory/*.cpp | reuse `smem.rs` (the store, activation, queries already match Soar) with new glue to the kernel's WM and instantiations |

Not copied: chunking, explanation, RL, epmem, WMA, SVS, rete-net save/load (all out of scope).

### Data layout

- Arenas (`Vec<T>` with free lists) and `u32` indices instead of pointers. Soar's intrusive
  doubly-linked lists become index-based lists with the same insertion points (head or tail),
  because their order decides firing, retraction and trace order.
- Beta-memory token hash tables keyed by (node, referent) with head insertion per key, as
  Soar's bucket chains are, so joins visit tokens in Soar's order.
- Fast hashing (FxHash-style) on integer handles; no `String` in hot paths (attribute and value
  strings are interned once).

## What must match, and how it is checked

Matching Soar exactly (firing and retraction order within an elaboration, order after
init-soar, batch timetag numbering) is now a goal, not a tolerance. Known limits stay as John
decided: smem retrieval order (Soar's depends on pointer order), RL templates (out of scope).

Checks, in the order they become possible:

1. **Matcher** — the new Rete against the spec matcher on every in-scope program and the
   match fuzzers (tools/matchcmp.py, tools/matchfuzz.py extended with a `--kernel new` mode):
   same match sets after every add/remove script.
2. **Decision cycle without smem** — `SKIP=smem tools/run_inscope.sh` three ways (Soar,
   soar-lean, new kernel): 1,695/1,695.
3. **Semantic memory** — `OPTS=smem tools/run_inscope.sh`: 1,695/1,695.
4. **Interfaces** — CLI, SML server and Python bindings switch to the new kernel; clicmp,
   runcmp (trace 1/3/5), xmlcmp, smlcmp, pycmp, remotecmp, dbgshot keep their current results.
5. **Order** — the full trace-3 sweep (`PRE='trace 3' tools/runcmp.py SETS 100000`) matches
   Soar, including the firing-order cases moved to this phase and init-soar.
6. **Speed** — tools/bench against Soar 9.6.6 on larger runs (the current list mostly halts
   early; it will be extended with long runs of the fuzz suites and agents).

The current kernel stays selectable (`--kernel spec`) until step 5 passes, then remains as the
oracle for fuzz testing.

## Milestones

| | Work | Check |
|---|---|---|
| M1 | symbols, WM arena, Rete (add/remove WME, add production, match-set changes) | 1 |
| M2 | instantiation, preferences, slots, decider, consistency, cycle | 2 |
| M3 | smem glue | 3 |
| M4 | CLI / SML / embed on the new kernel (trace, stats, print, matches, preferences, production commands read kernel structures) | 4 |
| M5 | order fidelity fixes found by the sweep; init-soar | 5 |
| M6 | profiling and tuning; packaging, docs, release tag | 6 |

Risk: the CLI's 6a work reads the spec port's structures (`St`); M4 needs an adapter layer
or a port of those readers. The order model (`rete.rs`, from Rete.lean) becomes unnecessary once
the real Rete exists.

## M4 plan (2026-12-10)

The CLI (`soar_core::cli`, ~7,800 lines) reads the spec port's `St` (about 75 fields and
methods) and builds its trace from the spec's event list. On the kernel, the trace is printed
where Soar prints it instead:

1. `kernel::print` — Soar's printers (print.cpp: `print_wme`, `print_preference`,
   `print_instantiation_with_wmes`, symbol and number formats, the output column for wrapping).
2. `kernel::trace` — trace settings (the CLI's `TraceSet` bits) and an output buffer, written at
   Soar's print points: phase headers (run_soar.cpp), decisions, state creation and removal
   (decide.cpp), firing and retracting (instantiation.cpp), preferences, `=>WM`/`<=WM`
   (print.cpp via working_memory.cpp), and the XML trace for SML clients.
3. The CLI's `Agent` holds a `Kernel` instead of `St`; each command reads kernel structures
   (print/wm/preferences/matches/production/stats/init-soar/smem/decide/run). Soar's own
   identifier names and timetags come from the kernel, so the spec-to-Soar mappings the 6a CLI
   needed (`soar_tt`, `retag`, name batches) go away.
4. `embed`, `soar-sml` and `soar-py` follow the CLI.

Checks: clicmp, runcmp (trace 1/3/5), xmlcmp, smlcmp, pycmp, remotecmp and dbgshot keep their
6a–6c results against Soar 9.6.6.
