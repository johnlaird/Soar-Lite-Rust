#!/bin/bash
# Run every in-scope program (tools/inscope.tsv) in Soar 9.6.6 and soar-lean, and in
# soar-lite-rust too when SOAR_RUST is set. Sets run JOBS at a time.
# Usage: CMCSOAR=... SOAR966=... [SOAR_RUST=...] [JOBS=4] [SKIP=REGEX] tools/run_inscope.sh OUTFILE
cd "$(dirname "$0")/.."
OUT=$(realpath -m "${1:-inscope-results.txt}"); TSV=$PWD/tools/inscope.tsv
JOBS=${JOBS:-4}; TMP=$(mktemp -d)
# KEEP=DIR keeps each set's full output in DIR
# SKIP=REGEX leaves out the sets whose options match it (SKIP=smem: phase 4, before semantic memory)
# OPTS=REGEX keeps only the sets whose options match it (OPTS=smem: the semantic-memory sets)
sets=$(awk -F'\t' -v skip="${SKIP:-^\$NEVER}" -v only="${OPTS:-}" '!/^#/ && $3=="in" && $5 !~ skip && $5 ~ only {print $1"\t"$5}' "$TSV" | sort -u)
echo "$sets" | while IFS=$'\t' read -r s opts; do
  echo "$s|$opts"
done | xargs -P "$JOBS" -I{} bash -c '
  s="${1%%|*}"; opts="${1#*|}"; f='"$TMP"'/$(echo "$s" | tr / _)
  r=$(LIST='"$TSV"' python3 tools/difft.py "$CMCSOAR/tests/$s" $opts </dev/null 2>&1)
  [ -n "$KEEP" ] && echo "$r" > "$KEEP/$(basename "$f")"
  tot=$(echo "$r" | grep -c "^== "); ok=$(echo "$r" | grep -c "^== .* MATCH")
  rt=$(echo "$r" | grep -c "^=R "); rok=$(echo "$r" | grep -c "^=R .* MATCH")
  { echo "## $s $opts : soar-lean $ok / $tot" $( [ -n "$SOAR_RUST" ] && echo ", rust $rok / $rt" )
    echo "$r" | grep -E "^(==|=R) " | grep -v MATCH; } > "$f"
  head -1 "$f"' _ {}
cat "$TMP"/* > "$OUT"; rm -rf "$TMP"
awk '/^## /{split($0,a," : "); n=split(a[2],b," "); ok+=b[2]; tot+=b[4]} END{print "TOTAL soar-lean", ok, "/", tot}' "$OUT" | tee -a "$OUT"
