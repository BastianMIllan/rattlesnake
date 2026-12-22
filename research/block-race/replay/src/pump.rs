//! Offline signed-slot diagnostic. All PumpSwap invocations run through this
//! path once enabled. No receipt, historical status or child list is consulted.
use std::{
    cell::RefCell, error::Error, fs, io::{BufReader,Read,Write}, path::{Path,PathBuf},
    process::{Child,ChildStderr,ChildStdin,Command,Stdio},
    sync::{OnceLock,atomic::{AtomicU64,Ordering::Relaxed}}
};
use solana_program_runtime::{invoke_context::InvokeContext,serialization::serialize_parameters,stable_log,solana_sbpf::vm::ContextObject};
use solana_pubkey::Pubkey;
use solana_runtime::bank::Bank;
use solana_instruction_error::InstructionError;
use solana_svm_log_collector::ic_logger_msg;
use sha2::{Digest,Sha256};
use super::cpi_native;
#[path="bank_image.rs"] mod bank_image;
use bank_image::BankImage;
#[path="marker.rs"] mod marker;
#[path="ranges.rs"] mod ranges;
#[path="guard.rs"] mod guard;
static NARROW:AtomicU64=AtomicU64::new(0);
static WHOLE:AtomicU64=AtomicU64::new(0);
static FINAL:AtomicU64=AtomicU64::new(0);
static BYTES:AtomicU64=AtomicU64::new(0);
const C67:&str="3b932488d0ee48bb5e857c4bc7b440cf211cdd3cca378b3cd50154dac9abef47";
#[path="bulk.rs"] mod bulk;

