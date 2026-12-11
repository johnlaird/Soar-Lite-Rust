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

Programs written for Soar's own module (`import Python_sml_ClientInterface`), such as
pysoarlib and THOR-Soar, run unchanged with this folder on `PYTHONPATH` in place of Soar's bin
folder: `Python_sml_ClientInterface.py` here is `soarlite.sml` under Soar's name.

Also as SML: the agent can run in another Python thread (pysoarlib's `SoarClient.start`; a run
releases the GIL, other threads can change input, read output and stop the agent meanwhile,
and their other commands wait for the run to end); `StopSelf` and `stop-soar` stop the run at
the end of its current step (a run by decisions stops at the stop phase); before-input-phase
run events, output handlers (`AddOutputHandler`), output notification, agent events
(created, destroyed, before/after init-soar); after `init-soar` the client's input-link
elements are added again (`WorkingMemory::Refresh`); `Kernel.AddRhsFunction` for `(exec ...)`;
`GetLastCommandLineResult`; `SendSVSInput` and `SVSQuery` (Soar-Rust build).

Not provided: remote connections (connect Soar's own Python module to soar-sml instead: the
same pysoarlib program runs that way with `remote_connection`), XML events, production
events, and `SpawnDebugger` (run the agent in soar-sml and attach the debugger there).

Checks: `tools/thor/thorcmp.py` runs a THOR-Soar-style pysoarlib program (connector, agent run
in its own thread, stop, init-soar, SVS) on Soar 9.6.6 in-process and remote, on this module
in-process, and on soar-sml through Soar's own client, and compares the transcripts.
tools/py: `pycmp.py DRIVER ARGS` runs a driver on Soar 9.6.6 and on Soar-Lite and
compares the transcripts; drivers `waterjug.py` (Soar's Water Jug agents) and
`gridworld/gridworld.py` (a small Eaters-like world).
