# Soar-Lite-Rust

Soar-Lite is a Rust implementation of a subset of the Soar cognitive architecture. It was ported
from the Lean specification of Soar (cmcsoar, locked release 2026-11-14). It is checked against
both the Lean executable (`soar-lean`) and Soar 9.6.6.

The kernel follows Soar 9.6.6's C design: its Rete, working memory, slots, preference memory,
link-count garbage collection and decider. Agents run with the same decisions, rule firings and
retractions, in the same order, as Soar 9.6.6. Its speed is close to Soar's.

Version 0.0.1. See [PLAN.md](PLAN.md) for the phases and their acceptance checks, and
[docs/sessions.md](docs/sessions.md) for the work log.

## Scope

Included:
- the parser;
- working memory and preferences (no working-memory activation);
- all RHS functions;
- matching with a Rete modelled on Soar's `rete.cpp`;
- the decision cycle;
- semantic memory, with its own base-level and spreading activation, held in memory or in a file
  database;
- the full user command set, with every default alias;
- an embedding API with Python bindings;
- the SML protocol used by the Soar Java Debugger.

Excluded: episodic memory, reinforcement learning, working-memory activation, chunking and SVS.
Their commands are accepted and print a warning, so existing agents still load. Justifications
are built as Soar builds them with learning off.

## Install

Release builds for Linux (x86-64, glibc 2.34 or later) and Windows (x86-64) hold the same parts:
- `soar-lite`: the command line;
- `soar-sml`: the kernel the debugger connects to;
- a script that starts `soar-sml` together with the Soar 9.6.6 Java Debugger;
- on Linux, also the Python module.

Each archive has a README.txt with the steps. To build them:

```sh
tools/release/build-linux.sh OUT_DIR   # soar-lite-0.0.1-linux-x86_64.tar.gz
tools/release/build-win.sh OUT_DIR     # soar-lite-0.0.1-windows-x86_64.zip
```

The Windows build needs `rustup target add x86_64-pc-windows-gnu` and the mingw-w64 linker
(`apt-get install gcc-mingw-w64-x86-64`).

For release builds, set `SOAR_AGENTS` to Soar 9.6.6's `Agents` folder. The scripts then build
with profile-guided optimization: `tools/release/pgo.sh` trains on eight of those agents (and on
the `PGO_EXTRA` tasks, if given). This makes runs about 5–10% faster. It needs
`rustup component add llvm-tools`.

To build from source, you need a recent stable Rust (tested with 1.97):

```sh
cargo build --release          # target/release/soar-lite and target/release/soar-sml
tools/build_py.sh              # Python module in python/soarlite
```

## Command line

```sh
soar-lite                       # interactive, like SoarCLI ("soar % " prompt; exit to quit)
soar-lite -s agent.soar         # source a file, then interactive
soar-lite --commands cmds.txt   # run the commands in a file, then exit
```

The commands and their output follow Soar 9.6.6. Examples are `source`, `run`, `print`,
`preferences`, `matches`, `trace`, `stats`, `smem`, `production`, `soar init` and `init-soar`.
`version` prints Soar-Lite's own version and build date.

## Java Debugger

Put the release's `SoarLite` folder inside the `SoarSuite_9.6.6` folder, next to
`SoarJavaDebugger.sh` (or `.bat`). Then run one of these:

```sh
SoarLite/soar-lite-debugger.sh [agent.soar]      # Linux
SoarLite\SoarLiteDebugger.bat [agent.soar]       # Windows (or drop a .soar file on it)
```

The script starts `soar-sml --port 12121 --agent soar1 [--source FILE]`. It then starts Soar's
debugger with `-remote -port 12121 -agent soar1`. Loading files, the command box,
run/step/stop and the watch levels all go to Soar-Lite.

## Python

`soarlite.sml` uses the names of Soar 9.6.6's Python SML client, so most drivers need only
their import line changed. See [python/README.md](python/README.md).

```python
import soarlite.sml as sml          # instead of: import Python_sml_ClientInterface as sml
k = sml.Kernel.CreateKernelInCurrentThread(True, 0)
agent = k.CreateAgent('soar')
agent.LoadProductions('agent.soar')
agent.RunSelf(10)
```

## Speed

Measured on the 36 agents in Soar 9.6.6's `Agents` folder, up to 5,000 decisions each:
- Every in-scope agent runs the same as in Soar. The five that differ use RL or episodic
  memory.
- Kernel CPU time is 1.11x Soar 9.6.6's (geometric mean over the agents that run 20 ms or
  more). Examples: fifteen-puzzle 0.97x, water-jug-look-ahead 0.84x,
  towers-of-hanoi-recursive 1.12x.
- Loading a 900-rule library takes about 46 ms, against Soar's 16 ms.

To rerun the benchmark: `tools/bench/agentscmp.py`. For the Soar-Lean task families:
`tools/bench/families.py`.

## Checks

| Check | Tool | Result |
|---|---|---|
| Parsing matches soar-lean | `tools/parsecmp.py` | 3,432/3,433 files; the other is a classified `$$` case |
| Matching | `tools/matchcmp.py`, `tools/matchfuzz.py` | all in-scope programs |
| Decision cycle and semantic memory | `tools/run_inscope.sh`, `tools/kcmp.py` | 1,695/1,695 programs |
| Scripted command sessions match Soar 9.6.6 | `tools/clicmp.py` | 674/674 commands |
| Full trace-3 sweep, with and without `init-soar` | `tools/runcmp.py` | 3,192/3,194; the other two are out of scope (RL) or an accepted smem-order case |
| SML sessions and Java Debugger | `tools/sml/smlcmp.py`, `tools/sml/dbgshot.sh` | all messages identical; debugger screenshots identical |
| Python drivers | `tools/py/pycmp.py` | Water Jug and a grid world identical |

See [tools/README.md](tools/README.md) for how to run each check. Reference inputs (Soar 9.6.6,
cmcsoar) go in `reference/`; see [docs/inputs.md](docs/inputs.md).

## Layout

| Crate | Purpose |
|---|---|
| `crates/soar-core` | Parser, the Soar-style kernel (`kernel/`), the spec port kept as the test oracle (`agent/`), semantic memory, the command set (`cli/`), the embedding API |
| `crates/soar-cli` | `soar-lite` (command line) and test dump tools |
| `crates/soar-sml` | `soar-sml`: SML wire protocol, events and XML trace for the Soar Java Debugger |
| `crates/soar-py` | Python bindings (`python/soarlite`) |

---
Built by Claude, supervised by John E. Laird.
