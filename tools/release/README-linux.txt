Soar-Lite (Rust) 0.0.3 for Linux (x86-64)
=========================================

Needs x86-64 Linux with glibc 2.34 or later (Ubuntu 22.04, Debian 12, RHEL 9 or newer).

Files
  soar-lite              Soar-Lite command line (like SoarCLI).
  soar-sml               Soar-Lite kernel that SML clients connect to over a socket, like a
                         Soar 9.6.6 kernel made with CreateKernelInNewThread(port). The Soar
                         Java Debugger connects to it with -remote.
  soar-lite-debugger.sh  Starts soar-sml and the Soar 9.6.6 Java Debugger connected to it.
  python/soarlite        Python module with the names of Soar's Python SML interface
                         (import soarlite.sml as sml); see python/README.md.

Command line
      ./soar-lite                         interactive, like SoarCLI (exit to quit)
      ./soar-lite -s path/agent.soar      sources the file first, then interactive
      ./soar-lite --commands cmds.txt     runs the commands in the file, then exits

Run with the debugger
  1. Unpack SoarSuite_9.6.6 (needs Java, as for Soar's own debugger).
  2. Copy this SoarLite folder into the SoarSuite_9.6.6 folder, next to
     SoarJavaDebugger.sh.
  3. SoarLite/soar-lite-debugger.sh [path/agent.soar]
  The kernel's sourcing output appears in the terminal; the debugger's title bar shows the
  agent soar1. File > Load source file, the command box, Run/Step/Stop and the watch levels
  all go to Soar-Lite. Closing the debugger stops the kernel. PORT=N picks another port
  (default 12121, as Soar's own kernel).

  By hand:
      ./soar-sml --port 12121 --agent soar1 --source path/agent.soar
      java -Djava.library.path=bin -jar bin/SoarJavaDebugger.jar -remote -port 12121 -agent soar1
  (the second line from the SoarSuite_9.6.6 folder, after running Soar's setup.sh once)

Python
      PYTHONPATH=/path/to/SoarLite/python python3 -c "import soarlite.sml as sml; ..."
  (needs Python 3.8 or later). Code written for Soar's own module
  (import Python_sml_ClientInterface as sml), such as pysoarlib, runs unchanged with this
  folder on PYTHONPATH in place of Soar's lib folder.

#L Scope: parser, working memory and preferences, all RHS functions, Rete matching, the
#L decision cycle, semantic memory, the full command set, the SML protocol for the debugger,
#L the embedding API with Python bindings. Not included: episodic memory, reinforcement
#L learning, working-memory activation, chunking, SVS (their commands are accepted and warn).
#R Scope: everything in the Lite build (parser, working memory and preferences, all RHS functions,
#R Rete matching, the decision cycle, semantic memory, the full command set, the SML protocol
#R for the debugger, the embedding API with Python bindings), plus reinforcement learning,
#R working-memory activation, episodic memory, chunking and SVS (with the `svs` inspection
#R commands, svs_query and the viewer connection).
#R `chunk merge-justifications` (on by default) drops repeated conditions from
#R justifications; turn it off to print justifications exactly as Soar 9.6.6 does.
