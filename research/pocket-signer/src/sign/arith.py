"""Field, scalar, inversion and point parts alone, with extreme values, against Python integers."""
from t import *
from tables import p,L,B,smul,affine
import itertools
random.seed(int(sys.argv[1]) if len(sys.argv)>1 else 7); N=int(sys.argv[2]) if len(sys.argv)>2 else 1
m=M(); m.seed(bytes(range(32))); m.msg(b''); m.call('PublicKey'); lib.sm_setsv(m.m,4)
b=lambda x,n=32:x.to_bytes(n,'little'); i=lambda y:int.from_bytes(y,'little')
adr={n:int(x[1:],16) for n,x in (l.split()[1:4:2] for l in open(d+'/signram.inc') if l.startswith('DEF v') and '$' in l)}
def put(n,x,k=32): m.poke(4,adr[n],b(x,k))
def get(n,k=32): return i(m.peek(4,adr[n],k))
def rg(bc=0,de=0,hl=0,a=0): return bytes([bc>>8,bc&255,de>>8,de&255,hl>>8,hl&255,0,a])
X=2**256
ext=[0,1,2,18,19,20,37,38,39,255,256,2**127,2**128-1,2**254,2**255-21,p-2,p-1,p,p+1,p+18,2**255-1,2**255,2**255+1,2*p-1,2*p,2*p+1,X-39,X-38,X-37,X-20,X-19,X-2,X-1,X-256,int('55'*32,16),int('aa'*32,16),int('ff00'*16,16),int('00ff'*16,16),int('80'*32,16),int('7f'*32,16),int('01'*32,16)]
n=0; paths={}
def run(f,r=None):
    global n
    n+=1; c=m.call(f,r); q=(c,lib.sm_path(m.m)); paths.setdefault(f,set()).add(q); return c
pairs=list(itertools.product(ext,ext))+[(random.getrandbits(256),random.choice(ext+[random.getrandbits(256)]*20)) for _ in range(4000*N)]
for x,y in pairs:
    put('vA',x); put('vB',y)
    run('SgFMul',rg(adr['vB'],adr['vI'],adr['vA'])); assert get('vI')%p==x*y%p and get('vP',32)>=0,(x,y)
    run('SgFAdd',rg(adr['vI'],adr['vA'],adr['vB'])); assert get('vI')%p==(x+y)%p,(x,y)
    run('SgFSub',rg(adr['vI'],adr['vA'],adr['vB'])); assert get('vI')%p==(x-y)%p,(x,y)
    put('vMA',x); m.poke(4,adr['vP'],bytes(32)); put('vB',y); run('SgPatchB',rg(hl=adr['vB'])); run('SgMulCore',rg(hl=adr['vP'])); assert get('vP',64)==x*y
print('field: %d pairs (all pairs of %d extreme values, the rest random): mul, add, sub, 512-bit product right'%(len(pairs),len(ext)))
xs=ext+[random.getrandbits(256) for _ in range(4000)]+[p+k for k in range(-40,40)]+[2*p+k for k in range(-40,38)]
for x in xs:
    put('vA',x); run('SgFreeze',rg(hl=adr['vA'])); assert get('vA')==x%p,x
for x in [0,X*X-1,(X-1)<<256,X-1]+[random.getrandbits(512) for _ in range(500)]:
    put('vP',x,64); run('SgReduce',rg(de=adr['vI'])); assert get('vI')%p==x%p
print('canonical form:',len(xs),'values right; reduction of 512 bits: 504 right')
zs=[x for x in ext if x%p]+[2**k for k in range(0,256,5)]+[random.getrandbits(256) for _ in range(400*N)]
for z in zs: put('vZ',z); run('SgInvert'); assert get('vI')*z%p==1,z
print('inversion:',len(zs),'values right')
# modulo L
cl=lambda n:m.sym[n][1]
hs=[0,1,L-1,L,L+1,2*L,X-1,X,X+1,X*X-1,X*X-L,(X*X//L)*L,(X*X//L)*L-1,(X-1)<<256,L<<256,(L<<256)-1,(L<<259)-1,L*L,L*L-1]+[k*L+e for k in (15,16,17,2**258,2**259) for e in (-1,0,1)]+[random.getrandbits(512) for _ in range(1500*N)]
R=X
def redc():
    run('SgRedcCore'); regs=m.r.raw; run('SgFixB',regs)
for h in hs:
    assert h<X*X
    put('vP',h,64); redc(); v=i(m.peek(4,adr['vP']+32,32)); assert v%L==h*pow(R,-1,L)%L
    run('SgMulConst',rg(hl=cl('SgConstR2'))); redc(); run('SgSubL'); v=i(m.peek(4,adr['vP']+32,32)); assert v==h%L,h
print('64 bytes modulo L:',len(hs),'values right, result always below L')
C_=sum(512<<(10*w) for w in range(26))
ks=[0,1,2,511,512,513,1023,1024,L-1,L-2,L//2,2**252,2**255-1,2**255-8,2**254,2**254+8]+[sum(dg<<(10*w) for w in range(25)) for dg in (1,511,512,513,1023)]+[1<<k for k in range(0,255,9)]+[random.choice([random.randrange(L),random.getrandbits(255)&(2**254-8)|2**254]) for _ in range(100*N)]
for k in ks:
    put('vN',k); run('SgScalarBase',rg(hl=adr['vN'])); x,y,z=(get(q) for q in ('vX','vY','vZ')); a,b_=affine(smul(k,B)); assert (x-a*z)%p==0==(y-b_*z)%p and z%p,k
    run('SgInvert')
print('scalar * base point:',len(ks),'scalars right (digits 0, 512, -512 of the windows among them)')
print('different instruction paths or times per routine:',{k:len(v) for k,v in paths.items()})