pub const ID:Pubkey=Pubkey::from_str_const("pAMMBay6oceH9fJKBRHGP5D4bD4sWpmSwMn52FMfXEA");
const IMAGE:Pubkey=Pubkey::from_str_const("6naEzKeUuFh1Jeeu51NXQgr5qkXgXtc9WKNct4xynVJc");
const HASH:&str="f805e0e4f4af4113e4b131b845de63d4c3562c0c7dc26a7d92b1717253e2f47e";
const RUNNER:&str="48dc9891939cc84fce1afc5c70ea79b5a4e15deea0ce6e2b2b906bd9354b333d";
type R<T> = Result<T,Box<dyn Error>>;
use std::borrow::Cow;
type Regions<'a>=Vec<(u64,bool,Cow<'a,[u8]>)>;
static ECHO_COUNT:AtomicU64=AtomicU64::new(0);
static ECHO_BYTES:AtomicU64=AtomicU64::new(0);
static BORROWED_BYTES:AtomicU64=AtomicU64::new(0);
// Retain only the immutable input. Each bank still validates every program
// byte plus the usual owner, image ID, version and deployment-slot checks.
struct Binding { selected:bool, borrow:bool, native_counts:bool, ro_audit:bool, window:u8,force:bool, direct107:bool, inline_touch:bool, touch:bool, bulk:bool, compact:Option<BankImage>, echo:bool, nesting:bool, pinned: Option<Vec<u8>>, reuse_abort:bool, runner:PathBuf, image:PathBuf, verbose:bool, sparse:bool, audit:bool }
static BIND:OnceLock<Binding>=OnceLock::new();
static CALLS:AtomicU64=AtomicU64::new(0);
static CPIS:AtomicU64=AtomicU64::new(0);
static FAILED:AtomicU64=AtomicU64::new(0);
static EXIT_ERRORS:AtomicU64=AtomicU64::new(0);
static LAUNCHES:AtomicU64=AtomicU64::new(0);
static ADDRESSES:AtomicU64=AtomicU64::new(0);
thread_local! {
    // A checked-out process cannot be reused by its own nested invocation.
    static IDLE:RefCell<Vec<Engine>>=RefCell::new(Vec::new());
}
fn sha(p:&Path)->String {format!("{:x}",Sha256::digest(fs::read(p).unwrap()))}
pub fn bind(bank:&Bank) {
    use solana_account::ReadableAccount;
    let Some(path)=std::env::var_os("PUMP_ENGINE")else{return};
    let program=bank.get_account(&ID).expect("program");
    let bytes=bank.get_account(&IMAGE).expect("programdata");
    assert!(program.executable() && *program.owner()==solana_sdk_ids::bpf_loader_upgradeable::id());
    assert!(program.owner()==bytes.owner() && !bytes.executable());
    assert_eq!(program.data()[..4],2u32.to_le_bytes());
    assert_eq!(&program.data()[4..],IMAGE.as_ref());
    assert_eq!(bytes.data()[..4],3u32.to_le_bytes());
    assert!(u64::from_le_bytes(bytes.data()[4..12].try_into().unwrap())<bank.slot());
    let pin=std::env::var("PUMP_PIN_IMAGE").as_deref()==Ok("1");
    let use_bank=std::env::var("PUMP_BANK_FILE").as_deref()==Ok("1");
    assert!(!use_bank || !pin);
    let inline_touch=match std::env::var("PUMP_INLINE_TOUCH"){
        Err(std::env::VarError::NotPresent)=>false,Ok(v) if v=="0"=>false,Ok(v) if v=="1"=>true,
        _=>panic!("unknown write observer"),
    };
    let touch=match std::env::var("PUMP_TOUCH") {
        Err(std::env::VarError::NotPresent)=>false, Ok(x) if x=="0"=>false, Ok(x) if x=="1"=>true,
        _=>panic!("invalid touch marker control"),
    };
    let bulk=match std::env::var("PUMP_BULK"){
        Err(std::env::VarError::NotPresent)=>false,
        Ok(ref x) if x=="1"=>true,
        Ok(ref x) if x=="0"=>false,
        _=>panic!("invalid PUMP_BULK"),
    };
    if !pin && !use_bank {assert_eq!(format!("{:x}",Sha256::digest(&bytes.data()[45..])),HASH);}
    let direct107=match std::env::var("PUMP_INPUT107"){
        Ok(v) if v=="1"=>true,Ok(v) if v=="0"=>false,
        Err(std::env::VarError::NotPresent)=>false,_=>panic!("invalid PUMP_INPUT107"),
    };
    let cfg=BIND.get_or_init(||{
        let runner=PathBuf::from(path);
        let compact=use_bank.then(|| BankImage::open(&bytes.data()[45..]).expect("authenticated bank image"));
        let image=compact.as_ref().map_or_else(||PathBuf::from(std::env::var_os("PUMP_IMAGE").unwrap()),|b|b.path.clone());
        let h=sha(&runner);
        let c60=h==bulk::RUNNER;
        let worker70=h=="2eb772ca6072e612aa351c2ce59f3e52beed07861e2162d31b29b7a69d19f684";
        assert_eq!(inline_touch,worker70);
        if worker70 {assert!(touch && bulk && !pin && use_bank);}
        let worker107=h=="041434e2422ee17ab941a3ef961279603c90b8498fd2d6fd1a980875f38b4c5d";
        // The launcher independently pins F (C163) or G (C168).
        // No candidate-specific settings are inherited by C or D.
        let c163=match std::env::var("C163_EXEC_HASH"){
            Err(std::env::VarError::NotPresent)=>false,
            Ok(pin)=>{assert_eq!(h,pin);true},
            _=>panic!("malformed candidate pin"),
        };
        let c168=match std::env::var("C168_EXEC_HASH"){
            Err(std::env::VarError::NotPresent)=>false,
            Ok(pin)=>{assert_eq!(h,pin);true},
            _=>panic!("malformed native candidate pin"),
        };
        assert!(!(c163 && c168));
        if c163 {assert_eq!(h,"d84c4005eb68c660317ccfbf8645f184ea06165d2173fd26beca8a4b15e3abe0");}
        let worker91=c163||c168||h=="07a85ab2b1d2ab140348b8c8db7e1254aed087c0204745e456c7da37bbcac499"||h=="7fd9e7907305191a8ad7674e4d211e01185731adf8c9ec75f6200a0cdb1834f2";
        let using=match std::env::var("PUMP_WINDOW"){
            Ok(ref s)if s=="1"=>true,
            Ok(ref s)if s=="0"=>false,
            Err(std::env::VarError::NotPresent)=>false,
            _=>panic!("unknown C91 control"),
        };
        let yes=|name:&str|match std::env::var(name){
            Err(std::env::VarError::NotPresent)=>false,
            Ok(ref s)if s=="1"=>true,Ok(ref s)if s=="0"=>false,
            _=>panic!("unexpected control"),
        };
        let audit=yes("PUMP_AUDIT");
        let force=yes("PUMP_FULL_STK");
        assert!(!using || (worker91 && bulk && touch && use_bank && !pin && !inline_touch && std::env::var("PUMP_DELTA").as_deref()==Ok("1")));
        assert!(!force || (using && audit));
        let window=if using {if audit{2}else{1}}else{0};
        if direct107 {assert!((worker107 || worker91) && touch && bulk && use_bank && !pin && !inline_touch);}
        assert!(!worker91 || direct107);
        assert!(!using || (direct107 && yes("PUMP_ECHO") && yes("PUMP_NEST")));
        let worker69=worker91||worker107||worker70||h=="56be584d154a343e373c4d5a3cd5c628f006e37e4cd01c7f1265f6d3403c332f"||h=="1bfcca83b3e9f2e349527af9a21b881b5b3ac06d5b92b49340cead4f2ffac394";
        let worker67=h==C67;
        assert!(touch && !pin && use_bank && (worker69 || worker67) && (!bulk || worker69));
        assert!(touch);
        if bulk {assert!(worker69 && use_bank && !pin,"unverified bulk worker configuration");}
        if use_bank && !c60 && !worker67 && !worker69 {assert_eq!(h,"9b8f5a08afbefb309d15cf2bfd9b56ba37189df9c2d56b1d59de57121f3715d2");}
        let supports_reentry=worker69||worker67||c60||h=="9b8f5a08afbefb309d15cf2bfd9b56ba37189df9c2d56b1d59de57121f3715d2"||h=="9b2f9a69bf3b855709b88779be2a7c31da758c6f40748244a9b0e361b9979318";
        let nesting=std::env::var("PUMP_NEST").as_deref()==Ok("1");
        assert!(!nesting || supports_reentry && std::env::var("PUMP_RECYCLE").as_deref()==Ok("1"));
        assert!(supports_reentry||h==RUNNER||h=="39166f49fdd276da55be5c7e46280a887c7bc3d903b0dfb2f2dd1af90b3bf33b"||h=="cca99110c8a46b0ff5834e403d2efacc920a685135598b3ff26a15a7d5c736c5");
        let pinned=if pin {
            let data=fs::read(&image).expect("pump image");
            assert_eq!(format!("{:x}",Sha256::digest(&data)),HASH);
            Some(data)
        } else {if !use_bank {assert_eq!(sha(&image),HASH);} None};
        if c163 || c168 {
            assert!(using && direct107 && audit==cfg!(save_observer));
        }
        let borrow=match std::env::var("C169_BORROW"){
             Err(std::env::VarError::NotPresent)=>false,
             Ok(v) if v=="1"=>true,
             _=>panic!("invalid borrow mode"),
        };
        let selected=yes("C175_SELECTED");
        if selected { assert!(c168 && using && direct107 && h=="2200ce326362532cdc837eb956ae01f6bae378d3d1f32afbd956ba62d765310a"); }
        if borrow {assert!(selected && direct107 && std::env::var("PUMP_ECHO").as_deref()==Ok("1"));}
        Binding{selected,borrow,native_counts:c168 && audit,ro_audit:(c163||c168) && audit,window,force,direct107,inline_touch,touch,bulk,compact,echo:std::env::var("PUMP_ECHO").as_deref()==Ok("1"),nesting,pinned,reuse_abort:std::env::var("PUMP_RECYCLE").as_deref()==Ok("1"),runner,image,verbose:std::env::var_os("PUMP_TRACE").is_some(),
            sparse:std::env::var("PUMP_DELTA").as_deref()==Ok("1"),
            audit:std::env::var("PUMP_AUDIT").as_deref()==Ok("1")}
    });
    assert_eq!(cfg.pinned.is_some(),pin);
    assert_eq!(cfg.bulk,bulk);
    assert_eq!(cfg.direct107,direct107);
    assert_eq!(cfg.touch,touch);
    assert_eq!(cfg.inline_touch,inline_touch);
    assert_eq!(cfg.compact.is_some(),use_bank);
    if let Some(b)=&cfg.compact {
        b.verify(&bytes.data()[45..]).expect("unchanged complete bank image");
        if cfg.audit { eprintln!("C52 VERIFIED {}",bank.slot()); }
    }
    if let Some(pin)=&cfg.pinned {
        check_image(pin,bytes.data().get(45..).expect("programdata header")).expect("program bytes changed");
    }
    assert_eq!(cfg.runner.as_os_str(),std::env::var_os("PUMP_ENGINE").unwrap());
}
pub fn enabled()->bool{BIND.get().is_some()}
pub fn counts()->[u64;6]{[&CALLS,&CPIS,&FAILED,&EXIT_ERRORS,&LAUNCHES,&ADDRESSES].map(|n|n.load(Relaxed))}
pub fn finish(){
    if enabled(){
        assert!(PAUSED.with(|s|s.borrow().is_empty()));
        let mut idle=IDLE.with(|x|x.take());
        while let Some(mut worker)=idle.pop(){worker.finish().unwrap()}
        if let Some(b)=&BIND.get().unwrap().compact {b.finish();}
        if BIND.get().unwrap().audit {
            if BIND.get().unwrap().selected { cpi_native::report175(); }
            eprintln!("C169_ECHO {} {} {}",ECHO_COUNT.load(Relaxed),ECHO_BYTES.load(Relaxed),BORROWED_BYTES.load(Relaxed));
        }
        eprintln!("C91 {} {} {} {} {}",BIND.get().unwrap().window,NARROW.load(Relaxed),WHOLE.load(Relaxed),FINAL.load(Relaxed),BYTES.load(Relaxed));
    }
}
fn read_n<const N:usize>(stream:&mut impl Read)->R<[u8;N]>{let mut b=[0;N];stream.read_exact(&mut b)?;Ok(b)}
fn get(stream:&mut impl Read)->R<u64>{Ok(u64::from_le_bytes(read_n(stream)?))}
fn blob(stream:&mut impl Read,limit:usize)->R<Vec<u8>>{
    let n=usize::try_from(get(stream)?)?;
    if n>limit{return Err("transport length".into())}
    let mut data=vec![0;n];stream.read_exact(&mut data)?;Ok(data)
}
fn put(buf:&mut Vec<u8>,v:u64){buf.extend_from_slice(&v.to_le_bytes())}
// Only private stack and heap carry a short representation. Decode the
// exact original extent before Agave builds its checked memory mapping.
fn private_region(stream:&mut impl Read,idx:usize,flags:u64,addr:u64,heap:usize)->R<(Vec<u8>,usize)>{
    if flags!=3||idx>1{return Err("invalid short region tag".into())}
    let n=get(stream)?;
    let (address,length)=if idx==0 {(0x200000000u64,262144u64)} else {(0x300000000u64,heap as u64)};
    if addr!=address || n!=length || n>262144 || n<32768 {return Err("wrong private region".into())}
    let sent=get(stream)?;
    if sent>=n || (n-sent)%16384!=0{return Err("invalid omitted extent".into())}
    let mut data=vec![0u8;n as usize];
    stream.read_exact(&mut data[..sent as usize])?;
    Ok((data, sent as usize))
}
// Wire flags 4 and 5 reference a complete data region in the immutable
// original input of this particular invocation. Offsets come from the host
// serializer, never from guest-mutated headers or a prior transaction.
// The live Agave checks on account permissions and current sizes still apply.
fn echo_region<'a>(stream:&mut impl Read, idx:usize, flags:u64, addr:u64,
               raw:&'a [u8], spans:&[(usize,usize)]) -> R<(u64,&'a [u8])> {
    if idx<3 || idx%2==0 || !matches!(flags,4 | 5) {return Err("invalid echoed region".into())}
    let &(off,n)=spans.get((idx-3)/2).ok_or("missing original account")?;
    let expected=if BIND.get().is_some_and(|cfg|cfg.direct107) {
        codec107::guest(off,(idx-3)/2)?
    }else{0x400000000u64.checked_add(off as u64).ok_or("address overflow")?};
    if !(1024..=16<<20).contains(&n) || get(stream)?!=n as u64 ||
       addr!=expected {
        return Err("invalid original account extent".into())
    }
    let end=off.checked_add(n).ok_or("account range overflow")?;
    let data=raw.get(off..end).ok_or("short original input")?;
    Ok((flags-4,data))
}
fn check_image(pinned:&[u8],bank:&[u8])->R<()> {
    if pinned.is_empty() || pinned!=bank {return Err("wrong bank program".into())}
    Ok(())
}
// An acknowledged guest abort ends just this call. Any I/O or framing error
// leaves the engine unusable. Preserve the original Agave error verbatim.
enum Complete { Exit(u64), Aborted(Box<dyn Error>) }
fn end_abort(src:&mut impl Read,err:Box<dyn Error>)->R<Complete>{
    if read_n::<4>(src)?!=*b"ABRT"{return Err("missing abort acknowledgement".into())}
    Ok(Complete::Aborted(err))
}
struct Engine {
    proc:Child, input:ChildStdin, output:bulk::Output<BufReader<ChildStderr>>,
    ro_start:u64,ro:std::sync::Arc<Vec<u8>>, finished:bool
}
impl Drop for Engine{
    fn drop(&mut self){if !self.finished {let _=self.proc.kill();let _=self.proc.wait();}}
}
impl Engine{
    fn start(cfg:&Binding)->R<Self>{
        let (file,stdout)=bulk::handles(cfg.bulk)?;
        let mut command=Command::new(&cfg.runner);
        command
            .args(["exec"]).arg(&cfg.image).arg("/dev/null")
            .env_clear().env("MAINNET","1").env("BANK_CPI","1").env("BANK_ECHO",if cfg.echo{"1"}else{"0"}).env("HOST_ADDRESS_CACHE","1")
            .env("BANK_WINDOW_1",cfg.window.to_string())
            .env("BANK_INLINE_TOUCH",if cfg.inline_touch{"1"}else{"0"})
            .env("BANK_TOUCH",if cfg.touch{"1"}else{"0"})
            .env("BANK_COMPACT_INPUT",if cfg.direct107{"1"}else{"0"})
            .env("BANK_BULK_1",if cfg.bulk{"1"}else{"0"})
            .stdin(Stdio::piped()).stdout(stdout).stderr(Stdio::piped());
        if cfg.ro_audit {
            command.env("BANK_RO_AUDIT","1");
        }
        if cfg.native_counts {
            assert!(cfg.ro_audit && cfg.audit && cfg!(save_observer));
            command.env("BANK_NATIVE_COUNTS","1");
        }
        let mut proc=command.spawn()?;
        let input=proc.stdin.take().unwrap();
        let output=bulk::Output::new(BufReader::new(proc.stderr.take().unwrap()),file,cfg.audit);
        let mut engine=Self{proc,input,output,ro_start:0,ro:std::sync::Arc::new(vec![]),finished:false};
        assert_eq!(read_n::<4>(&mut engine.output)?,*b"ROP1");
        engine.ro_start=get(&mut engine.output)?;
        engine.ro=std::sync::Arc::new(blob(&mut engine.output,16<<20)?);
        engine.output.end()?;
        assert_eq!(engine.ro_start,0x100000000);
        if cfg.audit {
            assert_eq!(format!("{:x}",Sha256::digest(engine.ro.as_slice())),"a7f21a72bf914d92b41416cc8632611bf67e2ffb0255b3d60454953392f713c1");
        }
        LAUNCHES.fetch_add(1,Relaxed);
        Ok(engine)
    }
    fn finish(&mut self)->R<()>{
        bulk::sending(BIND.get().unwrap().audit,&[&[0u8;24]]);
        self.input.write_all(&[0u8;24])?;
        assert_eq!(read_n::<4>(&mut self.output)?,*b"DONE");
        self.output.end()?;
        if BIND.get().unwrap().native_counts {
            let [hits1,steps1,hits2,steps2]=self.output.native_counts()?;
            eprintln!("C168_COUNTS {hits1} {steps1} {hits2} {steps2}");
        }
        let mut byte=[0u8;1];assert_eq!(self.output.read(&mut byte)?,0);
        assert!(self.proc.wait()?.success());
        self.output.close()?;
        self.finished=true;Ok(())
    }
    fn address(&mut self,create:bool)->R<()>{
        let n=read_n::<1>(&mut self.output)?[0];
        if n>16||(!create&&n>15){return Err("invalid seed count".into())}
        let program=Pubkey::new_from_array(read_n(&mut self.output)?);
        let mut seeds=Vec::new();
        for _ in 0..n {
            let len=read_n::<1>(&mut self.output)?[0]as usize;
            if len>32{return Err("invalid seed length".into())}
            let mut v=vec![0;len];self.output.read_exact(&mut v)?;seeds.push(v);
        }
        let refs=seeds.iter().map(|s|s.as_slice()).collect::<Vec<_>>();
        let mut out=[0u8;33];
        if create {
            match Pubkey::create_program_address(&refs,&program){
                Ok(address)=>out[1..].copy_from_slice(address.as_ref()),
                Err(_)=>out[0]=1
            }
        }else{
            let (address,bump)=Pubkey::try_find_program_address(&refs,&program).ok_or("PDA search failed")?;
            if bump==0{return Err("invalid bump".into())}
            out[0]=bump;out[1..].copy_from_slice(address.as_ref());
        }
        self.output.end()?;
        bulk::sending(BIND.get().unwrap().audit,&[&out]);
        ADDRESSES.fetch_add(1,Relaxed);self.input.write_all(&out)?;Ok(())
    }

