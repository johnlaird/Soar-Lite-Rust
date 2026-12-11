# SML protocol and Java debugger: survey (phase 0)

Source: SoarGroup/Soar, branch `fix/lean4-kernel-defects` at commit `2b8dae987` (2026-11-13), the
last commit before the Soar 9.6.6 zip was built (see docs/inputs.md). Paths below are in that
tree. This is a map for phases 6a to 6c, not a specification.

## How the debugger reaches a kernel

- `SoarJavaDebugger.jar` normally starts a **local** kernel in its own process through JNI
  (`libJava_sml_ClientInterface.so` loading `libSoar.so`). A Rust kernel cannot be loaded that way
  without re-implementing the C++ client library, so Soar-Lite serves the debugger over the
  network: the debugger is started with `-remote [-ip H] [-port P] [-agent NAME]`
  (`Java/Debugger/src/edu/umich/soar/debugger/SWTApplication.java`) and connects to a listener in
  the Rust kernel. The debugger's own SML client (C++, through JNI) then speaks the wire protocol
  below, so the Rust side only has to be a correct SML **server**.
- Default port 12121 (`sml_Connection.h`, `kDefaultSMLPort`). `Agent::SpawnDebugger`
  (`Core/ClientSML/src/sml_ClientAgent.cpp`) launches `java -jar SoarJavaDebugger.jar -remote
  -port P -agent NAME`; the CLI's `debug port` prints the listener port (`cli_debug.cpp`).
  Soar-Lite's embedding API should spawn the debugger the same way.

## Wire protocol

- Framing (`Core/ConnectionSML/src/sock_DataSender.cpp`): each message is a 4-byte big-endian
  length followed by that many bytes of XML text. One TCP connection per client.
- Messages are ElementXML documents (`Core/ElementXML`): `<sml smlversion="1.0"
  doctype="call|response|notify" soarVersion=… id="N" [ack="N"]>`, with a `<command name="…">`
  child holding `<arg param="…" type="…">value</arg>` elements for calls, and `<result>` or
  `<error>` for responses (`sml_Names.cpp`: `kTagSML`, `kTagCommand`, `kTagArg`, `kTagResult`,
  `kTagError`, ...; `sml_MessageSML.cpp`, `sml_AnalyzeXML.cpp`).
- Calls are synchronous (the client waits for the response with the matching `ack`); events are
  `doctype="call"` messages the kernel sends to the client, which answers them.
- 36 command names (`kCommand_*` in `sml_Names.cpp`), handled in
  `Core/KernelSML/src/sml_KernelSMLHandlers.cpp`: `create_agent`, `destroy_agent`,
  `get_agent_list`, `get_input_link`, `get_output_link`, `run`, `input`, `output`,
  `stop_on_output`, `register_for_event`, `unregister_for_event`, `event`, `fire_event`,
  `suppress_event`, `check_for_incoming_commands`, `set_interrupt_check_rate`, `shutdown`,
  `version`, `is_running`, `get_connections`, `set_connection_info`, `get_all_input`,
  `get_all_output`, `get_run_state`, `is_production_loaded`, `send_client_message`,
  `on_run_list`, `last_run_result`, `initial_time_tag`, `output_init`, `convert_identifier`,
  `get_listener_port`, `cmdline` (with an option for XML output), and `svs_input`,
  `svs_output`, `svs_query` (out of scope: SVS).

## Events

`Core/ConnectionSML/src/sml_Events.h` defines about 60 events in groups: system, run (phases,
decision cycles, run start/stop, interrupt, halt), production (added, removed, fired,
retracted), agent (created, destroyed, reinitialized), working-memory (input and output phase
callbacks), print (`echo`, `print`), RHS (user functions, filters, client messages), XML
(`xml_trace_output`, `xml_input_received`), update (after all output phases) and string events.

The debugger registers for (from `Java/Debugger`):

| Event | Use |
|---|---|
| `smlEVENT_SYSTEM_START`, `SYSTEM_STOP` | run/stop state of the toolbar |
| `smlEVENT_SYSTEM_PROPERTY_CHANGED` | kernel settings changed elsewhere |
| `smlEVENT_INTERRUPT_CHECK` | keeping the UI responsive during long runs |
| `smlEVENT_AFTER_AGENT_CREATED`, `BEFORE_AGENT_DESTROYED`, `AFTER_AGENT_REINITIALIZED` | agent list and window refresh |
| `smlEVENT_AFTER_DECISION_CYCLE` | refreshing views after each step |
| `smlEVENT_PRINT`, `smlEVENT_ECHO` | the text trace window |
| `smlEVENT_XML_TRACE_OUTPUT` | the structured trace window (fold-out tree) |
| `smlEVENT_AFTER_ALL_OUTPUT_PHASES` | update events while running |

## Commands the debugger issues

The debugger drives the kernel almost entirely through `cmdline` (`ExecuteCommandLine` for text,
`ExecuteCommandLineXML` for structured results in `doc/DocumentThread*.java`). Strings found
in its menus and views: `run`, `run 1000`, `step`, `stop-soar`, `soar init`, `soar stop-phase`,
`print <s>`, `print <o>`, `print --stack`, `print --depth`, `print --internal`, `print --chunks`,
`print --justifications`, `print --all`, `matches`, `preferences`, `trace` with
`--wmes --timetags --productions --preferences --phases --decisions --level --loading
--justifications --fullwmes --nowmes --chunks --backtracing --learning`, `source`, `pwd`,
`rete-net --save/--load`, `output log ...`, `help`. Its views therefore depend on the text and
XML output of the user command set (phase 6a) being faithful.

## XML trace

`Core/shared/soar_TraceNames.h` defines 126 tag and attribute names (`trace`, `state`,
`operator`, `phase`, `subphase`, `production`, `wme`, `adding_wme`, `removing_wme`,
`preference`, `warning`, `error`, `candidate`, `left-matches`, `right-matches`, ...). The
kernel emits them through `xml_begin_tag`, `xml_end_tag`, `xml_att_val` and `xml_object`
(`Core/SoarKernel/src/shared/xml.cpp`), called from about 20 files (decide.cpp, run_soar.cpp,
rete.cpp, print.cpp, trace.cpp, working_memory.cpp, ...). Chunking, RL, episodic memory and WMA
emitters are out of scope.

## User command set (for phase 6a)

`Core/CLI/src/cli_CommandLineInterface.cpp` registers 32 top-level commands: alias, cd, chunk,
debug, decide, dirs, echo, epmem, explain, gp, help, learn, load, ls, output, popd,
preferences, print, production, pushd, pwd, rl, run, save, smem, soar, sp, stats, visualize,
trace, wm, svs. `cli_Aliases.h` adds about 60 default aliases (`p`, `s`, `wmes`, `matches`,
`excise`, `source`, `srand`, `watch` via `w`, `init`, `stop-soar` via `stop`, ...). Under
PLAN.md assumption 2, chunk/learn/rl/epmem/svs/wma are parsed and warn.

## Risks noted

- The debugger's local-kernel mode cannot be used; acceptance in 6c must be with `-remote`.
- `cmdline` XML results (`ExecuteCommandLineXML`) need the same structure as the C++ CLI's
  `m_XMLResult` builders, which have no specification beyond the code.
- Event ordering relative to the print stream (print events interleaved with run events) is
  observable in the debugger and must follow `sml_AgentSML.cpp` / `sml_KernelHelpers.cpp`.
