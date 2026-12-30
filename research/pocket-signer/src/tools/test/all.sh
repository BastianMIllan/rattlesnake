#!/bin/bash
# every test of the two tools; about 40 s. "all.sh mutants" also checks that wrong CPU cores are noticed (3 minutes)
cd "$(dirname "$0")"; set -e
gcc -O2 -o ../gb.new ../gb.c; mv ../gb.new ../gb; gcc -O2 -DFLAT -w -o cpuflat ../gb.c
python3 asmtest.py; python3 ../asm.py t1.asm -o t1.gbc -s t1.sym 2>/dev/null; python3 t1_check.py t1.asm t1.gbc | head -1
python3 cputest.py ./cpuflat 200; python3 machtest.py 60
[ "$1" = mutants ] && python3 mutants.py || true
