#!/bin/bash
# freeze_list.sh : writes FREEZE.txt before the closed blocks are opened: fingerprints of every program, library, learned file, setting and script of the race
B=/PROJECT/build; O=/PROJECT/notes/evidence/final/FREEZE.txt
[ -e $O ] && mv $O $O.$(date +%H%M)
{
echo "Frozen $(date '+%d %B %Y, %H:%M:%S (UTC%:z)'). The blocks of the closed set (slots 484198511 to 484198638) have not been replayed by anything before this moment."
echo; echo "== contestants (name, program, settings)"; cat $B/race/arms.txt
echo; echo "== SHA-256 of the programs and libraries they use"
cd $B/race; for f in $(grep -v '^#' arms.txt | awk 'NF{print $2}' | sort -u); do sha256sum /dev/shm/PROJECT-race/bin/$f; done
grep -o '/HOME/[^ ]*\.\(so\|bin\|txt\)' arms.txt | sort -u | xargs sha256sum
echo; echo "== scripts that run and judge the race"; sha256sum gwin2.py race.sh final2.sh run.py table.py $B/tools/freeze.py $B/race/arms.txt ../../notes/evidence/final/RACE-RULES.md
echo; echo "== block data"; for w in 484198446 c3; do d=/PROJECT/windows/$w; for f in $d/harness/state.bin $d/harness/window.json; do [ -e $f ] && sha256sum $f; done; done
echo; echo "== source trees (fingerprint over all files)"
t(){ (cd $1 && find . -type f -not -path './target*' -print0 | sort -z | xargs -0 sha256sum | sha256sum | cut -c1-64); }
for d in ${TREES:-finh/patch finh/bank win/arms/stock win/arms/next race/arms/trjitt race/arms/lean}; do [ -d $B/$d ] && echo "$(t $B/$d)  $d"; done
echo; echo "== compilers"; /CARGO/bin/rustc -vV | head -7; cat /CARGO/config.toml 2>/dev/null | head -20
echo; echo "== other projects"; for r in rivals/lean-svm-jit rivals/trjitt; do echo "$r $(git -C /PROJECT/$r rev-parse HEAD 2>/dev/null)"; done
echo; echo "== machine"; grep -m1 'model name' /proc/cpuinfo; uname -r; free -g | sed -n 2p
} > $O 2>&1
sha256sum $O; wc -l $O
