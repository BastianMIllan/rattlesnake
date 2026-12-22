//! Offline diagnostic. A sparse account bank cannot prove a historical root.
use std::{collections::{BTreeMap,BTreeSet}, fs, io::{BufWriter,Write}, path::Path, sync::Arc};
use agave_feature_set::FeatureSet;
use base64::Engine;
use serde_json::{Value,json};
use sha2::{Sha256,Digest};
use solana_account::{Account,AccountSharedData,ReadableAccount};
use solana_hash::Hash;
use solana_pubkey::Pubkey;
use solana_runtime::bank::Bank;
mod verified;
#[cfg(feature = "fastalloc")] mod fastalloc;
mod hugetext;
#[cfg(feature = "fastalloc")] #[global_allocator] static GA: fastalloc::Fast = fastalloc::Fast;
#[cfg(save_observer)] mod stores;
mod pump;
mod affinity;
mod cpi_native;
mod router;
#[cfg(save_observer)] mod measure;
mod warm;
mod window;
mod car;
mod judge;
mod raw;
use raw::Raw as Instant;
use std::sync::atomic::{AtomicU64,Ordering::Relaxed};
static LAST_TX:AtomicU64=AtomicU64::new(0);
use solana_svm::transaction_processor::ExecutionRecordingConfig;
use solana_transaction::{TransactionVerificationMode,versioned::VersionedTransaction};
mod prior;
/// only for the column vote_touch of the receipts file that the lab compared (old window, runs without RS_TIGHT)
const VOTE:&str="J1to1yufRnoWn81KYg1XkTWzmKjnYSnmE2VY8DGUJ9Qv";
const RECENT:&str="SysvarRecentB1ockHashes11111111111111111111";
const SLOTH:&str="SysvarS1otHashes111111111111111111111111111";
const CLOCK:&str="SysvarC1ock11111111111111111111111111111111";
const RENT:&str="SysvarRent111111111111111111111111111111111";
const SYS:&str="Sysvar1111111111111111111111111111111111111";
const FEATURE:&str="Feature111111111111111111111111111111111111";
type Map=BTreeMap<Pubkey,Account>;
type Case=(VersionedTransaction,car::Receipt);
fn key(x:&str)->Pubkey{x.parse().unwrap()}
fn sha(x:&[u8])->String{format!("{:x}",Sha256::digest(x))}
fn num(x:&[u8],i:usize)->u64{u64::from_le_bytes(x[i..i+8].try_into().unwrap())}
fn take<const N:usize>(x:&mut &[u8])->[u8;N]{let(a,b)=x.split_at(N);*x=b;a.try_into().unwrap()}
fn expected(tx:&VersionedTransaction,meta:&car::Receipt)->Vec<Pubkey>{
    let mut all=tx.message.static_account_keys().to_vec();
    all.extend(&meta.writable);all.extend(&meta.readonly);
    all
}
/// name of a transaction in the receipts file: hash over its signatures
fn case_id(tx:&VersionedTransaction)->String {
    let mut h=Sha256::new();
    for sig in &tx.signatures {h.update(sig.as_ref());}
    format!("{:x}",h.finalize())
}
fn snap(bank:&Bank,keys:&[Pubkey])->Vec<Option<AccountSharedData>>{keys.iter().map(|k|bank.get_account(k)).collect()}
fn fingerprint(accounts:&[Option<AccountSharedData>])->String{
    let mut h=Sha256::new();
    for a in accounts{
        if let Some(a)=a{
            h.update([1,u8::from(a.executable())]);
            h.update(a.owner().as_ref());
            h.update(a.lamports().to_le_bytes());
            h.update(a.rent_epoch().to_le_bytes());
            h.update((a.data().len() as u64).to_le_bytes());
            h.update(a.data());
        }else { h.update([0]); }
    }
    format!("{:x}",h.finalize())
}

