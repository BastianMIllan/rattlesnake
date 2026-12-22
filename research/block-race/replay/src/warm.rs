//! Matched prefill of live parent programs in stock Agave's own runtime. The same file in every arm.
//! No guest execution, worker launch, signature work or reference data here.
//! A program that is closed or that Agave's loader refuses gets the entry that Agave itself would cache for it.
use super::{Bank, Map, Pubkey, ReadableAccount, sha, json, Value};
use solana_program_runtime::program_cache_entry::{ProgramCacheEntry, ProgramCacheEntryType};
use std::{collections::BTreeMap, sync::{Arc,atomic::{AtomicU64,Ordering::Relaxed}}};

struct Pinned {
    entry: Arc<ProgramCacheEntry>,
    uses: u64,
    code: bool,
}

pub struct CacheCheck {
    entries: BTreeMap<Pubkey, Pinned>,
    pub inserted: u64,
    pub resident: u64,
    /// closed, refused by the loader, owned by no loader
    pub without_code: [u64; 3],
    digest: String,
    cumulative_hits: u64,
    /// insertions before the first transaction: built-in programs and the prefill
    base: u64,
    /// misses, reloads, insertions, replacements, lost insertions, evictions, prefilled entries that the window replaced
    pub inside: [u64; 7],
}

/// is there compiled code behind this entry?
fn jit(entry:&ProgramCacheEntry)->bool {
    match &entry.program {
        ProgramCacheEntryType::Loaded(e)=>{assert!(e.get_compiled_program().is_some(),"stock JIT compilation missing");true}
        ProgramCacheEntryType::Closed|ProgramCacheEntryType::FailedVerification(_)=>false,
        other=>panic!("unexpected cache entry {other:?}"),
    }
}
/// the ProgramData account of an upgradeable program, if the account names one
fn link(a:&solana_account::Account)->Option<Pubkey> {
    (a.owner==solana_sdk_ids::bpf_loader_upgradeable::id()&&a.data.len()>=36&&a.data[..4]==2u32.to_le_bytes())
        .then(||Pubkey::from(<[u8;32]>::try_from(&a.data[4..36]).unwrap()))
}

