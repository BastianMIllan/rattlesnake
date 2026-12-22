//! One window of real blocks. Everything the replay knows about its slots comes from the folder RS_WINDOW, made by windows/tools/collect.py;
//! no constant of a particular window is in this program. Every file must have the SHA-256 that harness/window.json gives for it.
//! The same file in every arm. Nothing here runs inside the clock.
use super::*;
use std::{path::PathBuf,sync::OnceLock};

pub struct Row {
    pub slot:u64,
    /// place in the leader schedule, place in the published rank map (equal stakes are ordered differently there)
    pub rank:usize,pub bls:usize,pub id:Pubkey,pub vote:Pubkey,
    pub n:usize,pub entries:usize,pub failed:usize,pub signatures:u64,
    /// transactions and failed ones from the start of the window to the end of this slot
    pub sums:(usize,usize),
    pub bank_hash:Hash,pub block_id:Hash,pub blockhash:Hash,
}
pub struct Window {pub dir:PathBuf,pub j:Value,pub sha:String,pub p:u64,pub n:u64,pub epoch:u64,lead:Row,rows:Vec<Row>}
static W:OnceLock<Window>=OnceLock::new();
pub fn get()->&'static Window {W.get_or_init(load)}
/// the parent slot: its state is the start of the replay
pub fn p()->u64 {get().p}
/// number of slots
pub fn n()->u64 {get().n}
pub fn row(slot:u64)->&'static Row {
    let w=get();
    if slot==w.p {&w.lead} else {assert!(slot>w.p && slot<=w.p+w.n,"slot {slot} is not in the window");&w.rows[(slot-w.p-1) as usize]}
}
fn u(v:&Value)->u64 {v.as_u64().unwrap_or_else(||panic!("not a number in window.json: {v}"))}
fn hash(v:&Value)->Hash {v.as_str().unwrap().parse().unwrap()}
fn load()->Window {
    let dir=PathBuf::from(std::env::var_os("RS_WINDOW").expect("RS_WINDOW=folder of the window (made by windows/tools/collect.py)"));
    let raw=fs::read(dir.join("harness/window.json")).unwrap_or_else(|e|panic!("{}: {e}",dir.join("harness/window.json").display()));
    let j:Value=serde_json::from_slice(&raw).unwrap();
    assert_eq!(j["format"],1);
    assert_eq!(j["shred_version"],SHRED);
    let (p,n)=(u(&j["parent"]["slot"]),u(&j["count"]));
    let lead=|l:&Value|(u(&l["rank"]) as usize,u(&l["bls_rank"]) as usize,key(l["id"].as_str().unwrap()),key(l["vote"].as_str().unwrap()));
    let (rank,bls,id,vote)=lead(&j["parent_leader"]);
    let first=Row{slot:p,rank,bls,id,vote,n:0,entries:0,failed:0,signatures:0,sums:(0,0),bank_hash:hash(&j["parent"]["bank_hash"]),block_id:hash(&j["parent"]["block_id"]),blockhash:Hash::default()};
    let mut sums=(0,0);
    let rows:Vec<Row>=j["slots"].as_array().unwrap().iter().enumerate().map(|(i,r)|{
        let (rank,bls,id,vote)=lead(&r["leader"]);
        assert_eq!(u(&r["slot"]),p+1+i as u64,"a window has no skipped slots");
        let (n,failed)=(u(&r["transactions"]) as usize,u(&r["failed"]) as usize);
        sums=(sums.0+n,sums.1+failed);
        assert_eq!(r["cumulative"],json!([sums.0,sums.1]));
        Row{slot:p+1+i as u64,rank,bls,id,vote,n,entries:u(&r["entries"]) as usize,failed,signatures:u(&r["signatures"]),sums,
            bank_hash:hash(&r["bank_hash"]),block_id:hash(&r["block_id"]),blockhash:hash(&r["blockhash"])}
    }).collect();
    assert_eq!(rows.len() as u64,n);assert!(n>0);
    assert_eq!(j["totals"],json!([sums.0,sums.1]));
    let epoch=u(&j["parent"]["epoch"]);
    assert_eq!((p/432_000,(p+n)/432_000),(epoch,epoch),"a window stays inside one epoch");
    Window{dir,sha:sha(&raw),j,p,n,epoch,lead:first,rows}
}
/// a file of the window, checked against window.json
pub fn read(rel:&str)->Vec<u8> {
    let w=get();
    let want=w.j["files"][rel].as_str().unwrap_or_else(||panic!("{rel} is not listed in window.json"));
    let b=fs::read(w.dir.join(rel)).unwrap_or_else(|e|panic!("{rel}: {e}"));
    assert_eq!(sha(&b),want,"{rel} is not the file that window.json describes");
    b
}
pub fn text(rel:&str)->Value {serde_json::from_slice(&read(rel)).unwrap()}

