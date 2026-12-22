#!/usr/bin/env python3
"""Reader for one block slice of an Old Faithful epoch CAR: transactions, entries, header, footer, id and receipts.
No network. Used by collect.py; run directly it checks itself against slices that are already on disk."""
import base64,ctypes,hashlib,json,struct,sys
Z=ctypes.CDLL("libzstd.so.1")
Z.ZSTD_getFrameContentSize.restype=ctypes.c_ulonglong
Z.ZSTD_getFrameContentSize.argtypes=[ctypes.c_char_p,ctypes.c_size_t]
Z.ZSTD_decompress.restype=ctypes.c_size_t
Z.ZSTD_decompress.argtypes=[ctypes.c_char_p,ctypes.c_size_t,ctypes.c_char_p,ctypes.c_size_t]
Z.ZSTD_isError.argtypes=[ctypes.c_size_t]
def unzstd(b,limit=64<<20):
    n=Z.ZSTD_getFrameContentSize(b,len(b))
    if n>limit:n=limit
    out=ctypes.create_string_buffer(max(n,1));r=Z.ZSTD_decompress(out,n,b,len(b))
    if Z.ZSTD_isError(r):raise ValueError("bad zstd frame")
    return out.raw[:r]
def varint(b,i):
    v=s=0
    while True:
        x=b[i];i+=1;v|=(x&127)<<s;s+=7
        if x<128:return v,i
def cbor(b,i=0):
    h=b[i];i+=1;m,a=h>>5,h&31
    if a<24:v=a
    elif a in(24,25,26,27):n=1<<(a-24);v=int.from_bytes(b[i:i+n],"big");i+=n
    else:raise ValueError("cbor length")
    if m==0:return v,i
    if m==1:return -1-v,i
    if m==2:return bytes(b[i:i+v]),i+v
    if m==3:return b[i:i+v].decode(),i+v
    if m==4:
        o=[]
        for _ in range(v):x,i=cbor(b,i);o.append(x)
        return o,i
    if m==6:x,i=cbor(b,i);return x,i
    if m==7:return {20:False,21:True}.get(v),i
    raise ValueError("cbor kind")
def pb(b):
    i=0
    while i<len(b):
        t,i=varint(b,i);w=t&7
        if w==0:v,i=varint(b,i)
        elif w==1:v=b[i:i+8];i+=8
        elif w==2:n,i=varint(b,i);v=b[i:i+n];i+=n
        elif w==5:v=b[i:i+4];i+=4
        else:raise ValueError("protobuf wire type")
        yield t>>3,w,v
A="123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"
def b58(b):
    n=int.from_bytes(b,"big");s=""
    while n:n,r=divmod(n,58);s=A[r]+s
    return "1"*(len(b)-len(b.lstrip(b"\0")))+s
def unb58(s,size=None):
    n=0
    for c in s:n=n*58+A.index(c)
    b=n.to_bytes((n.bit_length()+7)//8,"big");b=b"\0"*(len(s)-len(s.lstrip("1")))+b
    if size is not None and len(b)!=size:raise ValueError("base58 size")
    return b
def nums(w,v):
    if w==0:return [v]
    o=[];i=0
    while i<len(v):x,i=varint(v,i);o.append(x)
    return o
def status(raw):
    """TransactionStatusMeta (protobuf) to the fields of a getBlock answer that the replay compares."""
    m=dict(err=None,fee=0,preBalances=[],postBalances=[],innerInstructions=[],logMessages=[],writable=[],readonly=[],units=None,returnData=None)
    for f,w,v in pb(raw):
        if f==1:m["err"]=next((bytes(x) for a,_,x in pb(v) if a==1),b"")
        elif f==2:m["fee"]=v
        elif f==3:m["preBalances"]+=nums(w,v)
        elif f==4:m["postBalances"]+=nums(w,v)
        elif f==5:
            row={"index":0,"instructions":[]}
            for a,_,x in pb(v):
                if a==1:row["index"]=x
                elif a==2:
                    ix=dict(programIdIndex=0,accounts=[],data="",stackHeight=None)
                    for c,_,y in pb(x):
                        if c==1:ix["programIdIndex"]=y
                        elif c==2:ix["accounts"]=list(y)
                        elif c==3:ix["data"]=b58(y)
                        elif c==4:ix["stackHeight"]=y
                    row["instructions"].append(ix)
            m["innerInstructions"].append(row)
        elif f==6:m["logMessages"].append(v.decode("utf-8","replace"))
        elif f==12:m["writable"].append(b58(v))
        elif f==13:m["readonly"].append(b58(v))
        elif f==14:
            r=dict(programId=None,data="")
            for a,_,x in pb(v):
                if a==1:r["programId"]=b58(x)
                elif a==2:r["data"]=base64.b64encode(x).decode()
            m["returnData"]=r
        elif f==16:m["units"]=v
    return m
def frame(x):
    if x[0]!=6 or x[2] not in(None,1) or x[3] not in(None,[]):raise ValueError("payload split over several objects")
    return x[4]
def parse(b,slot):
    """Every object is checked against its own content id. Returns the block in ledger order."""
    i=0;obj={};order=[]
    while i<len(b):
        n,j=varint(b,i);raw=b[j:j+n]
        if len(raw)!=n or raw[:4]!=bytes.fromhex("01711220") or hashlib.sha256(raw[36:]).digest()!=raw[4:36]:raise ValueError("content id at %d"%i)
        o,e=cbor(raw,36)
        if e!=n:raise ValueError("trailing bytes")
        obj[bytes(raw[:36])]=o;order.append(o);i=j+n
    blk=[o for o in order if o[0]==2]
    if len(blk)!=1 or blk[0][1]!=slot:raise ValueError("block object")
    blk=blk[0];cid=lambda c:obj[bytes(c[1:]) if len(c)==37 and c[0]==0 else bytes(c)]
    tx=[];entries=[]
    for c in blk[3]:
        e=cid(c)
        if e[0]!=1:raise ValueError("entry object")
        rows=[cid(t) for t in e[3]]
        for t in rows:
            if t[0]!=0 or t[3]!=slot or t[4]!=len(tx):raise ValueError("transaction order")
            meta=frame(t[2]);tx.append((frame(t[1]),status(unzstd(meta)) if meta else None))
        entries.append((e[1],e[2],[frame(t[1]) for t in rows]))
    parent,when,height=blk[4][:3];extra=blk[4][3:] or [None]
    return dict(slot=slot,parent=parent,time=when,height=height,extra=blk[4][3:],id=blk[4][4] if len(blk[4])>4 else None,entries=entries,tx=tx,rewards=blk[5] and cid(blk[5]))
