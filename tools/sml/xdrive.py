"""Drive an X display through XTEST (python-xlib): click X Y | type TEXT | key NAME | sleep S | shot FILE.
usage: DISPLAY=:99 xdrive.py ACTION... e.g. click 22 912 sleep 2 shot /tmp/a.png"""
import sys, time, subprocess
from Xlib import X, XK, display
from Xlib.ext import xtest
d = display.Display()

def click(x, y):
    d.screen().root.warp_pointer(x, y); d.sync()
    xtest.fake_input(d, X.ButtonPress, 1); d.sync(); time.sleep(0.05)
    xtest.fake_input(d, X.ButtonRelease, 1); d.sync()

SHIFTED = '~!@#$%^&*()_+{}|:"<>?ABCDEFGHIJKLMNOPQRSTUVWXYZ'
NAMES = {' ': 'space', '<': 'less', '>': 'greater', '-': 'minus', '^': 'asciicircum', '*': 'asterisk',
         '.': 'period', '/': 'slash', '_': 'underscore', '=': 'equal', '(': 'parenleft', ')': 'parenright',
         '|': 'bar', ':': 'colon', '"': 'quotedbl', '\'': 'apostrophe', ',': 'comma', '+': 'plus', '!': 'exclam'}

def key(name, shift=False):
    code = d.keysym_to_keycode(XK.string_to_keysym(name))
    sh = d.keysym_to_keycode(XK.string_to_keysym('Shift_L'))
    if shift: xtest.fake_input(d, X.KeyPress, sh)
    xtest.fake_input(d, X.KeyPress, code); xtest.fake_input(d, X.KeyRelease, code)
    if shift: xtest.fake_input(d, X.KeyRelease, sh)
    d.sync(); time.sleep(0.02)

def type_(s):
    for ch in s: key(NAMES.get(ch, ch), ch in SHIFTED)

a = sys.argv[1:]
i = 0
while i < len(a):
    op = a[i]
    if op == 'click': click(int(a[i+1]), int(a[i+2])); i += 3
    elif op == 'type': type_(a[i+1]); i += 2
    elif op == 'key': key(a[i+1]); i += 2
    elif op == 'sleep': time.sleep(float(a[i+1])); i += 2
    elif op == 'shot': subprocess.run(['import', '-window', 'root', a[i+1]], check=True); i += 2
    else: sys.exit('bad op ' + op)
