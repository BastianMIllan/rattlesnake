#!/bin/bash
# builds the unchanged engine for this PC: obj/native/doom
H=$(cd "$(dirname "$0")/.." && pwd); S=$H/../doomgeneric/doomgeneric; O=$H/obj/native; mkdir -p $O; L=$(sed -n 's/^SRC_DOOM = //p' $S/Makefile | sed 's/doomgeneric_xlib.o//')
for f in $L; do echo ${f%.o}; done | xargs -P 16 -I{} gcc -O1 -fwrapv -fno-strict-aliasing -w -DCMAP256 -DDOOMGENERIC_RESX=320 -DDOOMGENERIC_RESY=200 -DNORMALUNIX -DLINUX -c $S/{}.c -o $O/{}.o
gcc -O1 -w -DCMAP256 -I$S -c $H/tools/native.c -o $O/native.o && gcc -o $O/doom $O/*.o -lm; mkdir -p $O/m; gcc -O1 -w -DMAPPED -DCMAP256 -I$S -c $H/tools/native.c -o $O/m/native.o && gcc -o $O/doom-mapped $O/m/native.o $(ls $O/*.o | grep -v "native.o\|w_file_stdc") -lm
