# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
#
# simple.py GEN OUT : the generator of test blocks, changed for an engine that runs single transactions and follows an older loader: only SBPFv3 programs without other
# mistakes, room for every upgrade from the beginning, and no call in the block that deploys the program
import sys
t=open(sys.argv[1]).read()
def s(a,b):
    global t; assert t.count(a)==1,(t.count(a),a[:70]); t=t.replace(a,b)
s("version=R.choice([0, 1, 2, 4, 5]))","version=3)")
s("authority + file, 10**10); return k","authority + file + bytes(12000), 10**10); return k")
s("len(file) + R.choice([0, 0, 100, 5000])","len(file) + R.choice([12000, 12100, 17000])")
s("; call_it(2, prog, 1); call_it(4, prog, number(new))","; call_it(4, prog, number(new))")
s("    for b in (1, 1, 3, 5): call_it(b, prog, number(file))","    for b in (1, 1, 5): call_it(b, prog, number(file))")
s("    k = R.randrange(16)\n","    k = R.choice([0, 1, 2, 3, 4, 5, 6, 7, 8, 11, 12, 13])\n")
open(sys.argv[2],'w').write(t)
