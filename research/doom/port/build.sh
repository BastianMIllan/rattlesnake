#!/bin/bash
# build.sh [NAME] : everything from the sources to carts/NAME (default doom). For tests: WARP='"3","5"' EXTRA='"-skill","4"' ./build.sh doom-e3m5
set -e; H=$(cd "$(dirname "$0")" && pwd); cd $H; P=${PLATFORM_TOOLS:-$HOME/.cache/solana/v1.57/platform-tools}/llvm/bin; N=${1:-doom}; O=$H/obj; mkdir -p $O
F="-target sbf -mcpu=v3 ${OPT:--O3} -fno-builtin -ffreestanding -fno-strict-aliasing -fwrapv -std=gnu17 -Ilibc -Wno-everything -Werror=implicit-function-declaration -Werror=frame-larger-than=4000 -ffile-prefix-map=$H=. $MORE"
T="${WARP:+-DWARP=$WARP} ${EXTRA:+-DEXTRA=$EXTRA}"
ls doom/*.c libc/libc.c | xargs -P 16 -I{} bash -c "$P/clang $F -c {} -o $O/\$(basename {} .c).o"
$P/clang $F $T -c platform.c -o $O/platform-$N.o
./mkcart.sh $N $O/platform-$N.o $(ls doom/*.c libc/libc.c | sed "s|.*/\(.*\)\.c|$O/\1.o|")