    fn payload<'a>(&mut self,ctx:&InvokeContext,raw:&'a [u8],spans:&[(usize,usize)],markers:&mut [bool;515],touch:bool,view:&mut ranges::View,window:u8)->R<Regions<'a>>{
        let policy=BIND.get().unwrap();
        let n=get(&mut self.output)?;
        if n>1024{return Err("log count".into())}
        let log=ctx.get_log_collector();
        for _ in 0..n{
            let line=String::from_utf8(blob(&mut self.output,10000)?)?;
            ic_logger_msg!(log,"{}",line);
        }
        let nr=get(&mut self.output)?;
        if !(3..=515).contains(&nr){return Err("region count".into())}
        let mut regs=Vec::with_capacity(nr as usize);
        let mut end=0u64;
        let mut size=0usize;
        let mut sent_total=0usize;
        for i in 0..nr{
            let start=get(&mut self.output)?;
            let (flags,wrote)=marker::decode(get(&mut self.output)?,i as usize,touch)?;
            markers[i as usize]=wrote;
            if flags==9 {
                if window==0 || wrote || view.audit!=(window==2) || start<end{return Err("unauthorized projection".into())}
                let (addr,cap,data)=view.take(&mut self.output,i as usize,start,ctx.get_compute_budget().heap_size as usize)?;
                size+=cap;
                sent_total+=data.len();
                end=start.checked_add(cap as u64).ok_or("projected address overflow")?;
                regs.push((addr,true,Cow::Owned(data)));
                continue;
            }
            if window>0 && view.terminal && i<2{return Err("missing private descriptor".into())}
            let (flags,data)=if flags==4 || flags==5 {
                let (permit,src)=echo_region(&mut self.output,i as usize,flags,start,raw,spans)?;
                // Borrow only the original immutable invocation-owned payload.
                let part=if policy.borrow {Cow::Borrowed(src)} else {Cow::Owned(src.to_vec())};
                if policy.audit {
                    assert_eq!(part.as_ref(),src);
                    ECHO_COUNT.fetch_add(1,Relaxed);
                    ECHO_BYTES.fetch_add(src.len() as u64,Relaxed);
                    if let Cow::Borrowed(p)=&part {
                        assert!(std::ptr::eq(*p,src));
                        BORROWED_BYTES.fetch_add(p.len() as u64,Relaxed);
                    }
                }
                (permit,part)
            } else if flags>1 {
                let (data,sent)=private_region(&mut self.output,i as usize,flags,start,ctx.get_compute_budget().heap_size as usize)?;
                sent_total+=sent;
                (1,Cow::Owned(data))
            } else {
                let data=blob(&mut self.output,16<<20)?;
                sent_total+=data.len();
                (flags,Cow::Owned(data))
            };
            if wrote && data.is_empty(){return Err("empty data region marked written".into())}
            size+=data.len();
            if size>(64<<20)||start<end||flags>1{return Err("invalid region".into())}
            end=start.checked_add(data.len()as u64).ok_or("region overflow")?;
            if (i==0 && (start!=0x200000000||data.len()!=262144||flags!=1))||
               (i==1 && (start!=0x300000000||data.len()!=ctx.get_compute_budget().heap_size as usize||flags!=1))||
               (i==2 && start!=0x400000000){return Err("invalid address map".into())}
            regs.push((start,flags==1,data));
        }
        if BIND.get().unwrap().audit{
            eprintln!("PREFIX {size} {sent_total}");
            let mut check=Sha256::new();
            for (i,(a,wr,part)) in regs.iter().enumerate() {
                let (addr,d)=view.original(i).unwrap_or((*a,part.as_ref()));
                check.update(addr.to_le_bytes());check.update([*wr as u8]);check.update(d.len().to_le_bytes());check.update(d);
            }
            eprintln!("FULL52 {:x}",check.finalize());
        }
        Ok(regs)
    }
}
// Only an active CPI in this thread can lend its worker. There are no
// pointers to a paused stack frame in the registry. Taking the owned engine
// removes it from the parent until the complete child protocol has returned.
thread_local! {
    static PAUSED: RefCell<Vec<Option<Engine>>> = const { RefCell::new(Vec::new()) };
}
struct Pause(bool);
impl Pause {
    fn new(slot:&mut Option<Engine>) -> Self {
        PAUSED.with(|s| s.borrow_mut().push(Some(slot.take().expect("live parent"))));
        Pause(true)
    }
    fn resume(mut self) -> R<Engine> {
        self.0=false;
        PAUSED.with(|s|s.borrow_mut().pop().flatten()).ok_or_else(||"nested transport failure".into())
    }
}
impl Drop for Pause {
    fn drop(&mut self){
        if self.0 { PAUSED.with(|s|{s.borrow_mut().pop();}); }
    }
}
struct Lease { engine:Option<Engine>, nested:bool }
impl std::ops::Deref for Lease {
    type Target=Engine;
    fn deref(&self)->&Engine {self.engine.as_ref().expect("borrowed only while running")}
}
impl std::ops::DerefMut for Lease {
    fn deref_mut(&mut self)->&mut Engine {self.engine.as_mut().expect("borrowed only while running")}
}
impl Lease {
    fn acquire(cfg:&Binding)->R<Self>{
        if cfg.nesting {
            let parent=PAUSED.with(|s|s.borrow_mut().last_mut().and_then(Option::take));
            if let Some(engine)=parent {
                return Ok(Lease{engine:Some(engine),nested:true});
            }
        }
        let worker=match IDLE.with(|pool|pool.borrow_mut().pop()){
            Some(w)=>w,None=>Engine::start(cfg)?,
        };
        Ok(Self{engine:Some(worker),nested:false})
    }
    fn release(mut self){
        let engine=self.engine.take().expect("no completed transport");
        if self.nested{
            PAUSED.with(|s|{
                let mut stack=s.borrow_mut();
                let slot=stack.last_mut().expect("missing parent");
                assert!(slot.is_none());
                *slot=Some(engine);
            });
        } else {
            IDLE.with(|s|s.borrow_mut().push(engine));
        }
    }
    fn execute(&mut self,ctx:&mut InvokeContext,seq:u64,cfg:&Binding)->R<Complete>{
        let heap=ctx.get_compute_budget().heap_size;
        let heap_cost=solana_program_runtime::vm::calculate_heap_cost(heap,ctx.get_execution_cost().heap_cost);
        ctx.consume_checked(heap_cost)?;
        let budget=ctx.get_remaining();
        let (input,spans)=if cfg.direct107 {compact107(ctx)?}else{ordinary107(ctx,cfg.echo)?};
        let cache=ctx.environment_config.sysvar_cache();
        let rent=cache.get_rent()?;
        let clock=cache.get_clock()?;
        let ticket=bulk::ticket(seq)?;
        let mut req=Vec::with_capacity(if cfg.bulk{104}else{input.len()+if self.nested{96}else{88}});
        if self.nested{
            put(&mut req,3);
            if cfg.audit{eprintln!("NEST {seq}");}
        }
        put(&mut req,budget);put(&mut req,heap as u64);put(&mut req,input.len() as u64);
        put(&mut req,rent.lamports_per_byte);
        #[allow(deprecated)]
        {req.extend_from_slice(&rent.exemption_threshold);req.push(rent.burn_percent);}
        req.extend_from_slice(&[0;7]);
        for word in [clock.slot,clock.epoch_start_timestamp as u64,clock.epoch,clock.leader_schedule_epoch,clock.unix_timestamp as u64]{put(&mut req,word)}
        if cfg.direct107{
            if cfg.audit{
                let (raw,full)=ordinary107(ctx,true)?;
                codec107::audit(&input,&spans,&raw,&full)?;
                let mut logical=req.clone();
                let at=if self.nested{24}else{16};
                logical[at..at+8].copy_from_slice(&(raw.len()as u64).to_le_bytes());
                bulk::sending(true,&[&logical,&raw]);
                eprintln!("C107I {seq} {} {} {:x} {:x}",raw.len(),input.len(),Sha256::digest(&raw),Sha256::digest(&input));
            }
            codec107::tag(&mut req,input.len(),self.nested)?;
        }else{bulk::sending(cfg.audit,&[&req,&input]);}
        if cfg.bulk {
            self.output.publish(ticket,&input)?;
            put(&mut req,ticket);
        } else {
            req.extend_from_slice(&input);
        }
        self.input.write_all(&req)?;
        drop(req);
        let mut ord=0u64;
        loop{
            let cmd=self.output.command(ticket)?;
            match &cmd {
                b"PDA1"|b"PDA2"=>{self.address(cmd==*b"PDA2")?;}
                b"FLT1"=>{
                    let used=get(&mut self.output)?;
                    let pc=get(&mut self.output)?;
                    let text=String::from_utf8(blob(&mut self.output,2048)?)?;
                    panic!("unsupported guest exit seq={seq} ordinal={ord} used={used} pc={pc} {text}");
                }
                b"FIN1"|b"CPI1"=>{
                    let used=get(&mut self.output)?;
                    let code=get(&mut self.output)?;
                    let consumed=budget.checked_sub(ctx.get_remaining()).ok_or("remaining meter increased")?;
                    if used>budget||consumed>used{return Err("inconsistent meter".into())}
                    ctx.consume_checked(used-consumed)?;
                    let mut markers=[false;515];
                    if &cmd==b"FIN1"{
                        let mut view=ranges::View::new(true,cfg.audit);
                        let regs=self.payload(ctx,&input,&spans,&mut markers,cfg.touch,&mut view,cfg.window)?;
                        if view.used{FINAL.fetch_add(1,Relaxed);}
                        self.output.end()?;
                        if cfg.verbose{eprintln!("PUMP_FINAL {seq} {ord} {used} {code}");}
                        if code!=0{
                            EXIT_ERRORS.fetch_add(1,Relaxed);
                            return Ok(Complete::Exit(code))
                        }
                        cpi_native::finish(ctx,&regs,&markers,view.used)?;
                        return Ok(Complete::Exit(0))
                    }
                    let mut args=[0u64;5];
                    for arg in &mut args{*arg=get(&mut self.output)?;}
                    let mut view=ranges::View::new(false,cfg.audit);
                    let mut regs=self.payload(ctx,&input,&spans,&mut markers,cfg.touch,&mut view,cfg.window)?;
                    self.output.end()?;
                    let mut narrow=false;
                    let mut picked=None;
                    if view.used{
                        let selected=guard::select(args,self.ro_start,&self.ro,&regs);
                        BYTES.fetch_add(regs[0].2.len()as u64,Relaxed);
                        if selected.is_some() && !cfg.force{
                            if cfg.selected{picked=selected;}
                            narrow=true;
                            NARROW.fetch_add(1,Relaxed);
                        } else {
                            bulk::sending(cfg.audit,&[&4u64.to_le_bytes()]);
                            self.input.write_all(&4u64.to_le_bytes())?;
                            ranges::receive(&mut self.output,&mut regs,&view,[ticket,used,code])?;
                            self.output.end()?;
                            WHOLE.fetch_add(1,Relaxed);
                        }
                    }
                    if cfg.audit && cfg.window>0 {eprintln!("C91VIEW {seq} {ord} {} {} {} {}",view.used,narrow,regs[0].0,regs[0].2.len());}
                    let before=ctx.get_remaining();
                    if cfg.verbose{eprintln!("PUMP_PRE {seq} {ord} {used} {code} {args:?}");}
                    CPIS.fetch_add(1,Relaxed);
                    let mut dirty=[false;515];
                    let original=cfg.audit.then(||regs.clone());
                    let n=regs.len();
                    let result=if cfg.nesting && !self.nested {
                        let start=self.ro_start;
                        let ro=self.ro.clone();
                        let paused=Pause::new(&mut self.engine);
                        let result=cpi_native::invoke(ctx,args,start,ro.as_slice(),&mut regs,&mut dirty[..n],&markers,narrow,picked);
                        self.engine=Some(paused.resume()?);
                        result
                    }else{
                        cpi_native::invoke(ctx,args,self.ro_start,&self.ro,&mut regs,&mut dirty[..n],&markers,narrow,picked)
                    };
                    let charge=before.checked_sub(ctx.get_remaining()).ok_or("child meter increased")?;
                    if cfg.verbose{eprintln!("PUMP_POST {seq} {ord} {charge} {result:?}");}
                    if let Err(err)=result{
                        bulk::sending(cfg.audit,&[&0u64.to_le_bytes()]);
                        self.input.write_all(&0u64.to_le_bytes())?;
                        let completed=end_abort(&mut self.output,err)?;
                        self.output.end()?;
                        FAILED.fetch_add(1,Relaxed);
                        return Ok(completed)
                    }
                    assert_eq!(result.unwrap(),0);
                    let (pid,ret)=ctx.transaction_context.get_return_data();
                    let mut changed=0;
                    let mut total=0;
                    let mut payload=0;
                    for (j,r) in regs.iter().enumerate() {
                        total+=r.2.len();
                        if dirty[j]{changed+=1;payload+=r.2.len();}
                    }
                    // Use the complete form for dense updates. No second invocation.
                    let logical=if narrow {
                        if dirty[0] || !cfg.sparse {return Err("C91 unexpected stack write".into())}
                        total-regs[0].2.len()+ranges::N
                    }else{total};
                    let delta=cfg.sparse && (8+changed*32+payload<regs.len()*24+logical);
                    if narrow && !delta{return Err("C91 needs sparse resumption".into())}
                    let total=logical;
                    let mut answer=Vec::with_capacity(72+ret.len()+if delta{changed*32+payload}else{regs.len()*24+total});
                    put(&mut answer,if delta{2}else{1});put(&mut answer,charge);
                    answer.extend_from_slice(pid.as_ref());put(&mut answer,ret.len()as u64);
                    answer.extend_from_slice(ret);put(&mut answer,regs.len()as u64);
                    if delta{put(&mut answer,changed as u64);}
                    for (j,(a,w,b)) in regs.iter().enumerate(){
                        if delta && !dirty[j]{continue;}
                        if delta{put(&mut answer,(j+1)as u64);}
                        put(&mut answer,*a);put(&mut answer,*w as u64);
                        put(&mut answer,b.len()as u64);answer.extend_from_slice(b);
                    }
                    if let Some(old)=original {
                        for (j,prior) in old.iter().enumerate(){
                            assert_eq!(prior.0,regs[j].0);
                            assert_eq!(dirty[j],prior!=&regs[j]);
                        }
                        verify_wire(&answer,&old,&regs,charge,pid.as_ref(),ret);
                        eprintln!("DELTA {seq} {ord} {delta} {total} {payload} {changed} {} {}",answer.len(),64+ret.len()+regs.len()*24+total);
                    }
                    bulk::sending(cfg.audit,&[&answer]);
                    self.input.write_all(&answer)?;
                    ord+=1;
                }
                x=>panic!("worker protocol {x:?} at seq={seq}, child={ord}"),
            }
        }
    }
}

