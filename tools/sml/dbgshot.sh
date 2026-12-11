#!/bin/sh
# Phase 6c: drive the Soar Java Debugger (headless, on Xvfb DISPLAY) connected to a Soar 9.6.6
# kernel (soar) or to soar-sml (rust) running water-jug, and take a screenshot after the same
# clicks. usage: DISPLAY=:99 tools/sml/dbgshot.sh soar|rust OUT.png
# (needs SOAR966 and swt.jar copied into $SOAR966/../java; button positions are for a
# 1270x1000 window at 0,0)
set -e
HERE=$(cd "$(dirname "$0")" && pwd); ROOT="$HERE/../.."
B="$SOAR966/.."
WJ="$ROOT/reference/soar966/SoarSuite_9.6.6-bigbugfixrelease-Multiplatform/Agents/water-jug-simple/water-jug.soar"
PORT=${PORT:-12700}
if [ "$1" = soar ]; then python3 "$HERE/soarserver.py" $PORT "$WJ" >/dev/null 2>&1 & else "$ROOT/target/release/soar-sml" --port $PORT --agent soar1 --source "$WJ" >/dev/null 2>&1 & fi
SRV=$!
sleep 2
java -Djava.library.path="$SOAR966" -jar "$B/SoarJavaDebugger.jar" -remote -port $PORT -agent soar1 -x 0 -y 0 -width 1270 -height 1000 >/dev/null 2>&1 &
DBG=$!
sleep 12
X="python3 $HERE/xdrive.py"
# srand 1 typed in the command box, then Watch 5, Step x3, Run 1 -p, Matches
$X click 195 867 type "srand 1" key Return sleep 2 click 35 949 sleep 2 click 22 912 sleep 3 click 22 912 sleep 3 click 22 912 sleep 3 click 115 912 sleep 3 click 222 912 sleep 3 click 802 288 sleep 3 shot "$2"
kill $DBG $SRV 2>/dev/null || true
