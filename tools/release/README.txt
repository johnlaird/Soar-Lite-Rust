Soar-Lite (Rust) 0.0.2 for Windows (x86-64)
===========================================

Files
  soar-sml.exe          Soar-Lite kernel that SML clients connect to over a socket, like a
                        Soar 9.6.6 kernel made with CreateKernelInNewThread(port). The Soar
                        Java Debugger connects to it with -remote.
  soar-lite.exe         Soar-Lite command line (like SoarCLI).
  SoarLiteDebugger.bat  Starts soar-sml.exe and the Soar 9.6.6 Java Debugger connected to it.

Set up (once)
  1. Unzip SoarSuite_9.6.6 (needs Java, as for Soar's own debugger).
  2. Copy this SoarLite folder into the SoarSuite_9.6.6 folder, next to
     SoarJavaDebugger.bat.

Run with the debugger
  Double-click SoarLiteDebugger.bat, or drop a .soar file on it, or from a command prompt:
      SoarLite\SoarLiteDebugger.bat C:\path\to\agent.soar
  A console window "Soar-Lite kernel" opens (the kernel; its sourcing output appears in
  it), then the debugger. The debugger's title bar shows the agent soar1. File > Load
  source file, the command box, Run/Step/Stop and the watch levels all go to Soar-Lite.
  The first time, Windows may ask whether soar-sml.exe may use the network (it listens
  on port 12121, as Soar's own kernel does): allow it for private networks.
  Closing the debugger leaves the kernel window open: close it (or press Ctrl+C there) to
  stop the kernel.

  By hand (another port or agent name):
      soar-sml.exe --port 12121 --agent soar1 --source C:\path\to\agent.soar
      javaw -Djava.library.path=bin -jar bin\SoarJavaDebugger.jar -remote -port 12121 -agent soar1
  (the second line from the SoarSuite_9.6.6 folder, after running Soar's setup.bat once)

Command line
      soar-lite.exe                         interactive, like SoarCLI (exit to quit)
      soar-lite.exe -s C:\path\agent.soar   sources the file first, then interactive
      soar-lite.exe --commands cmds.txt     runs the commands in the file

#L Scope: parser, working memory and preferences, all RHS functions, Rete matching, the
#L decision cycle, semantic memory, the full command set, the SML protocol for the debugger.
#L Not included: episodic memory, reinforcement learning, working-memory activation,
#L chunking, SVS.
#R Scope: everything in the Lite build (parser, working memory and preferences, all RHS functions,
#R Rete matching, the decision cycle, semantic memory, the full command set, the SML protocol
#R for the debugger), plus reinforcement learning, working-memory activation, episodic
#R memory, chunking and SVS. Not yet included from SVS: the viewer and the inspection
#R commands beyond the scene graph.
#R `chunk merge-justifications` (on by default) drops repeated conditions from
#R justifications; turn it off to print justifications exactly as Soar 9.6.6 does.