use solana_signer::Signer;
use agave_transaction_view::transaction_view::UnsanitizedTransactionView;
use solana_runtime_transaction::transaction_with_meta::StaticTransactionWithMeta;
use solana_svm_transaction::svm_message::SVMMessage;
fn execute(bank:&Bank,i:usize,tx:&VersionedTransaction,m:&car::Receipt,prior:&mut Option<std::vec::IntoIter<verified::Checked>>)->Value {
    let keys=expected(tx,m);
    let before=snap(bank,&keys);let first=judge::look(bank,tx,m);
    #[cfg(save_observer)] measure::start(bank.slot(),i);
    let initial=router::counts();
    let mut row=json!({"slot":bank.slot(),"index":i,"id":case_id(tx),"signature":tx.signatures[0].to_string(),
        "vote_touch":keys.contains(&key(VOTE)),"err":m.err,"pre":fingerprint(&before),"expected_cu":m.units});
    let mut d=serde_json::Map::new();
    let mut check=|name:&str,want:Value,got:Value|{if want!=got{d.insert(name.to_owned(),json!({"recorded":want,"actual":got}));}};
    let mut committed=false;
    if let Ok(k)=std::env::var("RS_WARM") {
        let view=UnsanitizedTransactionView::try_new_unsanitized(wincode::serialize(tx).unwrap()).unwrap();
        if let Ok(rt)=bank.verify_transaction(view,TransactionVerificationMode::HashOnly) {
            for _ in 0..k.parse::<u32>().unwrap() {std::hint::black_box(bank.simulate_transaction_unchecked(&rt,true));}
        }
    }
    let clock=Instant::now();
    use solana_program_runtime::solana_sbpf::prof;
    prof::switch(1);
    match prior.as_mut().map_or_else(||verified::one(bank,tx),|it|Ok(it.next().unwrap())) {
        Err(e)=>{check("verify",Value::Null,json!(format!("{e:?}")));}
        Ok(rt)=>{
            assert!(rt.account_keys().iter().eq(keys.iter()));
            assert_eq!(&rt.to_versioned_transaction(),tx);
            let batch=bank.prepare_locked_batch_from_single_tx(&rt);
            let (mut done,_)=bank.load_execute_and_commit_transactions(&batch,
                ExecutionRecordingConfig{enable_cpi_recording:true,enable_log_recording:true,enable_return_data_recording:true,enable_transaction_balance_recording:false},&mut Default::default(),judge::limit());
            drop(batch);
            prof::switch(0);
            LAST_TX.store(clock.elapsed().as_nanos() as u64,Relaxed);
            assert_eq!(done.len(),1);
            match done.pop().unwrap(){
                Err(e)=>check("commit",Value::Null,json!(format!("{e:?}"))),
                Ok(result)=>{
                    committed=true;
                    let error=json!(result.status.as_ref().err());
                    let inner=result.inner_instructions.as_ref().map(|nested|nested.iter().enumerate().filter(|(_,v)|!v.is_empty()).map(|(index,v)|{
                        let instructions=v.iter().map(|ix|json!({
                            "accounts":ix.instruction.accounts, "data":bs58::encode(&ix.instruction.data).into_string(),
                            "programIdIndex":ix.instruction.program_id_index,"stackHeight":ix.stack_height
                        })).collect::<Vec<_>>();
                        json!({"index":index,"instructions":instructions})
                    }).collect::<Vec<_>>());
                    row["cu"]=json!(result.executed_units);
                    row["status"]=error.clone();
                    row["fee"]=json!(result.fee_details.total_fee());
                    row["log_sha256"]=json!(sha(&serde_json::to_vec(&result.log_messages).unwrap()));
                    row["inner_sha256"]=json!(sha(&serde_json::to_vec(&inner).unwrap()));
                    for name in judge::receipt(m,&result,true) {check(name,Value::Null,json!(judge::explain(name,m,&result,None)));}
                }
            }
        }
    }
    let last=router::counts();
    let counts=std::array::from_fn::<_,6,_>(|j|last[j].checked_sub(initial[j]).unwrap());
    let after=snap(bank,&keys);
    for name in judge::balances(m,&first,&judge::look(bank,tx,m)) {check(name,Value::Null,json!("see RS_AUDIT=1"));}
    row["post"]=json!(fingerprint(&after));
    row["committed"]=json!(committed);
    row["counts"]=json!(counts);
    row["diff"]=Value::Object(d);
    row
}
/// order of execution: 0 = as in the block, 1 = transactions with the same main program together, 2 = the same by all programs;
/// two transactions that lock the same account, one of them for writing, keep their order
fn tight_order(items:&[(usize,&VersionedTransaction,&car::Receipt)],mode:u32)->Vec<usize>{
    let n=items.len();
    if mode==0 {return (0..n).collect();}
    let common:Vec<Pubkey>=["ComputeBudget111111111111111111111111111111","11111111111111111111111111111111","TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA",
        "TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb","ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL","MemoSq4gqABAXKb96qnH8TysNcWxMyWCqXgDLGmfcHr"].iter().map(|x|key(x)).collect();
    let mut next:Vec<Vec<usize>>=vec![vec![];n];
    let mut wait=vec![0usize;n];
    let mut last:HashMap<Pubkey,(Option<usize>,Vec<usize>)>=HashMap::new();
    let mut group:HashMap<Vec<Pubkey>,usize>=HashMap::new();
    let mut kind=vec![0usize;n];
    for (i,(_,tx,m)) in items.iter().enumerate(){
        let keys=expected(tx,m);
        let h=tx.message.header();
        let st=tx.message.static_account_keys().len();
        let sg=h.num_required_signatures as usize;
        let loaded=m.writable.len();
        let mut before=std::collections::BTreeSet::new();
        for (j,k) in keys.iter().enumerate(){
            let w=if j<sg {j<sg-h.num_readonly_signed_accounts as usize} else if j<st {j<st-h.num_readonly_unsigned_accounts as usize} else {j<st+loaded};
            let e=last.entry(*k).or_default();
            if w { before.extend(e.0); before.extend(e.1.drain(..)); e.0=Some(i); } else { before.extend(e.0); e.1.push(i); }
        }
        before.remove(&i);
        wait[i]=before.len();
        for b in before {next[b].push(i);}
        let mut progs:Vec<Pubkey>=tx.message.instructions().iter().map(|x|keys[x.program_id_index as usize]).filter(|k|!common.contains(k)).collect();
        if mode==1 {progs.truncate(1);} else {progs.sort();progs.dedup();}
        let g=group.len();
        kind[i]=*group.entry(progs).or_insert(g);
    }
    let mut ready:Vec<std::collections::VecDeque<usize>>=vec![Default::default();group.len()];
    let mut left=vec![0usize;group.len()];
    for i in 0..n {left[kind[i]]+=1;if wait[i]==0 {ready[kind[i]].push_back(i);}}
    let mut out=Vec::with_capacity(n);
    let mut g=if n>0 {kind[0]} else {0};
    while out.len()<n {
        if ready[g].is_empty() {g=(0..ready.len()).max_by_key(|x|(ready[*x].len()==left[*x]&&!ready[*x].is_empty(),ready[*x].len())).unwrap();}
        let i=ready[g].pop_front().expect("a transaction that can run");
        left[g]-=1;
        out.push(i);
        for j in &next[i] {wait[*j]-=1;if wait[*j]==0 {ready[kind[*j]].push_back(*j);}}
    }
    out
}
/// what this thread has used so far: cycles in the outermost VM runs, cycles in signature checks, page faults, kernel time (ns), processor time (ns);
/// last: processor time (ns) of all other threads of the program (has to stay 0 inside the clock: everything runs on one processor)
fn clocks()->[i64;6]{
    let (f,k)=thread_usage();
    let sig:Value=serde_json::from_str(&sigt::report()).unwrap();
    [unsafe{solana_program_runtime::solana_sbpf::prof::VMCYC} as i64,sig["cycles"].as_i64().unwrap(),f,k,raw::cpu(3),raw::cpu(2)-raw::cpu(3)]
}
/// All transactions of a slot one after the other, nothing in between. Returns the time, per transaction: differs, error, time, and what clocks() counted
fn tight(bank:&Bank,items:&[(usize,&VersionedTransaction,&car::Receipt)],order:&[usize])->(u64,Vec<(bool,bool,u64)>,[i64;6]){
    use solana_program_runtime::solana_sbpf::prof;
    let mut wires:Vec<Option<Vec<u8>>>=items.iter().map(|x|Some(wincode::serialize(x.1).expect("signed message encoding"))).collect();
    let mut done=Vec::with_capacity(items.len());
    judge::wire(bank.slot(),items,&mut wires);
    let (limit,audit)=(judge::limit(),judge::audit());
    let mut views=HashMap::new();
    let used=clocks();
    let clock=Instant::now();
    prof::switch(1);
    let mut t=0u64;
    let num=|n:&str,d:usize|std::env::var(n).map_or(d,|v|v.parse().unwrap());
    let (chunk,look)=(num("RS_CHUNK",1).max(1),0);
    let rec=num("RS_RECORD",1)!=0;
    let mut left=order.iter();
    let mut queue=std::collections::VecDeque::with_capacity(chunk+8);
    loop {
        // as in the replay stage: a number of transactions is checked, then they run
        while queue.len()<=look {
            let before=queue.len();
            for i in left.by_ref().take(chunk) {
                let view=UnsanitizedTransactionView::try_new_unsanitized(wires[*i].take().unwrap()).expect("transaction view");
                queue.push_back((*i,bank.verify_transaction(view,TransactionVerificationMode::FullVerification)));
            }
            if queue.len()==before {break;}
        }
        let Some((i,r))=queue.pop_front() else {break};
        let seen=if audit {Some(judge::look(bank,items[i].1,items[i].2))} else {None};
        let r=match r {
            Err(e)=>Err(e),
            Ok(rt)=>{
                let batch=bank.prepare_locked_batch_from_single_tx(&rt);
                let (mut done,_)=bank.load_execute_and_commit_transactions(&batch,
                    ExecutionRecordingConfig{enable_cpi_recording:rec,enable_log_recording:rec,enable_return_data_recording:rec,enable_transaction_balance_recording:false},&mut Default::default(),limit);
                drop(batch);
                done.pop().unwrap()
            }
        };
        let z=clock.elapsed().as_nanos() as u64;
        done.push((i,r,z-t));
        t=z;
        if let Some(x)=seen {views.insert(i,(x,judge::look(bank,items[i].1,items[i].2)));}
    }
    prof::switch(0);
    let now=clocks();
    let used=std::array::from_fn(|k|now[k]-used[k]);
    let mut out=vec![(true,true,0);items.len()];
    for (i,r,ns) in done {
        let m=items[i].2;
        out[i]=match r {
            Err(e)=>{eprintln!("transaction {i} {e:?}");(true,true,ns)}
            Ok(result)=>{
                let mut bad=judge::receipt(m,&result,rec);
                let seen=views.remove(&i);
                if let Some((a,b))=&seen {bad.extend(judge::balances(m,a,b));}
                for name in &bad {eprintln!("DIFFER {} {i} {} {name}: {}",bank.slot(),items[i].1.signatures[0],judge::explain(name,m,&result,seen.as_ref()));}
                (!bad.is_empty(),result.status.is_err(),ns)
            }
        };
    }
    (t,out,used)
}
/// page faults without I/O and kernel time (ns) of this thread
fn thread_usage()->(i64,i64){
    unsafe extern "C" {fn getrusage(who:i32,u:*mut [i64;18])->i32;}
    let mut u=[0i64;18];
    assert_eq!(unsafe{getrusage(1,&mut u)},0);
    (u[8],u[2]*1_000_000_000+u[3]*1000)
}
fn feature_digest(features: &FeatureSet) -> String {
    let mut rows: Vec<_> = features.active().iter().collect();
    rows.sort_by_key(|(key, _)| **key);
    let mut h = Sha256::new();
    for (key, slot) in rows {
        h.update(key.as_ref());
        h.update(slot.to_le_bytes());
    }
    format!("{:x}", h.finalize())
}
fn account_view(opt:&Option<AccountSharedData>)->Value{
   if let Some(a)=opt {
    let mut out=String::with_capacity(a.data().len()*2);
    use std::fmt::Write;
    for b in a.data(){write!(&mut out,"{b:02x}").unwrap();}
    json!({"owner":a.owner().to_string(),"data_hex":out,"lamports":a.lamports(),"executable":a.executable()})
   } else { Value::Null }
}
fn parse_record(q:&Value)->Account{
    let text=q["data_hex"].as_str().unwrap();
    assert!(text.is_ascii() && text.len()%2==0);
    let data=(0..text.len()).step_by(2).map(|i|u8::from_str_radix(&text[i..i+2],16).unwrap()).collect();
    Account{lamports:q["lamports"].as_u64().unwrap(),owner:key(q["owner"].as_str().unwrap()),executable:q["executable"].as_bool().unwrap(),data,rent_epoch:u64::MAX}
}

