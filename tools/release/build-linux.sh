#!/bin/sh
# Build the Linux release tarball.  usage: tools/release/build-linux.sh OUT_DIR
set -e
HERE=$(cd "$(dirname "$0")" && pwd); ROOT="$HERE/../.."
OUT=${1:-/tmp/soar-lite-release}
# PRODUCT=rust builds Soar-Rust (the soar-rust feature: SoarRust folder, soar-rust CLI binary,
# soar-rust-VERSION archive); the default is Soar-Lite.
if [ "$PRODUCT" = rust ]; then
    FEAT="--features soar-cli/soar-rust,soar-sml/soar-rust"; PYFEAT="--features soar-py/soar-rust"
    DIR=SoarRust; NAME=soar-rust; CLI=soar-rust; PNAME="/^#L /d; s/^#R //; s/Soar-Lite (Rust)/Soar-Rust/g; s/Soar-Lite/Soar-Rust/g; "
else
    FEAT=""; PYFEAT=""; DIR=SoarLite; NAME=soar-lite; CLI=soar-lite; PNAME="/^#R /d; s/^#L //; "
fi
T=${CARGO_TARGET_DIR:-/tmp/tgt}
if [ "$PRODUCT" = rust ]; then T="$T-rust"; fi
cd "$ROOT"
# (profile-guided optimization: PGO_PROFILE=FILE uses a profile from pgo.sh; with SOAR_AGENTS set and
# no PGO_PROFILE, pgo.sh makes one; with neither, a plain release build)
if [ -z "$PGO_PROFILE" ] && [ -n "$SOAR_AGENTS" ]; then
    # (Soar-Rust trains its own build, learning on)
    if [ "$PRODUCT" = rust ]; then export PGO_FEAT="$FEAT" PGO_CHUNK="${PGO_CHUNK:-always}"; fi
    PGO_PROFILE="$OUT/$NAME.profdata"; mkdir -p "$OUT"; sh "$HERE/pgo.sh" "$PGO_PROFILE"
fi
if [ -n "$PGO_PROFILE" ]; then
    export RUSTFLAGS="-Cprofile-use=$(cd "$(dirname "$PGO_PROFILE")" && pwd)/$(basename "$PGO_PROFILE")"
    T="$T-pgo"
else
    echo "note: no PGO (set SOAR_AGENTS or PGO_PROFILE for the release build)" >&2
fi
CARGO_TARGET_DIR="$T" cargo build --release $FEAT --bin soar-sml --bin soar-lite
CARGO_TARGET_DIR="$T" cargo build --release -p soar-py $PYFEAT
D="$OUT/$DIR"
rm -rf "$D"; mkdir -p "$D/python/soarlite"
strip -o "$D/soar-sml" "$T/release/soar-sml"
strip -o "$D/$CLI" "$T/release/soar-lite"
strip -o "$D/python/soarlite/_soarlite.abi3.so" "$T/release/lib_soarlite.so"
cp python/soarlite/__init__.py python/soarlite/sml.py "$D/python/soarlite/"
cp python/README.md python/Python_sml_ClientInterface.py "$D/python/"
sed "${PNAME}s/soar-lite/$CLI/g; s/SoarLite/$DIR/g" "$HERE/README-linux.txt" > "$D/README.txt"
sed "s/SoarLite/$DIR/g" "$HERE/soar-lite-debugger.sh" > "$D/$NAME-debugger.sh"; chmod +x "$D/$NAME-debugger.sh"
V=$(sed -n 's/.*VERSION: &str = "\(.*\)".*/\1/p' crates/soar-core/src/lib.rs)
(cd "$OUT" && tar czf "$NAME-$V-linux-x86_64.tar.gz" "$DIR")
ls -la "$OUT"
