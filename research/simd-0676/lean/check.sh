#!/usr/bin/env bash
# Copyright 2027 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
#
# check.sh [NAME ...] : builds the judge with all its proofs, judges our recordings again, and compares the verdicts with those in verdicts/
#
#   NAME   a version as in ../engines, for example deepseek-round7. Default: the last version of each of the three. `all`: all seven
#
# Needs elan (https://github.com/leanprover/elan), which fetches the version of Lean in lean-toolchain, python3 and xz. It runs four judges at a time.
set -euo pipefail; cd "$(dirname "$0")"; export PATH=$HOME/.elan/bin:$PATH
# The scripts of the frozen edition ask systemd to limit their memory to 10 GB. Without systemd they run without a limit.
systemd-run --user --scope -q true 2> /dev/null || export IN_SCOPE=1
case "${1:-}" in -h|--help) sed -n '/^# check.sh/,/^set /s/^# \{0,1\}//p' "$0"; exit;; all) set -- $(ls verdicts | sed 's/\.txt$//');; '') set -- claude-a-round4 claude-b-round3 deepseek-round7;; esac
awk '/^== /{t=""; next} {t=t $0 "\n"} END{printf "%s", t}' FROZEN.txt | grep . | sed 's#../open13/src/main.rs#recorder/from/open13.rs#' | sha256sum --quiet -c - && echo "the files are those of the last entry in FROZEN.txt"
bash build.sh
tar xJf recordings.tar.xz --one-top-level=out/recordings
for n in base "$@"; do [ -d "out/recordings/$n" ] || { echo "there is no recording of $n" >&2; exit 2; }; mkdir -p "engines/$n/rec"; find "engines/$n/rec" -type f -delete; cp out/recordings/"$n"/*.txt "engines/$n/rec/"; rm -rf "engines/$n/print"; cp -r "out/recordings/$n/print" "engines/$n/"; done
bad=0
for n in "$@"; do
  bash judge.sh "$n" > /dev/null
  if cmp -s "engines/$n/summary.txt" "verdicts/$n.txt"; then echo "$n: $(grep -o '[0-9]* of [0-9]*, in [0-9]* reading' "engines/$n/summary.txt" | head -1 | sed 's/, in.*//') recordings accepted, the same verdict as in verdicts/$n.txt"
  else echo "$n: ANOTHER VERDICT than in verdicts/$n.txt"; diff "engines/$n/summary.txt" "verdicts/$n.txt" | head -20; bad=1; fi
done
exit $bad