pub fn invoke(ctx:&mut InvokeContext)->R<u64>{
    let cfg=BIND.get().expect("live binding");
    let seq=CALLS.fetch_add(1,Relaxed);
    let mut worker=Lease::acquire(cfg)?;
    let budget=ctx.get_remaining();
    let completion=worker.execute(ctx,seq,cfg);
    let (result,ready)=match completion {
        Ok(Complete::Exit(code))=>(Ok(code),true),
        Ok(Complete::Aborted(err))=>{
            if cfg.audit {eprintln!("ACK {seq} {}",cfg.reuse_abort);}
            (Err(err),cfg.reuse_abort)
        },
        Err(err)=>(Err(err),false),
    };
    if cfg.verbose{eprintln!("PUMP_END {seq} {} {result:?}",budget-ctx.get_remaining());}
    let log=ctx.get_log_collector();
    let heap=solana_program_runtime::vm::calculate_heap_cost(ctx.get_compute_budget().heap_size,ctx.get_execution_cost().heap_cost);
    ic_logger_msg!(log,"Program {} consumed {} of {} compute units",ID,budget-ctx.get_remaining()-heap,budget);
    let (_,ret)=ctx.transaction_context.get_return_data();
    if !ret.is_empty(){stable_log::program_return(&log,&ID,ret);}
    // Errors leave no process available for a subsequent call unless the
    // original response was completed. Never retry an invocation.
    if ready{worker.release()}
    match result {
        Ok(0)=>Ok(0),
        Ok(code)=>Err(Box::new(InstructionError::from(code))),
        Err(err)=>Err(err)
    }
}

