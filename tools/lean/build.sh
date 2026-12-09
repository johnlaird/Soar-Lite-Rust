#!/bin/bash
# Build the reference dump tools next to soar-lean in the unpacked cmcsoar release.
# Usage: tools/lean/build.sh   (CMCSOAR defaults to reference/cmc/cmcsoar)
set -e
here=$(cd "$(dirname "$0")" && pwd)
CM=${CMCSOAR:-$here/../../reference/cmc/cmcsoar}
cp "$here/SLCommon.lean" "$here/ParseDump.lean" "$here/UnitDump.lean" "$CM/"
grep -q 'lean_lib SLCommon' "$CM/lakefile.lean" || printf '\nlean_lib SLCommon\n' >> "$CM/lakefile.lean"
grep -q 'parse-dump' "$CM/lakefile.lean" || printf '\nlean_exe «parse-dump» where\n  root := `ParseDump\n' >> "$CM/lakefile.lean"
grep -q 'unit-dump' "$CM/lakefile.lean" || printf '\nlean_exe «unit-dump» where\n  root := `UnitDump\n' >> "$CM/lakefile.lean"
cd "$CM" && lake build parse-dump unit-dump
echo "$CM/.lake/build/bin/parse-dump $CM/.lake/build/bin/unit-dump"
