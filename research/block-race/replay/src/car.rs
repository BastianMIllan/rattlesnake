//! One block as the public archive (Old Faithful, epoch CAR file) holds it: transactions as signed, entries, header, footer, block id and the
//! receipts. Every object is checked against its own content id, every byte is accounted for, an unknown field stops the program.
//! The same file in every arm. Nothing here runs inside the clock.
use super::*;
use solana_transaction_error::TransactionError;

enum C<'a> {U(u64),B(&'a [u8]),A(Vec<C<'a>>),Other}
fn cbor<'a>(b:&'a [u8],i:&mut usize)->C<'a> {
    let h=b[*i];*i+=1;
    let v=match h&31 {
        a@0..24=>a as u64,
        a@24..=27=>{let n=1usize<<(a-24);let v=b[*i..*i+n].iter().fold(0u64,|s,x|s<<8|*x as u64);*i+=n;v}
        _=>panic!("length form in the archive"),
    };
    match h>>5 {
        0=>C::U(v),
        1=>C::Other,
        2=>{let s=&b[*i..*i+v as usize];*i+=v as usize;C::B(s)}
        3=>{*i+=v as usize;C::Other}
        4=>C::A((0..v).map(|_|cbor(b,i)).collect()),
        6=>cbor(b,i),
        7=>C::Other,
        _=>panic!("kind of object in the archive"),
    }
}
impl<'a> C<'a> {
    fn list(&self)->&[C<'a>] {let C::A(v)=self else {panic!("list expected")};v}
    fn num(&self)->u64 {let C::U(v)=self else {panic!("number expected")};*v}
    fn bytes(&self)->&'a [u8] {let C::B(v)=self else {panic!("bytes expected")};v}
    /// a payload that is not split over several objects
    fn frame(&self)->&'a [u8] {
        let f=self.list();
        assert_eq!(f[0].num(),6);
        let whole=matches!(&f[2],C::Other|C::U(1))&&match &f[3] {C::Other=>true,C::A(v)=>v.is_empty(),_=>false};
        assert!(whole&&f.len()==5,"payload split over several objects");
        f[4].bytes()
    }
}
fn varint(b:&[u8],i:&mut usize)->u64 {
    let (mut v,mut s)=(0u64,0);
    loop {let x=b[*i];*i+=1;v|=((x&127) as u64)<<s;if x<128 {return v;}s+=7;assert!(s<64);}
}
enum P<'a> {N(u64),B(&'a [u8]),F}
impl<'a> P<'a> {
    fn n(&self)->u64 {let P::N(v)=self else {panic!("number expected")};*v}
    fn b(&self)->&'a [u8] {let P::B(v)=self else {panic!("bytes expected")};v}
    fn s(&self)->String {String::from_utf8(self.b().to_vec()).expect("text in a receipt")}
    fn key(&self)->Pubkey {Pubkey::from(<[u8;32]>::try_from(self.b()).expect("address in a receipt"))}
    fn nums(&self,out:&mut Vec<u64>) {match self {P::N(v)=>out.push(*v),P::B(b)=>{let mut i=0;while i<b.len() {out.push(varint(b,&mut i));}}P::F=>panic!()}}
}
/// the fields of a protobuf message
fn fields(b:&[u8])->Vec<(u64,P<'_>)> {
    let (mut i,mut out)=(0,vec![]);
    while i<b.len() {
        let t=varint(b,&mut i);
        let v=match t&7 {
            0=>P::N(varint(b,&mut i)),
            1=>{i+=8;P::F}
            2=>{let n=varint(b,&mut i) as usize;let s=&b[i..i+n];i+=n;P::B(s)}
            5=>{i+=4;P::F}
            _=>panic!("wire type in a receipt"),
        };
        out.push((t>>3,v));
    }
    assert_eq!(i,b.len());
    out
}
#[derive(Clone,PartialEq,Debug)]
pub struct Inner {pub program:u32,pub accounts:Vec<u8>,pub data:Vec<u8>,pub height:Option<u32>}
#[derive(Clone,PartialEq,Debug)]
pub struct Token {pub index:u32,pub mint:String,pub amount:String,pub decimals:u32,pub owner:String,pub program:String}
/// what the network's node recorded about one transaction (TransactionStatusMeta)
#[derive(Clone,PartialEq,Debug,Default)]
pub struct Receipt {
    pub err:Option<TransactionError>,pub fee:u64,pub units:Option<u64>,
    pub pre:Vec<u64>,pub post:Vec<u64>,pub pre_token:Vec<Token>,pub post_token:Vec<Token>,
    /// the whole log, not cut
    pub logs:Vec<String>,
    pub inner:Vec<(u32,Vec<Inner>)>,pub ret:Option<(Pubkey,Vec<u8>)>,
    pub writable:Vec<Pubkey>,pub readonly:Vec<Pubkey>,
}
fn token(b:&[u8])->Token {
    let mut t=Token{index:0,mint:String::new(),amount:String::new(),decimals:0,owner:String::new(),program:String::new()};
    for (f,v) in fields(b) {match f {
        1=>t.index=v.n() as u32,2=>t.mint=v.s(),4=>t.owner=v.s(),5=>t.program=v.s(),
        3=>for (g,w) in fields(v.b()) {match g {2=>t.decimals=w.n() as u32,3=>t.amount=w.s(),1|4=>{} _=>panic!("unknown field {g} in a token amount")}},
        _=>panic!("unknown field {f} in a token balance")}}
    t
}
fn receipt(b:&[u8])->Receipt {
    let mut r=Receipt::default();
    for (f,v) in fields(b) {match f {
        1=>for (g,w) in fields(v.b()) {
            assert_eq!(g,1);
            let e:TransactionError=bincode::deserialize(w.b()).expect("error in a receipt");
            assert_eq!(bincode::serialize(&e).unwrap(),w.b());
            r.err=Some(e);
        },
        2=>r.fee=v.n(),3=>v.nums(&mut r.pre),4=>v.nums(&mut r.post),
        5=>{
            let (mut index,mut list)=(0,vec![]);
            for (g,w) in fields(v.b()) {match g {
                1=>index=w.n() as u32,
                2=>{
                    let mut x=Inner{program:0,accounts:vec![],data:vec![],height:None};
                    for (h,y) in fields(w.b()) {match h {1=>x.program=y.n() as u32,2=>x.accounts=y.b().to_vec(),3=>x.data=y.b().to_vec(),4=>x.height=Some(y.n() as u32),_=>panic!("unknown field {h} in an inner instruction")}}
                    list.push(x);
                }
                _=>panic!("unknown field {g} in inner instructions")}}
            r.inner.push((index,list));
        }
        6=>r.logs.push(v.s()),7=>r.pre_token.push(token(v.b())),8=>r.post_token.push(token(v.b())),
        12=>r.writable.push(v.key()),13=>r.readonly.push(v.key()),
        14=>{
            let (mut id,mut data)=(None,vec![]);
            for (g,w) in fields(v.b()) {match g {1=>id=Some(w.key()),2=>data=w.b().to_vec(),_=>panic!("unknown field {g} in return data")}}
            r.ret=Some((id.expect("program of the return data"),data));
        }
        // "not recorded" flags: only the one for return data may be set
        10|11=>assert_eq!(v.n(),0,"the archive has no logs or inner instructions for a transaction"),
        15=>assert!(v.n()<=1),
        16=>r.units=Some(v.n()),17=>{} // cost units: a figure of the block builder, not a result of the execution
        _=>panic!("unknown field {f} in a receipt")}}
    r
}
pub struct Block {
    pub slot:u64,pub parent:u64,pub height:u64,pub header:Vec<u8>,pub footer:Vec<u8>,pub id:Hash,
    pub entries:Vec<Entry>,pub tx:Vec<Case>,
}
impl Block {
    /// bank hash that the leader signed for this slot
    pub fn bank_hash(&self)->Hash {Hash::new_from_array(self.footer[6..38].try_into().unwrap())}
    pub fn parent_id(&self)->Hash {Hash::new_from_array(self.header[14..46].try_into().unwrap())}
    pub fn tip(&self)->Hash {self.entries.last().unwrap().hash}
}
pub fn block(raw:&[u8],slot:u64)->Block {
    let (mut i,mut objects,mut head)=(0,HashMap::<&[u8],C>::new(),None);
    while i<raw.len() {
        let n=varint(raw,&mut i) as usize;let o=&raw[i..i+n];i+=n;
        assert!(o[..4]==[1,0x71,0x12,0x20]&&Sha256::digest(&o[36..])[..]==o[4..36],"content id in slot {slot}");
        let mut at=36;let c=cbor(o,&mut at);assert_eq!(at,n);
        if c.list()[0].num()==2 {assert!(head.replace(&o[..36]).is_none(),"two blocks in one piece");}
        objects.insert(&o[..36],c);
    }
    let find=|c:&C|{let b=c.bytes();let b=if b.len()==37 {assert_eq!(b[0],0);&b[1..]} else {b};objects.get(b).expect("object of the block")};
    let head=objects[head.expect("block object")].list();
    assert_eq!(head[1].num(),slot);
    let meta=head[4].list();
    let mark=meta[3].list();
    assert_eq!((meta.len(),mark.len()),(5,2),"header and footer of slot {slot}");
    let (mut entries,mut tx)=(vec![],Vec::<Case>::new());
    for e in head[3].list() {
        let e=find(e).list();
        assert_eq!(e[0].num(),1);
        let mut own=vec![];
        for t in e[3].list() {
            let t=find(t).list();
            assert_eq!((t[0].num(),t[3].num(),t[4].num()),(0,slot,tx.len() as u64),"order of the transactions");
            let wire=t[1].frame();
            let x:VersionedTransaction=wincode::deserialize(wire).expect("signed transaction");
            assert_eq!(wincode::serialize(&x).unwrap(),wire);
            let m=receipt(&zstd::decode_all(t[2].frame()).expect("receipt"));
            let all=expected(&x,&m).len();
            assert_eq!((m.pre.len(),m.post.len()),(all,all));
            own.push(x.clone());tx.push((x,m));
        }
        entries.push(Entry{num_hashes:e[1].num(),hash:Hash::new_from_array(e[2].bytes().try_into().unwrap()),transactions:own});
    }
    Block{slot,parent:meta[0].num(),height:meta[2].num(),header:mark[0].bytes().to_vec(),footer:mark[1].bytes().to_vec(),
        id:Hash::new_from_array(meta[4].bytes().try_into().unwrap()),entries,tx}
}
