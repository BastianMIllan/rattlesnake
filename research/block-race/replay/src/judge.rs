//! The judge: what an engine made against what the block archive recorded. The same file in every arm, called outside the clock.
//! Timed runs compare status, fee, compute units, logs, inner instructions, return data, the balance of the fee payer and the bank hash of every slot.
//! Audit runs (RS_AUDIT=1, the same loop with the same switches, not for timing) also read all accounts of every transaction before and after it and
//! compare lamports and token balances, and prove for every receipt that one changed value in any field is noticed.
use super::*;
use car::{Inner,Receipt,Token};
use solana_svm::transaction_commit_result::CommittedTransaction;
use spl_generic_token::{generic_token,is_known_spl_token_id};
use std::{cell::Cell,sync::OnceLock};

/// Agave's own limit for the log of one transaction. The node that wrote the archive kept whole logs, so this is the one place where a correct
/// replay differs from the recorded data. RS_LOGLIMIT=0 runs without the limit: then the whole logs have to be equal.
pub const LIMIT:usize=10_000;
fn flag(n:&str)->u64 {std::env::var(n).map_or(0,|v|v.parse().unwrap_or_else(|_|panic!("{n} is not a number")))}
pub fn limit()->Option<usize> {
    static L:OnceLock<usize>=OnceLock::new();
    Some(*L.get_or_init(||match std::env::var("RS_LOGLIMIT") {Err(_)=>LIMIT,Ok(v) if v=="0"=>usize::MAX,Ok(v)=>panic!("RS_LOGLIMIT={v}: only 0 is known")}))
}
pub fn audit()->bool {static A:OnceLock<bool>=OnceLock::new();*A.get_or_init(||flag("RS_AUDIT")!=0)}
/// report differences and go on to the end of the slot
pub fn go_on()->bool {flag("RS_GO_ON")!=0}
/// the rule of solana-svm-log-collector: a line that would bring the sum to the limit is left out, the first time with a remark; later shorter lines may fit
pub fn cut(full:&[String],limit:Option<usize>)->(Vec<String>,bool) {
    let limit=limit.unwrap_or(usize::MAX);
    let (mut out,mut sum,mut said)=(vec![],0usize,false);
    for l in full {
        if sum+l.len()>=limit {if !said {out.push("Log truncated".to_owned());said=true;}} else {sum+=l.len();out.push(l.clone());}
    }
    (out,said)
}
/// every key that the collector asked for (present or absent)
pub static KNOWN:OnceLock<BTreeSet<Pubkey>>=OnceLock::new();
/// decimals of a token whose mint account no transaction of the window names: the number is a remark of the RPC node, not a result of the execution
const NOT_COLLECTED:u32=u32::MAX;
thread_local! {static CUT:Cell<u64>=const{Cell::new(0)};static CHANGES:Cell<u64>=const{Cell::new(0)};static TOKENS:Cell<u64>=const{Cell::new(0)};static LAMPORTS:Cell<u64>=const{Cell::new(0)};static NO_MINT:Cell<u64>=const{Cell::new(0)};}
fn inner(r:&CommittedTransaction)->Option<Vec<(u32,Vec<Inner>)>> {
    r.inner_instructions.as_ref().map(|all|all.iter().enumerate().filter(|(_,v)|!v.is_empty()).map(|(i,v)|(i as u32,v.iter().map(|x|Inner{
        program:x.instruction.program_id_index.into(),accounts:x.instruction.accounts.to_vec(),data:x.instruction.data.to_vec(),height:Some(x.stack_height.into())}).collect())).collect())
}
fn logs(r:&CommittedTransaction)->Option<Vec<String>> {r.log_messages.as_ref().map(|v|v.iter().map(|x|x.to_string()).collect())}
/// names of the fields that differ
fn differ(m:&Receipt,r:&CommittedTransaction,rec:bool,want:&[String],have:&Option<Vec<String>>,calls:&Option<Vec<(u32,Vec<Inner>)>>)->Vec<&'static str> {
    let mut bad=vec![];
    let mut same=|name,ok:bool|if !ok {bad.push(name)};
    same("status",m.err.as_ref()==r.status.as_ref().err());
    same("fee",m.fee==r.fee_details.total_fee());
    same("units",m.units==Some(r.executed_units));
    same("payer",r.fee_payer_post_balance.is_none_or(|b|m.post[0]==b));
    if rec {
        same("logs",have.as_deref()==Some(want));
        same("inner",calls.as_ref()==Some(&m.inner));
        same("return",m.ret==r.return_data.as_ref().map(|x|(x.program_id,x.data.to_vec())));
    }
    bad
}
/// rec: logs, inner instructions and return data were recorded (as for RPC users)
pub fn receipt(m:&Receipt,r:&CommittedTransaction,rec:bool)->Vec<&'static str> {
    let (want,was_cut)=if rec {cut(&m.logs,limit())} else {(vec![],false)};
    let (have,calls)=(logs(r),inner(r));
    let bad=differ(m,r,rec,&want,&have,&calls);
    if rec&&was_cut {CUT.set(CUT.get()+1);}
    if audit()&&bad.is_empty() {
        // is every field looked at? one value of the recorded receipt changed at a time
        let test=|name:&str,f:&mut dyn FnMut(&mut Receipt)->bool|{
            let mut x=m.clone();
            if !f(&mut x) {return;}
            let want=if rec {cut(&x.logs,limit()).0} else {vec![]};
            if want==cut(&m.logs,limit()).0&&name=="logs" {return;} // a change behind the limit
            assert_eq!(differ(&x,r,rec,&want,&have,&calls),[name],"the judge did not notice a changed {name}");
            CHANGES.set(CHANGES.get()+1);
        };
        use solana_transaction_error::TransactionError::{AccountInUse,ProgramAccountNotFound};
        test("status",&mut|x|{x.err=if x.err.is_some() {None} else {Some(AccountInUse)};true});
        test("status",&mut|x|x.err.as_mut().is_some_and(|e|{*e=if *e==AccountInUse {ProgramAccountNotFound} else {AccountInUse};true}));
        test("fee",&mut|x|{x.fee^=1;true});
        test("units",&mut|x|{x.units=x.units.map(|u|u^1);x.units.is_some()});
        if r.fee_payer_post_balance.is_some() {test("payer",&mut|x|{x.post[0]^=1;true});}
        if rec {
            let n=m.logs.len();
            for k in [0,n/2,n.saturating_sub(1)] {test("logs",&mut|x|x.logs.get_mut(k).is_some_and(|l|{l.push('x');true}));}
            test("logs",&mut|x|x.logs.pop().is_some());
            test("inner",&mut|x|x.inner.pop().is_some());
            test("inner",&mut|x|x.inner.last_mut().is_some_and(|v|{v.0^=1;true}));
            test("inner",&mut|x|x.inner.last_mut().and_then(|v|v.1.last_mut()).is_some_and(|i|{i.program^=1;true}));
            test("inner",&mut|x|x.inner.last_mut().and_then(|v|v.1.last_mut()).and_then(|i|i.accounts.last_mut()).is_some_and(|a|{*a^=1;true}));
            test("inner",&mut|x|x.inner.last_mut().and_then(|v|v.1.last_mut()).and_then(|i|i.data.last_mut()).is_some_and(|a|{*a^=1;true}));
            test("inner",&mut|x|x.inner.last_mut().and_then(|v|v.1.last_mut()).and_then(|i|i.height.as_mut()).is_some_and(|a|{*a^=1;true}));
            test("return",&mut|x|x.ret.as_mut().and_then(|v|v.1.last_mut()).is_some_and(|a|{*a^=1;true}));
            test("return",&mut|x|{x.ret=if x.ret.is_some() {None} else {Some(Default::default())};true});
        }
    }
    bad
}
/// all accounts of a transaction as the bank has them now
pub struct Seen {native:Vec<u64>,token:Vec<Token>}
/// The balances as solana-svm's BalanceCollector finds them, but read from the bank between two transactions, so that no engine has to take part.
pub fn look(bank:&Bank,tx:&VersionedTransaction,m:&Receipt)->Seen {
    let keys=expected(tx,m);
    let all=snap(bank,&keys);
    let any=keys.iter().any(is_known_spl_token_id);
    let called=|i:usize|tx.message.instructions().iter().any(|x|usize::from(x.program_id_index)==i);
    let token=all.iter().enumerate().filter_map(|(i,a)|{
        let a=a.as_ref()?;
        if !any||called(i)||is_known_spl_token_id(&keys[i])||!is_known_spl_token_id(a.owner()) {return None;}
        let program=*a.owner();
        let generic_token::Account{mint,owner,amount}=generic_token::Account::unpack(a.data(),&program)?;
        let decimals=match bank.get_account(&mint) {
            Some(a) if *a.owner()==program=>generic_token::Mint::unpack(a.data(),&program)?.decimals.into(),
            None if !KNOWN.get().unwrap().contains(&mint)=>NOT_COLLECTED,
            _=>return None,
        };
        Some(Token{index:i as u32,mint:mint.to_string(),amount:amount.to_string(),decimals,owner:owner.to_string(),program:program.to_string()})
    }).collect();
    Seen{native:all.iter().map(|a|a.as_ref().map_or(0,|a|a.lamports())).collect(),token}
}
fn same_tokens(here:&[Token],recorded:&[Token])->bool {
    here.len()==recorded.len()&&here.iter().zip(recorded).all(|(a,b)|a==b||a.decimals==NOT_COLLECTED&&*a==Token{decimals:NOT_COLLECTED,..b.clone()})
}
pub fn balances(m:&Receipt,before:&Seen,after:&Seen)->Vec<&'static str> {
    let test=|m:&Receipt|{
        let mut bad=vec![];
        if before.native!=m.pre {bad.push("lamports before");}
        if after.native!=m.post {bad.push("lamports after");}
        if !same_tokens(&before.token,&m.pre_token) {bad.push("tokens before");}
        if !same_tokens(&after.token,&m.post_token) {bad.push("tokens after");}
        bad
    };
    let bad=test(m);
    LAMPORTS.set(LAMPORTS.get()+(m.pre.len()+m.post.len()) as u64);TOKENS.set(TOKENS.get()+(m.pre_token.len()+m.post_token.len()) as u64);
    NO_MINT.set(NO_MINT.get()+before.token.iter().chain(&after.token).filter(|t|t.decimals==NOT_COLLECTED).count() as u64);
    if bad.is_empty() {
        let change=|name:&str,f:&mut dyn FnMut(&mut Receipt)->bool|{
            let mut x=m.clone();
            if f(&mut x) {assert_eq!(test(&x),[name],"the judge did not notice changed {name}");CHANGES.set(CHANGES.get()+1);}
        };
        let n=m.pre.len()-1;
        change("lamports before",&mut|x|{x.pre[n]^=1;true});change("lamports after",&mut|x|{x.post[n]^=1;true});
        change("tokens before",&mut|x|x.pre_token.last_mut().is_some_and(|t|{t.amount.push('0');true}));
        change("tokens after",&mut|x|x.post_token.last_mut().is_some_and(|t|{t.amount.push('0');true}));
    }
    bad
}
/// where the first difference is, for people
pub fn explain(name:&str,m:&Receipt,r:&CommittedTransaction,seen:Option<&(Seen,Seen)>)->String {
    fn first<T:PartialEq+std::fmt::Debug>(a:&[T],b:&[T])->String {
        let i=a.iter().zip(b).position(|(x,y)|x!=y).unwrap_or(a.len().min(b.len()));
        format!("place {i} of {} and {}: recorded {:?} here {:?}",a.len(),b.len(),a.get(i),b.get(i))
    }
    let mut s=match name {
        "status"=>format!("recorded {:?} here {:?}",m.err,r.status),
        "fee"=>format!("recorded {} here {}",m.fee,r.fee_details.total_fee()),
        "units"=>format!("recorded {:?} here {}",m.units,r.executed_units),
        "payer"=>format!("recorded {} here {:?}",m.post[0],r.fee_payer_post_balance),
        "logs"=>first(&cut(&m.logs,limit()).0,&logs(r).unwrap_or_default()),
        "inner"=>first(&m.inner.iter().flat_map(|(i,v)|v.iter().map(move|x|(*i,x.clone()))).collect::<Vec<_>>(),&inner(r).unwrap_or_default().iter().flat_map(|(i,v)|v.iter().map(move|x|(*i,x.clone()))).collect::<Vec<_>>()),
        "return"=>format!("recorded {:?} here {:?}",m.ret,r.return_data),
        "lamports before"=>first(&m.pre,&seen.unwrap().0.native),"lamports after"=>first(&m.post,&seen.unwrap().1.native),
        "tokens before"=>first(&m.pre_token,&seen.unwrap().0.token),"tokens after"=>first(&m.post_token,&seen.unwrap().1.token),
        _=>String::new(),
    };
    if s.len()>900 {let mut k=900;while !s.is_char_boundary(k) {k-=1;}s.truncate(k);s.push_str(" ...");}
    s
}
pub fn report(count:usize,failed:usize,mismatches:usize,hashes:usize,rec:bool)->Value {
    json!({"transactions":count,"failed":failed,"mismatches":mismatches,"bank_hashes":hashes,"audit":audit(),"recorded":rec,"log_limit":if limit()==Some(LIMIT) {LIMIT} else {0},
        "logs_cut":CUT.get(),"lamport_values":LAMPORTS.get(),"token_values":TOKENS.get(),"decimals_not_checked":NO_MINT.get(),"changes_noticed":CHANGES.get()})
}
/// RS_SPOIL=sig:SLOT:INDEX : the engine gets this transaction with one changed bit in its first signature. Before the clock.
pub fn wire(slot:u64,items:&[(usize,&VersionedTransaction,&Receipt)],wires:&mut [Option<Vec<u8>>]) {
    let Ok(s)=std::env::var("RS_SPOIL") else {return};
    let a:Vec<&str>=s.split(":").collect();
    if a[0]!="sig"||a[1].parse::<u64>().unwrap()!=slot {return;}
    let i=a[2].parse::<usize>().unwrap();
    let mut t=items[i].1.clone();let mut x=<[u8;64]>::from(t.signatures[0]);x[40]^=1;t.signatures[0]=x.into();
    wires[i]=Some(wincode::serialize(&t).unwrap());
}
/// Negative controls. RS_SPOIL=receipt:SLOT:INDEX changes one recorded fee, sig:SLOT:INDEX one bit of a signature in the transaction that the engine
/// gets (see wire), entry:SLOT:INDEX one bit of a signature in the block, lamport:KEY one lamport and data:KEY:OFFSET one bit of an account in the parent state. Every one of them has to make the run fail.
pub fn spoil(blocks:&mut BTreeMap<u64,car::Block>,accounts:&mut BTreeMap<Pubkey,AccountSharedData>) {
    let Ok(s)=std::env::var("RS_SPOIL") else {return};
    eprintln!("SPOILED {s}");
    let a:Vec<&str>=s.split(':').collect();
    let num=|i:usize|a[i].parse::<u64>().unwrap();
    match a[0] {
        "receipt"=>blocks.get_mut(&num(1)).unwrap().tx[num(2) as usize].1.fee^=1,
        "sig"=>{} // see wire()
        "entry"=>{
            let b=blocks.get_mut(&num(1)).unwrap();let i=num(2) as usize;
            let t=&mut b.tx[i].0;let mut x=<[u8;64]>::from(t.signatures[0]);x[40]^=1;t.signatures[0]=x.into();
            let sig=t.signatures[0];
            let mut k=0;for e in &mut b.entries {for t in &mut e.transactions {if k==i {t.signatures[0]=sig;}k+=1;}}
        }
        "lamport"|"data"=>{
            let v=accounts.get_mut(&key(a[1])).expect("account of the parent state");
            let mut x=Account::from(v.clone());
            if a[0]=="lamport" {x.lamports^=1;} else {x.data[num(2) as usize]^=1;}
            *v=x.into();
        }
        _=>panic!("RS_SPOIL={s}"),
    }
}
