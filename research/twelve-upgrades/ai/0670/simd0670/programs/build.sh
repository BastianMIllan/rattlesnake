#!/bin/sh
# Makes the programs from driver.c. The results are kept in the repository, so the tests need no on-chain compiler.
# Usage: LLVM=/sbf/llvm/bin ./build.sh
set -e
cd "$(dirname "$0")"
LLVM=${LLVM:-/sbf/llvm/bin}
T=$(mktemp -d)
python3 hashes.py > "$T/hashes.h"
for loader in v1 v2; do for call in with without; do
    D=""
    [ $loader = v1 ] && D="$D -DV1_LOADER"
    [ $call = with ] && D="$D -DV2_CALL"
    for sbpf in v0 v3; do
        CPU=generic; [ $sbpf = v3 ] && CPU=v3
        S=""; LINK="-z notext -shared --Bdynamic -z max-page-size=4096"
        [ $sbpf = v3 ] && S="-DSTATIC_CALLS -I$T" && LINK="-static"
        "$LLVM/clang" -target sbf -mcpu=$CPU -O2 -fno-builtin -Wall $D $S -c driver.c -o "$T/d.o"
        "$LLVM/ld.lld" $LINK --entry entrypoint -T $sbpf.ld --strip-all "$T/d.o" -o "loader-$loader-sbpf-$sbpf-$call.so"
    done
done; done
rm -r "$T"
ls -l *.so
