# Tools

| File | Purpose |
|---|---|
| `scope.py` | Sorts the cmcsoar regression programs into in scope / out of scope; writes `inscope.tsv` |
| `inscope.tsv` | One line per program: set, program, in/out, reasons, options to run with |
| `difft.py` | Three-way differential tool: Soar 9.6.6, soar-lean and (with `SOAR_RUST`) soar-lite-rust. Derived from cmcsoar `tools/diff.py`; the Soar/soar-lean comparison is unchanged |
| `tolcmp.py` | Compares two engines' output files: symbols and decision order exactly, floats within relative tolerance `TOL` (default 1e-9), `NEAR-TIE` when decisions differ while some number differed within tolerance |
| `run_inscope.sh` | Runs every in-scope program, sets in parallel (`JOBS`, default 4); `SKIP=REGEX` leaves out sets whose options match (`SKIP=smem` for phase 4); `OPTS=REGEX` keeps only those that match (`OPTS=smem` for phase 5); `KEEP=DIR` saves each set's full output |
| `lean/SLCommon.lean` | soar-lean's loader (copied from Main.lean) and the S-expression printers, shared by the reference dumps |
| `lean/ParseDump.lean`, `lean/build.sh` | Reference `parse-dump` built from the Lean specification next to soar-lean: what soar-lean reads from a file (productions, their printed form, smem/agent/exploration settings, multi-attributes, symbol order) |
| `lean/MtCheck.lean` | Reference random-number sequence (`lake env lean --run`), compared with `target/release/mt-check` |
| `parsecmp.py` | Phase 1 check: Lean and Rust `parse-dump` agree on every in-scope program (`--all`: every program) |
| `parsefuzz.py` | Mutation fuzzing of the same comparison |
| `lean/UnitDump.lean` | Reference `unit-dump` (built by `lean/build.sh`): RHS values with and without a synthetic agent state, preference resolution and OSK sets, the working-memory index |
| `unitgen.py` | Generates random RHS productions, preference sets and add/remove sequences for `unit-dump` |
| `matchcmp.py` | Phase 3 check: `unit-dump match` (join order, Soar's and the Rete's condition orders, matches, Rete step records through a script of additions and removals) on every in-scope program, Lean against Rust |
| `kcmp.py` | Phase 7 M2 check: reruns each recorded Rust command line (`NAME.rargs`, written by `difft.py` when `run_inscope.sh` runs with `SOAR_RUST`) with `SOAR_KERNEL=new` (the Soar-style kernel) and compares trace and wm with soar-lean's (`SOAR_RUST=BIN [JOBS=4] [NORM=1] [PROG=RE] kcmp.py [SET...]`) |
| `matchfuzz.py` | The same comparison on random rules and random working memories. With `KERNEL=1`, both compare the new kernel Rete (`unit-dump kmatch`) with the Rete model instead of Lean |
| `unitcmp.py` | Phase 2 check: `unitcmp.py gen [SEEDS] [N]` on generated cases, `unitcmp.py tests` on every RHS value of the in-scope programs; Lean and Rust `unit-dump` must agree exactly |

## Environment

    export CMCSOAR=$PWD/reference/cmc/cmcsoar           # unpacked release, soar-lean built
    export SOAR966=$PWD/reference/soar966/SoarSuite_9.6.6-bigbugfixrelease-Multiplatform/bin/linux_x86-64
    export SOAR_RUST=$PWD/target/release/soar-lite      # optional: the Rust engine (cargo build --release)
    tools/run_inscope.sh results.txt

One set: `LIST=$PWD/tools/inscope.tsv python3 tools/difft.py $CMCSOAR/tests/smem --smem </dev/null`.
Each program prints `== name MATCH|DIFF` (Soar 9.6.6 vs soar-lean) and, with `SOAR_RUST`,
`=R name MATCH|DIFF|NEAR-TIE` (soar-lean vs Rust).

