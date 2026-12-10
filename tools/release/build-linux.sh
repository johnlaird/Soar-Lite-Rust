#!/bin/sh
# Build the Linux release tarball.  usage: tools/release/build-linux.sh OUT_DIR
set -e
HERE=$(cd "$(dirname "$0")" && pwd); ROOT="$HERE/../.."
OUT=${1:-/tmp/soar-lite-release}
T=${CARGO_TARGET_DIR:-/tmp/tgt}
cd "$ROOT"
CARGO_TARGET_DIR="$T" cargo build --release --bin soar-sml --bin soar-lite
CARGO_TARGET_DIR="$T" cargo build --release -p soar-py
D="$OUT/SoarLite"
rm -rf "$D"; mkdir -p "$D/python/soarlite"
for b in soar-sml soar-lite; do
    strip -o "$D/$b" "$T/release/$b"
done
strip -o "$D/python/soarlite/_soarlite.abi3.so" "$T/release/lib_soarlite.so"
cp python/soarlite/__init__.py python/soarlite/sml.py "$D/python/soarlite/"
cp python/README.md "$D/python/"
cp "$HERE/soar-lite-debugger.sh" "$D/"
cp "$HERE/README-linux.txt" "$D/README.txt"
V=$(sed -n 's/.*VERSION: &str = "\(.*\)".*/\1/p' crates/soar-core/src/lib.rs)
(cd "$OUT" && tar czf "soar-lite-$V-linux-x86_64.tar.gz" SoarLite)
ls -la "$OUT"
