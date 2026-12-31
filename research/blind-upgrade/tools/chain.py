# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
#
# chain.py WINDOW SLOTS OUT : the results that the chain itself recorded, in the form of a record
import sys,struct
from pathlib import Path
w=Path(sys.argv[1]); N=int(sys.argv[2]); rows=(w/'slots.idx').read_bytes(); head=b''; total=0
for i in range(1,min(N,len(rows)//384-1)+1):
    r=rows[384*i:384*i+384]
    if r[16]&1: continue
    head+=r[224:256]+r[96:160]; total+=struct.unpack_from('<I',r,48)[0]
with open(w/'receipts.bin','rb') as f, open(sys.argv[3],'wb') as o:
    o.write(head); left=72*total
    while left: b=f.read(min(left,1<<24)); o.write(b); left-=len(b)
print(total)
