#!/bin/bash
# race.sh ROUNDS TAG WINDOW ARM.. : the race with the whole machine to itself: one exclusive hold of the timing lock for the whole series,
# two runs prepared side by side, everything else of the project stopped while a clock runs. The table comes from table.py.
cd /PROJECT/build/race; R=$1; T=$2; W=$3; shift 3
F=/dev/shm/PROJECT-timing.lock.first; [ -e flock_race ] || ln -s /usr/bin/flock flock_race; cp $F $F.before; echo flock_race > $F # next in the queue of the timed runs
exec 9</dev/shm/PROJECT-timing.lock; ./flock_race -x 9 || exit 1; cp $F.before $F
date "+%T the machine is ours, $T"
RS_EXCLUSIVE=1 python3 gwin2.py $R $T window=$W at=${AT:-2} cpus=${CPUS:-18} "$@" 9<&-
date "+%T done"
