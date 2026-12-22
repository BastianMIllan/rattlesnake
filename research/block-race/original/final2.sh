#!/bin/bash
# final2.sh [ROUNDS [ROUNDS_NOTHING_RECORDED [ROUNDS_OTHER_CORE]]] : everything that happens after the freeze, in one exclusive hold of the machine:
# 1. Agave opens the closed blocks and writes the reference for the accounts  2. every contestant once with every check switched on
# 3. the race  4. the race with nothing recorded, as a voting validator  5. the race on a core of the other half of the processor
cd /PROJECT/build/race; W=${WIN:-/PROJECT/windows/c3}; F=${FROM:-484198511}; T=${TAG:-C3}
[ -e ../../notes/evidence/final/FREEZE.txt ] || { echo "no FREEZE.txt"; exit 1; }
ALL="STOCK NEXT TRJ LEAN ENG ENG0 OURS OURS0"; Q=/dev/shm/PROJECT-timing.lock.first
[ -e flock_race ] || ln -s /usr/bin/flock flock_race; cp $Q $Q.before; echo flock_race > $Q
exec 9</dev/shm/PROJECT-timing.lock; ./flock_race -x 9 || exit 1; cp $Q.before $Q; date "+%T the machine is ours"
one(){ # ARM CPU KEY=VAL.. : one replay without a clock that counts
  a=$1; c=$2; shift 2; b=$(grep "^$a " arms.txt | cut -d' ' -f2)
  timeout 400 python3 -B run.py /dev/shm/PROJECT-race/bin/$b f-$a $c WINDOW=$W $(grep "^$a " arms.txt | cut -d' ' -f3-) "$@" 9<&- | tail -1 > log/f-$T-$a.json
  python3 -c "import json,sys;z=json.load(open('log/f-$T-$a.json'));print('%-6s match %s audited %s bad %s | rc %s %s %s' % ('$a',z['match'],z.get('audited'),z['bad'][:3],z.get('rc'),json.dumps(z.get('judge'))[:300],json.dumps(z.get('err') or z.get('differ') or '')[-300:]));sys.exit(0 if z['match'] else 1)"; }
export -f one; export W T
one STOCK 18 RS_REFERENCE=1 RS_AUDIT=1 || { echo "Agave itself does not reproduce these blocks here: stop"; exit 3; }
date "+%T opened"; for a in NEXT TRJ LEAN ENG ENG0 OURS OURS0; do echo $a; done | xargs -P 2 -I{} bash -c 'one {} $((20 + 2 * (RANDOM % 3))) RS_AUDIT=1'
date "+%T every contestant checked once"
go(){ RS_EXCLUSIVE=1 python3 gwin2.py "$@" at=2 9<&- | cut -c1-200; }
[ ${1:-10} -gt 0 ] && go ${1:-10} ${T}a window=$W cpus=18 $ALL && python3 table.py ${T}a from=$F json=log/${T}a.json | cut -c1-420
date "+%T race done"
V=; for a in $ALL; do V="$V ${a}v=$a+RS_RECORD=0"; done
[ ${2:-5} -gt 0 ] && go ${2:-5} ${T}v window=$W cpus=18 $V && python3 table.py ${T}v base=STOCKv from=$F json=log/${T}v.json | cut -c1-420
date "+%T nothing recorded done"
[ ${3:-3} -gt 0 ] && go ${3:-3} ${T}c window=$W cpus=14 $ALL && python3 table.py ${T}c from=$F json=log/${T}c.json | cut -c1-420
date "+%T done"
