#!/bin/bash
# tables (made and checked), unrolled code, test ROM, test core, all tests
set -e; cd "$(dirname "$0")"
python3 tables.py; python3 gentab.py; python3 gen.py
python3 ../tools/asm.py test.asm -o test.gbc -s test.sym
gcc -O2 -shared -fPIC -o sm83.so sm83.c
[ "$1" = test ] && { python3 arith.py; python3 same.py; python3 bulk.py 400; }
exit 0
