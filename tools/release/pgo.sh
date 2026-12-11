#!/bin/sh
# Profile-guided optimization: build an instrumented soar-lite, run the training agents, and
# merge the profile.  usage: tools/release/pgo.sh PROFDATA
#   SOAR_AGENTS  Soar 9.6.6's Agents folder (required)
#   PGO_FEAT     optional: cargo feature flags of the build (Soar-Rust: its features)
#   PGO_CHUNK    optional: the training runs' learning setting (default never)
#   PGO_EXTRA    optional: dir:file:decisions entries, space-separated, run as extra training
#                (for example a Soar-Lean world-lean task, which loads the large shared library)
# Needs: rustup component add llvm-tools.  The profile is built on the host; the Windows build
# uses it too (same compiler and source; functions without a matching profile are left as is).
set -e
HERE=$(cd "$(dirname "$0")" && pwd); ROOT="$HERE/../.."
OUT=${1:?usage: pgo.sh PROFDATA}
: "${SOAR_AGENTS:?set SOAR_AGENTS to Soar 9.6.6's Agents folder}"
PD=$(ls -d "$(rustc --print sysroot)"/lib/rustlib/*/bin | head -1)/llvm-profdata
[ -x "$PD" ] || { echo "llvm-profdata not found: rustup component add llvm-tools" >&2; exit 1; }
RAW=$(mktemp -d); T=$(mktemp -d)
cd "$ROOT"
RUSTFLAGS="-Cprofile-generate=$RAW" CARGO_TARGET_DIR="$T" cargo build --release $PGO_FEAT --bin soar-lite
B="$T/release/soar-lite"
train() {  # dir file decisions
    printf "source %s\nchunk ${PGO_CHUNK:-never}\nsrand 1\ntrace 0\nrun %s\nstats\n" "$2" "$3" > "$RAW/cmds.txt"
    (cd "$1" && "$B" --commands "$RAW/cmds.txt" >/dev/null 2>&1) || echo "pgo: training run failed: $1/$2" >&2
}
for a in fifteen-puzzle/fifteen-puzzle.soar water-jug-look-ahead/water-jug-look-ahead.soar \
         towers-of-hanoi-recursive/towers-of-hanoi-recursive.soar arithmetic/arithmetic.soar \
         graph-search/graph-search.soar mac-planning/mac-planning.soar \
         BW-Hierarchical-LA/BW-Hierarchical-LA.soar towers-of-hanoi-simple/towers-of-hanoi.soar; do
    # (with learning on, these two run for many minutes in Soar 9.6.6 too)
    case "${PGO_CHUNK:-never}:$a" in
        never:*) ;;
        *:towers-of-hanoi-recursive/*|*:graph-search/*) continue ;;
    esac
    train "$SOAR_AGENTS/$(dirname $a)" "$(basename $a)" 5000
done
for e in $PGO_EXTRA; do
    train "${e%%:*}" "$(echo "$e" | cut -d: -f2)" "${e##*:}"
done
"$PD" merge -o "$OUT" "$RAW"/*.profraw
rm -rf "$RAW" "$T"
echo "profile: $OUT"
