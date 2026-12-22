#!/usr/bin/env python3
"""Collects N blocks behind a full snapshot slot P, and the account states before them, for a sparse Agave replay.

Nothing goes over the network without --go. Without it every command only prints what it would ask for.
Every request is written to OUT/P/requests.jsonl before it is sent, with its size limit. The paid key is read from
the environment variable ALCHEMY_KEY, is never printed or written, and is only used by "accounts".

  collect.py check                      free   which snapshots and which block archives are still served
  collect.py head     -p P --name FILE  free   first 8 MiB of the snapshot archive: parent bank, status cache, leaders
  collect.py blocks   -p P -n N         free   block slices (Old Faithful), receipts (public getBlock), rank map
  collect.py keys     -p P -n N         local  list of the accounts that the blocks need
  collect.py accounts -p P --usd 0.25   PAID   reads them at exactly slot P
  collect.py locate   -p P              free   finds the file that slot P wrote (vote accounts, sysvars), 0.1 to 0.5 GB, at worst 2 GB
  collect.py stream   -p P --part i/k   free   replaces accounts and locate: reads the whole archive once, in k parts
  collect.py pack     -p P -n N         local  state.bin, votes.jsonl, sysvars and window.json for the harness, with all checks

Order: check, head, blocks, keys, then either accounts and locate, or stream, then pack.
Paid key without leaving it in the shell history:  read -rs ALCHEMY_KEY; export ALCHEMY_KEY
selftest.py repeats the window 483398302 to 483398317 with files that are already on disk, without any network.
"""
import argparse,base64,bisect,ctypes as C,datetime,gzip,hashlib,http.client,io,json,os,re,statistics,struct,sys,tarfile,threading,time
from pathlib import Path
sys.dont_write_bytecode=True
HERE=Path(__file__).resolve().parent
sys.path.insert(0,str(HERE))
import carlib
from carlib import b58,unb58
EPOCH=432000;FRAME=32<<20;STEP=24<<20;MAXDATA=10485760
OF="files.old-faithful.net";SNAP="snapshots.vx.tools";PUB="api.mainnet-beta.solana.com";PAID="solana-mainnet.g.alchemy.com"
CU=10;USD_PER_CU=0.525e-6
VOTE="Vote111111111111111111111111111111111111111";LOADER="BPFLoaderUpgradeab1e11111111111111111111111"
CLOCK="SysvarC1ock11111111111111111111111111111111";RENT="SysvarRent111111111111111111111111111111111"
ALPENCLOCK="GaGQ2vyb3xuUwjKiq9tQQWoqhzWYh7LbiLXvqG2sUzzG";REWARDSTATE="3vJzniWALu2qGFJ1ZY6JD3Y2ZmA5zWqmVdDX7yBXHgu7"
GENESISCERT="42Ym56TQ7AKFThRv5nyoSABq5ZPgE2TLKo8BALZEtoU1"
PARENT_SYSVARS=[CLOCK,"SysvarRecentB1ockHashes11111111111111111111","SysvarS1otHashes111111111111111111111111111","SysvarS1otHistory11111111111111111111111111",ALPENCLOCK]
OTHER_SYSVARS=["SysvarEpochRewards1111111111111111111111111","SysvarEpochSchedu1e111111111111111111111111","SysvarFees111111111111111111111111111111111","SysvarLastRestartS1ot1111111111111111111111","SysvarRewards111111111111111111111111111111","SysvarStakeHistory1111111111111111111111111"]
sha=lambda b:hashlib.sha256(b).hexdigest()
class Stop(SystemExit):pass
def need(x,why):
    if not x:raise Stop("STOP: "+why)
def dump(p,x):
    p.parent.mkdir(parents=True,exist_ok=True)
    if not isinstance(x,(bytes,bytearray)):x=(json.dumps(x,separators=(",",":"))+"\n").encode()
    t=p.with_name(p.name+".part");t.write_bytes(x);os.replace(t,p)
def load(p):
    need(Path(p).exists(),"%s is missing, run the earlier steps first"%p)
    with open(p,"rb") as f:return json.loads(f.read())
def lines(p):
    if not Path(p).exists():return
    with open(p) as f:
        for l in f:yield json.loads(l)

# ---------------------------------------------------------------- network
class Net:
    """The only place that opens a connection. Refuses without --go and above the byte limit."""
    hosts={OF,SNAP,PUB,PAID}
    def __init__(s,out,go,cap):s.log=out/"requests.jsonl";s.go=go;s.cap=cap;s.used=0;s.lock=threading.Lock();s.conn=threading.local()
    def note(s,**k):
        with s.lock:
            s.log.parent.mkdir(parents=True,exist_ok=True)
            with open(s.log,"a") as f:f.write(json.dumps(dict(t=round(time.time(),3),**k))+"\n")
    def drop(s,host):
        c=getattr(s.conn,host,None);setattr(s.conn,host,None)
        if c:c.close()
    def open(s,host,path,method="GET",rng=None,body=None,cap=0,shown=None,gz=False):
        need(host in s.hosts,"host not on the list");need(s.go,"network is off, add --go")
        with s.lock:
            need(s.used+cap<=s.cap,"byte limit reached, see --max-gb");s.used+=cap
        s.note(host=host,path=shown or path,method=method,range=rng,cap=cap)
        h={"User-Agent":"range-reader/1","Accept-Encoding":"gzip" if gz else "identity"}
        if rng:h["Range"]="bytes=%d-%d"%rng
        if body:h["Content-Type"]="application/json"
        c=getattr(s.conn,host,None) or http.client.HTTPSConnection(host,timeout=40);setattr(s.conn,host,c)
        try:c.request(method,path,body=body,headers=h);return c.getresponse()
        except Exception as e:s.drop(host);raise OSError(type(e).__name__) from None # never the path: it may hold the key
    def fetch(s,host,path,cap,**k):
        """Whole answer, at most four attempts, only for transient errors."""
        for n in range(4):
            got=0
            try:
                r=s.open(host,path,cap=cap,**k)
                if r.status in(429,500,502,503,504):raise OSError("HTTP %d"%r.status)
                b=r.read(cap+1);got=len(b)
                if got>cap:s.drop(host);raise Stop("STOP: answer larger than allowed")
                return r.status,{a.lower():v for a,v in r.getheaders()},b
            except (OSError,http.client.HTTPException) as e:
                s.drop(host);s.note(host=host,failed=str(e) if type(e) is OSError else type(e).__name__)
                if n==3:raise Stop("STOP: %s failed four times"%host) from None
                time.sleep(3*(n+1))
            finally:
                with s.lock:s.used-=cap-got
    def rng(s,host,path,lo,n,etag=None):
        st,h,b=s.fetch(host,path,n,rng=(lo,lo+n-1))
        need(st==206 and len(b)==n and h.get("content-range","").startswith("bytes %d-%d/"%(lo,lo+n-1)),"no range answer, HTTP %d"%st)
        need(etag is None or h.get("etag")==etag,"the file on the server changed");return h,b
    def stream(s,host,path,lo,hi,etag):
        """Open answer for the long pass. Its bytes count when they are read, so a broken connection does not use up the limit."""
        s.drop(host);r=s.open(host,path,rng=(lo,hi-1))
        if r.status!=206 or r.getheader("etag")!=etag:
            st=r.status;s.drop(host)
            if st in(429,500,502,503,504):raise OSError("HTTP %d"%st)
            raise Stop("STOP: archive changed or gone, HTTP %d"%st)
        read=r.read
        def counted(n=-1):
            b=read(n)
            with s.lock:s.used+=len(b);full=s.used>s.cap
            need(not full,"byte limit reached, see --max-gb");return b
        r.read=counted;return r
    def head(s,host,path):
        st,h,b=s.fetch(host,path,0,method="HEAD");return st,h
    def rpc(s,host,path,method,params,cap,shown=None):
        body=json.dumps(dict(jsonrpc="2.0",id=1,method=method,params=params),separators=(",",":")).encode()
        st,h,b=s.fetch(host,path,cap,method="POST",body=body,shown=(shown or path)+" "+method,gz=True)
        if h.get("content-encoding")=="gzip":b=gzip.decompress(b)
        try:x=json.loads(b)
        except ValueError:x={}
        return st,x

