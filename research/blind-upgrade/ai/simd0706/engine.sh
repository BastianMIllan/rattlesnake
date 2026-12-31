#!/usr/bin/env bash
# engine.sh WINDOW : SIMD-0706 through the whole engine. Makes blocks full of deployments, upgrades and calls of sol_alloc_free_ (src/chain.rs) on
# top of a recorded WINDOW, and runs them one after the other through Agave as published and through Fang, without and with the feature.
#
#   BIN=DIR     where `fang` and `agave` are (research/nasdaq-day/build.sh makes them)
#   OUT=DIR     for the blocks, records and logs (a few MB)
#   BLOCKS=96   TARGET=DIR for cargo
#
# What has to come out, and is checked:
#   without the feature  Fang (all switches; plain) = Agave as published, every receipt and bank hash, byte for byte
#   with the feature     Fang with all switches = Fang plain, one transaction after the other, byte for byte
#   both                 every receipt is as expected.txt says: which transactions change, how, and by how many units
#   compared             with bank hashes and receipts in the blocks Fang itself finds everything right, and the wrong ones wrong
set -uo pipefail
export LC_ALL=C
[ $# = 1 ] || { sed -n '/^# engine.sh/,/^set /s/^# \{0,1\}//p' "$0"; exit 1; }
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd); FROM=$1; BIN=${BIN:?} OUT=${OUT:?} TARGET=${TARGET:-$HERE/target}; W=$OUT/chain; R=$OUT/runs
FEATURE=Ft1oWKGJUqiM7eXqqp5R2NEyqizjvxb5MwqdENpDe1gN
(cd "$HERE" && cargo build --offline --release --bin chain --target-dir "$TARGET" 2> /dev/null) || { echo "chain doesn't build"; exit 1; }
CHAIN=$TARGET/release/chain; mkdir -p "$W" "$R"
# the settings of the race, research/one-hour/replay/contestants.txt, line fang
race=(MALLOC_CONF=thp:always,dirty_decay_ms:-1,muzzy_decay_ms:-1 RS_OPT=2200255 RS_SYS=95 RS_SETUP=236 RS_SHAPE=58755 RSX_FLAT=63 RSX_PRE=3 RS_G2=115 RSX_CROSS=5679 RS_KF=25
  RSX_SIG8=1 RS_GUESS=1 RSX_SYSC=62 RS_CHECKED=2 RS_HUGETEXT=2 RS_LATER=2 RS_LATER_CPUS=1-15,1-15 RSX_FOOTER=3 RSX_VOTES=59 RSX_STREAM=524289 RSX_STREAM_CPUS=2,4,6,8,10,12,14/0)
bad=0
run(){ # NAME agave|agave-serial|fang|plain|serial WINDOW [options]
  local name=$1 how=$2 window=$3 c files r free; shift 3
  free=$(free -g | awk 'NR == 2 {print $7}'); [ "$free" -ge 12 ] || { echo "only $free GB of memory available: no run"; exit 2; }
  case $how in
    agave) c=("$BIN/agave" "$window" --engine=agave --threads=6 --checks=6);;
    agave-serial) c=("$BIN/agave" "$window" --engine=serial);;
    fang) c=(env "${race[@]}" "$BIN/fang" "$window" --engine=overlap --threads=8);;
    serial) c=(env "${race[@]}" "$BIN/fang" "$window" --engine=serial);;
    plain) c=("$BIN/fang" "$window" --engine=serial);;
  esac
  files=$(mktemp -d "$OUT/files.XXXXXX")
  prlimit --core=1:1 timeout 300 "${c[@]}" "--files=$files" "$@" > "$R/$name.txt" 2>&1; r=$?
  find "$files" -delete
  printf '%-24s exit %s  %s\n' "$name" $r "$(grep -hE '^(RIGHT|WRONG|RECORDED)' "$R/$name.txt" | cut -c1-230)"
  return $r
}
same(){ if cmp "$R/$1.rec" "$R/$2.rec"; then echo "$1 = $2, byte for byte"; else bad=1; fi; }
right(){ run "$@" || bad=1; }
wrong(){ if run "$@"; then echo "this had to be noticed"; bad=1; fi; }

"$CHAIN" make "$FROM" "$W" "${BLOCKS:-96}" || exit 1
right agave-off agave "$W" "--record=$R/agave-off.rec"
right agave-serial-off agave-serial "$W" "--record=$R/agave-serial-off.rec"
right fang-off fang "$W" "--record=$R/fang-off.rec"
right plain-off plain "$W" "--record=$R/plain-off.rec"
right plain-on plain "$W" "--record=$R/plain-on.rec" --activate=$FEATURE
right serial-on serial "$W" "--record=$R/serial-on.rec" --activate=$FEATURE
for i in 1 2 3; do right fang-on-$i fang "$W" "--record=$R/fang-on-$i.rec" --activate=$FEATURE; done
for x in agave-serial-off fang-off plain-off; do same $x agave-off; done
for x in serial-on fang-on-1 fang-on-2 fang-on-3; do same $x plain-on; done
"$CHAIN" check "$W" "$R/agave-off.rec" "$R/fang-on-1.rec" || bad=1
for x in off on; do
  mkdir -p "$W-$x"; cp -P --remove-destination "$W"/{accounts.bin,accounts.idx,blocks.bin,expected.txt,parent,slots.idx,window.json} "$W-$x/"
done
"$CHAIN" fill "$W-off" "$R/agave-off.rec"; "$CHAIN" fill "$W-on" "$R/plain-on.rec"
right compared-off fang "$W-off"
right compared-on fang "$W-on" --activate=$FEATURE
wrong must-fail-on fang "$W-off" --activate=$FEATURE
wrong must-fail-off fang "$W-on"
[ $bad = 0 ] && echo "ALL AS IT HAS TO BE" || echo "SOMETHING IS WRONG"
exit $bad
