#!/bin/sh
# Build the Windows release zip (needs: rustup target add x86_64-pc-windows-gnu, and the
# mingw-w64 linker: apt-get install gcc-mingw-w64-x86-64).  usage: tools/release/build-win.sh OUT_DIR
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
T=${CARGO_TARGET_DIR:-/tmp/tgt-win}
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
CARGO_TARGET_DIR="$T" cargo build --release --target x86_64-pc-windows-gnu $FEAT --bin soar-sml --bin soar-lite
CARGO_TARGET_DIR="$T" cargo build --release --target x86_64-pc-windows-gnu -p soar-py $PYFEAT
# (staged apart from the Linux build, which uses the same folder name)
D="$OUT/win/$DIR"
rm -rf "$D"; mkdir -p "$D/python/soarlite"
x86_64-w64-mingw32-strip -o "$D/soar-sml.exe" "$T/x86_64-pc-windows-gnu/release/soar-sml.exe"
x86_64-w64-mingw32-strip -o "$D/$CLI.exe" "$T/x86_64-pc-windows-gnu/release/soar-lite.exe"
x86_64-w64-mingw32-strip -o "$D/python/soarlite/_soarlite.pyd" "$T/x86_64-pc-windows-gnu/release/_soarlite.dll"
cp python/soarlite/__init__.py python/soarlite/sml.py "$D/python/soarlite/"
cp python/README.md python/Python_sml_ClientInterface.py "$D/python/"
BAT=$( [ "$PRODUCT" = rust ] && echo SoarRustDebugger.bat || echo SoarLiteDebugger.bat)
sed "s/SoarLite/$DIR/g" "$HERE/SoarLiteDebugger.bat" > "$D/$BAT"
sed "${PNAME}s/soar-lite\.exe/$CLI.exe/g; s/SoarLiteDebugger/${BAT%.bat}/g; s/SoarLite/$DIR/g" "$HERE/README.txt" > "$D/README.txt"
# (Windows line ends for the text files)
sed -i 's/$/\r/' "$D/$BAT" "$D/README.txt"
V=$(sed -n 's/.*VERSION: &str = "\(.*\)".*/\1/p' crates/soar-core/src/lib.rs)
(cd "$OUT/win" && rm -f "../$NAME-$V-windows-x86_64.zip" && python3 -c "
import zipfile,os,sys
z=zipfile.ZipFile(sys.argv[1],'w',zipfile.ZIP_DEFLATED)
for r,ds,fs in sorted(os.walk(sys.argv[2])):
    ds.sort()
    for f in sorted(fs): z.write(os.path.join(r,f))
" "../$NAME-$V-windows-x86_64.zip" "$DIR")
ls -la "$OUT"
