#!/bin/bash
# Which instructions does each path really use? Runs every program on one valid signature, one
# instruction at a time, and counts the kinds of instruction inside the program's own file.
# Takes one to two minutes. Run compare.sh before: it makes border.bin.
set -euo pipefail
cd "$(dirname "$0")"
gcc -O2 -o bin/trace trace.c
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
bin/gen one border.bin 0 "$tmp/case" # a signature with ‖z‖∞ = γ1 − β − 1
while IFS='|' read -r name env program; do
  case $name in "#"* | proved) continue ;; esac
  [ -x "$program" ] || continue
  echo "$name"
  env ${env:+"$env"} bin/trace "$tmp/trace" "$program" "$tmp/case" "$tmp/answer" > "$tmp/log"
  python3 -I trace.py "$program" "$tmp/trace" 4
done < paths.txt