use std::collections::HashMap;
use solana_runtime::{
    bank::{BankRc,BankFieldsToDeserialize},epoch_stakes::VersionedEpochStakes,stakes::Stakes,
    installed_scheduler_pool::BankWithScheduler,snapshot_bank_utils::bank_fields_from_snapshot_archives
};
use solana_accounts_db::{accounts::Accounts,accounts_db::AccountsDb,ancestors::Ancestors};
use solana_vote::vote_account::{VoteAccount,VoteAccounts};
use solana_entry::{block_component::VersionedBlockMarker,entry::Entry};
use agave_votor_messages::{
    certificate::{CertSignature,GenesisCert},migration::{MigrationStatus,GENESIS_CERTIFICATE_ACCOUNT},
    wire::{WireBlockCertMessage,get_vote_payload_to_sign},vote::Vote,
};
use agave_snapshots::snapshot_config::SnapshotConfig;
use solana_svm_timings::ExecuteTimings;
const SHRED:u16=50093;
fn verified_file(p:impl AsRef<Path>,digest:&str)->Vec<u8>{
    let v=fs::read(p.as_ref()).unwrap();
    assert_eq!(sha(&v),digest,"bad pin {:?}",p.as_ref());
    v
}
fn json_pin(p:&str,digest:&str)->Value{
    serde_json::from_slice(&verified_file(p,digest)).unwrap()
}
fn cert()->(GenesisCert,Account){
    use blst::{min_pk::{PublicKey,Signature},BLST_ERROR};
    use solana_signer_store::{Decoded,decode};
    let body=json_pin("mainnet-genesis-cert.json","fb121622c6ad6d4fe4918542729ff6ddcf022dbf5fb7e9e8b68d34d53068c019");
    let map=json_pin("mainnet-rank-map-1064.json","813ad6c377925538c0aea9181261a9a1bb310d8ae0e00751bcde7c75fcad5183");
    assert_eq!(body["cluster"],"mainnet");
    assert_eq!(map["epoch"],1064);assert_eq!(map["shred_version"],SHRED);
    assert_eq!(map["validator_count"],673);assert_eq!(map["source"]["snapshot_slot"],459274955);
    let wire:WireBlockCertMessage=serde_json::from_value(body["certificate"].clone()).unwrap();
    assert_eq!(wire.block.slot,459652999);
    let roster=map["entries"].as_array().unwrap();
    assert_eq!(roster.len(),673);
    let Decoded::Base2(ranks)=decode(&wire.signature.bitmap,roster.len()).unwrap() else{panic!("invalid genesis encoding")};
    let mut all=0u64;let mut support=0u64;let mut selected=Vec::new();
    let mut bls=BTreeSet::new();let mut ids=BTreeSet::new();let mut votes=BTreeSet::new();
    for (i,row) in roster.iter().enumerate(){
        let raw=bs58::decode(row["bls_pubkey"].as_str().unwrap()).into_vec().unwrap();
        let pk=PublicKey::key_validate(&raw).unwrap();
        assert_eq!(pk.compress().as_slice(),raw.as_slice());
        assert!(bls.insert(raw));
        assert!(ids.insert(key(row["node_pubkey"].as_str().unwrap())));
        assert!(votes.insert(key(row["vote_pubkey"].as_str().unwrap())));
        assert_eq!(row["rank"],i);
        let stake=row["stake"].as_u64().unwrap();
        assert!(stake>0);all=all.checked_add(stake).unwrap();
        if i<ranks.len() && ranks[i]{selected.push(pk); support=support.checked_add(stake).unwrap();}
    }
    assert_eq!(all,438519784817155174);assert_eq!(map["total_stake"],all);
    assert!(support as u128*100>=all as u128*82);
    let sig=Signature::sig_validate(&wire.signature.signature.0,true).unwrap();
    let keys:Vec<_>=selected.iter().collect();
    let payload=get_vote_payload_to_sign(Vote::new_genesis_vote(wire.block),SHRED);
    let invalid=get_vote_payload_to_sign(Vote::new_genesis_vote(wire.block),SHRED^1);
    // The pinned archival rank file supplies the snapshot validator keys. Verify their
    // subgroups and aggregate against the actual Votor bytes. No arbitrary assumed PoPs.
    let check=|p:&[u8]|sig.fast_aggregate_verify(true,p,solana_bls_signatures::hash::HASH_TO_POINT_DST,&keys);
    assert_eq!(check(&payload),BLST_ERROR::BLST_SUCCESS);
    assert_ne!(check(&invalid),BLST_ERROR::BLST_SUCCESS);
    let data=wincode::serialize(&wire).unwrap();
    assert_eq!(wincode::deserialize::<WireBlockCertMessage>(&data).unwrap(),wire);
    let account=Account {lamports:solana_rent::Rent::default().minimum_balance(data.len()),owner:Pubkey::default(),data,rent_epoch:u64::MAX,executable:false};
    eprintln!("genesis_verified signers={} stake={} total={} wrong_shred_rejected=true",keys.len(),support,all);
    let cert=GenesisCert {block:wire.block,signature:CertSignature{signature:wire.signature.signature,bitmap:wire.signature.bitmap}};
    (cert,account)
}
fn rooted(accounts:impl Iterator<Item=(Pubkey,AccountSharedData)>)->BankRc{
    rooted_with_notifier(accounts,None)
}
fn rooted_with_notifier(accounts:impl Iterator<Item=(Pubkey,AccountSharedData)>,
    observer:Option<solana_accounts_db::accounts_update_notifier_interface::AccountsUpdateNotifier>)->BankRc{
    let db=AccountsDb::new_with_config(Vec::new(),solana_accounts_db::accounts_db::ACCOUNTS_DB_CONFIG_FOR_TESTING,
        observer,Arc::default());
    let rc=BankRc::new(Accounts::new(Arc::new(db)));
    let id=rc.next_bank_id();let history=Ancestors::from(vec![(window::p(),id)]);
    let rows:Vec<_>=accounts.collect();
    let refs:Vec<_>=rows.iter().map(|(k,v)|(k,v)).collect();
    rc.accounts.store_accounts((window::p(),refs.as_slice()),id,None,&history);
    rc.accounts.accounts_db.add_root(id);
    rc
}