// Audit-only independent decoder. Build the resumed state from the exact
// pre-child snapshot and compare against every byte of the live response.
fn verify_wire(b:&[u8],old:&Regions,new:&Regions,charge:u64,pid:&[u8],ret:&[u8]){
    fn num(b:&mut &[u8])->usize{let (x,left)=b.split_at(8);*b=left;u64::from_le_bytes(x.try_into().unwrap())as usize}
    let mut data=b;
    let flag=num(&mut data);
    assert!(flag==1||flag==2);
    assert_eq!(num(&mut data)as u64,charge);assert_eq!(&data[..32],pid);data=&data[32..];
    assert_eq!(num(&mut data),ret.len());assert_eq!(&data[..ret.len()],ret);data=&data[ret.len()..];
    let n=num(&mut data);assert_eq!(n,old.len());
    let k=if flag==1{n}else{num(&mut data)};assert!(k<=n);
    let mut prior=0;
    let mut image=old.clone();
    for i in 1..=k{
        let j=if flag==1{i}else{num(&mut data)};
        assert!(prior<j&&j<=n);prior=j;
        let addr=num(&mut data)as u64;assert_eq!(addr,image[j-1].0);
        let writable=num(&mut data);assert!(writable<=1);
        let len=num(&mut data);let (x,left)=data.split_at(len);data=left;
        image[j-1]=(addr,writable==1,Cow::Owned(x.to_vec()));
    }
    assert!(data.is_empty()&&image==*new);
}

