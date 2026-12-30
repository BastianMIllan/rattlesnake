#!/usr/bin/env python3
"""Makes and checks the ROM tables of the signer.
mul.bin   8 banks: for a: bank a&7, page 2*(a>>3): 256 low bytes of a*b, then 256 high bytes
comb.bin  78 banks: window w (10 bits, 26 windows), planes y+x, y-x, 2dxy; entry i = (i+1)*1024^w*B, 512 entries of 32 bytes"""
import hashlib, random, sys
p=2**255-19; L=2**252+27742317777372353535851937790883648493
d=(-121665*pow(121666,-1,p))%p
By=4*pow(5,-1,p)%p
def recover(y):
    x2=(y*y-1)*pow(d*y*y+1,-1,p)%p
    x=pow(x2,(p+3)//8,p)
    if (x*x-x2)%p: x=x*pow(2,(p-1)//4,p)%p
    assert (x*x-x2)%p==0
    return x
Bx=recover(By); Bx=Bx if Bx%2==0 else p-Bx
B=(Bx,By,1,Bx*By%p)
def add(P,Q):
    X1,Y1,Z1,T1=P; X2,Y2,Z2,T2=Q
    A=(Y1-X1)*(Y2-X2)%p; Bb=(Y1+X1)*(Y2+X2)%p; C=2*d*T1*T2%p; D=2*Z1*Z2%p
    E,F,G,H=Bb-A,D-C,D+C,Bb+A
    return (E*F%p,G*H%p,F*G%p,E*H%p)
def smul(k,P):
    R=(0,1,1,0)
    while k:
        if k&1: R=add(R,P)
        P=add(P,P); k>>=1
    return R
def affine(P):
    z=pow(P[2],-1,p); return P[0]*z%p,P[1]*z%p
def build():
    out=bytearray(); pts=[]
    base=B
    for w in range(26):
        row=[]; Q=base
        for i in range(512):
            row.append(Q); Q=add(Q,base)
        # one inversion for the row
        acc=[1]
        for P in row: acc.append(acc[-1]*P[2]%p)
        inv=pow(acc[-1],-1,p); aff=[None]*512
        for i in range(511,-1,-1):
            zi=inv*acc[i]%p; inv=inv*row[i][2]%p
            aff[i]=(row[i][0]*zi%p,row[i][1]*zi%p)
        pts.append(aff)
        for f in (lambda x,y:(y+x)%p, lambda x,y:(y-x)%p, lambda x,y:2*d*x*y%p):
            for x,y in aff: out+=f(x,y).to_bytes(32,'little')
        base=add(row[511],row[511])   # 1024*base
    return bytes(out),pts
def check(blob,n=300):
    """every entry is read back from the file: on the curve, and equal to an independent double-and-add"""
    ent={}
    for w in range(26):
        for i in range(512):
            v=[int.from_bytes(blob[(3*w+f)*16384+32*i:][:32],'little') for f in range(3)]
            y=(v[0]+v[1])*pow(2,-1,p)%p; x=(v[0]-v[1])*pow(2,-1,p)%p
            assert (-x*x+y*y-1-d*x*x*y*y)%p==0 and v[2]==2*d*x*y%p and max(v)<p
            ent[w,i]=(x,y)
    # chain check: every entry i>0 is entry i-1 plus entry 0, first entry by double-and-add
    for w in range(26):
        assert ent[w,0]==affine(smul(pow(1024,w),B))
        for i in random.sample(range(512),20)+[511]:
            assert ent[w,i]==affine(smul((i+1)*1024**w,B))
        for i in range(1,512):
            a=ent[w,i-1]; b=ent[w,0]
            P=add((a[0],a[1],1,a[0]*a[1]%p),(b[0],b[1],1,b[0]*b[1]%p)); c=ent[w,i]
            assert (P[0]-c[0]*P[2])%p==0 and (P[1]-c[1]*P[2])%p==0
    from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey as K
    from cryptography.hazmat.primitives.serialization import Encoding as En, PublicFormat as Pf
    for t in range(n):
        s=random.randbytes(32); h=hashlib.sha512(s).digest()
        a=int.from_bytes(h[:32],'little'); a=a&(2**254-8)|2**254
        Q=(0,1,1,0); k=a+sum(512<<(10*w) for w in range(26))
        for w in range(26):
            dg=((k>>(10*w))&1023)-512
            if dg:
                x,y=ent[w,abs(dg)-1]
                if dg<0: x=p-x
                Q=add(Q,(x,y,1,x*y%p))
        x,y=affine(Q)
        assert (y|((x&1)<<255)).to_bytes(32,'little')==K.from_private_bytes(s).public_key().public_bytes(En.Raw,Pf.Raw)
if __name__=='__main__':
    m=bytearray(8*16384)
    for a in range(256):
        o=(a&7)*16384+512*(a>>3)
        for b in range(256):
            m[o+b]=(a*b)&255; m[o+256+b]=(a*b)>>8
    open('mul.bin','wb').write(m)
    blob,_=build(); open('comb.bin','wb').write(blob)
    check(open('comb.bin','rb').read()); print('comb.bin: 13312 entries checked, 300 public keys equal to cryptography')
