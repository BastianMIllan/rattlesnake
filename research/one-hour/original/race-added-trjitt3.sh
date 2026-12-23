#!/bin/bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
# race-added-trjitt3.sh : race.sh of FREEZE.txt with one difference: it also runs an arm that was added after the freeze and stands in ADDED-trjitt3.txt with its sums.
# race.sh : the race over a whole hour. Every contestant runs with the line `race` of its switches file, with everything on processors 0 to 15; only the
# judge is outside, on 28 to 31. The contestants take turns. What disturbs a run is decided by the rules in record.py; such a run is repeated at once.
#
#   race.sh take FOLDER ARM ...                 copies FOLDER/bin/ARM and FOLDER/arms/ARM.switches of another engine into this folder
#   race.sh freeze ARM ... [-- FILE ...]        writes the SHA-256 of the programs, of their switches, of the tools and of these files into FREEZE.txt
#   race.sh ready [WINDOW]                      would a run count now? Ten seconds with the rules of record.py, and who works
#   race.sh check WINDOW                        compares FREEZE.txt and all files of the window. A window that is still closed (mode 000): OPEN=yes opens it
#   race.sh run ROUNDS TAG WINDOW NAME=ARM ...  check, then the race; rows in log/alt-TAG.jsonl, one line per second in log/machine/
#
# LABEL=final (default) or rehearsal goes into the rows. MORE="--slots=1000" adds options for a trial. LIMIT: seconds for one run at most (3600).
# The same TAG again adds rounds behind those that are there. NAME=ARM@SET: another line of the switches file than `race`. Unchanged Agave (the arm stock) is
# the measure of all others: if one of its runs is wrong, nothing else is run.
set -e
cd "$(dirname "$0")/.."
windows=$(realpath "${WINDOWS:-../../windows}")

# SHA-256 of the file SHA256SUMS of each window
declare -A sums=(
  [hour-a]=e401bdc418fe0d43822545ea89351eff6da1f50a5de276f2198c7d9d394d121e  # the slots behind 484198446
  [hour-b]=e172f4854a787c2c40ddfd83c8576271976b669fcc3a991a170a8739df17e4ed  # the slots behind 484398596
  [hour-c]=814f52a5515418bc557ceab044a0d10871a85cc01843e373838cf7d5217e359c) # the slots behind 484598649

check() {
  sha256sum --quiet --strict -c FREEZE.txt || { echo "programs, switches, tools or texts are not those of FREEZE.txt"; exit 1; }
  sha256sum --quiet --strict -c <(grep -E '^[0-9a-f]{64}  ' ADDED-trjitt3.txt) || { echo "programs or switches are not those of ADDED-trjitt3.txt"; exit 1; }
  local w=$windows/$1
  [ -n "${sums[$1]}" ] || { echo "no window of the race: $1"; exit 1; }
  [ -r "$w" ] || [ "$OPEN" = yes ] || { echo "$1 is closed; OPEN=yes opens it, for the race and only then"; exit 1; }
  [ -r "$w" ] || chmod 555 "$w"
  [ "$(sha256sum < "$w/SHA256SUMS" | cut -c1-64)" = "${sums[$1]}" ] || { echo "SHA256SUMS of the window is not the one that was written down when it was closed"; exit 1; }
  (cd "$w" && sha256sum --quiet --strict -c SHA256SUMS) || { echo "the window is not the one of its SHA256SUMS"; exit 1; }
  echo "programs, switches, tools, texts and window are the frozen ones: FREEZE.txt $(sha256sum < FREEZE.txt | cut -c1-64), window ${sums[$1]}"
}

case $1 in
take)
  from=$2; shift 2
  for a in "$@"; do
    grep -q '^race:' "$from/arms/$a.switches" || { echo "$from/arms/$a.switches has no line race:" >&2; exit 1; }
    cp "$from/bin/$a" bin/$a.new; cmp "$from/bin/$a" bin/$a.new; mv bin/$a.new bin/$a; cp "$from/arms/$a.switches" arms/
    sha256sum bin/$a arms/$a.switches
  done ;;
freeze)
  shift
  files=()
  while [ $# -gt 0 ] && [ "$1" != -- ]; do
    grep -q '^race:' arms/$1.switches || { echo "arms/$1.switches has no line race:" >&2; exit 1; }
    files+=(bin/$1 arms/$1.switches); shift
  done
  [ $# -eq 0 ] || shift
  sha256sum "${files[@]}" tools/{final.sh,race.sh,alt.py,run.py,quiet.py,aside.py,record.py,memticket.py} "$@" > FREEZE.new
  mv FREEZE.new FREEZE.txt
  cat FREEZE.txt; echo "FREEZE.txt: $(sha256sum < FREEZE.txt | cut -c1-64)" ;;
ready) python3 tools/record.py ready "$windows/${2:-hour-a}" ;;
check) check "$2" ;;
run)
  rounds=$2; tag=$3; window=$4; shift 4
  specs=()
  for spec in "$@"; do
    arm=${spec#*=}; set=race
    case $arm in *@*) set=${arm#*@}; arm=${arm%@*} ;; esac
    grep -q " bin/$arm$" FREEZE.txt ADDED-trjitt3.txt || { echo "bin/$arm is neither in FREEZE.txt nor in ADDED-trjitt3.txt"; exit 1; }
    s="${spec%%=*}=$arm:SET=$set:WINDOW=$windows/$window:TIMED=long:CPUS=0-15:JUDGE=28,29,30,31:LABEL=${LABEL:-final}:LIMIT=${LIMIT:-3600}"
    [ $arm != stock ] || s="$s:MEASURE=1"
    for o in $MORE; do s="$s:$o"; done
    specs+=("$s")
  done
  check "$window"
  exec taskset -c 28-31 python3 tools/alt.py "$rounds" "$tag" "${specs[@]}" ;;  # the runner itself stays outside, too
*) sed -n '4,18p' "$0"; exit 2 ;;
esac