#[cfg(test)]
mod prefix_cases{
 use super::*;
 fn wire(n:u64,p:u64,m:usize)->Vec<u8>{
   let mut w=vec![];put(&mut w,n);put(&mut w,p);w.resize(m+16,29);w
 }
 #[test]fn roundtrip(){
    for (i,addr,n)in [(0,0x200000000,262144),(1,0x300000000,32768),(1,0x300000000,262144)]{
      for lead in (0..n).step_by(16384){
        let w=wire(n,lead,lead as usize);let mut buf=w.as_slice();
        let (v,r)=private_region(&mut buf,i,3,addr,n as usize).unwrap();
        assert!(buf.is_empty());assert_eq!(v.len(),n as usize);assert_eq!(r,lead as usize);
        assert!(v[..r].iter().all(|x|*x==29)&&v[r..].iter().all(|x|*x==0))
      }
    }
 }
 #[test]fn strict_decode(){
    for (idx,flag,addr,n,p,b)in [
        (0,2,0x200000000,262144,0,0),(0,7,0x200000000,262144,0,0),
        (2,3,0x400000000,262144,0,0),(1,3,0x200000000,32768,0,0),
        (1,3,0x300000000,65536,0,0),(0,3,0x200000000,32768,0,0),
        (0,3,0x200000000,262144,1,1),(0,3,0x200000000,262144,262144,0),
        (0,3,0x200000000,262144,u64::MAX,0),(1,3,0x300000000,32768,16384,16383)
    ]{
        assert!(private_region(&mut wire(n,p,b).as_slice(),idx,flag,addr,32768).is_err())
    }
 }
}

