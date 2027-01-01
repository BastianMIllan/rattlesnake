#!/bin/sh
# Solana's compiler makes both versions of the program of the tests. The two files are in the repository, so the tests do not need it.
set -e
cd "$(dirname "$0")"
L=${SBF:-/sbf}/llvm/bin
python3 calls.py > calls.h
for v in v0 v3; do
    o=$(mktemp)
    $L/clang -Werror -target sbf $([ $v = v3 ] && echo -mcpu=v3 -DV3) -O2 -fno-builtin -fPIC -c robot.c -o "$o"
    $L/ld.lld --strip-all -z notext -shared --Bdynamic $([ $v = v3 ] && echo -Bsymbolic) -entry entrypoint --script $v.ld -o robot_$v.so "$o"
    # whatever the program calls has to be a system call
    if $L/llvm-readelf --dyn-syms robot_$v.so | grep " UND [^ ]" | grep -v " UND sol_"; then exit 1; fi
    rm "$o"
done
