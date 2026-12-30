#!/usr/bin/env python3
"""Tables for the inversion modulo p (divsteps of Bernstein and Yang, 74 times 8 steps, variant with delta = 1/2).
The 8 steps depend only on g/f mod 256 and on zeta; zeta <= -10 and zeta >= 9 each behave as one class.
step.bin: 5 banks, class c in bank c//4, page 14*(c%4): 14 pages indexed by g/f mod 256:
   for u, v, q, r: bank and page of the row of products for |entry| (0..256), low address byte of the operand (sign chosen); then s, k: zeta = (zeta xor s) + k
misc.bin (bank 19): row for 256 (2 pages), 1/f mod 256, 5 pages for m*p, 6+6 pages class of zeta -> bank, page"""
import random
p=2**255-19; MUL=24; STEP=110; LO,HI=-10,9
def steps(zeta,f,g,n=8):
    u,v,q,r=1,0,0,1; s,k=1,0      # zeta = s*zeta0 + k
    for _ in range(n):
        neg=zeta<0; odd=g&1
        if odd:
            if neg: x,y,z=-f,-u,-v
            else: x,y,z=f,u,v
            g+=x; q+=y; r+=z
        if neg and odd:
            zeta=-zeta-2; s,k=-s,-k-2; f+=g; u+=q; v+=r
        else: zeta-=1; k-=1
        g>>=1; u*=2; v*=2
    return (u,v,q,r),(s,k),zeta
def clamp(z): return max(LO,min(HI,z))
def make():
    T={}
    for c in range(LO,HI+1):
        for x in range(256): T[c,x]=steps(c,1,x)[:2]
    # the classes and the dependence on g/f only: all f, g mod 256 and all zeta that can happen
    for z in list(range(-40,41))+[-592,-300,300,592]:
        for x in range(256):
            for f in ([1,3,255,random.randrange(1,256,2)]):
                m,sk,z2=steps(z,f,f*x%256)
                assert (m,sk)==T[clamp(z),x] and z2==sk[0]*z+sk[1]
    ent=[e for m,_ in T.values() for e in m]; assert min(ent)>-256 and max(ent)==256
    return T
def row(m): return (19,0x40) if m==256 else (MUL+(m&7),0x40+2*(m>>3))
def write():
    T=make(); out=bytearray(5*16384)
    for (c,x),((u,v,q,r),(s,k)) in T.items():
        ci=c-LO; base=(ci//4)*16384+(ci%4)*14*256+x; f=[]
        for e,low in ((u,0),(v,68),(q,0),(r,68)): f+=[*row(abs(e)),low+(34 if e<0 else 0)]
        f+=[0,k&255] if s==1 else [255,(k+1)&255]
        for i,b in enumerate(f): out[base+256*i]=b
    open('step.bin','wb').write(out)
    m=bytearray(256)+bytes(range(256))
    m+=bytes(pow(f,-1,256) if f&1 else 0 for f in range(256))
    mp=[(t*pow(19,-1,256)%256)*p for t in range(256)]
    for i in (0,1,2,31,32): m+=bytes(v>>(8*i)&255 for v in mp)
    for v in mp: assert v.to_bytes(34,'little')[2:31]==bytes([v>>16&255])*29 and v>>264==0
    zs=[clamp(z)-LO for z in range(-768,768)]
    m+=bytes(STEP+c//4 for c in zs)+bytes(0x40+14*(c%4) for c in zs)
    open('misc.bin','wb').write(m)
    return T
def inv(x,T):
    f,g,d,e,z=p,x,0,1,-1; mx=0
    for _ in range(74):
        (u,v,q,r),(s,k)=T[clamp(z),pow(f,-1,256)*g%256]
        f,g=(u*f+v*g),(q*f+r*g); assert f%256==0==g%256; f>>=8; g>>=8
        def upd(a,b):
            t=a*d+b*e; m=(t%256)*pow(19,-1,256)%256; t+=m*p; assert t%256==0; return t>>8
        d,e=upd(u,v),upd(q,r); z=s*z+k; mx=max(mx,abs(d),abs(e),abs(f),abs(g)); assert -768<=z<768
    assert g==0 and f in (1,-1); assert mx<2**262
    return f*d%p
if __name__=='__main__':
    T=write(); random.seed(3)
    xs=[1,2,3,19,p-1,p-2,(p-1)//2,2**254,2**255-20,2**128,2**128-1]+[2**i for i in range(255)]+[random.randrange(1,p) for _ in range(3000)]
    for x in xs: assert inv(x,T)*x%p==1
    print('step.bin, misc.bin made;',len(xs),'inverses right in the model; pages of misc:',len(open('misc.bin','rb').read())//256)
