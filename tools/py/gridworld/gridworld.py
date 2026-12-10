"""A small Eaters-like grid world driven through the SML client interface, for phase 6b's
acceptance check: the same driver runs on Soar 9.6.6 (KERNEL=soar) and on Soar-Lite
(KERNEL=rust), and the two transcripts must be identical.

The world is a square grid with walls on the border and some inside, normal food (5 points)
and bonus food (10 points), made from SEED with Python's own generator (so both kernels see the
same map). The input link holds:
  ^eater <e>   with ^x ^y ^score (updated when they change)
  ^sensor <s>  with ^north ^south ^east ^west <cell>, each <cell> ^content wall|empty|
               normalfood|bonusfood (the sensor is destroyed and made again after every move,
               so identifiers are made and removed)
  ^step N      (updated every output phase, so it blinks)
  ^done yes    (added when no food is left or after MAX moves)
The agent answers with a command (<ol> ^move <m>) (<m> ^direction <dir>); the world moves the
eater, eats, and adds ^status complete to the command.

Usage: KERNEL=soar|rust gridworld.py [SEED] [SIZE] [MAX] [WATCH]"""
import os, random, sys
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), '..'))
import kernelsel
from kernelsel import sml

seed = int(sys.argv[1]) if len(sys.argv) > 1 else 1
size = int(sys.argv[2]) if len(sys.argv) > 2 else 7
max_moves = int(sys.argv[3]) if len(sys.argv) > 3 else 60
watch = sys.argv[4] if len(sys.argv) > 4 else '1'

R = random.Random(seed)
grid = {}
for y in range(size):
    for x in range(size):
        if x in (0, size - 1) or y in (0, size - 1):
            grid[x, y] = 'wall'
        else:
            r = R.random()
            grid[x, y] = 'wall' if r < 0.1 else 'bonusfood' if r < 0.25 else 'normalfood' if r < 0.75 else 'empty'
ex, ey = 1, 1
grid[ex, ey] = 'empty'
score = 0
moves = 0
DIRS = {'north': (0, -1), 'south': (0, 1), 'east': (1, 0), 'west': (-1, 0)}

log = []
k = kernelsel.kernel()
agent = k.CreateAgent('eater')
agent.RegisterForPrintEvent(sml.smlEVENT_PRINT, lambda i, u, a, m: log.append(m), None)
agent.ExecuteCommandLine('srand %d' % seed)
here = os.path.dirname(os.path.abspath(__file__))
if not agent.LoadProductions(os.path.join(here, 'eater.soar')):
    print('load failed'); sys.exit(1)
agent.ExecuteCommandLine('watch %s' % watch)

il = agent.GetInputLink()
eater = agent.CreateIdWME(il, 'eater')
wx = agent.CreateIntWME(eater, 'x', ex)
wy = agent.CreateIntWME(eater, 'y', ey)
wscore = agent.CreateIntWME(eater, 'score', score)
wstep = agent.CreateIntWME(il, 'step', 0)
sensor = None
done = None


def make_sensor():
    global sensor
    if sensor is not None:
        agent.DestroyWME(sensor)
    sensor = agent.CreateIdWME(il, 'sensor')
    for d, (dx, dy) in sorted(DIRS.items()):
        c = agent.CreateIdWME(sensor, d)
        agent.CreateStringWME(c, 'content', grid[ex + dx, ey + dy])


def food_left():
    return any(v in ('normalfood', 'bonusfood') for v in grid.values())


make_sensor()
agent.Commit()


def on_update(event, data, kernel, flags):
    global ex, ey, score, moves, done
    n = agent.GetNumberCommands()
    for i in range(n):
        cmd = agent.GetCommand(i)
        name = cmd.GetCommandName()
        d = cmd.GetParameterValue('direction')
        if name == 'move' and d in DIRS:
            dx, dy = DIRS[d]
            if grid[ex + dx, ey + dy] != 'wall':
                ex, ey = ex + dx, ey + dy
                score += {'normalfood': 5, 'bonusfood': 10}.get(grid[ex, ey], 0)
                grid[ex, ey] = 'empty'
            moves += 1
            log.append('[world] move %s to (%d,%d) score %d timetag %d\n' % (d, ex, ey, score, cmd.GetTimeTag()))
            cmd.AddStatusComplete()
        else:
            log.append('[world] bad command %s\n' % name)
            cmd.AddStatusError()
    if n:
        if wx.GetValue() != ex:
            agent.Update(wx, ex)
        if wy.GetValue() != ey:
            agent.Update(wy, ey)
        if wscore.GetValue() != score:
            agent.Update(wscore, score)
        make_sensor()
    agent.Update(wstep, wstep.GetValue() + 1)
    if done is None and (not food_left() or moves >= max_moves):
        done = agent.CreateStringWME(il, 'done', 'yes')
    agent.Commit()


k.RegisterForUpdateEvent(sml.smlEVENT_AFTER_ALL_OUTPUT_PHASES, on_update, None)
agent.RunSelf(max_moves * 3 + 10)
sys.stdout.write(''.join(log))
print('\n[end] moves %d score %d food left %s' % (moves, score, food_left()))
print(agent.ExecuteCommandLine('print --depth 3 i1').rstrip())
print(agent.ExecuteCommandLine('stats').splitlines()[0] if False else '')
kernelsel.finish(k, agent)
