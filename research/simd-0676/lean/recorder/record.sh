#!/bin/bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
# record.sh NAME : every chain of both test programs with the engine NAME, each in a process of its own -> engines/NAME/rec/{s,o}NNN-K.txt (K = 0 is the chain
# itself unless the test program makes another one first), and what the programs print -> engines/NAME/print/
L=$(cd "$(dirname "$0")/.." && pwd); . $L/limits.sh "$@"; D=$L/engines/$1; S=$(date +%s); rm -rf $D/rec $D/print; mkdir -p $D/rec $D/print
"$D/open13" list > $D/print/o.list; "$D/stakes" list > $D/print/s.list
export D
one() { p=$1 i=$2; n=$(printf %03d $i); c=$(sed -n "${i}p" $D/print/$p.list); [ $p = s ] && b=stakes || b=open13; rm -f $D/rec/$p$n-*.txt
  REC=$D/rec/$p$n- timeout 100 $D/$b "$c" > $D/print/$p$n.txt 2> $D/print/$p$n.err; e=$?; [ $e = 0 ] || echo "  ended with $e" >> $D/print/$p$n.txt; }; export -f one
# one at a time: the computer has little memory left.
for p in s o; do for i in $(seq $(wc -l < $D/print/$p.list)); do [ $(space) -ge 11 ] || { echo "$1: stopped before $p$i, C: has only $(space) GB free"; exit 3; }; one $p $i; done; done
# a chain for which the memory of the test computer ran out says nothing about the engine: again, one at a time, up to 5 times
for k in 1 2 3 4 5; do again=$(grep -la "Cannot allocate memory" $D/print/*.err 2>/dev/null) || break; for f in $again; do x=$(basename $f .err); echo "$1: $x again, no memory"; one ${x:0:1} $((10#${x:1})); done; sleep 2; done
echo "$1: $(cat $D/print/*.txt | grep -c '^chain: ') chains, $(ls $D/rec | wc -l) recordings, $(du -sm $D/rec | cut -f1) MB, in $(( $(date +%s) - S )) s; controls that say NO: $(cat $D/print/*.txt | grep -c 'control: .*: NO$'); out of time or killed: $(cat $D/print/*.txt | grep -c '  ended with'); complaints of the recorder: $(cat $D/print/*.err | grep -c RECORDER); not saved: $(cat $D/rec/*.txt | grep -c '^unsaved'); broken: $(cat $D/rec/*.txt | grep -c '^broken'); without an end: $(grep -L '^end$' $D/rec/*.txt | wc -l)"
