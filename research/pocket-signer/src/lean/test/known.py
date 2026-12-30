# every known instruction with edge values, right and slightly wrong; writes known.bin
import random, struct, sys
from damage import save, cu
A='123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz'
def un(s):
    n=0
    for c in s: n=n*58+A.index(c)
    return n.to_bytes(32,'big')
rnd=random.Random(5); key=lambda: rnd.choice([rnd.randbytes(32),bytes(rnd.randrange(32))+b'\x07'+rnd.randbytes(31)][:2])[:32].ljust(32,b'\x01')
U64=[0,1,9,10,999999999,1000000000,1500000000,2**32,2**63-1,2**63,2**64-1,10**19,123456789012345678,5000,100]
u64=lambda: struct.pack('<Q',rnd.choice(U64+[rnd.getrandbits(64),rnd.getrandbits(20)]))
u32=lambda: struct.pack('<I',rnd.choice([0,1,2**32-1,200000,rnd.getrandbits(32)]))
dec=lambda: bytes([rnd.choice([0,1,2,5,6,8,9,18,19,20,21,60,255])])
s=lambda: (lambda t: struct.pack('<Q',len(t))+t)(rnd.choice([b'',b'seed',b'back\\slash',b'new\nline',bytes(range(256)),b'x'*32]))
ok=lambda: rnd.choice([b'\0',b'\1'+key(),b'\2'+key()])
t4=lambda n: struct.pack('<I',n)
SYS=[lambda:t4(2)+u64(),lambda:t4(0)+u64()+u64()+key(),lambda:t4(13)+u64()+u64()+key(),lambda:t4(3)+key()+s()+u64()+u64()+key(),
 lambda:t4(4),lambda:t4(11)+u64()+s()+key(),lambda:t4(1)+key(),lambda:t4(5)+u64(),lambda:t4(6)+key(),lambda:t4(7)+key(),
 lambda:t4(8)+u64(),lambda:t4(9)+key()+s()+u64()+key(),lambda:t4(10)+key()+s()+key(),lambda:t4(12),lambda:t4(14)]
BUD=[lambda:b'\2'+u32(),lambda:b'\3'+u64(),lambda:b'\4'+u32(),lambda:b'\1'+u32(),lambda:b'\0'+u32()]
TOK=[(lambda n:(lambda:bytes([n])+u64()+dec()))(n) for n in (12,13,14,15)]+[(lambda n:(lambda:bytes([n])+u64()))(n) for n in (3,4,7,8)]+\
 [(lambda n:(lambda:bytes([n])))(n) for n in (5,9,10,11,17,1,22,21,99)]+[lambda:b'\6'+bytes([rnd.randrange(20)])+ok()]*4+\
 [lambda:b'\x10'+key(),lambda:b'\x12'+key(),lambda:b'\0'+dec()+key()+ok(),lambda:b'\x14'+dec()+key()+ok()]
ATA=[lambda:b'',lambda:b'\0',lambda:b'\1',lambda:b'\2']
MEM=[lambda:b'hello there',lambda:bytes(range(256)),lambda:b'']
STK=[lambda:t4(2),lambda:t4(4)+u64(),lambda:t4(5),lambda:t4(1)+key()+t4(rnd.randrange(3)),lambda:t4(10)+t4(rnd.randrange(3)),lambda:t4(3)+u64(),lambda:t4(7),
 lambda:t4(0)+key()+key()+u64()+u64()+key(),lambda:t4(9),lambda:t4(1)+key()+b'\0\1\0\0']
P=[('ComputeBudget111111111111111111111111111111',BUD),('11111111111111111111111111111111',SYS),('TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA',TOK),
 ('TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb',TOK),('ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL',ATA),('MemoSq4gqABAXKb96qnH8TysNcWxMyWCqXgDLGmfcHr',MEM),
 ('Memo1UhkJRfHyvLMcVucJwxXeuD728EqVDDwQDxFMNo',MEM),('Memo4c2pN8afCj432Lb7RMVKi9PbQnnW7ewFFaV3oAH',MEM),('Stake11111111111111111111111111111111111111',STK),
 ('Vote111111111111111111111111111111111111111',MEM)]
def msg(ixs):   # ixs: (program key, account count, data); formats in turn
    ks=[key() for _ in range(rnd.randint(1,8))]; ps=[]
    for p,_,_ in ixs:
        if p not in ps: ps.append(p)
    nk=len(ks)+len(ps); f=rnd.randrange(3); tw,tr=rnd.randint(0,4),rnd.randint(1,4); tot=nk+(tw+tr if f==1 else 0)
    ns=rnd.randint(1,len(ks)); h=bytes([ns,rnd.randrange(ns),rnd.randint(0,nk-ns)])
    I=[(len(ks)+ps.index(p),bytes(rnd.randrange(tot) for _ in range(n)),d) for p,n,d in ixs]; K=b''.join(ks+ps); bh=rnd.randbytes(32)
    if f<2:
        o=(b'\x80' if f else b'')+h+cu(nk)+K+bh+cu(len(I))+b''.join(bytes([p])+cu(len(a))+a+cu(len(d))+d for p,a,d in I)
        if f: o+=b'\1'+key()+cu(tw)+rnd.randbytes(tw)+cu(tr)+rnd.randbytes(tr)
        return o
    m=0; v=b''
    if rnd.random()<.6: m|=3; v+=u64()
    for b in (4,8,16):
        if rnd.random()<.6: m|=b; v+=u32()
    return b'\x81'+h+t4(m)+bh+bytes([len(I),nk])+K+v+b''.join(struct.pack('<BBH',p,len(a),len(d)) for p,a,d in I)+b''.join(a+d for _,a,d in I)
if __name__=='__main__':
    out=[]
    for r in range(int(sys.argv[1])):
        for p,fs in P:
            for f in fs:
                d=f(); x=rnd.random()
                if x<.08: d+=b'\0'
                elif x<.16 and d: d=d[:-1]
                out.append(msg([(un(p),rnd.randint(0,9),d)]+([(rnd.randbytes(32),rnd.randint(0,3),rnd.randbytes(rnd.randint(0,30)))] if rnd.random()<.3 else [])))
    save(sys.argv[2],out); print(len(out),'messages')
