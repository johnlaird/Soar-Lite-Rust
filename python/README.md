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

Semantics follow SML: input changes are made at the agent's next input phase, in the order
made (elements made on the client have timetag 0 until then); `Update` removes and re-adds
with a new timetag; a new identifier takes the first letter of its attribute (`I` for `S` or a
non-letter); commands are the identifiers just added on the output link (cleared after each
apply phase); the update event runs after every output phase. `ExecuteCommandLine` returns a
command's output as its result, except `run`, whose trace goes to the print event.

Not provided: remote connections and threads (the kernel runs in the caller's thread), XML
events, run events other than the update event, production events, `SpawnDebugger` (phase 6c),
and keeping client input across `init-soar`.

Checks (tools/py): `pycmp.py DRIVER ARGS` runs a driver on Soar 9.6.6 and on Soar-Lite and
compares the transcripts; drivers `waterjug.py` (Soar's Water Jug agents) and
`gridworld/gridworld.py` (a small Eaters-like world).
