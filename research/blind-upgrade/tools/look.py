# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
#
# look.py WINDOW RECORD [RECORD2] : results by kind of transaction; with a second record, what differs
import sys,struct,collections
from pathlib import Path
w=Path(sys.argv[1]); names=[l.split(' ',1) for l in (w/'names.txt').read_text().splitlines()]
ERR={0:'GenericError',1:'InvalidArgument',2:'InvalidInstructionData',3:'InvalidAccountData',4:'AccountDataTooSmall',5:'InsufficientFunds',26:'Custom?',}
def read(p):
    b=Path(p).read_bytes(); n=len(names); k=(len(b)-72*n)//96; assert k*96+72*n==len(b),(len(b),n)
    return [b[i*96:i*96+96].hex() for i in range(k)],[b[k*96+72*i:][:72] for i in range(n)]
def err(r):
    if not r[0]: return 'ok'
    e=r[1:1+r[0]]; kind=struct.unpack_from('<I',e)[0]
    return 'instr %d err %d'%(e[4],struct.unpack_from('<I',e,5)[0]) if kind==8 else 'tx err %d'%kind
a=read(sys.argv[2]); c=collections.Counter()
if len(sys.argv)==3:
    for n,r in zip(names,a[1]): c[(n[1],err(r))]+=1
    for k,v in sorted(c.items()): print('%6d  %-34s %s'%(v,*k))
else:
    b=read(sys.argv[3]); fields=[('error',0,16),('fee',16,24),('payer',24,32),('units',32,36),('flags',36,40),('logs',40,48),('inner',48,56),('return',56,64),('addresses',64,72)]
    print('state hashes the same: %d of %d'%(sum(x==y for x,y in zip(a[0],b[0])),len(a[0])),'| results the same: %d of %d'%(sum(x==y for x,y in zip(a[1],b[1])),len(names)))
    for n,x,y in zip(names,a[1],b[1]):
        if x!=y: c[(n[1],','.join(f for f,i,j in fields if x[i:j]!=y[i:j]),err(x)+' -> '+err(y))]+=1
    for k,v in sorted(c.items(),key=lambda t:-t[1])[:40]: print('%6d  %-34s %-28s %s'%(v,*k))