The Rust CLI must accept soar-lean's options (`-d N`, `--settings`, `--trace-file`, `--wm-file`,
`--all-wm`, `--hints`, `--smem-file`, `--input`, `--db-dir`) and write the same file formats.
`SOAR_RUST=$CMCSOAR/.lake/build/bin/soar-lean` checks the tool itself (every program gives `=R MATCH`).

## Phase 6b (embedding interface)

    tools/build_py.sh                                    # builds python/soarlite/_soarlite.abi3.so
    python3 tools/py/pycmp.py tools/py/gridworld/gridworld.py SEED [SIZE] [MAX] [WATCH]
    NOCHUNK=1 python3 tools/py/pycmp.py tools/py/waterjug.py $SOAR966/../../Agents/water-jug-simple/water-jug.soar SEED

`pycmp.py` runs a Python SML driver with KERNEL=soar (Soar 9.6.6's Python SML) and KERNEL=rust
(`soarlite.sml`) and compares the transcripts; working-memory and preference lines are compared
as sets within each run of them (`tracenorm.py`, shared with `runcmp.py`).

## Phase 6c (SML wire protocol, Java debugger)

    cargo build --release                                # also builds target/release/soar-sml
    IDNORM=1 python3 tools/xmlcmp.py . 3                 # XML trace (PRE='trace 5' default) vs Soar's XML trace events
    python3 tools/sml/smlcmp.py tools/sml/scripts/dbg.txt $WJ    # raw SML session vs a Soar 9.6.6 server
    python3 tools/sml/remotecmp.py tools/py/gridworld/gridworld.py SEED SIZE MAX WATCH
    DISPLAY=:99 tools/sml/dbgshot.sh soar|rust OUT.png   # the real Java debugger, same clicks

(`WJ` = `$SOAR966/../../Agents/water-jug-simple/water-jug.soar`.)

- `xmlcmp.py` runs in-scope programs with `soar-lite --xml` and in Soar 9.6.6 (embedded,
  `RegisterForXMLEvent`) and compares the XML trace messages through `xmlnorm.py`
  (working-memory and preference elements as sets within each run of them, timetags by element).
- `sml/smlcmp.py SCRIPT FILE` starts a fresh Soar 9.6.6 kernel (`sml/soarserver.py PORT FILE`)
  and a fresh `soar-sml --port N --agent soar1 --source FILE`, plays the script through
  `sml/smlclient.py` (lines `reg EVENT [agent]`, `cmd LINE`, `raw <command…>`) against each,
  and compares every message the kernel sent (ids, timings, ports and the Soar server's own
  embedded connection left out). Scripts: `w5` (trace 5 run), `dbg` (the debugger's startup
  sequence, its view refresh after every step, Step/Run/run -p/-e/-o, watch levels,
  init-soar), `misc` (errors and small kernel commands), `nonraw` (structured results).
- `sml/remotecmp.py DRIVER ARGS` runs a phase 6b Python driver with Soar 9.6.6's Python client
  connected over the socket (`KERNEL=soar SML_PORT=N`, see `py/kernelsel.py`) to each server.
- `sml/dbgshot.sh` starts `SoarJavaDebugger.jar -remote` against either server on Xvfb, clicks
  srand 1 / Watch 5 / Step ×3 / Run 1 -p / matches with `sml/xdrive.py`, and takes a
  screenshot; the two screenshots are compared pixel by pixel. Needs `Xvfb :99 -screen 0
  1280x1024x24 -ac` and swt.jar copied into `$SOAR966/../java`.
- `sml/smlproxy.py LPORT RPORT LOG` logs the traffic between a client and a kernel.

Diagnosis: `FIRESET=1` (read by tools/tracenorm.py, so runcmp/clicmp) compares the firings and
retractions of each elaboration as a set, each with the lines it printed. `PROG=REGEX` limits
runcmp to matching program names.
