#!/bin/bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
# attacks.sh READING "DIR..." [publish] : changes every recording of these folders that follows the rules in this reading, in every way of Attacks.lean.
# With `publish`, they hold recordings of the engine without the feature, and what the text asks for is put into each of them first (Model.lean).
# Each way has to find a place in one recording at least, and every changed recording has to be refused, for the right reason. Lines with "still right": changes
# that are allowed, after which the recording has to be accepted.
. "$(dirname "$0")/limits.sh" "$@"; cd "$(dirname "$0")"; export R=$1 D=$2 HOW=$3; export T=$(mktemp -d -p out)
one() { f=$1; n=$(basename $1); b=engines/base/rec/$n; [ -f $b ] || b=; if [ "$HOW" = publish ]; then timeout 900 out/judge publish $R $f attacks; else timeout 900 out/judge attacks $R $f $b; fi > $T/$n 2>/dev/null
        c=$?; [ $c = 124 ] && printf 'OUT OF TIME\t(the judge)\t%s\t\n' $n >> $T/$n; true; }; export -f one
for d in $D; do ls $d/*.txt; done | xargs -P ${JOBS:-4} -I{} bash -c 'one {}'
# the others do not follow the rules in this reading, so there is nothing to attack
echo "recordings attacked: $(find $T -name '*.txt' -size +0 | wc -l) of $(ls $T/*.txt | wc -l)"
awk -F'\t' '{ if(!($2 in o)) {o[$2]=++k; name[k]=$2}; if($1=="refused"){ok[$2]++; why[$2]=$4} else if($1=="right"){ok[$2]++; fine[$2]++; why[$2]=$4} else if($1!="-"){b++; print "BAD: " $0} }
  END { for(i=1;i<=k;i++){a=name[i]; printf "%-100s %5d %s%s  %s\n", a, ok[a], (fine[a]?"accepted":"refused"), (ok[a]?"":"   NEVER TRIED"), substr(why[a],1,110); if(fine[a]) {f+=fine[a]} else {w++; t+=ok[a]}; if(!ok[a]) never++ }
        printf "%d ways, %d changed recordings refused, %d not refused or for another reason, %d ways found no place; %d changes that are allowed, accepted\n", w, t, b, never, f; exit (b||never||!k) }' $T/*.txt; c=$?
rm -rf $T; exit $c
