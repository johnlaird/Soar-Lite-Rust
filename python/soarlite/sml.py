"""Soar 9.6.6's Python SML client interface (Python_sml_ClientInterface) on Soar-Lite.

The classes and methods keep SML's names and calling conventions: Kernel, Agent, Identifier,
WMElement (StringElement, IntElement, FloatElement), the event ids, and the callback
signatures. The kernel is embedded: there is no connection, no remote client, and one thread.

Input changes are buffered and made at the agent's next input phase, as SML does; elements made
on the client have timetag 0 until then. Output is read after each output phase; the commands
are the identifiers just added on the output link (cleared after each apply phase, as SML's
automatic change tracking does)."""

from . import _soarlite

# Event ids (values as in Soar 9.6.6's SML)
smlEVENT_AFTER_DECISION_CYCLE = 29
smlEVENT_PRINT = 47
smlEVENT_BEFORE_INPUT_PHASE = 13
smlEVENT_AFTER_ALL_OUTPUT_PHASES = 53
smlEVENT_BEFORE_AGENT_REINITIALIZED = 43
smlEVENT_AFTER_AGENT_REINITIALIZED = 44

smlRunFlags = 0

# Run states (sml_Events.h smlRunState)
sml_RUNSTATE_STOPPED = 0
sml_RUNSTATE_INTERRUPTED = 1
sml_RUNSTATE_RUNNING = 2
sml_RUNSTATE_HALTED = 3


class WMElement(object):
    """An element of working memory as the client holds it."""

    def __init__(self, agent, parent, attr, handle, kind, value):
        self._agent = agent
        self._parent = parent
        self._attr = attr
        self._h = handle
        self._kind = kind
        self._value = value
        self._out_tt = None

    def GetAttribute(self):
        return self._attr

    def GetIdentifier(self):
        return self._parent

    def GetIdentifierName(self):
        return self._parent.GetValueAsString()

    def GetValueType(self):
        return self._kind

    def GetValueAsString(self):
        if self._kind == "float":
            return repr(float(self._value))
        return str(self._value)

    def GetTimeTag(self):
        if self._out_tt is not None:
            return self._out_tt
        return self._agent._a.timetag(self._h) if self._h else 0

    def IsIdentifier(self):
        return False

    def IsJustAdded(self):
        return False

    def ConvertToIdentifier(self):
        return self if self.IsIdentifier() else None

    # SML's element-level forms of Agent.Update and Agent.DestroyWME (used by pysoarlib)
    def Update(self, value):
        return self._agent.Update(self, value)

    def DestroyWME(self):
        return self._agent.DestroyWME(self)


class StringElement(WMElement):
    def GetValue(self):
        return self._value


class IntElement(WMElement):
    def GetValue(self):
        return self._value


class FloatElement(WMElement):
    def GetValue(self):
        return self._value


class Identifier(WMElement):
    """An identifier: the input link, one the client made, or one on the output link."""

    def __init__(self, agent, parent, attr, handle, known, number, name=None):
        WMElement.__init__(self, agent, parent, attr, handle, "id", None)
        self._known = known
        self._n = number
        self._name = name
        self._children = []
        self._just_added = False

    def _ref(self):
        return (self._known, self._n)

    def IsIdentifier(self):
        return True

    def IsJustAdded(self):
        return self._just_added

    def GetValueAsString(self):
        if self._name is None:
            self._name = self._agent._a.id_name(self._known, self._n)
        return self._name or ""

    GetIdentifierSymbol = GetValueAsString

    def GetCommandName(self):
        return self._attr

    def GetNumberChildren(self):
        return len(self._children)

    def GetChild(self, i):
        return self._children[i] if 0 <= i < len(self._children) else None

    def FindByAttribute(self, attr, index):
        for c in self._children:
            if c.GetAttribute() == attr:
                if index == 0:
                    return c
                index -= 1
        return None

    def GetParameterValue(self, attr):
        c = self.FindByAttribute(attr, 0)
        return None if c is None else c.GetValueAsString()

    # SML's identifier-level forms of the Agent.Create*WME methods (used by pysoarlib)
    def CreateStringWME(self, attr, value):
        return self._agent.CreateStringWME(self, attr, value)

    def CreateIntWME(self, attr, value):
        return self._agent.CreateIntWME(self, attr, value)

    def CreateFloatWME(self, attr, value):
        return self._agent.CreateFloatWME(self, attr, value)

    def CreateIdWME(self, attr):
        return self._agent.CreateIdWME(self, attr)

    def CreateSharedIdWME(self, attr, shared):
        return self._agent.CreateSharedIdWME(self, attr, shared)

    def AddStatusComplete(self):
        self._agent.CreateStringWME(self, "status", "complete")

    def AddStatusError(self):
        self._agent.CreateStringWME(self, "status", "error")

    def AddErrorCode(self, code):
        self._agent.CreateIntWME(self, "error-code", code)


