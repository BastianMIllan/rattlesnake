#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""drive.py DIR [n=16] [warm=none|first|window] [pda=cold|keep] [judge=0|1] [wait=1] [json=FILE] [so=FILE] [lib=FILE] KEY=VAL ...
Replays a window that convert.py wrote through Emberdancer's own block harness (libfd_exec_sol_compat.so) as a chain of slots and compares every bank hash
with the signed footer; with judge=1 also error and units of every transaction with the receipts. KEY=VAL are switches of the engine.
warm=first   the first slot is replayed once before, on a fork that is thrown away (what the author's bench_spans.py --warm does)
warm=window  the whole window is replayed once before (needs EMBERDANCER_CHAIN_RESTART of measure.patch); accounts are thrown away and loaded again
pda=cold|keep  with warm=window: the table of derived addresses is emptied before the timed pass (default), or kept
times=FILE   time of every transaction without its signature check (with EMBERDANCER_RAW_TICKS=2), slot,index,ns
layout=first all accounts are handed over with the first slot instead of with the slot that needs them (protobuf fields are only moved)
gate=FILE    waits before the first timed slot until somebody opens this fifo
ghz=N        speed of the time stamp counter. Without it, it is taken from the clock of Linux; ours runs 6 to 10 % fast, so our runs used ghz=4.1999
from=SLOT    the times in words count from this slot on (484198511 for the raced blocks)
The result in words on stderr, then one json line. Every number of milliseconds is time stamp counter / ghz, as printed by the harness ("tsc")."""
import ctypes as C,json,os,re,resource,sys,tempfile,time
from pathlib import Path
GHZ=0.0
A="123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"
def b58(b):
    n=int.from_bytes(b,"big");s=""
    while n:n,r=divmod(n,58);s=A[r]+s
    return "1"*(len(b)-len(b.lstrip(b"\0")))+s
def varint(b,i):
    v=s=0
    while True:
        x=b[i];i+=1;v|=(x&127)<<s;s+=7
        if x<128:return v,i
def effects(b):
    """has_error, bank hash and capitalization of a BlockEffects message"""
    i=0;r=dict(err=0,cap=0,hash=bytes(32))
    while i<len(b):
        t,i=varint(b,i);f,w=t>>3,t&7
        if w==0:
            v,i=varint(b,i)
            if f==1:r["err"]=v
            if f==2:r["cap"]=v
        elif w==2:
            n,i=varint(b,i)
            if f==3:r["hash"]=b[i:i+n]
            i+=n
        else:i+=8 if w==1 else 4
    return r
def error(h):
    """(transaction error, instruction error, custom code) in the numbers of the harness from the raw receipt"""
    if h is None:return (0,0,0)
    b=bytes.fromhex(h);v=int.from_bytes(b[:4],"little")
    if v!=8:return (-1-v,None,None)
    k=int.from_bytes(b[5:9],"little");return (-9,-1-k,int.from_bytes(b[9:13],"little") if k==25 else 0)
def main():
    global GHZ
    d=Path(sys.argv[1]);kv=dict(a.split("=",1) for a in sys.argv[2:]);meta=json.loads((d/"meta.json").read_text());here=Path(__file__).resolve().parent
    n=int(kv.pop("n",meta["count"]));GHZ=float(kv.pop("ghz","0"));since=int(kv.pop("from","0"));warm=kv.pop("warm","none");judge=kv.pop("judge","0")=="1";out=kv.pop("json",None);gate=kv.pop("gate",None);wait=kv.pop("wait","1")=="1";pda=kv.pop("pda","cold")
    so=str(Path(kv.pop("so",str(here/"libfd_exec_sol_compat.so"))).resolve());keep=kv.pop("stderr",None);times=kv.pop("times",None);first=kv.pop("layout","slot")=="first"
    for k in list(os.environ):
        if k.startswith(("EMBERDANCER","SOLCAP","TRJITT","FD_")):del os.environ[k]
    os.environ.update(kv);os.environ.update(EMBERDANCER_SOLCAP_REPLAY="1",EMBERDANCER_BENCH_METRICS="1",EMBERDANCER_CHAIN_RESTART="2" if pda=="cold" else "1");os.environ.setdefault("FD_LOG_PATH","")
    f=open(keep,"w+b") if keep else tempfile.TemporaryFile();saved=os.dup(2);os.dup2(f.fileno(),2)
    lib=C.CDLL(so);lib.sol_compat_init.argtypes=[C.c_int];run=lib.sol_compat_block_execute_v1;run.argtypes=[C.c_void_p,C.POINTER(C.c_ulong),C.c_void_p,C.c_ulong];run.restype=C.c_int
    t0=time.clock_gettime(4);lib.sol_compat_init(0);cap=32<<20;buf=(C.c_ubyte*cap)();slots=meta["slots"][:n];marks={}
    def load(s):
        p=d/("block-%d.blockctx"%s);b=bytearray(p.stat().st_size)
        with open(p,"rb",buffering=0) as h:
            v=memoryview(b);i=0
            while i<len(b):i+=h.readinto(v[i:])
        return b
    whole=load
    def split(b):
        """a BlockContext without its accounts, and the accounts alone"""
        i=0;rest=bytearray();acc=bytearray();v=memoryview(b)
        while i<len(b):
            a=i;t,i=varint(b,i);assert t&7==2;n,i=varint(b,i);i+=n
            if t>>3==2:acc+=v[a:i]
            else:rest+=v[a:i]
        return rest,acc
    if first:
        def load(s):
            rest,acc=split(whole(s))
            if s!=slots[0]["slot"]:return rest
            for x in slots:
                if x["slot"]==s:rest+=acc
                else:rest+=split(whole(x["slot"]))[1]
            return rest
    def one(s):
        b=load(s);z=C.c_ulong(cap);a=(C.c_ubyte*len(b)).from_buffer(b);rc=run(buf,C.byref(z),a,len(b));del a
        if rc!=1:raise RuntimeError("slot %d: the harness gave up, rc %d"%(s,rc))
        return effects(bytes(memoryview(buf)[:z.value]))
    def chain():
        r=[]
        for x in slots:os.environ["SOLCAP_FOOTER"]=str(d/("block-%d.footer"%x["slot"]));r.append(one(x["slot"]))
        return r
    def here_now():sys.stderr.flush();lib.fflush(None);return f.seek(0,2)
    os.environ["EMBERDANCER_QUIET_TX"]="1";failed=None;r=[];start=0
    try:
        if warm=="first":one(slots[0]["slot"])
        if warm=="window":os.environ["SOLCAP_CHAIN"]="1";chain()
        if wait:lib.sol_compat_jit_wait_idle_v1()
        start=here_now();os.environ["SOLCAP_CHAIN"]="1"
        if judge:del os.environ["EMBERDANCER_QUIET_TX"]
        if gate:Path(gate+".ready").touch();open(gate).read()
        c0=resource.getrusage(resource.RUSAGE_SELF);m0=resource.getrusage(resource.RUSAGE_THREAD);r=chain();c1=resource.getrusage(resource.RUSAGE_SELF);m1=resource.getrusage(resource.RUSAGE_THREAD)
        others=(c1.ru_utime+c1.ru_stime-c0.ru_utime-c0.ru_stime)-(m1.ru_utime+m1.ru_stime-m0.ru_utime-m0.ru_stime)
        if gate:Path(gate+".done").touch()
    except RuntimeError as e:failed=str(e);others=None
    try:huge=[int(re.search(k+r":\s+(\d+)",Path("/proc/self/smaps_rollup").read_text())[1])//1024 for k in("Rss","AnonHugePages","ShmemPmdMapped")]
    except Exception:huge=None
    if not failed:
        if wait:lib.sol_compat_jit_wait_idle_v1() # late promotions still reach the store
        lib.sol_compat_fini()
    here_now();os.dup2(saved,2);f.seek(0);b=f.read();text=b[start:].decode(errors="replace");before=b[:start].decode(errors="replace")
    if not GHZ:w=[l.split() for l in text.splitlines() if l.startswith("runtime ")];GHZ=sum(int(x[3]) for x in w)/sum(int(x[1]) for x in w) if w else 1.0
    rows=[];i=-1;tx=[];bad=[];nums=lambda l:{k:float(v) if "." in v else int(v) for k,v in re.findall(r"([a-z_0-9]+) (-?[0-9.]+)(?= |$)",l)}
    cur={};csv=["slot,index,tx_ns"]
    for l in text.splitlines():
        if l.startswith("tx "):tx.append([int(x) for x in l.split()[1:]])
        elif l.startswith("wave_stats "):cur["wave"]=nums(l[11:])
        elif l.startswith("wave_stage "):cur["stage"]=nums(l[11:])
        elif l.startswith("raw_ticks "):cur["raw"]=nums(l[10:])
        elif l.startswith("raw_tx "):w=l.split();csv.append("%d,%s,%d"%(cur["raw"]["slot"],w[1],int(w[2])/GHZ))
        elif l.startswith("raw_block "):cur["block"]=nums(l[10:])
        elif l.startswith("optv_stats "):cur["pda"]={k:v for k,v in nums(l[11:]).items() if k.startswith("pda")}
        elif l.startswith("runtime "):w=l.split();cur["ns"]=int(w[1]);cur["tsc"]=int(w[3])
        elif l.startswith("VM ticks "):cur["vm"]=int(l.split()[2]);cur["tx"]=tx;tx=[];rows.append(cur);cur={}
    ok=not failed and len(r)==len(slots)==len(rows)
    for x,e,q in zip(slots,r,rows):
        q["slot"]=x["slot"];q["ok"]=not e["err"] and b58(e["hash"])==x["bank_hash"]
        if not q["ok"]:ok=False;bad.append("slot %d bank hash %s instead of %s, error %d"%(x["slot"],b58(e["hash"]),x["bank_hash"],e["err"]))
        if judge:
            if len(q["tx"])!=x["transactions"]:ok=False;bad.append("slot %d: %d transactions printed, %d in the block"%(x["slot"],len(q["tx"]),x["transactions"]))
            for t,(err,units,fee) in zip(q["tx"],x["receipts"]):
                w=error(err);g=(t[1],t[2] if w[1] is not None else None,t[3] if w[1] is not None else None)
                if g!=w or t[4]!=units:ok=False;bad.append("slot %d transaction %d: error %s units %d, receipt %s %d"%(x["slot"],t[0],g,t[4],w,units))
    ms=lambda t:t/(GHZ*1e6);s=lambda a,b:sum(q.get(a,{}).get(b,0) for q in rows)
    z=dict(dir=d.name,layout="first" if first else "slot",n=len(slots),ok=ok,judged=judge,pda_table=pda if warm=="window" else "starts empty",transactions=sum(x["transactions"] for x in slots),bad=bad[:12],bad_n=len(bad),failed=failed,warm=warm,switches=kv)
    if rows and "tsc" in rows[-1]:
        z.update(total=round(ms(sum(q["tsc"] for q in rows)),3),printed=round(sum(q["ns"] for q in rows)/1e6,3),rate=round(sum(q["ns"] for q in rows)/1e6/ms(sum(q["tsc"] for q in rows)),4),vm=round(ms(sum(q["vm"] for q in rows)),3))
        fix=1/z["rate"];z["wave"]={k:round(s("wave",k)*(fix if k.endswith("ms") else 1),3) for k in rows[0].get("wave",{}) if k!="slot"};z["stage"]={k:round(s("stage",k)*(fix if k.endswith("ms") else 1),3) for k in rows[0].get("stage",{}) if k!="slot"}
        if "raw" in rows[0]:z["raw"]={k:round(ms(s("raw",k)),3) if not k.endswith("cnt") else s("raw",k) for k in rows[0]["raw"] if k!="slot"}
        if "raw" in rows[0]:
            f=lambda q,*k:round(ms(sum(q["raw"][x] for x in k)),4)
            z["slots"]=[dict(slot=x["slot"],n=x["transactions"],units=x["units"],tx=f(q,"sig","load","exec","commit","sched"),nosig=f(q,"load","exec","commit","sched"),vm=f(q,"vm"),own=round(ms(q["tsc"]),4),engine=q["stage"].get("engine"),ok=q["ok"]) for x,q in zip(slots,rows)]
            z["engines"]=sorted({q["stage"].get("engine") for q in rows})
        if "block" in rows[0]:
            z["block"]={k:round(ms(s("block",k)),3) for k in rows[0]["block"] if k not in("slot","native","interp","proghash")}
            was=[nums(l[10:]) for l in before.splitlines() if l.startswith("raw_block ")];was=was[-1] if was else {}
            z["calls"]={k:rows[-1]["block"][k]-was.get(k,0) for k in("native","interp","proghash") if k in rows[-1]["block"]} # timed pass: program calls compiled and interpreted, program images hashed again
        z["pda"]=rows[-1].get("pda");z["others_cpu_ms"]=round(others*1e3,1) if others is not None else None
    z["report"]=[l[:600] for l in text.splitlines() if re.match(r"(native calls|token transfers|pda|store|region|jit|vm_report|EMBER|trjitt|fission)",l.strip(),re.I)][:20]
    z["log"]=[l[:400] for l in (before+text).splitlines() if re.search(r"ERR|CRIT|WARNING|FAIL",l)][:8];z["rss_mb"]=resource.getrusage(resource.RUSAGE_SELF).ru_maxrss//1024;z["process_s"]=round(time.clock_gettime(4)-t0,1)
    z["huge_mb"]=huge
    if times:Path(times).write_text("\n".join(csv)+"\n")
    if out:
        with open(out,"a") as h:h.write(json.dumps(z|dict(rows=[{k:v for k,v in q.items() if k!="tx"} for q in rows],t=time.time()))+"\n")
    p=[x for x in z.get("slots",[]) if x["slot"]>=since];say=["%s: %d of %d bank hashes right"%("ALL RIGHT" if ok else "NOT RIGHT",sum(q.get("ok",False) for q in rows),len(slots))]
    say.append("%d transactions compared (error, compute units), %d differences"%(sum(len(q["tx"]) for q in rows),sum("bank hash" not in x for x in bad)) if judge else "transactions not compared, judge=1 does that")
    if failed:say.append(failed)
    if p:say.append("from slot %d: %.0f ms transactions, %.0f ms without signature checks, %.0f ms inside programs; by its own block clock %.0f ms"%(p[0]["slot"],*(sum(x[k] for x in p) for k in("tx","nosig","vm","own"))))
    print("\n".join(say),file=sys.stderr);print(json.dumps(z));return 0 if ok else 1
if __name__=="__main__":rc=main();sys.stdout.flush();os._exit(rc)