/// The accounts of the parent state in six groups, and every key the collector asked for (present or absent).
pub fn state()->([Map;6],BTreeSet<Pubkey>) {
    let manifest=text("harness/state.json");
    let bytes=read("harness/state.bin");
    assert_eq!(sha(&bytes),manifest["sha256"].as_str().unwrap());
    let mut raw=&bytes[..];assert_eq!(&take::<8>(&mut raw),b"RSLOTD01");
    let mut sets:[Map;6]=Default::default();
    let mut seen=BTreeMap::new();
    loop {
        let [tag]=take(&mut raw);
        if tag==255{break}
        let group=usize::from(tag&127);
        assert!(group<6);
        let id=Pubkey::from(take::<32>(&mut raw));
        assert!(seen.insert(id,group).is_none(),"{id} is there twice");
        if tag>=128{continue}
        let owner=Pubkey::from(take::<32>(&mut raw));
        let lamports=u64::from_le_bytes(take(&mut raw));
        let rent_epoch=u64::from_le_bytes(take(&mut raw));
        let [exe]=take(&mut raw);
        let len=u32::from_le_bytes(take(&mut raw)) as usize;
        assert!(len<=10_485_760&&exe<=1&&lamports>0);
        let (data,next)=raw.split_at(len);raw=next;
        sets[group].insert(id,Account{lamports,rent_epoch,owner,executable:exe==1,data:data.to_vec()});
    }
    assert!(raw.is_empty());
    assert_eq!(manifest["slot"],p());
    let mut groups=BTreeSet::new();
    for f in manifest["inputs"].as_object().unwrap().values(){
        let g=u(&f["kind"]) as usize;
        assert!(g<6&&groups.insert(g));
        assert_eq!(f["live"],sets[g].len());
        assert_eq!(f["records"],seen.values().filter(|x|**x==g).count());
    }
    assert_eq!(groups.len(),6);
    eprintln!("STATE {} records, {} present",seen.len(),sets.iter().map(|s|s.len()).sum::<usize>());
    (sets,seen.into_keys().collect())
}
/// the blockhash queue of the parent: 301 entries, oldest first
fn hashes(data:&[Value])->Vec<(Hash,u64)> {
    assert_eq!(data.len(),301);
    let mut seen=BTreeSet::new();
    data.iter().map(|i|{
        let h=hash(&i["hash"]);
        assert!(seen.insert(h));
        (h,u(&i["fee"]))
    }).collect()
}
/// The bank of the parent as Agave reads it from the snapshot, against everything else that is known about it.
pub fn parent()->(BankFieldsToDeserialize,HashMap<u64,VersionedEpochStakes>) {
    let w=get();let q=&w.j["parent"];
    read(&format!("parent/metadata-only/{}",q["archive"].as_str().unwrap()));
    let cfg=SnapshotConfig{
        full_snapshot_archives_dir:w.dir.join("parent/metadata-only"),
        incremental_snapshot_archives_dir:"tmp/incremental".into(),bank_snapshots_dir:"tmp/bank".into(),
        use_direct_io:false,use_registered_io_uring_buffers:false,..Default::default()};
    let mut f=bank_fields_from_snapshot_archives(&cfg).unwrap();
    assert_eq!(f.hash,w.lead.bank_hash);
    let epochs:HashMap<_,VersionedEpochStakes>=std::mem::take(&mut f.versioned_epoch_stakes).into_iter().map(|(e,v)|(e,v.into())).collect();
    assert_eq!(epochs.len(),q["epoch_stakes"].as_object().unwrap().len());
    // the validators of the epoch: snapshot against the published rank map
    let e=&epochs[&w.epoch];let ranks=e.bls_pubkey_to_rank_map();
    let map=text(&format!("parent/mainnet-rank-map-{}.json",w.epoch));
    assert_eq!(map["epoch"],w.epoch);assert_eq!(map["shred_version"],SHRED);
    let list=map["entries"].as_array().unwrap();
    assert_eq!(ranks.len(),list.len());assert_eq!(map["total_stake"],e.total_stake());
    assert_eq!(q["epoch_stakes"][w.epoch.to_string()],list.len());
    for (i,entry) in ranks.iter(){
        let r=&list[usize::from(i)];
        assert_eq!(r["rank"],i);
        assert_eq!(r["vote_pubkey"],entry.vote_account_pubkey.to_string());
        assert_eq!(r["node_pubkey"],entry.node_pubkey.to_string());
        assert_eq!(r["stake"],entry.stake.get().get());
        let vote=&e.stakes().vote_accounts().as_ref()[&entry.vote_account_pubkey].1;
        assert_eq!(r["bls_pubkey"],bs58::encode(vote.vote_state_view().bls_pubkey_compressed().unwrap()).into_string());
    }
    // the leaders: schedule file, window.json and rank map
    let schedule=read(&format!("parent/schedule-{}.bin",w.epoch));
    assert_eq!(schedule.len(),216_000);
    for slot in w.p..=w.p+w.n {
        let r=row(slot);
        let at=2*((slot%432_000)/4) as usize;
        assert_eq!(u16::from_le_bytes(schedule[at..at+2].try_into().unwrap()) as usize,r.rank);
        assert_eq!(list[r.bls]["node_pubkey"],r.id.to_string());
        assert_eq!(list[r.bls]["vote_pubkey"],r.vote.to_string());
    }
    assert_eq!(q["lattice_checksum"],f.accounts_lt_hash.0.checksum().to_string());
    assert_eq!(f.slot,w.p);assert_eq!(q["block_height"],f.block_height);
    assert_eq!(q["capitalization"],f.capitalization);assert_eq!(q["signature_count"],f.signature_count);
    assert_eq!(q["accounts_data_len"],f.accounts_data_len);assert_eq!(q["ticks_per_slot"],f.ticks_per_slot);
    assert_eq!(f.max_tick_height,(w.p+1)*f.ticks_per_slot);assert_eq!(f.tick_height,f.max_tick_height);
    assert_eq!(f.leader_id,w.lead.id);
    assert_eq!(f.block_id,Some(w.lead.block_id.into()));
    let old=hashes(text("parent/hashes.json").as_array().unwrap());
    for (j,(h,fee)) in old.iter().rev().enumerate(){assert_eq!(f.blockhash_queue.get_hash_age(h),Some(j as u64));assert_eq!(f.blockhash_queue.get_lamports_per_signature(h),Some(*fee));}
    assert_eq!(q["lamports_per_signature"],f.fee_rate_governor.lamports_per_signature);
    eprintln!("PARENT {} epoch {} ranks {} queue 301 lattice checksum as in the archive name",w.p,w.epoch,ranks.len());
    (f,epochs)
}
/// The blocks, read from the pieces of the block archive. Counts and hashes as window.json says.
pub fn blocks()->BTreeMap<u64,car::Block> {
    let w=get();
    let parent=car::block(&read(&format!("ledger/{}.car-slice",w.p)),w.p);
    assert_eq!(parent.id,w.lead.block_id);
    let (mut id,mut tip,mut height)=(parent.id,parent.tip(),parent.height);
    assert_eq!(w.j["parent"]["block_height"],height);
    let mut cut=(0usize,0usize);
    let out:BTreeMap<u64,car::Block>=(w.p+1..=w.p+w.n).map(|slot|{
        let r=row(slot);
        let b=car::block(&read(&format!("ledger/{slot}.car-slice")),slot);
        assert_eq!((b.parent,b.height),(slot-1,height+1));
        assert_eq!((b.id,b.bank_hash(),b.tip()),(r.block_id,r.bank_hash,r.blockhash));
        assert_eq!(b.parent_id(),id,"block id chain at {slot}");
        assert_eq!((b.tx.len(),b.entries.len()),(r.n,r.entries));
        assert_eq!(b.tx.iter().filter(|x|x.1.err.is_some()).count(),r.failed);
        assert_eq!(b.tx.iter().map(|x|x.0.signatures.len() as u64).sum::<u64>(),r.signatures);
        assert!(b.entries[0].verify(&tip),"first entry of {slot}");
        for m in b.tx.iter().map(|x|&x.1) {cut.0+=usize::from(judge::cut(&m.logs,Some(judge::LIMIT)).1);cut.1=cut.1.max(m.logs.iter().map(|l|l.len()).sum());}
        (id,tip,height)=(b.id,b.tip(),b.height);
        (slot,b)
    }).collect();
    let t=w.rows.last().unwrap().sums;
    eprintln!("WINDOW {}",json!({"dir":w.dir,"sha256":w.sha,"parent":w.p,"slots":w.n,"epoch":w.epoch,"transactions":t.0,"failed":t.1,
        "signatures":w.rows.iter().map(|r|r.signatures).sum::<u64>(),"units":out.values().flat_map(|b|b.tx.iter()).map(|x|x.1.units.unwrap_or(0)).sum::<u64>(),
        "logs_over_limit":cut.0,"longest_log":cut.1}));
    out
}