class Agent(object):
    def __init__(self, kernel, name):
        self._kernel = kernel
        self._name = name
        self._a = _soarlite.Agent()
        self._print = []
        self._run_events = []
        self._input_link = Identifier(self, None, "input-link", 0, True, self._a.input_link())
        self._output_link = None
        self._out_ids = {}
        self._out_elems = {}
        self._last_result = ""
        self._output_handlers = []
        self._a.set_update_handler(self._after_output)

    # -- events --

    def RegisterForPrintEvent(self, id, func, userData, ignoreOwnEchos=True, addToBack=True):
        self._print.append((func, userData))
        return len(self._print)

    def UnregisterForPrintEvent(self, cb_id):
        if 0 < cb_id <= len(self._print):
            self._print[cb_id - 1] = None
        return True

    def RegisterForRunEvent(self, id, func, userData, addToBack=True):
        self._run_events.append((id, func, userData))
        if id == smlEVENT_BEFORE_INPUT_PHASE:
            self._a.set_input_handler(self._before_input)
        return len(self._run_events)

    def UnregisterForRunEvent(self, cb_id):
        if 0 < cb_id <= len(self._run_events):
            self._run_events[cb_id - 1] = None
        return True

    def AddOutputHandler(self, commandName, func, userData, addToBack=True):
        """SML's output handler: func(userData, agentName, commandName, outputWme) is called,
        after each output phase, for each command just added on the output link under
        ^commandName."""
        self._output_handlers.append((commandName, func, userData))
        return len(self._output_handlers)

    def RemoveOutputHandler(self, cb_id):
        if 0 < cb_id <= len(self._output_handlers):
            self._output_handlers[cb_id - 1] = None
        return True

    def _fire_output_handlers(self):
        if not any(self._output_handlers):
            return
        for w in list(self.Commands()):
            if w is None or w._parent is not self._output_link:
                continue
            for h in list(self._output_handlers):
                if h is not None and h[0] == w._attr:
                    h[1](h[2], self._name, w._attr, w)

    def _before_input(self):
        self._flush_prints()
        for e in list(self._run_events):
            if e is not None and e[0] == smlEVENT_BEFORE_INPUT_PHASE:
                e[1](smlEVENT_BEFORE_INPUT_PHASE, e[2], self, 0)

    def SendSVSInput(self, text):
        self._a.svs_input(text)

    def SVSQuery(self, q):
        return self._a.svs_query(q)

    def GetSVSOutput(self):
        return ""

    def _flush_prints(self, extra=""):
        texts = self._a.take_prints()
        if extra:
            texts.append(extra)
        for t in texts:
            for p in self._print:
                if p is not None:
                    p[0](smlEVENT_PRINT, p[1], self, t)

    def _after_output(self):
        self._flush_prints()
        self._read_output()
        self._fire_output_handlers()
        self._kernel._fire_update(self)

    # -- commands --

    def GetAgentName(self):
        return self._name

    def GetKernel(self):
        return self._kernel

    def ExecuteCommandLine(self, line, echoResults=False, noFilter=False):
        words = line.split()
        reinit = words[:1] == ["init-soar"] or words[:2] == ["soar", "init"]
        if reinit:
            self._kernel._fire_agent_event(smlEVENT_BEFORE_AGENT_REINITIALIZED, self)
        printed, result = self._a.execute(line)
        self._flush_prints(printed)
        self._last_result = result
        if reinit:
            self._kernel._fire_agent_event(smlEVENT_AFTER_AGENT_REINITIALIZED, self)
        return result

    def SpawnDebugger(self, port=-1, jarpath=None):
        return False

    def KillDebugger(self):
        return False

    def GetLastCommandLineResult(self):
        return True

    def LoadProductions(self, path, echoResults=True):
        r = self.ExecuteCommandLine("source {%s}" % path)
        return "Error" not in r

    def InitSoar(self):
        return self.ExecuteCommandLine("init-soar")

    def RunSelf(self, n, step=None):
        return self.ExecuteCommandLine("run %d" % n)

    def RunSelfForever(self):
        return self.ExecuteCommandLine("run")

    def GetRunState(self):
        return sml_RUNSTATE_HALTED if self._a.halted() else sml_RUNSTATE_STOPPED

    def StopSelf(self):
        self._a.stop()
        return True

    # -- input --

    def GetInputLink(self):
        return self._input_link

    GetILink = GetInputLink

    def _add(self, parent, attr, kind, value, cls):
        h = self._a.add(parent._known, parent._n, attr, kind, value)
        w = cls(self, parent, attr, h, kind, value)
        parent._children.append(w)
        return w

    def CreateStringWME(self, parent, attr, value):
        return self._add(parent, attr, "string", str(value), StringElement)

    def CreateIntWME(self, parent, attr, value):
        return self._add(parent, attr, "int", int(value), IntElement)

    def CreateFloatWME(self, parent, attr, value):
        return self._add(parent, attr, "float", float(value), FloatElement)

    def CreateIdWME(self, parent, attr):
        n = self._a.new_id()
        h = self._a.add(parent._known, parent._n, attr, "id", (False, n))
        w = Identifier(self, parent, attr, h, False, n)
        parent._children.append(w)
        return w

    def CreateSharedIdWME(self, parent, attr, shared):
        h = self._a.add(parent._known, parent._n, attr, "id", shared._ref())
        w = Identifier(self, parent, attr, h, shared._known, shared._n)
        w._children = shared._children
        parent._children.append(w)
        return w

    def Update(self, wme, value):
        """A removal and an addition with a new timetag (blink-if-no-change)."""
        if self._a is None:
            return False
        self._a.remove(wme._h)
        kind = wme._kind
        v = {"string": str, "int": int, "float": float}[kind](value)
        wme._h = self._a.add(wme._parent._known, wme._parent._n, wme._attr, kind, v)
        wme._value = v

    def DestroyWME(self, wme):
        if self._a is None:  # the agent was destroyed; SML's client returns false here
            return False
        if isinstance(wme, Identifier) and not wme._known:
            # SML removes an identifier's client-made children with it
            for c in list(wme._children):
                self.DestroyWME(c)
        self._a.remove(wme._h)
        p = wme._parent
        if p is not None and wme in p._children:
            p._children.remove(wme)
        return True

    def Commit(self):
        return True

    def IsCommitRequired(self):
        return False

    # -- output --

    def _read_output(self):
        rows = self._a.output()
        ids = {}
        old = self._out_elems
        elems = {}
        ol = self._a.output_link()
        if self._output_link is None and any(r[0] == ol for r in rows):
            self._output_link = Identifier(self, None, "output-link", 0, True, ol, None)
        if self._output_link is not None:
            self._output_link._children = []
            ids[ol] = self._output_link
        for (idn, idname, attr, kind, text, vid, tt) in sorted(rows, key=lambda r: r[6]):
            if idn not in ids:
                ids[idn] = Identifier(self, None, "", 0, True, idn, idname)
                ids[idn]._name = idname
            parent = ids[idn]
            if kind == "id":
                if tt in old and isinstance(old[tt], Identifier):
                    w = old[tt]
                    w._children = []
                else:
                    w = Identifier(self, parent, attr, 0, True, vid)
                w._parent = parent
                ids.setdefault(vid, w)
            else:
                v = {"string": str, "int": int, "float": float}[kind](text)
                cls = {"string": StringElement, "int": IntElement, "float": FloatElement}[kind]
                w = cls(self, parent, attr, 0, kind, v)
            w._out_tt = tt
            elems[tt] = w
            parent._children.append(w)
        # the identifier elements' children are the identifiers' own
        for tt, w in elems.items():
            if isinstance(w, Identifier) and w._n in ids and ids[w._n] is not w:
                w._children = ids[w._n]._children
        cmds = set(self._a.commands())
        for tt, w in elems.items():
            if isinstance(w, Identifier):
                w._just_added = tt in cmds
        self._out_elems = elems

    def GetOutputLink(self):
        return self._output_link

    def GetNumberCommands(self):
        return len(self._a.commands())

    def GetCommand(self, i):
        cmds = self._a.commands()
        if 0 <= i < len(cmds):
            return self._out_elems.get(cmds[i])
        return None

    def Commands(self):
        for t in self._a.commands():
            yield self._out_elems.get(t)

    def ClearOutputLinkChanges(self):
        self._a.clear_output_changes()
        for w in self._out_elems.values():
            if isinstance(w, Identifier):
                w._just_added = False


