"""Signatures of the Game Boy code against `cryptography`: byte for byte."""
from t import *
from multiprocessing import Pool
import json
RFC=json.load(open(d+'/rfc8032.json'))   # sk, message, pk, signature, as printed in RFC 8032 7.1 (copied from the crate solana-ed25519 0.3.0)
def one(m,s,msg,fresh=True):
    k=K.from_private_bytes(s); pk=k.public_key().public_bytes(En.Raw,Pf.Raw); sig=k.sign(msg)
    if fresh: m.reset(random.getrandbits(31)); m.seed(s)
    m.msg(msg); c1=0
    if fresh and random.random()<.5: c1=m.call('PublicKey'); assert m.peek(3,0xD040,32)==pk,(s,'pk')
    lib.sm_setsv(m.m,1); c=m.call('Sign')
    assert m.peek(3,0xD000,64)==sig and m.peek(3,0xD040,32)==pk,(s.hex(),msg.hex())
    assert lib.sm_sv(m.m)==1 and lib.sm_bank(m.m)==16 and m.peek(1,0xD000,len(msg))==msg
    return len(msg),c1,c
def work(a):
    sd,n=a; random.seed(sd); m=M(); r=[]
    for i in range(n):
        s=random.randbytes(32); l=random.choice([random.randint(1,4096),random.randint(1,1232),random.choice([0,1,47,48,79,80,81,95,96,111,112,113,127,128,129,207,208,4095,4096])])
        r.append(one(m,s,random.randbytes(l))+(1,))
        r.append(one(m,s,random.randbytes(random.randint(1,300)),False)+(0,))   # same key again: kept
    return r
if __name__=='__main__':
    m=M()
    for s,x,pk,sg in RFC:
        s=bytes.fromhex(s); x=bytes.fromhex(x); one(m,s,x)
        assert m.peek(3,0xD040,32).hex()==pk and m.peek(3,0xD000,64).hex()==sg
    print(len(RFC),'vectors of RFC 8032 equal, message lengths',[len(x[1])//2 for x in RFC])
    n=int(sys.argv[1]) if len(sys.argv)>1 else 100; sd=int(sys.argv[2]) if len(sys.argv)>2 else 1
    t=time.time()
    with Pool(4) as p: R=sum(p.map(work,[(sd*1000+i,n//8) for i in range(8)]),[])
    print(len(R),'signatures equal,',sum(1 for r in R if r[1]),'public keys called alone; lengths',min(r[0] for r in R),'to',max(r[0] for r in R),'; host s',round(time.time()-t,1))
    w=[r for r in R if r[3]==0]; print('key ready, up to 300 bytes: %.2f to %.2f s of Game Boy time'%(min(r[2] for r in w)/2097152,max(r[2] for r in w)/2097152))
