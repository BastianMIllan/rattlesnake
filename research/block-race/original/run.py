#!/usr/bin/env python3
"""run.py BINARY LABEL CPU [KEY=VAL ...] : one replay of a window of real blocks, prints one json line and appends it to log/runs.jsonl
WINDOW=DIR   the window (made by windows/tools/collect.py), default windows/old16; the environment variable WINDOW does the same
KEEP=1       keeps the files of the run in /dev/shm/PROJECT-win/keep/LABEL
HARNESS=old  for a binary with the harness of base-m13, which knows only the 16 old slots
Everything else goes to the program. match is True only if the program ended well, every receipt and every bank hash equals the recorded one and
(old window) all files with the written accounts are those of the lab, (other windows) those of the stock arm, once log/state-WINDOW.json exists."""
import sys,os,json,hashlib,subprocess as sp,time,shutil,resource
from pathlib import Path as P
S=P(__file__).resolve().parent;NAME=S.name;W=P("/dev/shm/PROJECT-"+NAME);L=S/"log"
WINDOWS=P("/PROJECT/windows")
A=P("/OLD-PROJECT/slot-archive/c226-bank") # only for HARNESS=old
AUDIT=("RS_AUDIT","RS_LOGLIMIT","RS_GO_ON")
def h(p):return hashlib.sha256(p.read_bytes()).hexdigest()
def binsha(b,seen={}):
 k=(str(b),os.stat(b).st_mtime_ns)
 if k not in seen:seen[k]=h(P(b))
 return seen[k]
def window(d):
 """folder of a window from its name or path"""
 d=P(d);return d if d.is_absolute() else WINDOWS/d
def sizes(d):
 j=json.loads((d/"harness/window.json").read_text());return j["count"],j["totals"]
def key(b,env,win):
 """what an audit is good for: this binary with these switches on this window"""
 e=sorted((k,v if not k.startswith(("RS_KIND","RS_SPLIT")) else h(P(v))[:16]) for k,v in env.items() if k not in AUDIT and k.startswith(("RS","PARALLEL")))
 return hashlib.sha256(json.dumps([binsha(b),e,h(win/"harness/window.json")]).encode()).hexdigest()[:24]
def audits():
 f=L/"audits.jsonl";return {json.loads(l)["key"]:json.loads(l) for l in f.read_text().splitlines()} if f.exists() else {}
def busy(cpu):
 """seconds that all processors, and this one alone, have worked since the start of Linux (/proc/stat, 100 ticks a second)"""
 r={l.split()[0]:[int(x) for x in l.split()[1:9]] for l in open("/proc/stat") if l.startswith("cpu")};f=lambda v:(v[0]+v[1]+v[2]+v[5]+v[6]+v[7])/100
 return f(r["cpu"]),f(r["cpu%s"%cpu])