#[cfg(test)]
mod lifecycle_tests{
    use super::*;
    #[test] fn only_complete_abort_can_return_original_error(){
        for tag in [b"".as_slice(),b"A",b"AB",b"ABR",b"ABRX",b"FIN1",b"DONE",b"CPI1"] {
            let mut src=tag;
            assert!(end_abort(&mut src,Box::new(InstructionError::Custom(23))).is_err());
        }
        let mut src=b"ABRT".as_slice();
        let done=end_abort(&mut src, Box::new(InstructionError::Custom(23))).unwrap();
        assert!(src.is_empty());
        let Complete::Aborted(err)=done else{panic!("aborted call became a success")};
        assert_eq!(err.downcast_ref::<InstructionError>(),Some(&InstructionError::Custom(23)));
    }
    #[test] fn complete_image_required(){
        let pinned=vec![0x91u8;10485715];
        assert!(check_image(&pinned,&pinned).is_ok());
        assert!(check_image(&[],&[]).is_err());
        assert!(check_image(&pinned,&pinned[1..]).is_err());
        assert!(check_image(&pinned[1..],&pinned).is_err());
        let mut changed=pinned.clone();
        for at in [0,4096,pinned.len()/2,pinned.len()-1]{
            changed[at]^=1;
            assert!(check_image(&pinned,&changed).is_err());
            changed[at]^=1;
        }
    }
}

#[cfg(test)]
mod echo_cases {
 use super::*;
 #[test]
 fn full_account_identity_and_permissions(){
    let slots=[(96,1104),(2016,1024)];
    let mut bytes=vec![23;4096];bytes[2016..3040].fill(47);
    for (index,(off,n)) in slots.iter().copied().enumerate(){
        for flags in [4,5]{
           let expected=&bytes[off..off+n];
           let (f,decoded)=echo_region(&mut (n as u64).to_le_bytes().as_slice(),3+2*index,
                     flags,0x400000000+off as u64,&bytes,&slots).unwrap();
           assert_eq!(f,flags-4);
           assert_eq!(decoded,expected)
        }
    }
 }
 #[test]
 fn reject_invalid_echo(){
    let slots=[(96usize,1104usize),(2016,1024)];
    let bytes=vec![7u8;4096];let addr=0x400000060u64;
    for (idx,flags,at,n)in [
        (0usize,4u64,addr,1104u64),(1,4,addr,1104),(2,4,addr,1104),(4,4,addr,1104),(7,4,addr,1104),
        (3,6,addr,1104),(3,0,addr,1104),(3,3,addr,1104),(3,u64::MAX,addr,1104),
        (3,4,addr+1,1104),(3,4,0,1104),(3,4,addr,1103),(3,4,addr,1105),(3,4,addr,u64::MAX),
        (5,4,addr,1104),(5,4,addr,1024),
    ] {assert!(echo_region(&mut n.to_le_bytes().as_slice(),idx,flags,at,&bytes,&slots).is_err())}
    for k in 0..8 {assert!(echo_region(&mut &1104u64.to_le_bytes()[..k],3,4,addr,&bytes,&slots).is_err())}
    for spans in [&slots[0..0],&[(96,1023)][..],&[(96,(16<<20)+1)][..]]{
        assert!(echo_region(&mut 1104u64.to_le_bytes().as_slice(),3,4,addr,&bytes,spans).is_err());
    }
    assert!(echo_region(&mut 1104u64.to_le_bytes().as_slice(),3,4,addr,&bytes[..1199],&slots).is_err());
 }
}

pub(crate) fn child_check(cpu:usize)->usize {
    assert!(PAUSED.with(|x|x.borrow().is_empty()));
    IDLE.with(|x|{
        let pool=x.borrow();
        for w in pool.iter(){crate::affinity::child(&w.proc,cpu);}
        pool.len()
    })
}

