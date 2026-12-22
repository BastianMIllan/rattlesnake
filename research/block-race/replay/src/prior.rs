// Local diagnostic. Prior data only. No bank writes or live requests.
use solana_runtime::bank::{BankStatusCache,BankSlotDelta};
use solana_hash::Hash;
use solana_instruction_error::InstructionError;
use solana_transaction_error::TransactionError;
use wincode::{SchemaRead,SchemaWrite};
use std::{collections::{HashMap,BTreeSet},sync::{Arc,Mutex}};

include!("types.rs");
type Delta=(u64,bool,HashMap<Hash,(usize,Vec<([u8;20],Result<(),SerdeTransactionError>)>)>);
fn decode(bytes:&[u8])->Vec<BankSlotDelta>{
 let saved:Vec<Delta>=wincode::deserialize(bytes).unwrap();
 assert_eq!(saved.len(),300);
 assert_eq!(wincode::serialize(&saved).unwrap().len(),bytes.len());
 saved.into_iter().map(|(slot,root,map)|{
  let bucket=map.into_iter().map(|(key,(idx,v))|{
    (key,(idx,v.into_iter().map(|(k,r)|(k,r.map_err(TransactionError::from))).collect()))
  }).collect();
  (slot,root,Arc::new(Mutex::new(bucket)))
 }).collect()
}
pub(super) fn ordered(v:&[BankSlotDelta])->Vec<(u64,bool,Hash,usize,[u8;20],String)> {
 let mut out=vec![];
 for (s,b,m) in v {
  for (h,(k,rows))in m.lock().unwrap().iter(){
   for (key,r)in rows{
    out.push((*s,*b,*h,*k,*key,serde_json::to_string(r).unwrap()));
   }
  }
 }
 out.sort();out
}
fn valid(roots:&BTreeSet<u64>,d:&[BankSlotDelta])->bool{
 let actual:BTreeSet<_>=d.iter().map(|r|r.0).collect();
 actual.len()==d.len() && d.len()==300 && d.iter().all(|r|r.1 && r.0<=crate::window::p()) && &actual==roots
}
pub(super) fn restored()->BankStatusCache{
 let p=crate::window::p();
 let raw=crate::window::read("parent/status_cache");
 let hist=crate::window::read("parent/roots.bin");
 let roots:BTreeSet<_>=hist.chunks_exact(8).map(|b|u64::from_le_bytes(b.try_into().unwrap())).collect();
 let input=decode(&raw);
 assert!(valid(&roots,&input));
 let mut invalid=input.clone();invalid[0].1=false;assert!(!valid(&roots,&invalid));
 invalid=input.clone();invalid[0].0=p+1;assert!(!valid(&roots,&invalid));
 invalid[0].0=input[1].0;assert!(!valid(&roots,&invalid));
 invalid[0].0=p-500;assert!(!valid(&roots,&invalid));
 assert!(!valid(&roots,&input[1..]));
 let mut output=Vec::new();
 solana_runtime::serde_snapshot::serialize_status_cache_into(&mut output,&input).unwrap();
 let decoded=decode(&output);
 assert!(valid(&roots,&decoded));
 let mut cache=BankStatusCache::default();
 assert_eq!(cache.max_root_entries(),300);cache.append(&input);
 let delta=cache.root_slot_deltas();assert!(valid(&roots,&delta));
 let obs=ordered(&input);
 assert_eq!(obs,ordered(&decoded));assert_eq!(obs,ordered(&delta));
 cache
}