pub fn prefill(bank:&Bank, live:&Map) -> CacheCheck {
    let p=super::window::p();
    assert!(!bank.is_frozen());
    assert_eq!(bank.slot(),p+1);
    let parent_hash=bank.hash();
    let count=bank.transaction_count();
    let processor=bank.get_transaction_processor();
    let env=processor.program_runtime_environment_for_epoch(bank.epoch());
    let global=&processor.global_program_cache;
    let before=global.read().unwrap().stats.insertions.load(Relaxed);
    let threads=match std::env::var("PARALLEL_LOAD") {
        Ok(s) if s=="6"=>6,
        Err(std::env::VarError::NotPresent)=>1,
        _=>panic!("invalid prefill mode"),
    };
    // CPU allowance is inherited. Only immutable loader reads and compilation
    // occur in the threads. The cache is updated in the order of the keys below.
    let tasks:Vec<_>=live.iter().filter(|(_,a)|a.executable&&a.owner!=solana_sdk_ids::native_loader::id()).collect();
    // Schedule only by live parent account lengths. No trace input.
    let mut queue:Vec<_>=tasks.iter().enumerate().map(|(i,(_,a))|{
        let len=link(a).map_or(a.data.len(),|id|bank.get_account(&id).map_or(0,|x|x.data().len()));
        (std::cmp::Reverse(len),i)
    }).collect();
    queue.sort_unstable();
    let next=std::sync::atomic::AtomicUsize::new(0);
    let one=|key:&Pubkey,input:&solana_account::Account|{
        let mut prefix=Vec::new();
        let account=bank.get_account(key).expect("live executable");
        assert_eq!(&input.owner,account.owner());
        assert!(account.executable());
        assert_eq!(&input.data[..],account.data());
        if let Some(elf)=link(input).and_then(|id|bank.get_account(&id)) {
            if elf.data().len()>45&&elf.data()[..4]==3u32.to_le_bytes() {assert!(super::num(elf.data(),4)<=p);}
            prefix.extend_from_slice(sha(elf.data()).as_bytes());
        }
        let existing={
            let cache=global.read().unwrap();
            let versions=cache.get_slot_versions_for_tests(key);
            assert!(versions.len()<=1);
            versions.first().cloned()
        };
        let fresh=existing.is_none();
        let entry=existing.or_else(||bank.load_program(key,bank.epoch()));
        if let Some(entry)=&entry {
            if jit(entry) {assert!(entry.deployment_slot<=p);}
            prefix.extend_from_slice(key.as_ref());
            prefix.extend_from_slice(sha(account.data()).as_bytes());
            prefix.extend_from_slice(&entry.deployment_slot.to_le_bytes());
        }
        (fresh,entry,prefix)
    };
    let work=||{
        let mut part=Vec::new();
        while let Some(&(_,i))=queue.get(next.fetch_add(1,Relaxed)) {part.push((i,one(tasks[i].0,tasks[i].1)));}
        part
    };
    let mut compiled=if threads==1 {work()} else {std::thread::scope(|scope|{
        let jobs:Vec<_>=(0..threads).map(|_|scope.spawn(work)).collect();
        jobs.into_iter().flat_map(|j|j.join().expect("prefill thread")).collect()
    })};
    compiled.sort_unstable_by_key(|x|x.0);
    assert_eq!(compiled.len(),tasks.len());
    let mut entries=BTreeMap::new();
    let mut digest=Vec::new();
    let (mut inserted,mut resident,mut without_code)=(0,0,[0u64;3]);
    for (j,(i,(fresh,entry,prefix))) in compiled.into_iter().enumerate(){
        assert_eq!(j,i);
        let key=*tasks[i].0;
        let Some(entry)=entry else {without_code[2]+=1;continue;};
        match &entry.program {ProgramCacheEntryType::Closed=>without_code[0]+=1,ProgramCacheEntryType::FailedVerification(_)=>without_code[1]+=1,_=>{}}
        if fresh{
            assert!(!global.write().unwrap().assign_program(&env,key,p,entry.clone()));
            inserted+=1;
        }else{resident+=1;}
        let code=jit(&entry);
        if std::env::var("RS_PERPROG").is_ok() {
            if let ProgramCacheEntryType::Loaded(e)=&entry.program {
                let text=e.get_text_bytes().1;
                eprintln!("PROGRAM {:016x} {key} {} {:?}",solana_program_runtime::solana_sbpf::prof::key(text),text.len(),e.get_sbpf_version());
            }
        }
        digest.extend_from_slice(&prefix);
        let uses=entry.stats.uses.load(Relaxed);
        assert!(entries.insert(key,Pinned{entry,uses,code}).is_none());
    }
    eprintln!("PROGRAMS {} compiled before the clock, closed {}, refused {}, no program {}",entries.values().filter(|e|e.code).count(),without_code[0],without_code[1],without_code[2]);
    assert!(!entries.is_empty());
    assert_eq!(bank.transaction_count(), count);
    assert_eq!(bank.hash(),parent_hash);
    assert_eq!(global.read().unwrap().stats.insertions.load(Relaxed)-before,inserted);
    CacheCheck{entries,inserted,resident,without_code,digest:sha(&digest),cumulative_hits:0,base:before+inserted,inside:[0;7]}
}

impl CacheCheck {
    /// What the cache had to do inside the clock. In a window without a new program all numbers but the hits are zero.
    pub fn after_slot(&mut self,bank:&Bank) -> Value {
        let global=bank.get_transaction_processor().global_program_cache.read().unwrap();
        let s=&global.stats;
        // Bank::new_from_parent resets the global counters, not the entries: count each slot independently.
        let get=|a:&AtomicU64|a.load(Relaxed);
        let slot_hits=get(&s.hits);
        self.cumulative_hits+=slot_hits;
        let (mut touched,mut uses,mut gone)=(0,0,0);
        for (key,pinned) in &self.entries {
            let found=global.get_slot_versions_for_tests(key);
            if !(found.len()==1&&Arc::ptr_eq(&found[0],&pinned.entry)) {gone+=1;}
            if pinned.code {jit(&pinned.entry);}
            let delta=pinned.entry.stats.uses.load(Relaxed).checked_sub(pinned.uses).unwrap();
            if delta>0 {touched+=1;uses+=delta;}
        }
        let first=if bank.slot()==super::window::p()+1 {self.base} else {0};
        let now=[get(&s.misses),get(&s.reloads),get(&s.insertions)-first,get(&s.replacements),get(&s.lost_insertions),s.evictions.values().sum(),gone];
        for i in 0..6 {self.inside[i]+=now[i];}
        self.inside[6]=gone;
        json!({"slot":bank.slot(),"slot_hits":slot_hits,"cumulative_hits":self.cumulative_hits,
           "misses":now[0],"reloads":now[1],"insertions":now[2],"replacements":now[3],"lost":now[4],"evictions":now[5],"prefilled_replaced":gone,
           "jit_programs":self.entries.values().filter(|e|e.code).count(),"newly_compiled":self.inserted,
           "already_resident":self.resident,"program_set_sha256":self.digest,"distinct_programs_accessed":touched,
           "cumulative_program_uses":uses})
    }
}
