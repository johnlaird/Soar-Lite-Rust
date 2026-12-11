# soarlite (Python)

Soar-Lite for Python, with the names of Soar 9.6.6's Python SML client interface:

```python
import soarlite.sml as sml          # instead of: import Python_sml_ClientInterface as sml
k = sml.Kernel.CreateKernelInCurrentThread(True, 0)
agent = k.CreateAgent('soar')
agent.RegisterForPrintEvent(sml.smlEVENT_PRINT, lambda i, u, a, msg: print(msg, end=''), None)
agent.LoadProductions('agent.soar')
il = agent.GetInputLink()
x = agent.CreateIntWME(il, 'x', 1)
k.RegisterForUpdateEvent(sml.smlEVENT_AFTER_ALL_OUTPUT_PHASES, on_update, None)
agent.RunSelf(10)
```

Build: `tools/build_py.sh` (needs Rust; puts `_soarlite.abi3.so` in `python/soarlite`), then
`PYTHONPATH=python`.

Windows, natively (Rust's `x86_64-pc-windows-gnu` toolchain, no C compiler): mimalloc is the
only part that needs one, so build without it and copy the DLL in as a `.pyd`:

```sh
cargo build --release -p soar-py --no-default-features
cp target/release/_soarlite.dll python/soarlite/_soarlite.pyd
```

pysoarlib runs on it unchanged when `Python_sml_ClientInterface` is bound to `soarlite.sml`
before pysoarlib is imported (`sys.modules["Python_sml_ClientInterface"] = soarlite.sml`). The
module provides what pysoarlib calls: output handlers (`AddOutputHandler`, called after each
output phase for commands just added under that attribute), the before/after
agent-reinitialized events (fired around `init-soar`), the identifier-level `Create*WME`
methods, element-level `Update` and `DestroyWME` (an identifier is destroyed with its
client-made children), `SetAutoCommit`, and `CreateRemoteConnection`, which returns a kernel
whose `HadError()` is true.

Semantics follow SML: input changes are made at the agent's next input phase, in the order
made (elements made on the client have timetag 0 until then); `Update` removes and re-adds
with a new timetag; a new identifier takes the first letter of its attribute (`I` for `S` or a
non-letter); commands are the identifiers just added on the output link (cleared after each
apply phase); the update event runs after every output phase. `ExecuteCommandLine` returns a
command's output as its result, except `run`, whose trace goes to the print event.

Not provided: remote connections and threads (the kernel runs in the caller's thread), XML
events, run events other than before-input-phase, production events, `SpawnDebugger` (phase 6c),
and keeping client input across `init-soar`.

Checks (tools/py): `pycmp.py DRIVER ARGS` runs a driver on Soar 9.6.6 and on Soar-Lite and
compares the transcripts; drivers `waterjug.py` (Soar's Water Jug agents) and
`gridworld/gridworld.py` (a small Eaters-like world).
