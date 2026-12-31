# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
#
# effect.py WINDOW SLOTS CHAIN KEY : direct effects only. A result counts as direct if the transaction calls a program that uses sol_alloc_free_ and costs 100 units more for each call (or runs out of units);
# everything else is the after-effect of a changed state. Prints the first differing block of the window in full
import sys
src=open(__file__.replace('effect.py','compare.py')).read(); exec(src[:src.index("n=0; diff=0")])
import collections,struct
n=0; shown=0; direct=collections.Counter(); prog=collections.Counter(); fails=[]; blocks_same=0
for r in blocks:
    c=struct.unpack_from('<I',r,48)[0]
    if a[1][72*n:72*(n+c)]==b[1][72*n:72*(n+c)]: n+=c; continue
    at,length=struct.unpack_from('<QQ',r,24); size=struct.unpack_from('<Q',r,296)[0]; f.seek(at); raw=f.read(length)
    if r[16]&2: out=ctypes.create_string_buffer(size); assert z.ZSTD_decompress(out,ctypes.c_size_t(size),raw,ctypes.c_size_t(length))==size; raw=out.raw
    parts=struct.unpack_from('<I',raw)[0]; k=(4+4*parts+7)//8*8; txs=[]
    for l in struct.unpack_from('<%dI'%parts,raw,4):
        p=raw[k:k+l]; k+=l; q=8
        for _ in range(struct.unpack_from('<Q',p)[0]):
            m=struct.unpack_from('<Q',p,q+40)[0]; q+=48
            for _ in range(m): q,ins=tx(p,q); txs.append(ins)
    for j in range(c):
        x,y=a[1][72*(n+j):72*(n+j)+72],b[1][72*(n+j):72*(n+j)+72]
        if x==y: continue
        ux,uy=struct.unpack_from('<I',x,32)[0],struct.unpack_from('<I',y,32)[0]; same=x[:16]==y[:16]
        names=[MEMO.get(b58(p),b58(p)) if p else '(table)' for p,_,_ in txs[j]]
        if shown<4: shown+=1; print('  slot',struct.unpack_from('<Q',r)[0],'nr',j,err(x),'->',err(y),ux,'->',uy,sorted(set(names)))
        if same and x[:1]==b'\0' and uy-ux>0 and (uy-ux)%100==0: direct[uy-ux]+=1; [prog.update([p]) for p in set(names)]
        if 'Memo1' in names and not same: fails.append((struct.unpack_from('<Q',r)[0],j,err(x),err(y),ux,uy))
    n+=c
print('  +100, +200, ... units, still successful:',direct.most_common(8)); print('  programs named there:',prog.most_common(6)); print('  Memo1 named and another outcome:',len(fails),fails[:8])