class Kernel(object):
    """The embedded kernel: agents run in the caller's thread."""

    def __init__(self):
        self._agents = []
        self._update = []
        self._agent_events = []
        self._error = ""
        self._auto_commit = True

    @staticmethod
    def CreateKernelInCurrentThread(optimized=True, port=0):
        return Kernel()

    @staticmethod
    def CreateKernelInNewThread(port=0):
        return Kernel()

    @staticmethod
    def CreateRemoteConnection(sharedFileSystem=True, ipAddress=None, port=12121, ignoreOutput=False):
        k = Kernel()
        k._error = "Soar-Lite has no remote client connection (the kernel is embedded)"
        return k

    def SetAutoCommit(self, autoCommit):
        # Input changes are always buffered to the next input phase, so Commit is a no-op
        self._auto_commit = bool(autoCommit)

    def IsAutoCommitEnabled(self):
        return self._auto_commit

    def RegisterForAgentEvent(self, id, func, userData, addToBack=True):
        self._agent_events.append((id, func, userData))
        return len(self._agent_events)

    def UnregisterForAgentEvent(self, cb_id):
        if 0 < cb_id <= len(self._agent_events):
            self._agent_events[cb_id - 1] = None
        return True

    def _fire_agent_event(self, id, agent):
        for e in list(self._agent_events):
            if e is not None and e[0] == id:
                e[1](id, e[2], agent)

    def HadError(self):
        return bool(self._error)

    def GetLastErrorDescription(self):
        return self._error

    def CreateAgent(self, name):
        a = Agent(self, name)
        self._agents.append(a)
        return a

    def DestroyAgent(self, agent):
        if agent in self._agents:
            self._agents.remove(agent)
        # (the Rust agent holds the update handler, a bound method of the Python agent: a
        # cycle Python's collector cannot see; drop it so the agent's memory is freed)
        if agent._a is not None:
            agent._a.set_update_handler(None)
            agent._a = None
        return True

    def GetNumberAgents(self):
        return len(self._agents)

    def GetAgent(self, name):
        for a in self._agents:
            if a._name == name:
                return a
        return None

    def GetAgentByIndex(self, i):
        return self._agents[i]

    def RegisterForUpdateEvent(self, id, func, userData, addToBack=True):
        self._update.append((func, userData))
        return len(self._update)

    def UnregisterForUpdateEvent(self, cb_id):
        if 0 < cb_id <= len(self._update):
            self._update[cb_id - 1] = None
        return True

    def _fire_update(self, agent):
        for u in self._update:
            if u is not None:
                u[0](smlEVENT_AFTER_ALL_OUTPUT_PHASES, u[1], self, smlRunFlags)

    def ExecuteCommandLine(self, line, agentName=None, echoResults=False, noFilter=False):
        a = self.GetAgent(agentName) if agentName else (self._agents[0] if self._agents else None)
        return a.ExecuteCommandLine(line) if a else ""

    def RunAllAgents(self, n, step=None, interleave=None):
        return self._agents[0].RunSelf(n) if self._agents else ""

    def RunAllAgentsForever(self, interleave=None):
        return self._agents[0].RunSelfForever() if self._agents else ""

    def StopAllAgents(self):
        for a in self._agents:
            a.StopSelf()
        return True

    def Shutdown(self):
        for a in list(self._agents):
            self.DestroyAgent(a)

    def CheckForIncomingCommands(self):
        return False
