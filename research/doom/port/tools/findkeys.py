# findkeys.py OUT PICTURES SEED [doom arguments]: looks for a lively way through a level with the native engine (gametic keys)
import random,subprocess,sys,os
from concurrent.futures import ThreadPoolExecutor
H=os.path.dirname(os.path.abspath(__file__))+'/..'; W=H+'/../freedoom/freedoom1.wad'; out,total,seed=sys.argv[1],int(sys.argv[2]),int(sys.argv[3]); extra=sys.argv[4:]
R=random.Random(seed); SEG=70; tap=lambda t,k,n=4:[(t,1,k),(t+n,0,k)]
base=[] if extra else tap(30,0x1b)+tap(45,13)+tap(60,13)+tap(75,13); start=5 if extra else 90
def seg(t):
    e=[]; m=R.random()
    if m<.85: e+=[(t+R.randrange(6),1,0xad),(t+R.randrange(40,SEG),0,0xad)]
    elif m<.93: e+=[(t,1,0xaf),(t+R.randrange(8,40),0,0xaf)]
    for _ in range(R.randrange(3)): a=t+R.randrange(SEG-20); e+=tap(a,R.choice([0xac,0xae]),R.randrange(2,18))
    if R.random()<.25: a=t+R.randrange(SEG-30); e+=tap(a,R.choice([0xa0,0xa1]),R.randrange(5,28))
    if R.random()<.5: a=t+R.randrange(SEG-40); e+=tap(a,0xa3,R.randrange(4,39))
    for _ in range(R.randrange(3)): e+=tap(t+R.randrange(SEG-5),0xa2,3)
    return sorted(e)
def norm(ks):   # one key goes up at most per game tic: the original reads only one per tic
    used=set(); r=[]
    for t,d,k in sorted(ks):
        if not d:
            while t in used: t+=1
            used.add(t)
        r.append((t,d,k))
    return sorted(r,key=lambda x:(x[0],-x[1],x[2]))   # and nothing after it in the same tic
def run(x):
    i,keys,n=x; f='/tmp/fk%s_%d'%(seed,i); open(f,'w').write(''.join('%d %d %x\n'%k for k in norm(keys)))
    r=subprocess.run([H+'/obj/native/doom-mapped',W,str(n),f]+extra,capture_output=True,env={'SCORE':'1'}).stdout.decode(errors='replace'); os.remove(f); l=[q for q in r.split('\n') if q.startswith('score')]; return (int(l[0].split()[1]),l[0]) if l else (-10**9,'none')
beam=[(0,base,'')]; t=start
with ThreadPoolExecutor(30) as ex:
    while t<total:
        c=[b[1]+seg(t)+seg(t+SEG) for b in beam for _ in range(120//len(beam))]; r=list(ex.map(run,[(i,k,min(t+2*SEG+30,total+40)) for i,k in enumerate(c)])); o=sorted(range(len(c)),key=lambda i:-r[i][0])[:4]
        beam=[(r[i][0],[k for k in c[i] if k[0]<t+SEG or not k[1]],r[i][1]) for i in o]
        # keep only the first half of the look-ahead: keys that are still down then go up at its end
        beam=[(s,sorted(set((min(k[0],t+SEG),k[1],k[2]) for k in ks)),l) for s,ks,l in beam]; t+=SEG
print(beam[0][2]); open(out,'w').write(''.join('%d %d %x\n'%k for k in norm(beam[0][1])))