def mine():r=resource.getrusage(resource.RUSAGE_CHILDREN);return r.ru_utime+r.ru_stime
def launch(binary,label,cpu,env_extra={},prefix=[],keep=False,win=None,old=False,gate=None):
 win=window(win or os.environ.get("WINDOW") or "old16");tmp=W/"runs"/f"{label}-{os.getpid()}-{time.time_ns()%10**9}";name="run001"
 cwd=tmp/"slot-archive"/"c118-schedule" if old else tmp;out=cwd/name;out.mkdir(parents=True,mode=0o700)
 for n in ["mainnet-genesis-cert.json","mainnet-rank-map-1064.json"]:(cwd/n).symlink_to(S/"chain"/n)
 if old:
  for n in ["mainnet-rank-map-1118.json","source.json","seed.json","roots.bin"]:(cwd/n).symlink_to(A/n)
  for n in ["../c77-study","../c88-state","../holdout312-state","../holdout314-state","../holdout316-state","../rewardstate.jsonl","../votes.jsonl","../parent-sysvars.jsonl","../../full-replay-audit","../../slot-dependencies"]+["../holdout%d-ledger"%s for s in range(304,317,2)]:(cwd/n).symlink_to((A/n).resolve(strict=True))
 scratch=tmp/"temp";scratch.mkdir()
 env=dict(PATH="/usr/bin:/bin",LC_ALL="C",TMPDIR=str(scratch),HOME=str(scratch),RAYON_NUM_THREADS="2",SOLANA_RAYON_THREADS="2",PARENT_PREFILL="1",C87_CPU=str(cpu),PARALLEL_LOAD="6")|env_extra
 env={k:v for k,v in env.items() if v!=""} # KEY= removes a variable (PARALLEL_LOAD= : serial prefill)
 if not old:env["RS_WINDOW"]=str(win)
 if gate and not old:env["RS_GATE"]=gate # alt.py opens it
 load=os.getloadavg()[0]
 with (out/"stderr").open("xb") as err,(out/"result").open("xb") as res:
  tell=lambda:(time.clock_gettime_ns(4),time.clock_gettime_ns(1));b0,m0=busy(cpu),mine();a=tell() # CLOCK_MONOTONIC_RAW is true time, CLOCK_MONOTONIC is what the time service makes of it
  rc=sp.run(["prlimit","--core=1:1"]+prefix+["taskset","-c",os.environ.get("RS_CPUS","14,16,18,20,22,24"),str(binary),name],env=env,cwd=cwd,stdout=res,stderr=err).returncode
  b=tell();el=b[0]-a[0];rate=(b[1]-a[1])/el;b1,m1=busy(cpu),mine()
 foreign=(b1[0]-b0[0]-(m1-m0))/(el/1e9) # how many processors, on average, worked for somebody else while this run lasted
 text=(out/"stderr").read_text(errors="replace").splitlines();N,totals=sizes(win);z=dict(label=label,cpu=int(cpu),window=win.name,harness="old" if old else "new",rc=rc,match=False,process_ms=el/1e6,instant_rate=round(rate,4),load=load,foreign=round(foreign,2),rss_mb=resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss//1024)
 one=lambda w:next((json.loads(l[len(w)+1:]) for l in text if l.startswith(w+" ")),None)
 m,c,sg,j,sl,ck=one("METRIC") or {},one("CEIL") or {},one("SIGT"),one("JUDGE"),one("SLOTS"),one("CLOCK")
 fix=1 if ck else 1/rate # the old harness and binaries before the CLOCK line measured with the bent clock
 z.update({k[:-3]+"_ms":m[k]/1e6*fix for k in ("init_ns","prefill_ns","window_ns","tx_ns") if k in m});z.update(faults=m.get("faults"),kernel_ms=m.get("kernel_ns",0)/1e6,reserve=[m.get("reserve_mb"),m.get("reserve_left_mb")],cache=m.get("cache_inside"),ceil=c,sigt=sg,judge=j)
 ghz=ck["tsc_ghz"] if ck else c["tsc_ghz"]*rate if c else None;z["ghz"]=ghz
 if c:z["vm_ms"]=c["vm_ms"]*c["tsc_ghz"]/ghz
 if sg and ghz and m:z["sig_ms"]=sg["cycles"]/(ghz*1e6);z["txnosig_ms"]=z["tx_ms"]-z["sig_ms"]
 if sl and ghz:
  z["slots"]=[dict(slot=x["slot"],n=x["n"],units=x["units"],tx=round(x["ns"]*fix/1e6,4),nosig=round(x["ns"]*fix/1e6-x["sig"]/(ghz*1e6),4),vm=round(x["vm"]/(ghz*1e6),4),faults=x["faults"],kernel=round(x["kernel_ns"]/1e6,3),off=round((x["ns"]-x["cpu_ns"])/1e6,3) if "cpu_ns" in x else None,others=round(x["others_ns"]/1e6,3) if "cpu_ns" in x else None) for x in sl]
  if "cpu_ns" in sl[0]:z["clock_off_ms"]=sum(x["ns"]-x["cpu_ns"] for x in sl)/1e6;z["clock_others_ms"]=sum(x["others_ns"] for x in sl)/1e6 # inside the clock: time in which the thread did not run; work of other threads of the program
  z["clock_faults"]=sum(x["faults"] for x in sl);z["clock_kernel_ms"]=sum(x["kernel_ns"] for x in sl)/1e6
 # ---- the verdict
 nat=[l for l in text if l.startswith("NATIVE ")];files={p.name:h(p) for p in out.iterdir() if p.name not in ("stderr","result","times.csv") and p.name!="receipts"};bad=[]
 if win.name=="old16":
  r=json.loads((L/"ref.json").read_text());want=dict(r["files"])
  if env_extra.get("RS_TIGHT"):want={n:d for n,d in want.items() if not n.startswith("receipts")}
  else:files["receipts"]=h(out/"receipts") if (out/"receipts").exists() else None
  bad=[n for n,d in want.items() if files.get(n)!=d];z["state"]="lab, %d files"%len(want)
  if r.get("native") and [l for l in r["native"] if l.startswith("NATIVE ")]!=nat:bad.append("NATIVE lines")
 else:
  f=L/("state-%s.json"%win.name)
  if f.exists():want=json.loads(f.read_text());bad=[n for n,d in want.items() if files.get(n)!=d];z["state"]="stock, %d files"%len(want)
  else:z["state"]="no reference yet"
 hashes=len(nat)==N and all(json.loads(l[7:])["match"] for l in nat)
 judged=old or bool(j) and j["mismatches"]==0 and [j["transactions"],j["failed"]]==totals and j["bank_hashes"]==N
 z["bad"]=bad[:8];z["match"]=rc==0 and hashes and judged and not bad
 differ=[l for l in text if l.startswith("DIFFER ")]
 if differ:z["differ"]=[l[:700] for l in differ[:12]];z["differ_n"]=len(differ)
 for w in ("WINDOW","PROGRAMS","FEATURES","STATE","VOTES","SPOILED"):
  q=[l for l in text if l.startswith(w+" ")]
  if q:z["line_"+w.lower()]=q[0][len(w)+1:][:600]
 q=[l[:200] for l in text if l.startswith("SHAPE")]
 if q:z["shape_lines"]=q[:40]
 if rc:z["err"]=[l[:900] for l in text if l.startswith("CRASH") or "panicked" in l][:6]+[l[:400] for i,l in enumerate(text) if i and "panicked" in text[i-1]][:4] or text[-3:]
 if not old:
  k=key(binary,env_extra,win);z["key"]=k
  if j and j["audit"] and z["match"]:
   with (L/"audits.jsonl").open("a") as f:f.write(json.dumps(dict(key=k,label=label,binary=str(binary),sha=binsha(binary),window=win.name,env=env_extra,judge=j,t=time.time()))+"\n")
  z["audited"]=k in audits()
 if keep:shutil.copytree(out,W/"keep"/label,dirs_exist_ok=True)
 for f in tmp.glob("temp/*"):
  if f.is_file() and f.name.startswith("rsprof"):
   (W/"prof").mkdir(exist_ok=True);shutil.move(str(f),W/"prof"/(label+"."+f.name))
 shutil.rmtree(tmp)
 with (L/"runs.jsonl").open("a") as f:f.write(json.dumps(z)+"\n")
 return z|dict(files=files)
if __name__=="__main__":
 b,l,c=sys.argv[1:4]
 kv=dict(x.split("=",1) for x in sys.argv[4:])
 z=launch(b,l,c,win=kv.pop("WINDOW",None),old=kv.pop("HARNESS",None)=="old",keep=kv.pop("KEEP",None)=="1",gate=kv.pop("GATE",None),env_extra=kv)
 files=z.pop("files")
 if kv.get("RS_REFERENCE")=="1" and z["match"]:(L/("state-%s.json"%z["window"])).write_text(json.dumps(files))
 print(json.dumps(z))
