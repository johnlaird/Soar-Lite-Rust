#!/bin/sh
# Build the Windows release zip (needs: rustup target add x86_64-pc-windows-gnu, and the
# mingw-w64 linker: apt-get install gcc-mingw-w64-x86-64).  usage: tools/release/build-win.sh OUT_DIR
set -e
HERE=$(cd "$(dirname "$0")" && pwd); ROOT="$HERE/../.."
OUT=${1:-/tmp/soar-lite-release}
T=${CARGO_TARGET_DIR:-/tmp/tgt-win}
cd "$ROOT"
CARGO_TARGET_DIR="$T" cargo build --release --target x86_64-pc-windows-gnu --bin soar-sml --bin soar-lite
D="$OUT/SoarLite"
rm -rf "$D"; mkdir -p "$D"
for b in soar-sml soar-lite; do
    x86_64-w64-mingw32-strip -o "$D/$b.exe" "$T/x86_64-pc-windows-gnu/release/$b.exe"
done
cp "$HERE/SoarLiteDebugger.bat" "$HERE/README.txt" "$D/"
# (Windows line ends for the text files)
sed -i 's/$/\r/' "$D/SoarLiteDebugger.bat" "$D/README.txt"
V=$(sed -n 's/.*VERSION: &str = "\(.*\)".*/\1/p' crates/soar-core/src/lib.rs)
(cd "$OUT" && rm -f "soar-lite-$V-windows-x86_64.zip" && python3 -c "
import zipfile,os,sys
z=zipfile.ZipFile(sys.argv[1],'w',zipfile.ZIP_DEFLATED)
for f in sorted(os.listdir('SoarLite')): z.write(os.path.join('SoarLite',f))
" "soar-lite-$V-windows-x86_64.zip")
ls -la "$OUT"
