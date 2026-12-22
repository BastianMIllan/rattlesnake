// Observer only. Single bank dispatch thread. Track in call order, then serialize
// after the final transaction. A child's time belongs exclusively to that child.
use std::{cell::RefCell,io::Write,time::Instant};
use solana_pubkey::Pubkey;
use sha2::{Digest,Sha256};
#[derive(Default)]
struct Trace {
    slot:u64, index:usize, rows:Vec<Row>, parent:Option<usize>
}
struct Row {
    slot:u64,index:usize,parent:Option<usize>,depth:usize,
    key:Pubkey,input:[u8;32],pre:u64,left:u64,err:bool,
    kind:u8,elapsed:u64,children:u64
}
thread_local! {static TRACE:RefCell<Trace>=RefCell::new(Trace::default());}
pub fn start(slot:u64,index:usize){
    TRACE.with(|x|{let mut t=x.borrow_mut();assert!(t.parent.is_none());
        if t.rows.capacity()==0{t.rows.reserve_exact(30000);}
        t.slot=slot;t.index=index;
    });
}
pub struct Span(usize,Instant);
pub fn enter(depth:usize,key:Pubkey,data:&[u8],pre:u64)->Span {
    let input=Sha256::digest(data).into();
    let i=TRACE.with(|x|{
        let mut t=x.borrow_mut();
        let i=t.rows.len();assert!(i<30000 && t.slot>crate::window::p());
        let row=Row{slot:t.slot,index:t.index,parent:t.parent,depth,key,input,pre,left:0,err:false,kind:0,elapsed:0,children:0};
        if let Some(j)=t.parent{assert!(t.rows[j].depth<depth);}
        t.rows.push(row);t.parent=Some(i);i
    });
    Span(i,Instant::now())
}
impl Span{
    pub fn finish(self,kind:u8,left:u64,err:bool){
        let ns=self.1.elapsed().as_nanos()as u64;
        TRACE.with(|x|{
            let mut t=x.borrow_mut();
            assert_eq!(t.parent,Some(self.0));
            let row=&mut t.rows[self.0];assert_eq!(row.elapsed,0);
            assert!(ns>0 && ns>=row.children && row.pre>=left);
            row.elapsed=ns;row.kind=kind;row.left=left;row.err=err;
            let p=row.parent;
            if let Some(j)=p{t.rows[j].children+=ns;}
            t.parent=p;
        })
    }
}
pub fn dump(dest:&std::path::Path){
    TRACE.with(|x|{
        let t=x.borrow();assert!(t.parent.is_none());
        let mut f=crate::output(dest,"calls.csv");
        writeln!(f,"call,slot,tx,parent,depth,program,input,pre,left,error,route,total_ns,child_ns").unwrap();
        for (i,r)in t.rows.iter().enumerate(){
            assert!(r.elapsed>0);
            let code=u128::from_be_bytes(r.input[..16].try_into().unwrap());
            let tail=u128::from_be_bytes(r.input[16..].try_into().unwrap());
            writeln!(f,"{i},{},{},{},{},{},{code:032x}{tail:032x},{},{},{},{},{},{}",r.slot,r.index,r.parent.map(|a|a as i32).unwrap_or(-1),r.depth,r.key,r.pre,r.left,r.err as u8,r.kind,r.elapsed,r.children).unwrap();
        }
        f.flush().unwrap();
    });
}
