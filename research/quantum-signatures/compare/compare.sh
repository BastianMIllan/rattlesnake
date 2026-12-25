#!/bin/bash
# Gives the same cases to every program that build.sh and nyk.sh have made, and to the proved one.
#
#   ./compare.sh                    the official vectors, the border cases, the planted mistakes: 2 minutes
#   ./compare.sh random [SECONDS]   new random cases, for 60 seconds if not said otherwise
#   ./compare.sh same               the 13,612,860 random cases of results/random.txt: 4 to 5 hours of
#                                   processor time, 23 minutes with 12 processes
#
# WORKERS says how many processes work at the same time (default: one for each processor but two).
# The script ends with an error at the first difference. In the random runs the case is kept in out/.
set -euo pipefail
cd "$(dirname "$0")"
ulimit -c 0
workers=${WORKERS:-$(($(nproc) > 3 ? $(nproc) - 2 : 1))}
export tmp
tmp=$(mktemp -d "${TMPDIR:-/dev/shm}/mldsa44.XXXXXX")
trap 'rm -rf "$tmp"' EXIT

# The lines of paths.txt whose program is there
while IFS='|' read -r name env program; do
  case $name in "#"*) continue ;; esac
  if [ -x "${program#judge:}" ]; then
    echo "$name|$env|$program" >> "$tmp/paths"
  else
    echo "left out, because ${program#judge:} isn't there: $name"
  fi
done < paths.txt

# drive SEED FIRST COUNT SECONDS NAME: COUNT batches of 2,000 cases, from batch FIRST of SEED
drive() {
  bin/gen drive "$tmp/paths" "$tmp/$5" "$4" "$1" 2000 "out/$5" "$2" "$3" && rm -r "${tmp:?}/$5"
}
export -f drive
# all: one drive for each line of the input
all() {
  rm -rf out && mkdir out
  xargs -P "$workers" -L 1 bash -c 'drive "$@"' _
}
sum() {
  if [ -e out/STOP ]; then
    cat out/STOP
    exit 1
  fi
  bin/gen merge $(ls out/*.run | sed 's/\.run$//')
  echo "every case given to $(wc -l < "$tmp/paths") paths: $(cut -d'|' -f1 "$tmp/paths" | xargs)"
  echo "0 differences"
}

case ${1:-short} in
short)
  bin/gen border border.bin 1
  echo "638db8262734dd9de5e55071ede3a0d17056147dbe48d0b95a3882ccb83f50db  border.bin" | sha256sum --check
  bin/gen check border.bin
  bin/gen check vectors.bin
  echo && bin/gen compare vectors.bin "$tmp/paths" "$tmp/t"
  echo && bin/gen compare border.bin "$tmp/paths" "$tmp/t"
  echo && echo "planted mistakes: number, cases that find it, what is wrong, families and their cases"
  bin/gen planted border.bin mutants.txt "$tmp/t"
  ;;
random)
  seed=$((RANDOM * 32768 + RANDOM))
  echo "seeds $((seed + 1)) to $((seed + workers))"
  for w in $(seq "$workers"); do echo "$((seed + w)) 0 1000000 ${2:-60} $w"; done | all
  sum
  ;;
same)
  # Seeds 1 to 6 had this many batches. They are cut into pieces of 40, so that no worker is idle.
  for job in 1:1136 2:1136 3:1132 4:1127 5:1135 6:1137; do
    for first in $(seq 0 40 $((${job#*:} - 1))); do
      left=$((${job#*:} - first))
      echo "${job%:*} $first $((left < 40 ? left : 40)) 1000000 ${job%:*}-$first"
    done
  done | all
  sum
  ;;
*)
  sed -n '2,10p' compare.sh
  exit 2
  ;;
esac