// C107: direct ABI-v1 encoding for the tagged C83 bulk format.
// Only the 10,240 unmapped growth bytes per distinct account are absent.
// Offsets consumed by the guest include all of these virtual reservations.
mod codec107 {
    use super::{R,put};
    const BASE:u64=0x4_0000_0000;
    const LIMIT:usize=64<<20;
    pub(super) const GAP:usize=10_240;
    pub(super) type Frame=(Vec<u8>,Vec<(usize,usize)>);
    pub(super) struct Plan { count:usize, size:usize, distinct:usize }
    impl Plan {
        pub(super) fn new(count:usize, instruction_len:usize)->R<Self>{
            if count>255 || instruction_len>LIMIT {return Err("C107 account or instruction bound".into())}
            // count, minimum eight bytes per position, length, IX, PID, pointers.
            let size=8+8*count+8+instruction_len.next_multiple_of(8)+32+8*count;
            if size>LIMIT {return Err("C107 oversized instruction".into())}
            Ok(Self{count,size,distinct:0})
        }
        pub(super) fn unique(&mut self,n:usize)->R<()> {
            if n>10<<20 || self.distinct>=self.count {return Err("C107 invalid account length or count".into())}
            self.distinct+=1;
            self.size+=88+n.next_multiple_of(8);
            if self.size+self.distinct*GAP>LIMIT {return Err("C107 original input size limit".into())}
            Ok(())
        }
        pub(super) fn begin(self)->Builder{
            let mut bytes=Vec::with_capacity(self.size);
            put(&mut bytes,self.count as u64);
            Builder{spans:Vec::with_capacity(self.distinct),positions:Vec::with_capacity(self.count),bytes,plan:self}
        }
    }
    pub(super) struct Builder{
        plan:Plan,bytes:Vec<u8>,spans:Vec<(usize,usize)>,
        // (distinct ordinal, virtual address of the original account header)
        positions:Vec<(u8,u64)>,
    }
    impl Builder{
        pub(super) fn duplicate(&mut self, prior:usize)->R<()> {
            let &(ordinal,address)=self.positions.get(prior).ok_or("C107 invalid duplicate position")?;
            put(&mut self.bytes,ordinal as u64);
            self.positions.push((ordinal,address));
            Ok(())
        }
        pub(super) fn unique(&mut self,flags:[bool;3],key:&[u8;32],owner:&[u8;32],lamports:u64,data:&[u8])->R<()> {
            let ordinal=self.spans.len();
            if ordinal>=self.plan.distinct || data.len()>10<<20 {return Err("C107 inconsistent distinct account".into())}
            let address=guest(self.bytes.len(),ordinal)?;
            self.positions.push((ordinal as u8,address));
            self.bytes.extend_from_slice(&[255,flags[0]as u8,flags[1]as u8,flags[2]as u8,0,0,0,0]);
            self.bytes.extend_from_slice(key);
            self.bytes.extend_from_slice(owner);
            put(&mut self.bytes,lamports);put(&mut self.bytes,data.len()as u64);
            self.spans.push((self.bytes.len(),data.len()));
            self.bytes.extend_from_slice(data);
            self.bytes.resize(self.bytes.len().next_multiple_of(8),0);
            put(&mut self.bytes,u64::MAX);
            Ok(())
        }
        pub(super) fn finish(mut self,ix:&[u8],program:&[u8;32])->R<Frame>{
            if self.spans.len()!=self.plan.distinct || self.positions.len()!=self.plan.count || ix.len()>LIMIT {
                return Err("C107 account shape".into())
            }
            put(&mut self.bytes,ix.len()as u64);
            self.bytes.extend_from_slice(ix);self.bytes.extend_from_slice(program);
            self.bytes.resize(self.bytes.len().next_multiple_of(8),0);
            for (_,addr) in self.positions {put(&mut self.bytes,addr);}
            if self.bytes.len()!=self.plan.size{return Err("C107 size mismatch".into())}
            Ok((self.bytes,self.spans))
        }
    }
    pub(super) fn guest(offset:usize,ordinal:usize)->R<u64>{
        if ordinal>=255 || offset>=LIMIT {return Err("C107 invalid echo address".into())}
        Ok(BASE+(offset+ordinal*GAP)as u64)
    }
    pub(super) fn tag(header:&mut[u8],n:usize,nested:bool)->R<()>{
        let at=if nested{24}else{16};
        if header.len()!=at+72 || !(48..=LIMIT).contains(&n) || header[at..at+8]!=(n as u64).to_le_bytes(){
            return Err("C107 tag requires exact compact body length".into())
        }
        header[at..at+8].copy_from_slice(&((1u64<<63)|n as u64).to_le_bytes());Ok(())
    }
    // Audit-only. Independently compare every position's physical extent and all
    // non-omitted bytes to the ordinary normalized Agave input, including tail.
    pub(super) fn audit(body:&[u8],spans:&[(usize,usize)],raw:&[u8],full:&[(usize,usize)])->R<()>{
        if body.len()>LIMIT || spans.len()>255 || full.len()!=spans.len() ||
           raw.len()!=body.len()+GAP*spans.len() || raw.len()>LIMIT {
            return Err("C107 logical frame extent mismatch".into())
        }
        let mut pos=0;
        for (k,&(off,n)) in spans.iter().enumerate(){
            let end=off.checked_add(n).ok_or("C107 extent overflow")?;
            if end>body.len() || pos>off || full[k]!=(off+k*GAP,n) ||
               body[pos..end]!=raw[pos+k*GAP..end+k*GAP] ||
               raw[end+k*GAP..end+(k+1)*GAP].iter().any(|&v|v!=0) {
                return Err("C107 account reconstruction mismatch".into())
            }
            pos=end;
        }
        if body[pos..]!=raw[pos+spans.len()*GAP..]{return Err("C107 tail reconstruction mismatch".into())}
        Ok(())
    }
}


fn compact107(ctx:&InvokeContext)->R<codec107::Frame>{
    let ix=ctx.transaction_context.get_current_instruction_context()?;
    let n=ix.get_number_of_instruction_accounts();
    if n>255{return Err(InstructionError::MaxAccountsExceeded.into())}
    let pid=ix.get_program_key()?;
    if pid!=&ID || ix.get_program_owner()?!=solana_sdk_ids::bpf_loader_upgradeable::id() {
        return Err(InstructionError::UnsupportedProgramId.into())
    }
    let data=ix.get_instruction_data();
    let mut size=codec107::Plan::new(n as usize,data.len())?;
    // Keep the same distinct live borrows for sizing and serialization. All
    // are dropped before the worker can run or any inner call is attempted.
    let mut accounts=Vec::with_capacity(n as usize);
    for i in 0..n{
        if let Some(at)=ix.is_instruction_account_duplicate(i)?{
            if at>=i{return Err("C107 invalid account ordering".into())}
            accounts.push((at,None));
        }else{
            let a=ix.try_borrow_instruction_account(i)?;
            size.unique(a.get_data().len())?;
            accounts.push((i,Some(a)));
        }
    }
    let mut build=size.begin();
    for (pos,account) in accounts{
        if let Some(a)=account{
            #[allow(deprecated)]
            let flags=[a.is_signer(),a.is_writable(),a.is_executable()];
            build.unique(flags,a.get_key().as_array(),a.get_owner().as_array(),a.get_lamports(),a.get_data())?;
        }else{
            build.duplicate(pos as usize)?;
        }
    }
    build.finish(data,pid.as_array())
}


fn ordinary107(ctx:&InvokeContext,echo:bool)->R<codec107::Frame>{
        let ix=ctx.transaction_context.get_current_instruction_context()?;
        let mut input=serialize_parameters(&ix,false,false,true)?.parameter_bytes.as_slice().to_vec();
        // The probe's normalized input uses distinct-index duplicate markers.
        // mainnet_input converts them back to the original position in the ABI.
        let accounts=ix.get_number_of_instruction_accounts() as usize;
        let mut index=Vec::with_capacity(accounts);
        let mut next=0u8;
        let mut spans=if echo {Vec::with_capacity(accounts)} else {Vec::new()};
        let mut off=8usize;
        for i in 0..accounts{
            let at=*input.get(off).ok_or("short account")?;
            if at==255{
                let n=u64::from_le_bytes(input.get(off+80..off+88).ok_or("short header")?.try_into()?)as usize;
                if echo {spans.push((off+88,n));}
                index.push(next);next=next.checked_add(1).ok_or("too many accounts")?;
                off=off.checked_add(88+10240+8+n.next_multiple_of(8)).ok_or("account offset")?;
            }else{
                if at as usize>=i{return Err("forward reference".into())}
                let j=index[at as usize];input[off]=j;index.push(j);off+=8;
            }
        }
        let data=ix.get_instruction_data();
        assert_eq!(input.get(off+8..off+8+data.len()),Some(data));
        Ok((input,spans))
}
