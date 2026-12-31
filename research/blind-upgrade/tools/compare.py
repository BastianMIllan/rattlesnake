# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
#
# compare.py WINDOW SLOTS RECORD_A RECORD_B : which transactions of recorded blocks end differently in two records, and which programs they call
import sys,struct,collections,ctypes
from pathlib import Path
w=Path(sys.argv[1]); N=int(sys.argv[2]); z=ctypes.CDLL('libzstd.so.1'); z.ZSTD_decompress.restype=ctypes.c_size_t
A='123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz'
def b58(b):
    n=int.from_bytes(b,'big');s=''
    while n:n,r=divmod(n,58);s=A[r]+s
    return '1'*(len(b)-len(b.lstrip(b'\0')))+s
def cu(b,i):
    v=b[i]&127
    if b[i]<128:return v,i+1
    v|=(b[i+1]&127)<<7
    if b[i+1]<128:return v,i+2
    return v|b[i+2]<<14,i+3
def tx(b,i):
    """end, [(program or None, accounts named, data)]"""
    out=[]
    if b[i]==0x81:
        sigs=b[i+1]; mask=struct.unpack_from('<I',b,i+4)[0]; ni,na=b[i+40],b[i+41]; k=i+42; keys=[b[k+32*j:k+32*j+32] for j in range(na)]; k+=32*na+4*bin(mask).count('1')
        heads=[struct.unpack_from('<BBH',b,k+4*j) for j in range(ni)]; k+=4*ni
        for p,a,d in heads: out.append((keys[p] if p<na else None,a,b[k+a:k+a+d])); k+=a+d
        return k+64*sigs,out
    sigs,k=cu(b,i); k+=64*sigs; v0=b[k]&128; k+=1 if v0 else 0; k+=3; na,k=cu(b,k); keys=[b[k+32*j:k+32*j+32] for j in range(na)]; k+=32*na+32
    ni,k=cu(b,k)
    for _ in range(ni):
        p=b[k]; a,k=cu(b,k+1); k+=a; d,k=cu(b,k); out.append((keys[p] if p<na else None,a,b[k:k+d])); k+=d
    if v0:
        n,k=cu(b,k)
        for _ in range(n):
            k+=32; c,k=cu(b,k); k+=c; c,k=cu(b,k); k+=c
    return k,out
rows=(w/'slots.idx').read_bytes(); f=open(w/'blocks.bin','rb'); blocks=[]; total=0
for i in range(1,min(N,len(rows)//384-1)+1):
    r=rows[384*i:384*i+384]
    if r[16]&1: continue
    blocks.append(r); total+=struct.unpack_from('<I',r,48)[0]
def read(p):
    b=Path(p).read_bytes(); k=len(blocks); assert len(b)==96*k+72*total,(len(b),k,total); b=bytearray(b)
    for i in range(4): b[96*k+36+i::72]=bytes(total)
    return bytes(b[:96*k]),bytes(b[96*k:])
a,b=read(sys.argv[3]),read(sys.argv[4])
same=sum(a[0][96*i:96*i+32]==b[0][96*i:96*i+32] for i in range(len(blocks)))
print('%d blocks, %d transactions. State hashes the same: %d'%(len(blocks),total,same))
def err(r):
    if not r[0]: return 'ok'
    e=bytes(r[1:1+r[0]]); kind=struct.unpack_from('<I',e)[0]
    return 'instr err %d'%struct.unpack_from('<I',e,5)[0] if kind==8 else 'tx err %d'%kind
MEMO={'Memo1UhkJRfHyvLMcVucJwxXeuD728EqVDDwQDxFMNo':'Memo1','MemoSq4gqABAXKb96qnH8TysNcWxMyWCqXgDLGmfcHr':'Memo2'}
n=0; diff=0; kinds=collections.Counter(); more=collections.Counter(); moved=0; newly=0; first=[]; programs=collections.Counter()
for r in blocks:
    count=struct.unpack_from('<I',r,48)[0]
    if a[1][72*n:72*(n+count)]==b[1][72*n:72*(n+count)]: n+=count; continue
    at,length=struct.unpack_from('<QQ',r,24); size=struct.unpack_from('<Q',r,296)[0]; f.seek(at); raw=f.read(length)
    if r[16]&2: out=ctypes.create_string_buffer(size); assert z.ZSTD_decompress(out,ctypes.c_size_t(size),raw,ctypes.c_size_t(length))==size; raw=out.raw
    parts=struct.unpack_from('<I',raw)[0]; k=(4+4*parts+7)//8*8; txs=[]
    for l in struct.unpack_from('<%dI'%parts,raw,4):
        p=raw[k:k+l]; k+=l; c=struct.unpack_from('<Q',p)[0]; q=8
        for _ in range(c):
            m=struct.unpack_from('<Q',p,q+40)[0]; q+=48
            for _ in range(m): q,ins=tx(p,q); txs.append(ins)
        assert c==0 or q==len(p),(q,len(p))
    assert len(txs)==count,(len(txs),count)
    for j in range(count):
        x,y=a[1][72*(n+j):72*(n+j)+72],b[1][72*(n+j):72*(n+j)+72]
        if x==y: continue
        diff+=1; ux,uy=struct.unpack_from('<I',x,32)[0],struct.unpack_from('<I',y,32)[0]; same_end=x[:16]==y[:16]
        names=[MEMO.get(b58(p),b58(p)) if p else '(from a table)' for p,_,_ in txs[j]]; direct='Memo1' in names
        if same_end: more[(uy-ux,direct)]+=1; moved+=ux!=uy
        else: newly+=1; kinds[(err(x)+' -> '+err(y),direct)]+=1; first.append((struct.unpack_from('<Q',r)[0],j,err(x)+' -> '+err(y),ux,uy,sorted(set(names))))
        for p in set(names): programs[p]+=1
    n+=count
print('results that differ: %d. Same outcome, other price: %d. Other outcome: %d'%(diff,moved,newly))
print('extra units, how often (True: Memo1 is called directly):'); [print('  %+7d  %-5s %d'%(*k,v)) for k,v in more.most_common(16)]
print('other outcomes:'); [print('  %-34s %-5s %d'%(*k,v)) for k,v in kinds.most_common(16)]
print('programs in them:'); [print('  %6d %s'%(v,k)) for k,v in programs.most_common(12)]
for x in first[:8]: print(x)
