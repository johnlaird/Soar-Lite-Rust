#!/usr/bin/env bash
# Soar-Lite (Rust) kernel with the Soar 9.6.6 Java Debugger.
# Put this folder (SoarLite) inside the SoarSuite_9.6.6 folder, next to SoarJavaDebugger.sh.
# usage: SoarLite/soar-lite-debugger.sh [agent.soar]
set -o errexit -o nounset -o pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
SUITE=$(cd "$HERE/.." && pwd)
PORT=${PORT:-12121}
if [[ ! -f "$SUITE/SoarJavaDebugger.sh" ]]; then
    echo "This folder must be inside the SoarSuite_9.6.6 folder, next to SoarJavaDebugger.sh." >&2
    exit 1
fi
export SOAR_HOME="$SUITE/bin"
# (Soar's own first-time set-up moves the platform's libraries into bin)
"$SUITE/setup.sh"
if [[ $# -ge 1 ]]; then
    F=$(cd "$(dirname "$1")" && pwd)/$(basename "$1")
    (cd "$(dirname "$F")" && exec "$HERE/soar-sml" --port "$PORT" --agent soar1 --source "$F") &
else
    "$HERE/soar-sml" --port "$PORT" --agent soar1 &
fi
KPID=$!
trap 'kill $KPID 2>/dev/null || true' EXIT
# (give the kernel a moment to start listening)
sleep 1
FLAG=""
if [[ $(uname) == Darwin ]]; then FLAG="-XstartOnFirstThread"; fi
cd "$SUITE"
java $FLAG -Djava.library.path="$SOAR_HOME" -jar "$SOAR_HOME/SoarJavaDebugger.jar" -remote -port "$PORT" -agent soar1