# ---------------------------------------------------------------- zstd, tar, account files
Z=carlib.Z
class Buf(C.Structure):_fields_=[("p",C.c_void_p),("n",C.c_size_t),("at",C.c_size_t)]
Z.ZSTD_createDStream.restype=C.c_void_p;Z.ZSTD_initDStream.argtypes=[C.c_void_p];Z.ZSTD_initDStream.restype=C.c_size_t;Z.ZSTD_freeDStream.argtypes=[C.c_void_p]
Z.ZSTD_decompressStream.argtypes=[C.c_void_p,C.POINTER(Buf),C.POINTER(Buf)];Z.ZSTD_decompressStream.restype=C.c_size_t
Z.ZSTD_compress.argtypes=[C.c_char_p,C.c_size_t,C.c_char_p,C.c_size_t,C.c_int];Z.ZSTD_compress.restype=C.c_size_t
MAGIC=bytes.fromhex("28b52ffd")
def compress(b,level=2):
    o=C.create_string_buffer(len(b)+len(b)//128+1024);n=Z.ZSTD_compress(o,len(o),b,len(b),level);need(not Z.ZSTD_isError(n),"zstd");return o.raw[:n]
def unframe(b,i=0,out=None):
    """Decodes the zstd frame that starts at b[i]. Returns (content so far, bytes used or None if b ends inside it)."""
    out=out or C.create_string_buffer(FRAME);h=Z.ZSTD_createDStream();Z.ZSTD_initDStream(h);x=b[i:] if i else b
    src=Buf(C.cast(C.c_char_p(x),C.c_void_p),len(x),0);o=Buf(C.addressof(out),len(out),0);done=None
    try:
        while True:
            was=(src.at,o.at);r=Z.ZSTD_decompressStream(h,C.byref(o),C.byref(src))
            if Z.ZSTD_isError(r):raise ValueError("not a zstd frame")
            if r==0:done=src.at;break
            if (src.at,o.at)==was:
                if src.at<src.n:raise ValueError("frame larger than expected")
                break
    finally:Z.ZSTD_freeDStream(h)
    return C.string_at(out,o.at),done
def framestart(b,i=0):
    """Next place that looks like the start of a full frame."""
    while True:
        i=b.find(MAGIC,i)
        if i<0 or i+18>len(b):return None
        if Z.ZSTD_getFrameContentSize(b[i:i+18],18)==FRAME:return i
        i+=1
def header(b,i):
    """(name, size, is file) of the tar header at b[i], or None if there is none."""
    h=b[i:i+512]
    if len(h)<512 or h[257:262]!=b"ustar":return None
    try:t=tarfile.TarInfo.frombuf(h,"ascii","strict")
    except (tarfile.HeaderError,UnicodeDecodeError):return None
    need(t.type in(tarfile.REGTYPE,tarfile.AREGTYPE,tarfile.DIRTYPE),"unexpected tar entry");return t.name,t.size if t.isreg() else 0,t.isreg()
ACC=re.compile(r"accounts/(\d+)\.(\d+)$")
U64=struct.Struct("<Q").unpack_from
def records(b,at,end):
    """Walks one account file inside b: (position, key, data length)."""
    while at<end:
        n=U64(b,at+8)[0]
        if at+136+n>end:raise ValueError("account record runs over the end of its file")
        yield at,b[at+16:at+48],n
        at+=(136+n+7)&~7
def account(b,at,n):
    lam,rent=struct.unpack_from("<QQ",b,at+48);return dict(owner=b58(b[at+64:at+96]),lamports=lam,rent_epoch=rent,executable=bool(b[at+96]),data=bytes(b[at+136:at+136+n]))

# ---------------------------------------------------------------- parent bank
IV=(0x6A09E667,0xBB67AE85,0x3C6EF372,0xA54FF53A,0x510E527F,0x9B05688C,0x1F83D9AB,0x5BE0CD19)
def blake3_2048(b):
    """BLAKE3 of exactly two chunks: the checksum of a lattice hash."""
    M=0xffffffff
    def f(cv,w,ctr,ln,fl):
        v=list(cv)+list(IV[:4])+[ctr&M,ctr>>32,ln,fl];w=list(w)
        def g(a,e,c,d,x,y):
            v[a]=(v[a]+v[e]+x)&M;t=v[d]^v[a];v[d]=(t>>16|t<<16)&M;v[c]=(v[c]+v[d])&M;t=v[e]^v[c];v[e]=(t>>12|t<<20)&M
            v[a]=(v[a]+v[e]+y)&M;t=v[d]^v[a];v[d]=(t>>8|t<<24)&M;v[c]=(v[c]+v[d])&M;t=v[e]^v[c];v[e]=(t>>7|t<<25)&M
        for r in range(7):
            for i,q in enumerate(((0,4,8,12),(1,5,9,13),(2,6,10,14),(3,7,11,15),(0,5,10,15),(1,6,11,12),(2,7,8,13),(3,4,9,14))):g(*q,w[2*i],w[2*i+1])
            w=[w[i] for i in (2,6,3,10,7,0,4,13,1,11,12,5,9,14,15,8)]
        return [v[i]^v[i+8] for i in range(8)]
    need(len(b)==2048,"lattice hash size");cvs=[]
    for c in (0,1):
        cv=IV
        for k in range(16):cv=f(cv,struct.unpack_from("<16I",b,c*1024+64*k),c,64,(1 if k==0 else 0)|(2 if k==15 else 0))
        cvs+=cv
    return struct.pack("<8I",*f(IV,cvs,0,64,4|8))
def credits(d):
    """Newest epoch in which this vote account earned credits (vote state version 4)."""
    i=144;i+=49 if d[i] else 1;i+=8+13*U64(d,i)[0];i+=9 if d[i] else 1;i+=8+40*U64(d,i)[0];n,=U64(d,i);return U64(d,i+8+24*(n-1))[0] if n else 0
def manifest(b,P):
    """Bank fields of an Agave 4.5.1 snapshot (version 1.2.0). Stops at anything it does not know."""
    p=0
    def rd(f):
        nonlocal p
        x=struct.unpack_from("<"+f,b,p);p+=struct.calcsize("<"+f);return x
    def zero(n):need(rd("%ds"%n)[0]==bytes(n),"unknown field before byte %d"%p)
    last,has,tip,n=rd("QB32sQ");need(has==1 and n==301,"blockhash queue");q=sorted((rd("32sQQQ") for _ in range(n)),key=lambda r:r[2])
    need(rd("QQ")==(300,0) and [r[2] for r in q]==list(range(last-300,last+1)) and q[-1][0]==tip,"blockhash queue order")
    ah,ph,ps,nf=rd("32s32sQQ");forks=[rd("QQ") for _ in range(nf)];tx,tick,sigs,cap,maxt,hpt=rd("QQQQQB");need(hpt==0,"hashes per tick")
    per,ns,gen,year,alen,s,e0,height,lead=rd("Q16sqdQQQQ32s");need(s==P and tick==maxt==(s+1)*per,"slot in the manifest")
    zero(16);fee=rd("QQQQB");zero(74);need(rd("QQ?QQ")==(EPOCH,EPOCH,False,0,0),"epoch schedule");infl=rd("6d");zero(72);rd("?")
    zero(16);need(rd("Q")==(P,),"slot of the account list");zero(64);rd("5Q");zero(16);lps,=rd("Q");zero(2);cnt,=rd("Q");stakes={}
    for _ in range(cnt):
        e,ver=rd("QI");m,=rd("Q");need(ver==0 and e not in stakes and 0<m<5000,"epoch stakes");rows=[]
        for _ in range(m):
            k,st,lam,size=rd("32sQQQ");need(size<100000,"vote account size");d,own,ex,rent=rd("%ds32s?Q"%size);need(st>0 and d[:4]==b"\3\0\0\0" and b58(own)==VOTE,"vote account in the epoch stakes")
            rows.append((st,k,d[4:36],d[100:132],credits(d)))
        zero(16);need(rd("Q")==(e-1,),"stake epoch");zero(8);total,nodes=rd("QQ");need(total==sum(r[0] for r in rows),"stake sum")
        for _ in range(nodes):node,x=rd("32sQ");p+=32*x+8
        x,=rd("Q");p+=64*x;stakes[e]=sorted(rows,reverse=True)
    one,lt=rd("B2048s");two,ident=rd("B32s");need(one==two==1 and p==len(b),"end of the manifest")
    return dict(slot=P,epoch=P//EPOCH,index=P%EPOCH,bank_hash=b58(ah),parent_hash=b58(ph),parent_slot=ps,block_id=b58(ident),block_height=height,leader=b58(lead),transaction_count=tx,signature_count=sigs,capitalization=cap,
        accounts_data_len=alen,ticks_per_slot=per,lamports_per_signature=lps,lattice_checksum=b58(blake3_2048(lt)),epoch_stakes={str(e):len(v) for e,v in sorted(stakes.items())}),[dict(hash=b58(r[0]),fee=r[1]) for r in q],stakes
def schedule(rows,epoch):
    """Rank per four slots, as Agave draws it: ChaCha20 seeded with the epoch, weights sorted by stake and key."""
    from cryptography.hazmat.primitives.ciphers import Cipher,algorithms
    acc=[];t=0
    for r in rows:t+=r[0];acc.append(t)
    zone=(1<<64)-1-(1<<64)%t;enc=Cipher(algorithms.ChaCha20(epoch.to_bytes(32,"little"),bytes(16)),mode=None).encryptor();out=[]
    while len(out)<EPOCH//4:
        for (v,) in struct.iter_unpack("<Q",enc.update(bytes(1<<16))):
            hi,lo=divmod(v*t,1<<64)
            if lo<=zone:out.append(bisect.bisect_right(acc,hi))
    return out[:EPOCH//4]
TE="AccountInUse AccountLoadedTwice AccountNotFound ProgramAccountNotFound InsufficientFundsForFee InvalidAccountForFee AlreadyProcessed BlockhashNotFound InstructionError CallChainTooDeep MissingSignatureForFee InvalidAccountIndex SignatureFailure InvalidProgramForExecution SanitizeFailure ClusterMaintenance AccountBorrowOutstanding WouldExceedMaxBlockCostLimit UnsupportedVersion InvalidWritableAccount WouldExceedMaxAccountCostLimit WouldExceedAccountDataBlockLimit TooManyAccountLocks AddressLookupTableNotFound InvalidAddressLookupTableOwner InvalidAddressLookupTableData InvalidAddressLookupTableIndex InvalidRentPayingAccount WouldExceedMaxVoteCostLimit WouldExceedAccountDataTotalLimit DuplicateInstruction InsufficientFundsForRent MaxLoadedAccountsDataSizeExceeded InvalidLoadedAccountsDataSizeLimit ResanitizationNeeded ProgramExecutionTemporarilyRestricted UnbalancedTransaction ProgramCacheHitMaxLimit CommitCancelled BailOut".split()
IE="GenericError InvalidArgument InvalidInstructionData InvalidAccountData AccountDataTooSmall InsufficientFunds IncorrectProgramId MissingRequiredSignature AccountAlreadyInitialized UninitializedAccount UnbalancedInstruction ModifiedProgramId ExternalAccountLamportSpend ExternalAccountDataModified ReadonlyLamportChange ReadonlyDataModified DuplicateAccountIndex ExecutableModified RentEpochModified NotEnoughAccountKeys AccountDataSizeChanged AccountNotExecutable AccountBorrowFailed AccountBorrowOutstanding DuplicateAccountOutOfSync Custom InvalidError ExecutableDataModified ExecutableLamportChange ExecutableAccountNotRentExempt UnsupportedProgramId CallDepth MissingAccount ReentrancyNotAllowed MaxSeedLengthExceeded InvalidSeeds InvalidRealloc ComputationalBudgetExceeded PrivilegeEscalation ProgramEnvironmentSetupFailure ProgramFailedToComplete ProgramFailedToCompile Immutable IncorrectAuthority BorshIoError AccountNotRentExempt InvalidAccountOwner ArithmeticOverflow UnsupportedSysvar IllegalOwner MaxAccountsDataAllocationsExceeded MaxAccountsExceeded MaxInstructionTraceLengthExceeded BuiltinProgramsMustConsumeComputeUnits".split()
def error(b,i=0,borsh=False):
    """A stored TransactionError as getBlock prints it, and where it ends."""
    k=TE[struct.unpack_from("<I",b,i)[0]];i+=4
    if k=="InstructionError":
        n=b[i];e=IE[struct.unpack_from("<I",b,i+1)[0]];i+=5
        if e=="Custom":return {k:[n,{e:struct.unpack_from("<I",b,i)[0]}]},i+4
        if e=="BorshIoError" and borsh:i+=8+U64(b,i)[0]
        return {k:[n,e]},i
    if k=="DuplicateInstruction":return {k:b[i]},i+1
    if k in("InsufficientFundsForRent","ProgramExecutionTemporarilyRestricted"):return {k:{"account_index":b[i]}},i+1
    return k,i
def cache_roots(b):
    """Slots in the status cache of the snapshot (the harness needs the 300 newest roots)."""
    n,=U64(b);i=8;out=[]
    for _ in range(n):
        s,root,m=struct.unpack_from("<Q?Q",b,i);i+=17;need(root,"slot in the status cache is no root");out.append(s)
        for _ in range(m):
            i+=40;c,=U64(b,i);i+=8
            for _ in range(c):
                r,=struct.unpack_from("<I",b,i+20);i+=24
                if r:_,i=error(b,i,True)
    need(i==len(b) and len(set(out))==len(out),"status cache");return sorted(out)
def firstparts(raw):
    """version, bank manifest and status cache from the start of an archive, None if raw does not reach that far."""
    b=b"";i=0
    while i<len(raw):
        d,used=unframe(raw,i);b+=d
        if used is None:break
        i+=used
    at=0;got={}
    while True:
        h=header(b,at)
        if h is None:return None
        name,size,isfile=h
        if ACC.match(name):return got
        if isfile:
            if at+512+size>len(b):return None
            got[name]=b[at+512:at+512+size]
        at+=512+((size+511)&~511)
def cmd_head(o,net,D):
    need(o.name and re.fullmatch(r"snapshot-%d-[1-9A-HJ-NP-Za-km-z]{43,44}\.tar\.zst"%o.parent,o.name),"--name must be the archive of the parent slot")
    print("free: 1 HEAD and at least one range of 8 MiB of %s"%o.name)
    if not net.go:return
    st,h=net.head(SNAP,"/"+o.name);need(st==200,"archive not served, HTTP %d"%st);size=int(h["content-length"]);etag=h["etag"];raw=b"";parts=None
    while not parts:
        need(len(raw)<64<<20,"no bank data in the first 64 MiB");raw+=net.rng(SNAP,"/"+o.name,len(raw),8<<20,etag)[1];parts=firstparts(raw)
    finish_head(o,D,parts,size,etag)
def finish_head(o,D,got,size,etag):
    P=o.parent;key="snapshots/%d/%d"%(P,P);need(set(got)=={"version",key,"snapshots/status_cache"} and got["version"]==b"1.2.0","unexpected files at the start: %s"%sorted(got))
    m,q,stakes=manifest(got[key],P);need(m["lattice_checksum"]==o.name.split("-")[2].split(".")[0],"the bank data does not belong to this archive name")
    e=m["epoch"];rows=stakes[e];sch=schedule(rows,e);lead=lambda s:dict(rank=sch[s%EPOCH//4],id=b58(rows[sch[s%EPOCH//4]][2]),vote=b58(rows[sch[s%EPOCH//4]][1]))
    need(lead(P)["id"]==m["leader"],"leader schedule does not give the leader of the parent");roots=cache_roots(got["snapshots/status_cache"]);need(len(roots)==300 and roots[-1]==P,"roots in the status cache")
    tar=io.BytesIO()
    with tarfile.open(fileobj=tar,mode="w",format=tarfile.USTAR_FORMAT) as t:
        for name,data in [("version",b"1.2.0"),("snapshots",None),("snapshots/%d"%P,None),(key,got[key]),("snapshots/status_cache",got["snapshots/status_cache"])]:
            x=tarfile.TarInfo(name)
            if data is None:x.type=tarfile.DIRTYPE;t.addfile(x)
            else:x.size=len(data);t.addfile(x,io.BytesIO(data))
    A=D/"parent";dump(A/"metadata-only"/o.name,compress(tar.getvalue()));dump(A/"bank-header.bin",got[key]);dump(A/"status_cache",got["snapshots/status_cache"])
    dump(A/"roots.bin",struct.pack("<300Q",*reversed(roots)));dump(A/"hashes.json",q);dump(A/("schedule-%d.bin"%e),struct.pack("<%dH"%len(sch),*sch))
    dump(A/"ranks.json",[dict(rank=i,vote=b58(k),identity=b58(n),stake=st,collector=b58(c),credits=x) for i,(st,k,n,c,x) in enumerate(rows)])
    m.update(archive=o.name,archive_size=size,archive_etag=etag,roots_without_gap=roots==list(range(P-299,P+1)),leaders={str(s):lead(s) for s in range(P,min(P+257,(e+1)*EPOCH))});dump(A/"parent.json",m)
    print("parent",P,"epoch",e,"index",m["index"],"bank hash",m["bank_hash"],"checksum fits the archive name, 300 roots without a gap:",m["roots_without_gap"])

# ---------------------------------------------------------------- blocks
def cutlog(x,limit=10000):
    """The log limit of a validator: a line that does not fit is dropped, the first time with a remark, later short lines may still fit."""
    out=[];n=0;said=False
    for l in x:
        if n+len(l.encode())>=limit:
            if not said:out.append("Log truncated");said=True
        else:n+=len(l.encode());out.append(l)
    return out
def same_receipt(car,js):
    """Every field of the block archive receipt against the public getBlock answer. Returns the names that differ.
    The public node keeps at most 10,000 bytes of log per transaction, the archive holds the whole log."""
    m=js["meta"];la=m.get("loadedAddresses") or {"writable":[],"readonly":[]};r=m.get("returnData");bad=[]
    def c(n,a,b):
        if a!=b:bad.append(n)
    c("err",car["err"] and error(car["err"])[0],m["err"]);c("fee",car["fee"],m["fee"]);c("pre",car["preBalances"],m["preBalances"]);c("post",car["postBalances"],m["postBalances"])
    lg=m.get("logMessages") or [];c("logs",car["logMessages"] if car["logMessages"]==lg else cutlog(car["logMessages"]),lg);c("units",car["units"],m.get("computeUnitsConsumed"));c("loaded",[car["writable"],car["readonly"]],[la["writable"],la["readonly"]])
    c("inner",car["innerInstructions"],[dict(index=x["index"],instructions=[dict(programIdIndex=i["programIdIndex"],accounts=i["accounts"],data=i["data"],stackHeight=i.get("stackHeight")) for i in x["instructions"]]) for x in m.get("innerInstructions") or []])
    c("return",car["returnData"],r and dict(programId=r["programId"],data=r["data"][0]));return bad
def rewards(blk):
    out=[]
    if blk["rewards"]:
        for f,w,v in carlib.pb(carlib.unzstd(carlib.frame(blk["rewards"][2]))):
            if f==1:r={a:x for a,_,x in carlib.pb(v)};out.append(dict(pubkey=r[1].decode(),lamports=r.get(2,0),post_balance=r.get(3,0),type=r.get(4,0)))
    return out
def cmd_blocks(o,net,D):
    P,N=o.parent,o.count;e=P//EPOCH;need(P%EPOCH+N+1<EPOCH,"the window must stay inside one epoch");need(1<=N<=256,"-n must be 1 to 256")
    print("free: rank map of epoch %d (0.2 MB), %d bytes of the slot index, 1 HEAD, 1 range of about %.0f MB of the block archive, %d getBlock (about %.0f MB)"%(e,12*(N+2),.85*(N+2),N+1,.84*(N+1)))
    if not net.go:return
    st,h,b=net.fetch(OF,"/%d/mainnet-rank-map-%d.json"%(e,e),4<<20);need(st==200,"rank map of epoch %d: HTTP %d"%(e,st));rank_map(D,e,b)
    h,idx=net.rng(OF,"/%d/epoch-%d-slot-ranges.raw"%(e,e),P%EPOCH*12,12*(N+2));rows=list(struct.iter_unpack("<QI",idx))
    need(all(n>0 for _,n in rows),"skipped slot in the window, the harness needs direct parents: choose a smaller N");need(all(a[0]+a[1]==b[0] for a,b in zip(rows,rows[1:])),"slices are not contiguous")
    car="/%d/epoch-%d.car"%(e,e);st,h=net.head(OF,car);need(st==200,"block archive of epoch %d is not there, HTTP %d"%(e,st));total=sum(n for _,n in rows);need(total<256<<20,"slices too large")
    raw=net.rng(OF,car,rows[0][0],total,h["etag"])[1];slices={};js={};at=0
    for i,(a,n) in enumerate(rows):slices[P+i]=raw[at:at+n];at+=n
    for s in range(P,P+N+1):
        f=D/"ledger/archived"/("%d.json"%s)
        if not f.exists():
            st,x=net.rpc(PUB,"/","getBlock",[s,dict(commitment="finalized",encoding="json",transactionDetails="full",maxSupportedTransactionVersion=1,rewards=False)],24<<20);need(st==200 and x.get("result"),"getBlock %d: HTTP %d, code %s"%(s,st,(x.get("error") or {}).get("code")));dump(f,x["result"]);time.sleep(.65)
        js[s]=load(f)
    finish_blocks(o,D,slices,js)
def rank_map(D,e,b):
    """The published map and the snapshot must name the same validators. With equal stake their order differs (vote key up here, down in the leader schedule)."""
    m=json.loads(b);mine=load(D/"parent/ranks.json");t=[(r["vote_pubkey"],r["node_pubkey"],r["stake"]) for r in m["entries"]];need(m["epoch"]==e and sorted(t)==sorted((r["vote"],r["identity"],r["stake"]) for r in mine) and [r["rank"] for r in m["entries"]]==list(range(len(t))) and all(a[2]>=b[2] for a,b in zip(t,t[1:])),"rank map and snapshot disagree");dump(D/"parent"/("mainnet-rank-map-%d.json"%e),b)
def finish_blocks(o,D,slices,js):
    """Decodes, links and cross-checks. Writes the files the harness reads."""
    P,N=o.parent,o.count;L=D/"ledger";prev=None;man=[];info={};pj=load(D/"parent/parent.json")
    for s in range(P,P+N+2):
        b=carlib.parse(slices[s],s);need(b["parent"]==s-1 and len(b["extra"])==2 and len(b["extra"][0])==2,"slot %d has another parent or no markers"%s);hd,ft=b["extra"][0]
        need(len(hd)==46 and hd[:6]==bytes.fromhex("010001290001") and U64(hd,6)[0]==s-1,"header of %d"%s);need(prev is None or hd[14:46]==prev["id"],"block id chain at %d"%s)
        need(ft[:3]==b"\1\0\0" and ft[5]==1,"footer of %d"%s);prev=b;dump(L/("%d.car-slice"%s),slices[s])
        if s==P:need(b58(ft[6:38])==pj["bank_hash"] and b58(b["id"])==pj["block_id"],"the parent block does not belong to the snapshot")
        if s==P+N+1:break # only confirms that block P+N is on the finalized chain
        for x,v in(("header",hd),("footer",ft),("id",b["id"]),("entries.bin",struct.pack("<Q",len(b["entries"]))+b"".join(struct.pack("<Q32sQ",n,h,len(t))+b"".join(t) for n,h,t in b["entries"]))):dump(L/("%d.%s"%(s,x)),v)
        j=js[s];tx=j["transactions"];need(j["parentSlot"]==s-1 and j["blockHeight"]==b["height"] and j["blockTime"]==b["time"] and b58(b["entries"][-1][1])==j["blockhash"],"getBlock and archive disagree on %d"%s)
        need(not man or j["previousBlockhash"]==man[-1]["blockhash"],"blockhash chain at %d"%s);need(len(tx)==len(b["tx"]),"transaction count of %d"%s);bad={}
        for i,((wire,meta),t) in enumerate(zip(b["tx"],tx)):
            need(all(unb58(x,64) in wire for x in t["transaction"]["signatures"]),"signature of %d/%d"%(s,i));need(meta is not None,"no receipt in the archive")
            for x in same_receipt(meta,t):bad.setdefault(x,[]).append(i)
        need(not bad,"receipts of %d differ between the two sources: %s"%(s,{k:v[:3] for k,v in bad.items()}))
        if any(not x[2] for x in b["entries"][:-1]) or b["entries"][-1][2] or b["entries"][-1][0]!=1:print("note: slot %d has another tick layout than the harness expects (one tick, at the end)"%s)
        raw=(L/"archived"/("%d.json"%s)).read_bytes();man.append(dict(slot=s,file="%d.json"%s,height=j["blockHeight"],blockhash=j["blockhash"],transactions=len(tx),sha256=sha(raw)))
        info[s]=dict(transactions=len(tx),entries=len(b["entries"]),failed=sum(t["meta"]["err"] is not None for t in tx),signatures=sum(len(t["transaction"]["signatures"]) for t in tx),bank_hash=b58(ft[6:38]),block_id=b58(b["id"]),blockhash=j["blockhash"],time=b["time"],rewards=rewards(b))
    dump(L/"archived/manifest.json",dict(commitment="finalized",blocks=man));dump(D/"blocks.json",info);r=[info[s] for s in range(P+1,P+N+1)]
    print("blocks",N,"transactions",sum(x["transactions"] for x in r),"failed",sum(x["failed"] for x in r),"signatures",sum(x["signatures"] for x in r),"receipts equal in both sources, id and blockhash chains closed")

# ---------------------------------------------------------------- accounts
ED=2**255-19;EDD=-121665*pow(121666,-1,ED)%ED
def on_curve(b):
    y=(int.from_bytes(b,"little")&(1<<255)-1)%ED;v=(EDD*y*y+1)%ED;x2=(y*y-1)*pow(v,-1,ED)%ED;return x2==0 or pow(x2,(ED-1)//2,ED)==1
def programdata(k):
    for bump in range(255,-1,-1):
        h=hashlib.sha256(unb58(k,32)+bytes([bump])+unb58(LOADER,32)+b"ProgramDerivedAddress").digest()
        if not on_curve(h):return b58(h)
def all_keys(t):
    m=t["transaction"]["message"];la=t["meta"].get("loadedAddresses") or {"writable":[],"readonly":[]};return m["accountKeys"]+la["writable"]+la["readonly"]
def cmd_keys(o,net,D):
    P,N=o.parent,o.count;info=load(D/"blocks.json");ranks=load(D/"parent/ranks.json");lead=load(D/"parent/parent.json")["leaders"];first={};tables={};progs=set();grow=[]
    for s in range(P+1,P+N+1):
        for i,t in enumerate(load(D/"ledger/archived"/("%d.json"%s))["transactions"]):
            k=all_keys(t);m=t["transaction"]["message"];la=t["meta"].get("loadedAddresses") or {"writable":[],"readonly":[]};w=r=0
            for a,v in zip(k,t["meta"]["preBalances"]):first.setdefault(a,[s,i,v])
            for x in m.get("addressTableLookups") or []:
                e=tables.setdefault(x["accountKey"],{})
                for j in x["writableIndexes"]:e[str(j)]=la["writable"][w];w+=1
                for j in x["readonlyIndexes"]:e[str(j)]=la["readonly"][r];r+=1
            for x in m["instructions"]:progs.add(k[x["programIdIndex"]])
            for x in t["meta"].get("innerInstructions") or []:progs.update(k[y["programIdIndex"]] for y in x["instructions"])
        grow.append(len(set(first)|set(tables)))
    feat=load(HERE/"features.json");credited={r["pubkey"] for s in range(P+1,P+N+1) for r in info[str(s)]["rewards"]}|{ranks[lead[str(s)]["rank"]]["collector"] for s in range(P+1,P+N+1)};votes={r["vote"] for r in ranks}
    fixed=set(feat)|{RENT,CLOCK,GENESISCERT}|set(OTHER_SYSVARS)|set(PARENT_SYSVARS)
    g={"5":sorted(feat),"4":OTHER_SYSVARS,"3":[RENT,CLOCK],"1":sorted(set(tables)-fixed-votes),"2":sorted({programdata(k) for k in progs}-fixed-votes-set(tables))}
    g["0"]=sorted((set(first)|credited)-fixed-votes-set(g["1"])-set(g["2"]));dump(D/"keys.json",dict(slot=P,count=N,groups=g,votes=sorted(votes),parent=PARENT_SYSVARS,reward=REWARDSTATE,credited=sorted(credited),first=first,tables=tables,programs=sorted(progs)))
    n=sum(map(len,g.values()))+1;print("accounts in the messages",len(first),"tables",len(tables),"programs",len(progs),"votes",len(votes),"growth per slot",grow);print("the paid way reads about %d accounts and what the parent block wrote: %d units, $%.3f, about %.0f minutes at the measured 21 a second"%(n,n*CU,n*CU*USD_PER_CU,n/21/60))
def wanted(D):
    k=load(D/"keys.json");return k,list(dict.fromkeys([a for g in "543120" for a in k["groups"][g]]+[k["reward"]]))
def parent_writes(D,P):
    """Accounts that the transactions of block P may have written: (surely changed, balances the same).
    Slot P stores only what really changed. In 483398301 all 740 with another balance were stored, of 1,055 others 506."""
    out=set();old={};new={}
    for t in load(D/"ledger/archived"/("%d.json"%P))["transactions"]:
        m=t["transaction"]["message"];k=all_keys(t);n=len(m["accountKeys"]);h=m["header"];s=h["numRequiredSignatures"];lw=len((t["meta"].get("loadedAddresses") or {"writable":[]})["writable"]);f=m["instructions"][0] if m["instructions"] else None
        w=set(range(s-h["numReadonlySignedAccounts"]))|set(range(s,n-h["numReadonlyUnsignedAccounts"]))|set(range(n,n+lw))
        if t["meta"]["err"] is not None:w={0}|({f["accounts"][0]} if f and f["data"]=="6vx8P" and k[f["programIdIndex"]]=="1"*32 else set())
        elif LOADER not in k:w-={x["programIdIndex"] for x in m["instructions"]}
        out|={k[i] for i in w};x=t["meta"]
        for i,(a,b) in enumerate(zip(x["preBalances"],x["postBalances"])):old.setdefault(k[i],a);new[k[i]]=b
        for q in x.get("preTokenBalances") or []:old.setdefault((k[q["accountIndex"]],),q["uiTokenAmount"]["amount"])
        for q in x.get("postTokenBalances") or []:new[(k[q["accountIndex"]],)]=q["uiTokenAmount"]["amount"]
    sure={a for a in out if old[a]!=new[a] or old.get((a,))!=new.get((a,))};return sure,out-sure
def cmd_accounts(o,net,D):
    P=o.parent;k,todo=wanted(D);skip=set(k["votes"])|set(k["parent"]);a,b=parent_writes(D,P);todo=[(x,P) for x in dict.fromkeys(todo+sorted((a|b)-skip))]+[(x,P-1) for x in sorted(b-skip)];f=D/"accounts.jsonl";have={(r["pubkey"],r["slot"]) for r in lines(f)};left=[x for x in todo if x not in have]
    spent=sum(1 for r in lines(D/"requests.jsonl") if r.get("host")==PAID and "path" in r);cost=(spent+len(left))*CU*USD_PER_CU;print("PAID: %d reads now, %d before, %d units, $%.4f in total at $0.525 per million units"%(len(left),spent,(spent+len(left))*CU,cost))
    if not net.go or not left:return
    need(o.usd is not None and cost<=o.usd,"above the limit given with --usd");secret=os.environ.get("ALCHEMY_KEY","");need(re.fullmatch(r"[A-Za-z0-9_-]{16,}",secret),"set the environment variable ALCHEMY_KEY")
    lock=threading.Lock();it=iter(left);stop=[];out=open(f,"a");none=(None,None)
    def work():
        while not stop:
            with lock:a,at=next(it,none)
            if a is None:return
            try:
                st,x=net.rpc(PAID,"/v2/"+secret,"getAccountInfo",[a,dict(encoding="base64",slot=at,commitment="finalized")],16<<20,shown="/v2/<key>");r=x.get("result")
                if st!=200 or not r or r["context"]["slot"]!=at:stop.append("HTTP %d, code %s, no answer for exactly slot %d"%(st,(x.get("error") or {}).get("code"),at));return
                v=r["value"];row=dict(pubkey=a,slot=at,missing=True)
                if v is not None:need(v["data"][1]=="base64","encoding");row=dict(pubkey=a,slot=at,owner=v["owner"],lamports=v["lamports"],executable=v["executable"],rent_epoch=v["rentEpoch"],data=v["data"][0])
            except Stop as e:stop.append(str(e));return
            except Exception as e:stop.append(type(e).__name__);return
            with lock:out.write(json.dumps(row,separators=(",",":"))+"\n");out.flush()
            time.sleep(o.pause)
    ts=[threading.Thread(target=work) for _ in range(4)];[t.start() for t in ts];[t.join() for t in ts];out.close();n=e=0
    for r in lines(f):n+=1;e+="missing" in r and r["slot"]==P
    print("have",n,"of",len(todo),"empty answers at the parent",e);need(not stop,"stopped: "+"; ".join(stop[:2]))

# ---------------------------------------------------------------- snapshot archive
CURVE=[(.3372,8.541e6),(.3793,8.078e6),(.3807,8.066e6),(.4424,7.154e6),(.4571,6.889e6),(.4585,6.868e6),(.4898,6.228e6),(.6150,5.581e6),(.6352,5.526e6),(.6478,5.478e6),(.7189,4.921e6),(.8927,3.957e6)] # place and size of large files in the 483398301 archive
def interp(v):
    """place for a size (falling curve)"""
    (a,x),(b,y)=CURVE[:2] if v>CURVE[0][1] else CURVE[-2:]
    for l,r in zip(CURVE,CURVE[1:]):
        if l[1]>=v>=r[1]:(a,x),(b,y)=l,r;break
    return min(.99,max(.02,a+(b-a)*(x-v)/(x-y)))
def target(D,P):
    """Length of the file that slot P wrote: every changed account with its 136 byte header, padded to 8. None if reads are missing."""
    k=load(D/"keys.json");r=load(D/"parent/ranks.json");top=max(x["credits"] for x in r);n=sum(x["credits"]==top for x in r);skip=set(k["votes"])|set(k["parent"]);sure,maybe=parent_writes(D,P);at={}
    for x in lines(D/"accounts.jsonl"):
        a=x["pubkey"]
        if a in sure or a in maybe:at.setdefault(a,{})[x["slot"]]=[len(base64.b64decode(x["data"])),{q:v for q,v in x.items() if q!="slot"}] if "missing" not in x else [0,None]
    if any(P not in at.get(a,{}) for a in(sure|maybe)-skip) or any(P-1 not in at.get(a,{}) for a in maybe-skip):return None
    lens=[at[a][P][0] for a in(sure|maybe)-skip if a in sure or at[a][P][1]!=at[a][P-1][1]]+[3762]*((n+len(r))//2)+[40,8,6008,20488,131097];return sum((136+n+7)&~7 for n in lens)
def cmd_locate(o,net,D):
    P=o.parent;pj=load(D/"parent/parent.json");size,etag=pj["archive_size"],pj["archive_etag"];t=target(D,P);print("free: windows of 20 to 56 MiB, 0.1 to 0.5 GB in all, at worst 2 GB; expected file size",t or "unknown until accounts has run")
    if not net.go:return
    need(t,"accounts written by the parent block are not read yet, run accounts first");hit=search(lambda lo,n:net.rng(SNAP,"/"+o.name,lo,n,etag)[1],size,P,t,lambda x:print(x,flush=True));need(hit,"not found near the expected place, use stream");save_own(D,P,*hit)
def search(get,size,P,want,say):
    """The account files lie mixed, four small ones and then a large one, the large ones by falling size (give or take 10 kB).
    So close in on the place where the size fits, then read outwards from there."""
    known=[];pos=interp(want)*size;seen=set();full=STEP*3//2
    def look(p,n):
        p=int(max(0,min(p,size-n)));n=min(n,size-p);hit,big=scanwindow(get(p,n),P);m=statistics.median(big) if big else None;say("  %.3f %%: large files of %s bytes%s"%(100*p/size,round(m) if m else "?",", FOUND" if hit else ""));return p,hit,m
    for _ in range(12):
        p,hit,m=look(pos,STEP*5//6)
        if hit:return hit
        if m is None or abs(m-want)<want*.0015:break
        known.append((p,m));lo=max((x for x in known if x[1]>want),default=None);hi=min((x for x in known if x[1]<=want),default=None)
        if lo and hi:
            if hi[0]-lo[0]<full:break
            pos=lo[0]+(hi[0]-lo[0])*min(.95,max(.05,(lo[1]-want)/(lo[1]-hi[1])))
        else:pos=p+(interp(want)-interp(m))*size*1.2+(full if m>want else -full)
        pos=min(size*.995,max(size*.005,pos))
    for n in range(0,17):
        for q in((p,) if n==0 else (p+n*full,p-n*full)):
            if 0<=q+full and q<size:
                _,hit,_=look(q,STEP*7//3) # overlap of two whole frames, because a file can lie across two
                if hit:return hit
def scanwindow(b,P):
    """Full frames in a piece of the archive: the file of slot P if it is here, and the sizes of the large files."""
    i=framestart(b);small=[];tail=b""
    while i is not None and i<len(b):
        try:d,n=unframe(b,i)
        except ValueError:i=framestart(b,i+1);tail=b"";continue
        d=tail+d;q=0;tail=b""
        while True:
            q=d.find(b"accounts/",q)
            if q<0:break
            h=header(d,q) if q%512==0 else None
            if h and ACC.match(h[0]):
                small.append(h[1]) # sorted out below: every fifth file is a large one
                if int(ACC.match(h[0])[1])==P:
                    if q+512+h[1]<=len(d):return (h[0],d[q+512:q+512+h[1]]),[]
                    tail=d[q:];small.pop();break
            q+=9
        if n is None:break
        i+=n
    top=max(small,default=0);return None,[x for x in small if x>top/2]
def save_own(D,P,name,data):
    k=load(D/"keys.json");own={b58(a):account(data,x,n) for x,a,n in records(data,0,len(data))}
    with open(D/"own.jsonl","w") as f:
        for a,r in sorted(own.items()):f.write(json.dumps(dict(pubkey=a,slot=P,owner=r["owner"],lamports=r["lamports"],executable=r["executable"],rent_epoch=r["rent_epoch"],data=base64.b64encode(r["data"]).decode()),separators=(",",":"))+"\n")
    print("found",name,"with",len(own),"accounts,",sum(not r["lamports"] for r in own.values()),"deleted, votes",sum(r["owner"]==VOTE and a in set(k["votes"]) for a,r in own.items()),"of",len(k["votes"]));need(all(a in own for a in k["parent"]),"the parent file lacks a sysvar")
class Reader:
    """Reads the archive from any byte on and hides broken connections."""
    def __init__(s,opener,pos,size):s.opener=opener;s.pos=pos;s.size=size;s.hold=b"";s.src=None;s.hi=0;s.fails=0;s.buf=C.create_string_buffer(FRAME)
    def more(s,n=1<<20):
        at=s.pos+len(s.hold)
        if at>=s.size:return False
        while True:
            try:
                if s.src is None or at>=s.hi:s.src,s.hi=s.opener(at)
                x=s.src.read(min(n,s.hi-at))
                if not x:raise OSError("connection ended")
                s.hold+=x;s.fails=0;return True
            except (OSError,http.client.HTTPException):s.src=None;s.fails+=1;need(s.fails<=50,"too many broken connections");time.sleep(min(60,2*s.fails)*PAUSE)
    def frame(s):
        """Content of the frame that starts here, or None if none starts here."""
        want=s.last if hasattr(s,"last") else 1<<20
        while True:
            while len(s.hold)<want and s.more():pass
            try:d,n=unframe(s.hold,0,s.buf)
            except ValueError:return None
            if n is not None:s.hold=s.hold[n:];s.pos+=n;s.last=max(1<<20,n);return d
            if not s.more(2<<20):return None
            want=len(s.hold)+(1<<20)
    def sync(s):
        """Goes to the first real frame start at or after this byte."""
        while True:
            i=framestart(s.hold)
            if i is None:
                keep=min(17,len(s.hold));s.pos+=len(s.hold)-keep;s.hold=s.hold[len(s.hold)-keep:];need(s.more(),"no frame found");continue
            s.pos+=i;s.hold=s.hold[i:];p,h=s.pos,s.hold;d=s.frame()
            if d is not None and len(d)==FRAME:return p,d
            if d is not None:s.pos,s.hold=p,h
            s.pos+=1;s.hold=s.hold[1:]
PAUSE=1
class Walk:
    """Consumes the tar stream of one part of the archive and keeps the newest state of every wanted account."""
    def __init__(s,want,P,first):s.want=want;s.P=P;s.rest=b"";s.base=0;s.synced=first;s.limit=None;s.best={};s.files=s.seen=0;s.end=None
    def feed(s,d):
        b=s.rest+d if s.rest else d;i=0
        while not s.synced and i+512<=len(b): # started in the middle: what comes before the first file header belongs to the part before
            h=header(b,i)
            if h and ACC.match(h[0]):s.synced=True
            else:i+=512
        while s.synced and i+512<=len(b):
            if s.limit is not None and s.base+i>=s.limit:s.end="handed over";break
            h=header(b,i)
            if h is None:need(b[i:i+512]==bytes(512),"lost the tar structure");s.end="end of archive";break
            j=i+512+h[1]
            if j>len(b):break
            m=ACC.match(h[0])
            if m:s.take(b,i+512,j,int(m[1]))
            i=i+512+((h[1]+511)&~511)
        s.base+=i;s.rest=b[i:]
    def take(s,b,at,end,slot):
        need(slot<=s.P,"file newer than the snapshot");s.files+=1;want=s.want;best=s.best;n=0
        for p,k,l in records(b,at,end):
            n+=1
            if k in want and (k not in best or slot>best[k][0]):best[k]=(slot,b[p:p+136+l])
        s.seen+=n
def run_part(opener,size,a,b,want,P,say):
    """Frames whose first byte lies in [a,b) belong to this part. Its last file is read to the end, also beyond b."""
    r=Reader(opener,a,size);w=Walk(want,P,a==0);first=over=None;frames=0;told=time.time()
    while w.end is None:
        at=r.pos
        if first is None and a>0:at,d=r.sync()
        else:
            if at>=size:break
            d=None
        if first is None:first=at
        if at>=b and over is None:
            over=at;w.limit=w.base+len(w.rest)
            if not w.rest or not w.synced:break
        if d is None:d=r.frame();need(d is not None,"broken frame at byte %d"%at)
        frames+=1;w.feed(d)
        if time.time()-told>60:told=time.time();say("%.1f %% of this part, %d files, %d accounts found"%(100*(r.pos-a)/(b-a),w.files,len(w.best)))
    need(over is not None or w.end=="end of archive","the archive ended without its end mark")
    return w.best,dict(a=a,b=b,first=first,over=over,end=w.end,frames=frames,files=w.files,records=w.seen,found=len(w.best))
def cmd_stream(o,net,D):
    """One pass over the archive. Parts can run at the same time or one after the other, and each can be repeated."""
    P=o.parent;pj=load(D/"parent/parent.json");size,etag=pj["archive_size"],pj["archive_etag"];i,k=map(int,o.part.split("/"));need(1<=i<=k<=64,"--part i/k");a,b=size*(i-1)//k,size*i//k;ks,w=wanted(D);want={unb58(x,32) for x in w+ks["votes"]+ks["parent"]}
    print("free: part %d of %d, %.1f GB of %.1f GB, looking for %d accounts"%(i,k,(b-a)/1e9,size/1e9,len(want)))
    if not net.go:return
    def opener(lo):hi=min(size,max(b,lo)+(64<<20));return net.stream(SNAP,"/"+pj["archive"],lo,hi,etag),hi
    best,j=run_part(opener,size,a,b,want,P,lambda x:print(x,flush=True));dump(D/("part-%d-%d.bin"%(i,k)),b"".join(struct.pack("<QI",s,len(r))+r for s,r in best.values()));dump(D/("part-%d-%d.json"%(i,k)),j);print(j)
def read_parts(D):
    """Merges all parts: the highest slot wins, no lamports means deleted."""
    fs=sorted(D.glob("part-*-*.json"),key=lambda f:int(f.stem.split("-")[1]));js=[load(f) for f in fs];need(len(js)==int(fs[0].stem.split("-")[2]) and js[0]["a"]==0 and all(x["b"]==y["a"] for x,y in zip(js,js[1:])),"parts are missing")
    need(all(x["over"]==y["first"] for x,y in zip(js,js[1:]) if y["first"] is not None) and js[-1]["end"]=="end of archive","parts do not join");best={}
    for f in fs:
        b=f.with_suffix(".bin").read_bytes();i=0
        while i<len(b):
            s,n=struct.unpack_from("<QI",b,i);r=b[i+12:i+12+n];key=r[16:48];i+=12+n
            if key not in best or s>best[key][0]:best[key]=(s,r)
    return {b58(a):(account(r,0,len(r)-136) if U64(r,48)[0] else None) for a,(s,r) in best.items()}
def cmd_pack(o,net,D):
    P,N=o.parent,o.count;k,w=wanted(D);need(k["count"]==N and k["slot"]==P,"keys were made for another window");info=load(D/"blocks.json");pj=load(D/"parent/parent.json");state={};src="paid archive and parent file"
    if list(D.glob("part-*-*.json")):got=read_parts(D);state={a:got.get(a) for a in w+k["votes"]+k["parent"]};src="snapshot archive"
    else:
        for f in("accounts.jsonl","own.jsonl"): # the parent file wins over the paid answers
            for r in lines(D/f):
                if r["slot"]!=P:continue
                a=r["pubkey"];v=None if "missing" in r or not r["lamports"] else dict(owner=r["owner"],lamports=r["lamports"],rent_epoch=r["rent_epoch"],executable=r["executable"],data=base64.b64decode(r["data"]))
                if f=="own.jsonl" and a in state and state[a]!=v:print("corrected from the snapshot:",a,"paid answer was","empty" if state[a] is None else "different")
                state[a]=v
    lack=[a for a in w+k["parent"] if a not in state];need(not lack,"%d accounts not collected, first %s"%(len(lack),lack[:2]));lam=lambda a:state[a]["lamports"] if state.get(a) else 0
    # the balance before the first use of an account in the window must be the one in the parent state (accounts credited by a block only if used in the first one)
    late=set(k["credited"])|set(k["votes"])|set(k["parent"])|{k["reward"]};test=[(a,v) for a,(s,i,v) in k["first"].items() if a in state and (a not in late or s==P+1)];wrong=[(a,lam(a),v) for a,v in test if lam(a)!=v]
    need(not wrong,"%d accounts do not have the recorded first balance, for example (account, have, recorded) %s"%(len(wrong),wrong[:2]));bad=0
    for t,idx in k["tables"].items():
        x=state.get(t)
        if x is None: # made inside the window: then the block archive shows it as an account without lamports before its first use
            need(k["first"].get(t,[0,0,1])[2]==0,"lookup table %s is missing"%t);print("note: lookup table",t,"was made inside the window, slot",k["first"][t][0]);continue
        for j,a in idx.items():
            c=x["data"][56+32*int(j):88+32*int(j)];need(len(c)<32 or b58(c)==a,"table %s entry %s"%(t,j));bad+=len(c)<32
    if bad:print("note:",bad,"table entries were added inside the window")
    for a in k["programs"]:
        x=state.get(a)
        if x and x["owner"]==LOADER and x["data"][:4]==b"\2\0\0\0":need(state.get(b58(x["data"][4:36])),"ProgramData of %s is missing"%a)
    out=bytearray(b"RSLOTD01");count={}
    for g in "012345":
        c=[0,0]
        for a in k["groups"][g]:
            v=state[a]
            if g=="2" and v is None:continue # address derived for a program that is not upgradeable
            out.append(int(g)+(0 if v else 128));out+=unb58(a,32);c[v is None]+=1
            if v:need(len(v["data"])<=MAXDATA,"size");out+=unb58(v["owner"],32)+struct.pack("<QQBI",v["lamports"],v["rent_epoch"],v["executable"],len(v["data"]))+v["data"]
        count[g]=dict(live=c[0],absent=c[1])
    out.append(255);H=D/"harness";dump(H/"state.bin",out);dump(H/"state.json",dict(slot=P,sha256=sha(out),inputs={"group"+g:dict(kind=int(g),live=v["live"],records=v["live"]+v["absent"]) for g,v in count.items()}));row=lambda a:json.dumps(dict(slot=P,pubkey=a,owner=state[a]["owner"],lamports=state[a]["lamports"],rent_epoch=str(state[a]["rent_epoch"]),executable=state[a]["executable"],data_hex=state[a]["data"].hex()),separators=(",",":"))+"\n"
    votes=sorted(a for a in k["votes"] if state.get(a) and state[a]["owner"]==VOTE);dump(H/"votes.jsonl","".join(map(row,votes)).encode());dump(H/"parent-sysvars.jsonl","".join(map(row,sorted(k["parent"]))).encode());dump(H/"rewardstate.jsonl",row(k["reward"]).encode());n=f=0;slots=[]
    bls={r["vote_pubkey"]:r["rank"] for r in load(D/"parent"/("mainnet-rank-map-%d.json"%pj["epoch"]))["entries"]};lead=lambda s:dict(pj["leaders"][str(s)],bls_rank=bls[pj["leaders"][str(s)]["vote"]])
    for s in range(P+1,P+N+1):
        x=info[str(s)];n+=x["transactions"];f+=x["failed"];slots.append(dict(slot=s,leader=lead(s),cumulative=[n,f],**{a:x[a] for a in("transactions","entries","failed","signatures","bank_hash","block_id","blockhash")}))
    files={str(x.relative_to(D)):sha(x.read_bytes()) for d in("harness","parent","ledger") for x in sorted((D/d).rglob("*")) if x.is_file() and x.name!="window.json"}
    dump(H/"window.json",dict(format=1,parent={a:b for a,b in pj.items() if a!="leaders"},parent_leader=lead(P),count=N,source=src,shred_version=50093,vote_accounts=len(votes),state=count,slots=slots,totals=[n,f],files=files))
    print("state.bin",len(out),"bytes",count,"votes",len(votes),"first balances checked",len(test),"tables",len(k["tables"]),"source:",src)
def cmd_check(o,net,D):
    print("free: 2 small files, then at most 72 HEAD requests for snapshots and 5 for block archives")
    if not net.go:return
    names={};when={}
    for f in("status","latest"): # the server's own lists; the names of older snapshots stand among the downloads it counts
        st,h,b=net.fetch(SNAP,"/v1/"+f,64<<20);need(st==200,"%s/v1/%s HTTP %d"%(SNAP,f,st));dump(D/(f+".json"),b);names.update(find_names(b.decode()))
        when.update((int(m[1]),m[2]) for m in re.finditer(r'"archive":"snapshot-(\d{9})-[^"]*"[^{}]*?"(?:created_)?at":"([^"]*)"',b.decode()))
    need(names,"the server lists no snapshots");top=max(names);cars={}
    for e in range(top//EPOCH-4,top//EPOCH+1):st,h=net.head(OF,"/%d/epoch-%d.car"%(e,e));cars[e]=st;print("epoch",e,"block archive","HTTP %d"%st,h.get("content-length"),h.get("last-modified"))
    for s in sorted(names,reverse=True)[:24]:
        t=when.get(s)
        for _ in range(3): # deleted snapshots still come from some of the caches: usable is one that is there three times
            st,h=net.head(SNAP,"/"+names[s])
            if st!=200:break
        print("USABLE" if st==200 and cars.get(s//EPOCH)==200 else "no    ",s,"epoch %d index %d"%divmod(s,EPOCH),"published "+t if t else "","HTTP %d"%st,h.get("content-length") if st==200 else "",names[s])
def find_names(t):return {int(m[1]):m[0] for m in re.finditer(r"(?<!-)snapshot-(\d{9})-(?!1{43})([1-9A-HJ-NP-Za-km-z]{43,44})\.tar\.zst",t)}
def main():
    a=argparse.ArgumentParser(description=__doc__,formatter_class=argparse.RawDescriptionHelpFormatter);a.add_argument("cmd",choices="check head blocks keys accounts locate stream pack".split());a.add_argument("-p","--parent",type=int);a.add_argument("-n","--count",type=int,default=16);a.add_argument("--name");a.add_argument("--part",default="1/1")
    a.add_argument("--out",default=str(Path.home()/"rattle-blocks"));a.add_argument("--go",action="store_true",help="allow network requests");a.add_argument("--max-gb",type=float,help="byte limit of this run, default 1.5, locate 2.5, stream 135/k+0.5");a.add_argument("--usd",type=float);a.add_argument("--pause",type=float,default=.082)
    o=a.parse_args();need(o.cmd=="check" or o.parent,"-p is missing");D=Path(o.out)/str(o.parent or "check")
    if o.cmd=="locate":o.name=load(D/"parent/parent.json")["archive"]
    cap=o.max_gb if o.max_gb is not None else 135/int(o.part.split("/")[1])+.5 if o.cmd=="stream" else 2.5 if o.cmd=="locate" else 1.5
    globals()["cmd_"+o.cmd](o,Net(D,o.go,int(cap*1e9)),D)
if __name__=="__main__":main()
