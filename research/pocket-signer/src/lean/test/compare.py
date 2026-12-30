# the cartridge (emulator) against the compiled Lean specification: status, number of rows, every row that is looked at
import subprocess, struct, sys, os, random, tempfile
from concurrent.futures import ThreadPoolExecutor
from damage import load
HERE=os.path.dirname(os.path.abspath(__file__)); GB=HERE+'/../../tools/gb'; R=HERE+'/../.lake/build/bin/reader'; ROM=os.environ.get('ROM') or HERE+'/t.gbc'
def rows(t):
    out=[]; st=0
    for c in t:
        if c<32: out.append(bytearray([c])); st=c
        elif len(out[-1])<21: out[-1].append(c)
        else: out.append(bytearray([out[-1][0]|128,c]))
    return [bytes(r).ljust(21,b' ') for r in out]
def texts(which,f):
    d=subprocess.run([R,which,f],stdout=subprocess.PIPE,check=True).stdout; i=0; r=[]
    while i<len(d):
        c,n=struct.unpack_from('<BI',d,i); r.append((c,d[i+5:i+5+n])); i+=5+n
    return r
def device(m,first,tmp):
    open(tmp+'l','wb').write(struct.pack('<H',len(m))); open(tmp+'m','wb').write(m[:4096])
    q=subprocess.run([GB,ROM,'--call','ReadAt:1','--reg','de=%04X'%first,'--poke','C000:'+tmp+'l','--poke','1/D000:'+tmp+'m','--limit','2000000000',
      '--peek','C002:1:'+tmp+'s','--peek','2/D000:2080:'+tmp+'o'],stdout=subprocess.PIPE,stderr=subprocess.STDOUT)
    if q.returncode: return None,q.stdout.decode()
    cyc=int(q.stdout.decode().split(' machine cycles')[0].split()[-1]); o=open(tmp+'o','rb').read(); s=open(tmp+'s','rb').read()[0]
    st,n,f,k=struct.unpack_from('<BHHB',o); assert st==s and f==first,(st,s,f,first)
    return (s,n,[o[32+32*i:32+32*i+21] for i in range(k)],all(o[32+32*i+21:64+32*i]==bytes(11) for i in range(k))),cyc
def one(a):
    i,m,(c,t),maxw,d=a; w=rows(t); n=len(w); rnd=random.Random(i); tmp='%s/%d'%(d,i)
    fs=list(range(0,n,64)); 
    if len(fs)>maxw: fs=[0,n-1]+rnd.sample(range(n),maxw-2)
    top=0; bad=None
    for f in fs:
        r,cyc=device(m,f,tmp)
        if r is None: bad=(i,f,cyc); break
        top=max(top,cyc)
        if r[0]!=c or r[1]!=n or r[2]!=w[f:f+64] or not r[3]: bad=(i,f,'status %d/%d rows %d/%d first bad row %s'%(r[0],c,r[1],n,next((j for j,(x,y) in enumerate(zip(r[2],w[f:f+64])) if x!=y),'-'))); break
    for e in 'lmso':
        try: os.unlink(tmp+e)
        except OSError: pass
    return bad,len(fs),n,top,c,sum(len(w[f:f+64]) for f in fs)
if __name__=='__main__':
    f=sys.argv[1]; maxw=int(sys.argv[2]) if len(sys.argv)>2 else 6; ms=load(f); sp=texts('spec',f)
    mc=texts('machine',f); assert len(ms)==len(sp)==len(mc)
    print('Lean machine = Lean specification:',sum(a==b for a,b in zip(sp,mc)),'of',len(ms))
    with tempfile.TemporaryDirectory(dir='/dev/shm') as d, ThreadPoolExecutor(4) as ex:
        res=list(ex.map(one,[(i,m,s,maxw,d) for i,(m,s) in enumerate(zip(ms,sp))]))
    bad=[r[0] for r in res if r[0]]; cy=sorted(r[3] for r in res); from collections import Counter
    print('cartridge = Lean specification: %d of %d messages, %d calls, %d rows compared, %d rows in all'%(len(ms)-len(bad),len(ms),sum(r[1] for r in res),sum(r[5] for r in res),sum(r[2] for r in res)))
    print('status codes',dict(sorted(Counter(r[4] for r in res).items())),'| cycles median %d, 99%% %d, most %d (2,097,152 = 1 s)'%(cy[len(cy)//2],cy[len(cy)*99//100],cy[-1]))
    for b in bad[:10]: print('DIFFERENT',b)