fn one_record(v:&Value)->(Pubkey,Account){
    let mut data=parse_record(v);
    data.rent_epoch=v["rent_epoch"].as_str().unwrap().parse().unwrap();
    (key(v["pubkey"].as_str().unwrap()),data)
}
fn digest_account(a:&AccountSharedData)->String{
    if a.lamports()==0{return "dead".into();}
    let mut h=Sha256::new();
    h.update(a.lamports().to_le_bytes());h.update([u8::from(a.executable())]);
    h.update(a.owner().as_ref());h.update(a.data());
    format!("{:x}",h.finalize())
}
fn output(path:&Path,name:&str)->BufWriter<fs::File>{
    BufWriter::new(fs::OpenOptions::new().write(true).create_new(true).open(path.join(name)).unwrap())
}
fn dump(bank:&Bank,path:&Path,phase:&str){
    let mut out=output(path,&format!("{}.{}",bank.slot(),phase));
    let mut rows=bank.get_all_accounts_modified_since_parent();rows.sort_by_key(|(k,_)|*k);
    for (k,a)in &rows{
        writeln!(out,"{} {} {} {} {}",k,a.lamports(),a.data().len(),a.rent_epoch(),digest_account(a)).unwrap();
    }
    out.flush().unwrap();eprintln!("slot={} phase={} writes={} capitalization={}",bank.slot(),phase,rows.len(),bank.capitalization());
}
fn main(){
    let huge=hugetext::init();if huge!=0{eprintln!("HUGETEXT {} MB",huge>>20);}
    let start69=Instant::now();let rate=raw::Rate::start();
    use solana_program_runtime::solana_sbpf::prof;
    prof::init();
    let only=match std::env::var("ROUTE_CONTROL"){
        Err(std::env::VarError::NotPresent)=>false,
        Ok(x) if x=="1"=>true,
        _=>panic!("bad control mode")
    };
    if only {assert!(std::env::var_os("PUMP_ENGINE").is_none() && std::env::var_os("SLOT_WORKER").is_none());}
    let name=std::env::args().nth(1).unwrap();
    assert!(name.starts_with("run")&&name[3..].bytes().all(|b|b.is_ascii_digit()));
    let dest=Path::new(&name);assert!(dest.is_dir());
    #[allow(non_snake_case)] let P=window::p();
    let (mut pack,known)=window::state();
    let mut blocks=window::blocks();
    let (genesis,genesis_account)=cert();
    let (mut f,epochs)=window::parent();
    let epoch=window::get().epoch;
    let mut features=FeatureSet::default();
    let mut unknown=vec![];
    for (id,a) in &pack[5]{
        if a.owner==key(FEATURE)&&a.data[0]==1 {if features.inactive().contains(id){features.activate(id,num(&a.data,1));} else if !features.active().contains_key(id) {unknown.push(id.to_string());}}
    }
    let feature_id=feature_digest(&features);
    eprintln!("FEATURES {} active, digest {feature_id}, active on the chain but unknown to this Agave: {unknown:?}",features.active().len());
    let activation=features.active()[&agave_feature_set::alpenglow::id()];
    assert_eq!(activation,459648000);assert_eq!(genesis.block.slot,activation+4999);
    let migration=MigrationStatus::initialize(epoch,Some(activation),Some(genesis.clone()),&f.epoch_schedule);
    assert!(migration.is_full_alpenglow_epoch());
    let warm=std::env::var_os("PARENT_PREFILL").is_some();
    let mut images:Map=if warm {pack[0].iter().filter(|(_,v)|v.executable).map(|(k,v)|(*k,v.clone())).collect()}else{Map::new()};
    let mut accounts=BTreeMap::<Pubkey,AccountSharedData>::new();
    let mut insert=|k,a:Account|{
        let v=AccountSharedData::from(a);
        if let Some(old)=accounts.get(&k){assert_eq!(old,&v,"inconsistent parent account {k}");}
        else{accounts.insert(k,v);}
    };
    for set in &mut pack[..6]{for (k,a)in std::mem::take(set){insert(k,a)}}
    let mut live=Vec::new();
    for name in ["votes.jsonl","parent-sysvars.jsonl"]{
        let content=window::read(&format!("harness/{name}"));
        for row in content.split(|b|*b==10).filter(|s|!s.is_empty()){
            let item:Value=serde_json::from_slice(row).unwrap();
            assert_eq!(item["slot"],P);
            let (k,v)=one_record(&item);
            if name=="votes.jsonl"{
                let stake=epochs[&epoch].vote_account_stake(&k);
                assert!(stake>0);
                live.push((k,(stake,VoteAccount::try_from(AccountSharedData::from(v.clone())).unwrap())));
            }
            insert(k,v);
        }
    }
    assert_eq!(window::get().j["vote_accounts"],live.len());
    let staked=live.len();
    let vote_accounts:VoteAccounts=live.into_iter().collect();
    let reward=window::text("harness/rewardstate.jsonl");
    let (rid,reward_state)=one_record(&reward);insert(rid,reward_state);
    assert_eq!(GENESIS_CERTIFICATE_ACCOUNT.to_string(),"42Ym56TQ7AKFThRv5nyoSABq5ZPgE2TLKo8BALZEtoU1");
    insert(*GENESIS_CERTIFICATE_ACCOUNT,genesis_account);
    // every account that a transaction of the window names has to be in the collected state, present or absent
    let lack:BTreeSet<Pubkey>=blocks.values().flat_map(|b|b.tx.iter()).flat_map(|(tx,m)|expected(tx,m)).filter(|k|!known.contains(k)&&!accounts.contains_key(k)).collect();
    judge::KNOWN.set(known).unwrap();
    assert!(lack.is_empty(),"{} accounts were not collected, first {:?}",lack.len(),lack.iter().take(5).collect::<Vec<_>>());
    judge::spoil(&mut blocks,&mut accounts);
    let cache=prior::restored();
    assert_eq!(cache.roots().len(),300);
    let parent_aux=rooted(accounts.iter().filter(|(k,_)|**k==key(RENT)||**k==key(CLOCK)||**k==key("GaGQ2vyb3xuUwjKiq9tQQWoqhzWYh7LbiLXvqG2sUzzG")||**k==*GENESIS_CERTIFICATE_ACCOUNT).map(|(k,v)|(*k,v.clone())));
    let mut parent=Arc::new(Bank::new_for_txn_tests(parent_aux,f.clone(),features.clone(),epochs.clone()));
    // new_for_txn_tests does not propagate the checked parent ID into the auxiliary Bank.
    assert!(parent.block_id().is_none());
    parent.set_block_id(f.block_id);
    assert_eq!(parent.block_id(),Some(window::row(P).block_id.into()));
    assert_eq!(parent.hash(),window::row(P).bank_hash);
    assert_eq!(parent.get_alpenglow_genesis_certificate(),Some(genesis));
    assert_eq!(parent.clock().slot,P);assert!(parent.get_nanosecond_clock().is_some());
    let init_size=f.accounts_data_len;
    #[cfg(save_observer)] let capture=stores::Capture::new(dest);
    #[cfg(save_observer)] let rc=rooted_with_notifier(accounts.into_iter(),Some(capture.clone()));
    #[cfg(not(save_observer))] let rc=rooted(accounts.into_iter());
    #[cfg(save_observer)] capture.mark(P,"seed");
    f.slot=P+1;f.parent_slot=P;f.block_height+=1;f.parent_hash=f.hash;f.hash=Hash::default();
    f.max_tick_height=(f.slot+1)*64;f.tick_height=f.max_tick_height-1;
    f.signature_count=0;f.bank_hash_stats=Default::default();f.block_id=None;f.is_delta=false;
    let bank=Bank::new_for_block_tests(rc,f,features,epochs,Stakes::new(vote_accounts,epoch),init_size);
    *bank.status_cache.write().unwrap()=cache;
    let (mut working,forks)=bank.wrap_with_bank_forks_for_tests();
    let init_ns=start69.elapsed().as_nanos();
    let prefill=Instant::now();
    let mut cached=warm.then(||warm::prefill(&working,&images));
    let prefill_ns=prefill.elapsed().as_nanos();
    #[cfg(feature = "fastalloc")] let reserve=fastalloc::reserve();
    #[cfg(not(feature = "fastalloc"))] let reserve=0usize;
    // RS_GATE=FIFO: everything is loaded and compiled; say so and wait until the runner opens the gate. So several runs can load side by side and
    // are then timed one after another, each alone. FIFO.done appears when the last block is finished.
    if let Some(g)=std::env::var_os("RS_GATE") {fs::write(format!("{}.ready",g.to_str().unwrap()),b"").unwrap();fs::read(&g).unwrap();}
    let usage0=thread_usage();
    let span=Instant::now();
    let mut receipts=output(dest,"receipts");
    let mut bind_ns=0u128;
    let mut cache=vec![];
    let mut slot_ns=vec![];
    let mut trace=Vec::with_capacity(blocks.values().map(|b|b.tx.len()).sum());
    let mut slots=vec![];
    let mut good=0;
    let recorded=std::env::var("RS_RECORD").map_or(true,|v|v!="0");
    let mut roots:BTreeSet<u64>=working.status_cache.read().unwrap().roots().iter().copied().collect();
    let audit69=std::env::var_os("PUMP_AUDIT").is_some();
    let mut count=0;let mut mismatches=0;let mut failed=0;
    prof::sampler_start();
    for (slot,block) in blocks{
        let rows=&block.tx;
        let slot_start=Instant::now();
        let row=window::row(slot);
        let (leader_id,leader_vote)=(row.id,row.vote);
        let mut nonce_count=0;
        assert!(parent.is_frozen() && parent.slot()+1==slot);
        if slot>P+1{
            let mut next_leader=*parent.leader();
            next_leader.id=leader_id;
            next_leader.vote_address=leader_vote;
            working=Bank::new_from_parent_with_bank_forks(&forks,parent.clone(),next_leader,slot);
            working.set_tick_height(working.max_tick_height()-1);
        }
        let bank=BankWithScheduler::new_without_scheduler(working.clone());
        assert_eq!(bank.slot(),slot);assert!(bank.is_alpenglow());
        assert!(migration.should_have_alpenglow_ticks(slot));
        assert_eq!(bank.tick_height()+1,bank.max_tick_height());
        assert_eq!(bank.clock().slot,slot);
        assert_eq!(bank.clock().unix_timestamp,parent.clock().unix_timestamp);
        assert_eq!(bank.parent_hash(),parent.hash());
        assert_eq!(feature_digest(&bank.feature_set),feature_id);
        assert_eq!(bank.leader().id,leader_id);
        assert_eq!(bank.leader().vote_address,leader_vote);
        let votes=bank.vote_accounts().len();
        if votes!=staked {eprintln!("VOTES {slot} {votes} vote accounts, {staked} at the start");}
        assert!(bank.expected_bank_hash().is_none());
        let binding=Instant::now();
        pump::bind(&bank);
        if only {router::selection_only(&bank);} else {router::bind(&bank);}
        bind_ns+=binding.elapsed().as_nanos();
        let history=bank.get_account(&key(SLOTH)).unwrap();
        assert_eq!(num(history.data(),8),slot-1);
        assert_eq!(&history.data()[16..48],parent.hash().as_ref());
        dump(&bank,dest,"prepared");#[cfg(save_observer)] capture.mark(slot,"prepared");
        let (header,footer)=(block.header.clone(),block.footer.clone());
        let raw=|b:&Vec<u8>|{
            let v:VersionedBlockMarker=wincode::deserialize(b).unwrap();assert_eq!(*b,wincode::serialize(&v).unwrap());v
        };
        assert_eq!(num(&header,6),slot-1);
        let prev=Hash::new_from_array(header[14..].try_into().unwrap());
        assert_eq!(parent.block_id(),Some(prev.into()));
        let expected_hash=block.bank_hash();
        let mut timings=ExecuteTimings::default();
        let mut stages=bank.block_component_processor.write().unwrap();
        stages.on_marker(&bank,parent.clone(),SHRED,raw(&header),false,None,&migration,&mut timings).expect("parent marker");
        let entries:&Vec<Entry>=&block.entries;
        let mut n=0usize;let initial=bank.transaction_count();let mut tip=parent.last_blockhash();
        assert_eq!(bank.last_blockhash(),tip);
        let placement=affinity::Slot::enter();
        let tight_mode=std::env::var_os("RS_TIGHT").is_some();
        let mut waiting:Vec<(usize,&VersionedTransaction,&car::Receipt)>=vec![];
        for (idx,entry) in entries.iter().enumerate(){
            assert!(entry.verify(&tip));tip=entry.hash;
            let last=idx+1==entries.len();
            assert_eq!(entry.transactions.is_empty(),last);
            let views=solana_entry::entry::entry_views_for_tests(vec![entry.clone()]);
            if last && tight_mode {
                let mode=std::env::var("RS_ORDER").map_or(0,|v|v.parse().unwrap());
                let order=tight_order(&waiting,mode);
                let (ns,rr,used)=tight(&bank,&waiting,&order);
                let c=bank.status_cache.read().unwrap();
                for (i,(bad,err,own)) in rr.iter().enumerate() {
                    let tx=waiting[i].1;
                    let bh=tx.message.recent_blockhash();
                    let stored=c.get_status(&tx.signatures[0],bh,&bank.ancestors).expect("committed signature");
                    assert_eq!(stored.0,slot);assert_eq!(stored.1.is_err(),*err);
                    if tx.uses_durable_nonce(){nonce_count+=1;}
                    mismatches+=usize::from(*bad);
                    failed+=usize::from(*err);
                    trace.push((slot,i,*own,0,0));
                }
                n=rr.len();count+=n;
                eprintln!("TIGHT {slot} {n} {ns}");
                slots.push(json!({"slot":slot,"n":n,"failed":rr.iter().filter(|x|x.1).count(),"ns":ns,"vm":used[0],"sig":used[1],"faults":used[2],"kernel_ns":used[3],"cpu_ns":used[4],"others_ns":used[5],
                    "units":waiting.iter().map(|x|x.2.units.unwrap_or(0)).sum::<u64>()}));
            }
            if last{
                assert_eq!(n,rows.len());assert_eq!(entry.num_hashes,1);
                assert_eq!(bank.transaction_count()-initial,n as u64);
                dump(&bank,dest,"committed");#[cfg(save_observer)] capture.mark(slot,"committed");
                stages.on_marker(&bank,parent.clone(),SHRED,raw(&footer),false,None,&migration,&mut timings).expect("footer");
                assert_eq!(bank.expected_bank_hash(),Some(expected_hash));
                dump(&bank,dest,"footer");#[cfg(save_observer)] capture.mark(slot,"footer");
            }
            stages.on_entry_batch(&migration,slot,&views,last).expect("entry order");
            if last {bank.register_tick(&entry.hash);}
            if tight_mode {
                for tx in &entry.transactions {let i=waiting.len();let (signed,want)=&rows[i];assert_eq!(tx,signed);waiting.push((i,tx,want));}
                continue;
            }
            for tx in &entry.transactions{
                let (signed,want)=&rows[n];assert_eq!(tx,signed);
                let msg=tx.message.hash();
                let bh=tx.message.recent_blockhash();
                let sig=&tx.signatures[0];
                {
                    let c=bank.status_cache.read().unwrap();
                    assert!(c.get_status(&msg,bh,&bank.ancestors).is_none());
                    assert!(c.get_status(sig,bh,&bank.ancestors).is_none());
                }
                let p0=pump::counts();
                let mut rr=execute(&bank,n,tx,want,&mut None);
                let p1=pump::counts();
                let ns=LAST_TX.swap(0,Relaxed);
                assert!(ns>0);
                trace.push((slot,n,ns,p1[0]-p0[0],p1[1]-p0[1]));
                if rr["committed"]==true{
                    let c=bank.status_cache.read().unwrap();
                    let stored=c.get_status(sig,bh,&bank.ancestors).expect("committed signature");
                    assert_eq!(stored.0,slot);assert_eq!(json!(stored.1.as_ref().err()),rr["status"]);
                    let m=c.get_status(&msg,bh,&bank.ancestors);
                    if tx.uses_durable_nonce(){nonce_count+=1;assert_eq!(m,None);}else{assert_eq!(m,Some(stored));}
                }
                if audit69 && p1!=p0 {eprintln!("ROUTE66 {slot} {n} {} {}",p1[0]-p0[0],p1[1]-p0[1]);}
                rr["proxy_vote_input"]=json!(false);rr["slot_hashes_loaded"]=json!(true);
                if !rr["diff"].as_object().unwrap().is_empty() || rr["committed"]!=true{
                    mismatches+=1;
                    if mismatches<5{eprintln!("receipt mismatch {slot} {n} {:?}",rr["diff"].as_object().unwrap().keys().collect::<Vec<_>>());}
                }
                failed+=usize::from(!rr["status"].is_null());
                writeln!(receipts,"{rr}").unwrap();n+=1;count+=1;
                if n%64==0{receipts.flush().unwrap();eprintln!("slot={} signed={} mismatches={}",slot,n,mismatches);}
            }
        }
        receipts.flush().unwrap();
        placement.finish(slot);
        stages.on_final(&migration,slot,slot-1).expect("missing terminal marker");drop(stages);
        assert!(bank.is_complete());assert_eq!(bank.last_blockhash(),tip);
        bank.set_block_id(Some(block.id.into()));
        assert_eq!(bank.expected_bank_hash(),Some(expected_hash));
        let freeze=bank.freeze_and_verify_bank_hash();
        dump(&bank,dest,"frozen");#[cfg(save_observer)] capture.mark(slot,"frozen");
        eprintln!("NATIVE {}",json!({"slot":slot,"transactions":n,"sig":bank.signature_count(),"block_id":bank.block_id().unwrap().to_string(),
         "expected":expected_hash.to_string(),"actual":bank.hash().to_string(),"lt":bank.get_snapshot_hash().0.to_string(),
         "cap":bank.capitalization(),"match":freeze.is_ok(),"receipt_mismatches":mismatches,"cumulative_failures":failed}));
        freeze.expect("native historical hash");assert_eq!(bank.hash(),expected_hash);assert_eq!(expected_hash,row.bank_hash);good+=1;
        assert!(mismatches==0||judge::go_on(),"{mismatches} receipts differ from the recorded ones up to slot {slot}");
        // Observe a copy of the frozen bank fields. Never write a snapshot or mutate the bank.
        #[cfg(save_observer)]
        if slot>P+8 {
            let package=solana_runtime::snapshot_package::SnapshotPackage::new(
                agave_snapshots::SnapshotKind::Fastboot,&bank,Vec::new(),Vec::new());
            let fields=package.bank_snapshot_package.bank_fields;
            assert_eq!((fields.slot,fields.hash),(slot,expected_hash));
            let lt=fields.accounts_lt_hash.0;
            assert_eq!(lt.checksum().to_string(),bank.get_snapshot_hash().0.to_string());
            assert_eq!(lt.0.len(),1024);
            let mut file=output(dest,&format!("{slot}.lthash"));
            for word in lt.0 {file.write_all(&word.to_le_bytes()).unwrap();}
            file.flush().unwrap();
        }
        assert_eq!((count,failed),row.sums);
        {
            let mut c=bank.status_cache.write().unwrap();
            c.add_root(slot);
            roots.insert(slot);if roots.len()>300 {roots.pop_first();}
            assert!(roots.len()==300&&roots.iter().eq(c.roots().iter().copied().collect::<BTreeSet<_>>().iter()));
            eprintln!("STATUS77 {slot} {n} {nonce_count} {}",c.roots().len());
        }
        if let Some(c)=&mut cached {cache.push(c.after_slot(&bank));}
        parent=working.clone();
        slot_ns.push(slot_start.elapsed().as_nanos());
    }
    let ceil=prof::finish();
    let shutdown=Instant::now();
    pump::finish();
    router::finish();
    if only {
        router::verify_selection();
        #[cfg(save_observer)] measure::dump(dest);
    }
    receipts.flush().unwrap();drop(receipts);
    let finish_ns=shutdown.elapsed().as_nanos();
    let window_ns=span.elapsed().as_nanos();
    let usage1=thread_usage();
    if let Some(g)=std::env::var_os("RS_GATE") {fs::write(format!("{}.done",g.to_str().unwrap()),b"").unwrap();}
    let mut f=output(dest,"times.csv");
    writeln!(f,"slot,index,tx_ns,pump_calls,child_requests").unwrap();
    let mut tx_ns=0u64;
    for (slot,i,ns,calls,child) in trace {
        tx_ns+=ns;
        writeln!(f,"{slot},{i},{ns},{calls},{child}").unwrap();
    }
    f.flush().unwrap();
    #[cfg(feature = "fastalloc")] let left=fastalloc::left();
    #[cfg(not(feature = "fastalloc"))] let left=0usize;
    eprintln!("METRIC {}",json!({"reserve_mb":reserve,"reserve_left_mb":left,"cache_inside":cached.as_ref().map(|c|c.inside.to_vec()),"without_code":cached.as_ref().map(|c|c.without_code.to_vec()),"faults":usage1.0-usage0.0,"kernel_ns":usage1.1-usage0.1,"init_ns":init_ns,"prefill_ns":prefill_ns,"window_ns":window_ns,
        "bind_ns":bind_ns,"finish_ns":finish_ns,"slot_ns":slot_ns,"tx_ns":tx_ns,"cache":cache}));
    eprintln!("CEIL {ceil}");
    eprintln!("SLOTS {}",json!(slots));
    eprintln!("CLOCK {}",rate.report());
    eprintln!("JUDGE {}",judge::report(count,failed,mismatches,good,recorded));
    eprintln!("SIGT {}",sigt::report());
    eprintln!("PUMP66 {:?}",pump::counts());
    eprintln!("LOADER66 {:?}",router::counts());
    #[cfg(save_observer)] capture.finish();
    let sums=window::row(P+window::n()).sums;
    assert_eq!((count,failed,good as u64),(sums.0,sums.1,window::n()));
    assert_eq!(mismatches,0,"receipts differ from the recorded ones");
    eprintln!("PASS native component transitions on sparse prior, not full restoration");
}
