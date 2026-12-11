"""Drive tools/thor/thor-mini.soar through pysoarlib as THOR-Soar does: SoarClient with a
connector (input each input phase, output-command handlers with status replies, SGEL for
SVS), the agent run in pysoarlib's own thread, stopped from the connector, full_init, and
run again. Prints a log to compare across SML implementations.

Usage: python3 thordrive.py PYSOARLIB_SRC [remote]
  (the SML module is whatever Python_sml_ClientInterface the path gives)"""
import sys, time, threading
sys.path.insert(0, sys.argv[1])
from pathlib import Path
from pysoarlib.AgentConnector import AgentConnector
from pysoarlib.Config import Config
from pysoarlib.SoarClient import SoarClient
from pysoarlib.SoarWME import SoarWME

HERE = Path(__file__).resolve().parent
LOG = []
def log(s):
    LOG.append(s)

class Thor(AgentConnector):
    def __init__(self, client):
        AgentConnector.__init__(self, client)
        for c in ("move", "pickup", "put"):
            self.add_output_command(c)
        self.reset()
        self.stop_at = None

    def reset(self):
        self.x, self.y, self.holding = 0, 0, None
        self.objs = {"apple": (2, 1), "table": (3, 3), "chair": (0, 2)}
        self.self_id = None
        self.objs_id = None
        self.obj_ids = {}
        self.wx = SoarWME("x", 0)
        self.wy = SoarWME("y", 0)
        self.wh = None
        self.sent_svs = False
        self.ticks = 0

    def on_input_phase(self, il):
        self.ticks += 1
        if self.stop_at is not None and self.ticks == self.stop_at:
            log("connector: stop at tick %d" % self.ticks)
            self.client.stop()
        ag = self.client.agent
        if self.self_id is None:
            self.self_id = ag.CreateIdWME(il, "self")
            self.wx.add_to_wm(self.self_id)
            self.wy.add_to_wm(self.self_id)
            self.objs_id = ag.CreateIdWME(il, "objects")
            for n, (x, y) in sorted(self.objs.items()):
                o = ag.CreateIdWME(self.objs_id, "object")
                ag.CreateStringWME(o, "name", n)
                ag.CreateIntWME(o, "x", x)
                ag.CreateIntWME(o, "y", y)
                ag.CreateFloatWME(o, "size", 0.5)
                self.obj_ids[n] = o
        else:
            self.wx.set_value(self.x)
            self.wy.set_value(self.y)
            self.wx.update_wm()
            self.wy.update_wm()
        if self.holding and self.wh is None:
            self.wh = SoarWME("holding", self.holding)
            self.wh.add_to_wm(self.self_id)
        if self.holding and self.holding in self.obj_ids:
            ag.DestroyWME(self.obj_ids.pop(self.holding))
        # SVS: the scene follows the world
        if not self.sent_svs:
            for n, (x, y) in sorted(self.objs.items()):
                ag.SendSVSInput("add %s world v 0 0 0 1 0 0 0 1 0 0 0 1 p %d %d 0" % (n, x, y))
            ag.SendSVSInput("add self world b 0.5 p 0 0 0")
            self.sent_svs = True
        else:
            ag.SendSVSInput("change self p %d %d 0" % (self.x, self.y))

    def on_output_event(self, cmd, root):
        if cmd == "move":
            dx, dy = root.GetChildInt("dx"), root.GetChildInt("dy")
            self.x += dx
            self.y += dy
            log("out move %d %d -> %d %d (%s)" % (dx, dy, self.x, self.y, root.GetValueAsString()[:1]))
        elif cmd == "pickup":
            o = root.GetChildString("object")
            self.holding = o
            log("out pickup %s" % o)
        elif cmd == "put":
            o = root.GetChildString("object")
            log("out put %s" % o)
        root.AddStatusComplete()

    def on_init_soar(self):
        log("connector: on_init_soar")
        for w in (self.wx, self.wy):
            w.remove_from_wm()
        if self.wh is not None:
            self.wh.remove_from_wm()
        self.reset()

remote = len(sys.argv) > 2 and sys.argv[2] == "remote"
cfg = Config(agent_name="soar1" if remote else "thor", kernel_port=int(sys.argv[3]) if len(sys.argv) > 3 else 12121, agent_source=HERE / "thor-mini.soar",
             source_output="none", watch_level=1, remote_connection=remote, source_remote_agent=remote,
             write_to_stdout=False)
client = SoarClient(cfg, print_handler=lambda s: log("ph: " + s))
def pe(m):
    # (one line per entry: how SML splits the text into print events may differ)
    for l in m.splitlines():
        if l.strip():
            log("pe: " + l.rstrip())
client.add_print_event_handler(pe)
thor = Thor(client)
client.add_connector("thor", thor)
client.connect()

def wait():
    t0 = time.time()
    while client.is_running and time.time() - t0 < 60:
        time.sleep(0.01)
    log("stopped: running=%s" % client.is_running)

# 1: run forever in pysoarlib's thread; the connector stops it
thor.stop_at = 9
client.start()
time.sleep(0.05)
wait()
log("print: " + client.execute_command("print --depth 3 i2"))
log("last ok: %s" % client.agent.GetLastCommandLineResult())
client.execute_command("print nosuchthing")
log("bad cmd ok: %s" % client.agent.GetLastCommandLineResult())
# 2: init and run a fixed number of steps in the thread
thor.stop_at = None
client.full_init()
log("after init: " + client.execute_command("print --depth 3 i2"))
client.start(1)
wait()
log("after 1: " + client.execute_command("print --depth 3 i2"))
client.start(29)
wait()
log("svs: " + client.execute_command("svs S1.scene.world.self"))
client.kill()

for line in LOG:
    for l in line.splitlines():
        if l.strip():
            print(l.rstrip())
