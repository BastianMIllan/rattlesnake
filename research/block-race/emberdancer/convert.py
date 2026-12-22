#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""convert.py WINDOW OUT SOURCE [first]
Turns one of our windows of real blocks (../blocks/collect.py) into the input of Emberdancer's block harness (fd_block_harness.c with
EMBERDANCER_SOLCAP_REPLAY=1, SOLCAP_CHAIN=1, SOLCAP_FOOTER=file). SOURCE is the source tree of Emberdancer (its list of features).
Python only, no packages, no network. Writes to OUT, for every slot
  block-SLOT.blockctx   protobuf BlockContext: transactions, accounts not listed by an earlier slot (state before the window), bank fields
  block-SLOT.footer     u16 shred version, u16 length, u32 validators, block marker with the signed footer, 121 bytes per validator (vote key, BLS key)
  block-SLOT.wire       the transactions as signed (their harness compares its own encoding with it when SOLCAP_DIR is set)
and meta.json (bank hash of every footer, receipt of every transaction, what could not be passed on).
With "first" all accounts are listed by the first slot instead of by the slot that needs them first."""
import ctypes as C,hashlib,json,struct,sys
import os
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path
A="123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"
def b58(b):
    n=int.from_bytes(b,"big");s=""
    while n:n,r=divmod(n,58);s=A[r]+s
    return "1"*(len(b)-len(b.lstrip(b"\0")))+s
def unb58(s):
    n=0
    for c in s:n=n*58+A.index(c)
    b=n.to_bytes((n.bit_length()+7)//8,"big");return b"\0"*(len(s)-len(s.lstrip("1")))+b
def key(s):b=unb58(s);assert len(b)==32,s;return b
U64=struct.Struct("<Q").unpack_from
EPOCH=432000;SHRED=50093
VOTE=key("Vote111111111111111111111111111111111111111");LOADER=key("BPFLoaderUpgradeab1e11111111111111111111111");FEATURE=key("Feature111111111111111111111111111111111111")
GENESIS=key("42Ym56TQ7AKFThRv5nyoSABq5ZPgE2TLKo8BALZEtoU1");STAKE=key("Stake11111111111111111111111111111111111111")

# ---------------------------------------------------------------- block archive (the same rules as ../blocks/carlib.py)
Z=C.CDLL("libzstd.so.1");Z.ZSTD_getFrameContentSize.restype=C.c_ulonglong;Z.ZSTD_getFrameContentSize.argtypes=[C.c_char_p,C.c_size_t]
Z.ZSTD_decompress.restype=C.c_size_t;Z.ZSTD_decompress.argtypes=[C.c_char_p,C.c_size_t,C.c_char_p,C.c_size_t];Z.ZSTD_isError.argtypes=[C.c_size_t]
def unzstd(b,limit=64<<20):
    n=min(Z.ZSTD_getFrameContentSize(b,len(b)),limit);o=C.create_string_buffer(max(n,1));r=Z.ZSTD_decompress(o,n,b,len(b));assert not Z.ZSTD_isError(r);return o.raw[:r]
def varint(b,i):
    v=s=0
    while True:
        x=b[i];i+=1;v|=(x&127)<<s;s+=7
        if x<128:return v,i
def cbor(b,i=0):
    h=b[i];i+=1;m,a=h>>5,h&31
    if a<24:v=a
    elif a<28:n=1<<(a-24);v=int.from_bytes(b[i:i+n],"big");i+=n
    else:raise ValueError("cbor length")
    if m==0:return v,i
    if m==1:return -1-v,i
    if m==2:return bytes(b[i:i+v]),i+v
    if m==3:return b[i:i+v].decode(),i+v
    if m==4:
        o=[]
        for _ in range(v):x,i=cbor(b,i);o.append(x)
        return o,i
    if m==6:return cbor(b,i)
    if m==7:return {20:False,21:True}.get(v),i
    raise ValueError("cbor kind")
def pb(b):
    i=0
    while i<len(b):
        t,i=varint(b,i);w=t&7
        if w==0:v,i=varint(b,i)
        elif w==2:n,i=varint(b,i);v=b[i:i+n];i+=n
        elif w==1:v=b[i:i+8];i+=8
        elif w==5:v=b[i:i+4];i+=4
        else:raise ValueError("wire type")
        yield t>>3,v
def frame(x):assert x[0]==6 and x[2] in(None,1) and x[3] in(None,[]);return x[4]
def block(b,slot):
    """(entries, transactions as signed with their receipts, marker bytes) of one block; every object is checked against its content id"""
    i=0;obj={};head=None
    while i<len(b):
        n,j=varint(b,i);raw=b[j:j+n];assert raw[:4]==bytes.fromhex("01711220") and hashlib.sha256(raw[36:]).digest()==raw[4:36]
        o,e=cbor(raw,36);assert e==n;obj[bytes(raw[:36])]=o;i=j+n
        if o[0]==2:assert head is None;head=o
    assert head[1]==slot;cid=lambda c:obj[bytes(c[1:]) if len(c)==37 and c[0]==0 else bytes(c)];tx=[];tip=None
    for c in head[3]:
        e=cid(c);assert e[0]==1
        for t in e[3]:
            t=cid(t);assert t[0]==0 and t[3]==slot and t[4]==len(tx);m=dict(err=None,fee=0,units=0,load=[[],[]])
            for f,v in pb(unzstd(frame(t[2]))):
                if f==1:m["err"]=next((bytes(x).hex() for a,x in pb(v) if a==1),"")
                elif f==2:m["fee"]=v
                elif f==16:m["units"]=v
                elif f in(12,13):m["load"][f-12].append(bytes(v))
            tx.append((frame(t[1]),m))
        tip=e[2]
    return tip,tx,head[4]

# ---------------------------------------------------------------- transactions
def vi(n):
    o=bytearray()
    while n>127:o.append(n&127|128);n>>=7
    o.append(n);return bytes(o)
def num(f,n):return vi(f<<3)+vi(n) if n else b""
def raw(f,b):return vi(f<<3|2)+vi(len(b))+bytes(b)
def dbl(f,x):return vi(f<<3|1)+struct.pack("<d",x) if x else b""
def packed(f,l):return raw(f,b"".join(map(vi,l))) if l else b""
class Cur:
    def __init__(s,b):s.b=b;s.i=0
    def take(s,n):x=s.b[s.i:s.i+n];assert len(x)==n;s.i+=n;return x
    def u8(s):return s.take(1)[0]
    def cu(s):
        v,s.i=varint(s.b,s.i);return v
def transaction(w):
    """SanitizedTransaction message, static keys, lookup tables; the transaction is put together again and compared with the original"""
    c=Cur(w);cfg=None;tables=[];ix=[]
    if w[0]==0x81:
        ver=2;c.u8();h=c.take(3);mask,=struct.unpack("<I",c.take(4));bh=c.take(32);ni,na=c.u8(),c.u8();keys=[c.take(32) for _ in range(na)];cfg=b""
        assert mask&~31==0 and (mask&3) in(0,3)
        if mask&3:cfg+=vi(1<<3)+vi(U64(c.take(8))[0])
        for bit,f in((4,2),(8,3),(16,4)):
            if mask&bit:cfg+=vi(f<<3)+vi(struct.unpack("<I",c.take(4))[0])
        for p,a,d in [struct.unpack("<BBH",c.take(4)) for _ in range(ni)]:ix.append((p,a,d))
        ix=[(p,c.take(a),c.take(d)) for p,a,d in ix];sigs=[c.take(64) for _ in range(h[0])]
    else:
        sigs=[c.take(64) for _ in range(c.cu())];ver=1
        if w[c.i]&128:assert c.u8()==128;ver=0
        h=c.take(3);keys=[c.take(32) for _ in range(c.cu())];bh=c.take(32)
        for _ in range(c.cu()):p=c.u8();a=c.take(c.cu());ix.append((p,a,c.take(c.cu())))
        if ver==0:
            for _ in range(c.cu()):t=c.take(32);wr=c.take(c.cu());tables.append((t,wr,c.take(c.cu())))
    assert c.i==len(w),"bytes left in a transaction"
    m=raw(2,num(1,h[0])+num(2,h[1])+num(3,h[2]))+b"".join(raw(3,k) for k in keys)+raw(5,bh)
    m+=b"".join(raw(6,num(1,p)+packed(2,a)+(raw(3,d) if d else b"")) for p,a,d in ix)
    m+=b"".join(raw(7,raw(1,t)+packed(2,a)+packed(3,b)) for t,a,b in tables)+num(8,ver)+(raw(9,cfg) if cfg is not None else b"")
    return raw(1,m)+b"".join(raw(4,s) for s in sigs),keys,[t[0] for t in tables],ver

# ---------------------------------------------------------------- parent bank
def manifest(b,P):
    """bank fields of the snapshot (Agave 4.5.1), the same layout as ../blocks/collect.py manifest()"""
    p=0
    def rd(f):
        nonlocal p
        x=struct.unpack_from("<"+f,b,p);p+=struct.calcsize("<"+f);return x
    def zero(n):assert rd("%ds"%n)[0]==bytes(n),"unknown field before byte %d"%p
    last,has,tip,n=rd("QB32sQ");assert has==1 and n==301;q=sorted((rd("32sQQQ") for _ in range(n)),key=lambda r:r[2]);assert rd("QQ")==(300,0) and q[-1][0]==tip
    ah,ph,ps,nf=rd("32s32sQQ");forks=[rd("QQ") for _ in range(nf)];tx,tick,sigs,cap,maxt,hpt=rd("QQQQQB")
    per,ns,gen,year,alen,s,e0,height,lead=rd("Q16sqdQQQQ32s");assert s==P
    zero(16);fee=rd("QQQQB");zero(74);sched=rd("QQ?QQ");infl=rd("6d");zero(72);rd("?");zero(16);assert rd("Q")==(P,);zero(64);rd("5Q");zero(16);lps,=rd("Q");zero(2);cnt,=rd("Q");stakes={}
    for _ in range(cnt):
        e,ver=rd("QI");m,=rd("Q");rows=[]
        for _ in range(m):k,st,lam,size=rd("32sQQQ");d,own,ex,rent=rd("%ds32s?Q"%size);assert own==VOTE and d[:4]==b"\3\0\0\0";rows.append((k,st,d))
        zero(16);rd("Q");zero(8);total,nodes=rd("QQ");assert total==sum(r[1] for r in rows)
        for _ in range(nodes):node,x=rd("32sQ");p+=32*x+8
        x,=rd("Q");p+=64*x;stakes[e]=rows
    one,lt=rd("B2048s");two,ident=rd("B32s");assert one==two==1 and p==len(b)
    return dict(queue=[(r[0],r[1]) for r in q],bank_hash=ah,forks=forks,sigs=sigs,cap=cap,ns=ns,height=height,fee=fee,inflation=infl,lps=lps,stakes=stakes,lt=lt)
def vote_account(k,st,d,credits):
    """PrevVoteAccount from a vote state of version 4: collectors that equal the defaults are left out, as their own dump does"""
    node,infl,blk=d[4:36],d[68:100],d[100:132];c1,c2,pend=struct.unpack_from("<HHQ",d,132);i=144;bls=None
    if d[i]:bls=d[i+1:i+49]
    i+=49 if d[i] else 1;i+=8+13*U64(d,i)[0];i+=9 if d[i] else 1;i+=8+40*U64(d,i)[0];n,=U64(d,i);o=raw(1,k)+raw(2,node)+num(3,st)+num(4,c1)
    if credits:
        for j in range(n):e,c,pc=struct.unpack_from("<QQQ",d,i+8+24*j);o+=raw(5,num(1,e)+num(2,c)+num(3,pc))
    o+=num(6,2)
    if infl!=k:o+=raw(7,infl)
    if blk!=node:o+=raw(8,blk)
    return o+num(9,c2)+num(10,pend),bls

# ---------------------------------------------------------------- accounts of the parent
def accounts(H,chain):
    b=(H/"state.bin").read_bytes();assert b[:8]==b"RSLOTD01";i=8;out={};group={};ends={GENESIS}
    while b[i]!=255:
        t=b[i];k=b[i+1:i+33];i+=33;group[k]=t&127
        if t<128:own,lam,rent,exe,n=struct.unpack_from("<32sQQBI",b,i);i+=53;out[k]=(own,lam,exe,b[i:i+n]);i+=n
    assert i+1==len(b);ends|={k for k,g in group.items() if g in(3,4,5)} # sysvars and feature accounts: read before the first transaction
    for f in("votes.jsonl","parent-sysvars.jsonl","rewardstate.jsonl"):
        for l in open(H/f):
            r=json.loads(l);k=key(r["pubkey"]);a=(key(r["owner"]),r["lamports"],int(r["executable"]),bytes.fromhex(r["data_hex"]));assert out.get(k,a)==a,r["pubkey"];out[k]=a;ends.add(k)
    # the genesis certificate account (its address and content are public, the pinned file is the one our own replay uses; nothing in a window writes it)
    j=json.loads(chain.read_text())["certificate"];d=struct.pack("<Q",j["block"]["slot"])+bytes(j["block"]["blockId"])+bytes(j["signature"]["signature"])+struct.pack("<Q",len(j["signature"]["bitmap"]))+bytes(j["signature"]["bitmap"])
    out.setdefault(GENESIS,(bytes(32),(128+len(d))*6960,0,d));return out,group,ends
def acct(k,a):return raw(2,raw(1,k)+num(2,a[1])+num(4,a[2])+raw(6,a[0])+(raw(9,a[3]) if a[3] else b""))

def ledger(a):
    """one block: its last entry hash, footer, transactions in their format and as sent, receipts, accounts they name"""
    W,s,row=a;tip,tx,extra=block((W/("ledger/%d.car-slice"%s)).read_bytes(),s);assert b58(tip)==row["blockhash"] and len(tx)==row["transactions"] and extra[0]==s-1
    footer=extra[3][1];assert footer[:3]==b"\1\0\0" and b58(footer[6:38])==row["bank_hash"];ks=[];body=[];wire=[b"SVMWIRE1"];rec=[];vers=[]
    for w,r in tx:
        t,ka,ta,ver=transaction(w);vers.append(ver);body.append(raw(1,t));wire.append(struct.pack("<H",len(w))+w);ks+=ka+r["load"][0]+r["load"][1]+ta;rec.append([r["err"],r["units"],r["fee"]])
    return tip,footer,body,wire,rec,ks,extra[2],vers

def main():
    W,O=Path(sys.argv[1]),Path(sys.argv[2]);SRC=Path(sys.argv[3]);first=sys.argv[4:]==["first"];O.mkdir(parents=True,exist_ok=True);here=Path(__file__).resolve().parent
    j=json.loads((W/"harness/window.json").read_text());P,N,E=j["parent"]["slot"],j["count"],j["parent"]["epoch"];assert j["shred_version"]==SHRED
    for f,h in j["files"].items():
        if f.startswith("harness/") or f=="parent/bank-header.bin" or f.endswith(".car-slice"):assert hashlib.sha256((W/f).read_bytes()).hexdigest()==h,f
    with ProcessPoolExecutor(int(os.environ.get("JOBS","8"))) as pool:blocks=list(pool.map(ledger,[(W,s,j["slots"][s-P-1]) for s in range(P+1,P+N+1)]))
    m=manifest((W/"parent/bank-header.bin").read_bytes(),P);assert b58(m["bank_hash"])==j["parent"]["bank_hash"]
    state,group,ends=accounts(W/"harness",here.parent/"replay/chain/mainnet-genesis-cert.json")
    known={key(x["pubkey"]):x for x in json.loads((SRC/"src/flamenco/features/feature_map.json").read_text())};active=[];skipped=[]
    for k,a in state.items():
        if a[0]==FEATURE and len(a[3])>=9 and a[3][0]==1:
            if known.get(k,{}).get("implemented"):active.append(k)
            else:skipped.append((b58(k),known.get(k,{}).get("name","not in their list"),U64(a[3],1)[0]))
    t1=[vote_account(*r,True) for r in m["stakes"][E+1]];t2=[vote_account(*r,False) for r in m["stakes"][E]];keys=b""
    for (k,st,d),(_,bls) in zip(m["stakes"][E],t2):keys+=k+bytes(40)+(bls or bytes(48))+b"\0"
    bank_votes=b"".join(raw(17,x[0]) for x in t1)+b"".join(raw(18,x[0]) for x in t2)
    fee=m["fee"];gov=num(1,fee[0])+num(2,fee[1])+num(3,fee[2])+num(4,fee[3])+num(5,fee[4]);inf=b"".join(dbl(i+1,x) for i,x in enumerate(m["inflation"][:5]))
    feats=raw(16,raw(1,b"".join(sorted(k[:8] for k in active))));queue=list(m["queue"]);parent_hash=m["bank_hash"];cap,lt,sigs=m["cap"],m["lt"],m["sigs"];seen=set();rows=[];versions={0:0,1:0,2:0};refs=set();total=0
    need=[]
    for s in range(P+1,P+N+1):
        tip,footer,body,wire,rec,ks,height,vers=blocks[s-P-1];row=j["slots"][s-P-1]
        for v in vers:versions[v]+=1
        for k in list(ks):
            a=state.get(k)
            if a and a[0]==LOADER and a[3][:4]==b"\2\0\0\0":ks.append(bytes(a[3][4:36]))
        lead=row["leader"];ks+=[key(lead["id"]),key(lead["vote"])];d=state[key(lead["vote"])][3];ks+=[d[68:100],d[100:132]] # the collectors its vote account names
        need.append((s,tip,footer,body,wire,rec,list(dict.fromkeys(ks)),row,height))
        refs|=set(ks)
    for n,(s,tip,footer,body,wire,rec,ks,row,height) in enumerate(need):
        assert height==m["height"]+1+n
        want=[k for k in state if k not in refs or k in ends or first] + ([] if first else ks) if n==0 else [] if first else ks
        out=body;c=0;size=0
        for k in dict.fromkeys(want):
            if k in seen:continue
            seen.add(k);a=state.get(k)
            if a:out.append(acct(k,a));c+=1;size+=len(a[3])
        bank=b"".join(raw(1,raw(1,h)+num(2,f)) for h,f in queue)+num(2,m["lps"])+raw(3,gov)+num(4,s)+num(5,s-1)+num(6,cap)+raw(7,m["ns"])+raw(8,inf)+num(9,height)+raw(10,tip)+raw(11,parent_hash)+raw(12,lt)+num(13,sigs)+feats+bank_votes
        out.append(raw(6,bank));f=O/("block-%d.blockctx"%s)
        with open(f,"wb") as h:h.writelines(out)
        marker=bytes(8)+footer;(O/("block-%d.footer"%s)).write_bytes(struct.pack("<HHI",SHRED,len(marker),len(t2))+marker+keys);(O/("block-%d.wire"%s)).write_bytes(b"".join(wire))
        rows.append(dict(slot=s,bank_hash=row["bank_hash"],transactions=len(rec),failed=row["failed"],signatures=row["signatures"],units=sum(r[1] for r in rec),fees=sum(r[2] for r in rec),accounts=c,account_bytes=size,receipts=rec));total+=f.stat().st_size
        # the chain itself carries these five on from slot to slot; from the second slot on the harness overwrites what stands here
        queue=queue[1:]+[(tip,m["lps"])];parent_hash=key(row["bank_hash"]);cap=0;lt=bytes(2048);sigs=row["signatures"]
    stake=sum(a[0]==STAKE for a in state.values());lost=[b58(k) for k in state if k not in seen];assert not lost
    json.dump(dict(window=str(W),parent=P,count=N,epoch=E,accounts="all with the first slot" if first else "with the first slot that needs them",ns_per_slot=int.from_bytes(m["ns"],"little"),hard_forks=m["forks"],t1=len(t1),t2=len(t2),without_bls=sum(x[1] is None for x in t2),
        features=len(active),features_not_passed_on=skipped,stake_accounts=stake,versions=dict(legacy=versions[1],v0=versions[0],v1=versions[2]),slots=rows),open(O/"meta.json","w"))
    print("slots",N,"transactions",sum(r["transactions"] for r in rows),"accounts",len(state),"stake accounts",stake,"versions",versions,"bytes",total,"features",len(active),"not passed on",skipped,"t1",len(t1),"t2",len(t2),"ns per slot",int.from_bytes(m["ns"],"little"),"forks",m["forks"],"fee",fee,"inflation",m["inflation"],"lps",m["lps"])
if __name__=="__main__":main()
