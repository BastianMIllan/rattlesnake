// Bounded single-worker mailbox. The bank never maps the worker's memory.
// The process inherits only a fresh anonymous regular file on stdout.
// The kernel enforces a fixed maximum, including the input ticket.
// This adapter and its protocol are outside the Rattle executable proof.
use super::{get,read_n,R,Sha256,Digest};
use std::{fs::File,io::{self,Read},os::unix::fs::FileExt,process::Stdio};
use rustix::fs::{memfd_create,fcntl_add_seals,fcntl_get_seals,MemfdFlags,SealFlags};

const MAX:usize=64<<20;
const CAP:u64=MAX as u64+8;
pub(super) const RUNNER:&str="9fea00bf12aade6ad7a4f4fe7612f9f67c7a54a1944f0b22c55dca877246725f";

fn checked_extent(ticket:u64,seen:u64,n:u64)->R<usize>{
    if ticket==0 || seen!=ticket || !(20..=MAX as u64).contains(&n){
        return Err("invalid C60 response ticket or size".into())
    }
    Ok(n as usize)
}
pub(super) fn ticket(seq:u64)->R<u64>{
    seq.checked_add(1).ok_or_else(||"C60 ticket overflow".into())
}
fn verify_file(f:&File)->R<()>{
    let info=f.metadata()?;
    let seals=SealFlags::GROW|SealFlags::SHRINK|SealFlags::SEAL;
    if !info.is_file() || info.len()!=CAP || !fcntl_get_seals(f)?.contains(seals){
        return Err("invalid C60 file extent or seals".into())
    }
    Ok(())
}
pub(super) fn handles(bulk:bool)->R<(Option<File>,Stdio)>{
    if !bulk{return Ok((None,Stdio::null()))}
    let f=File::from(memfd_create("pump-c60",MemfdFlags::CLOEXEC|MemfdFlags::ALLOW_SEALING)?);
    f.set_len(CAP)?;
    fcntl_add_seals(&f,SealFlags::GROW|SealFlags::SHRINK|SealFlags::SEAL)?;
    verify_file(&f)?;
    let child=f.try_clone()?;
    verify_file(&child)?;
    Ok((Some(f),Stdio::from(child)))
}
pub(super) fn sending(audit:bool,parts:&[&[u8]]){
    if audit{
        let mut h=Sha256::new();let mut n=0;
        for part in parts {h.update(part);n+=part.len();}
        eprintln!("C60 SEND {n} {:x}",h.finalize());
    }
}

// The cursor never crosses into a later pipe control. The consumer must
// exhaust the published bytes before CPI, final apply or a nested request.
pub(super) struct Output<T>{
    pipe:T, file:Option<File>, frame:Vec<u8>, cursor:Option<(usize,usize)>,
    audit:Option<Sha256>, count:usize,
}
impl<T:Read> Output<T>{
    pub(super) fn new(pipe:T,file:Option<File>,audit:bool)->Self{
        Self{pipe,file,frame:vec![],cursor:None,audit:audit.then(Sha256::new),count:0}
    }
    fn record(&mut self,b:&[u8]){
        if let Some(h)=self.audit.as_mut(){h.update(b);self.count+=b.len();}
    }
    fn ready(&self)->R<()>{
        if self.cursor.is_some()||self.count!=0{return Err("unfinished C60 frame".into())}
        Ok(())
    }
    pub(super) fn publish(&mut self,ticket:u64,body:&[u8])->R<()>{
        self.ready()?;
        if ticket==0||!(48..=MAX).contains(&body.len()){return Err("invalid C60 request extent".into())}
        let f=self.file.as_ref().ok_or("missing C60 file")?;
        f.write_all_at(&ticket.to_le_bytes(),0)?;
        f.write_all_at(body,8)?;
        Ok(())
    }
    pub(super) fn command(&mut self,ticket:u64)->R<[u8;4]>{
        self.ready()?;
        let tag=read_n::<4>(&mut self.pipe)?;
        if self.file.is_none() || matches!(&tag,b"PDA1"|b"PDA2"){
            if &tag==b"BUL1"{return Err("unexpected C60 control on plain pipe".into())}
            self.record(&tag);
            return Ok(tag)
        }
        // The opt-in diagnostic accepts only complete bounded frames.
        // Oversized direct frames are outside this experiment.
        if &tag!=b"BUL1"{return Err("missing C60 control".into())}
        let n=checked_extent(ticket,get(&mut self.pipe)?,get(&mut self.pipe)?)?;
        if self.frame.len()<n{
            self.frame.try_reserve_exact(n-self.frame.len())?;
            self.frame.resize(n,0);
        }
        self.file.as_ref().unwrap().read_exact_at(&mut self.frame[..n],0)?;
        self.cursor=Some((0,n));
        let cmd=read_n::<4>(self)?;
        if !matches!(&cmd,b"CPI1"|b"FIN1"|b"FLT1"){return Err("wrong C60 frame type".into())}
        Ok(cmd)
    }
    pub(super) fn end(&mut self)->R<()>{
        if let Some((pos,len))=self.cursor{
            if pos!=len{return Err("trailing bytes in C60 frame".into())}
            self.cursor=None;
        }
        if let Some(h)=self.audit.as_mut(){
            eprintln!("C60 RECV {} {:x}",self.count,std::mem::take(h).finalize());
            self.count=0;
        }
        Ok(())
    }
    // Only after DONE is sealed, on G's observer. Out-of-band counters
    // do not change the canonical message digest or byte count.
    pub(super) fn native_counts(&mut self)->R<[u64;4]>{
        self.ready()?;
        if self.audit.is_none(){return Err("native counts outside observer".into())}
        let v=[get(&mut self.pipe)?,get(&mut self.pipe)?,get(&mut self.pipe)?,get(&mut self.pipe)?];
        if v[0]==0||v[0]>v[1]||(v[2]==0)!=(v[3]==0)||v[2]>v[3]{return Err("invalid C168 counts".into())}
        Ok(v)
    }
    pub(super) fn close(&mut self)->R<()>{
        self.ready()?;
        if let Some(f)=self.file.take(){verify_file(&f)?;drop(f);}
        Ok(())
    }
}
impl<T:Read> Read for Output<T>{
    fn read(&mut self,b:&mut [u8])->io::Result<usize>{
        let n=if let Some((start,end))=self.cursor{
            let n=(end-start).min(b.len());
            b[..n].copy_from_slice(&self.frame[start..start+n]);
            self.cursor=Some((start+n,end));n
        }else{self.pipe.read(b)?};
        self.record(&b[..n]);Ok(n)
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    use std::io::Cursor;
    fn token(t:u64,n:u64)->Vec<u8>{
        [b"BUL1".as_slice(),&t.to_le_bytes(),&n.to_le_bytes()].concat()
    }
    fn source(bytes:Vec<u8>)->Output<Cursor<Vec<u8>>>{
        let (f,child)=handles(true).unwrap();drop(child);
        Output::new(Cursor::new(bytes),f,false)
    }
    #[test]
    fn native_count_trailer_is_separate_and_complete(){
        let encode=|v:[u64;4]| v.into_iter().flat_map(u64::to_le_bytes).collect::<Vec<u8>>();
        let want=[3,700,0,0u64];
        let wire=[b"DONE".to_vec(),encode(want)].concat();
        let mut o=Output::new(Cursor::new(wire),None,true);
        assert_eq!(read_n::<4>(&mut o).unwrap(),*b"DONE");
        assert!(o.native_counts().is_err());
        o.end().unwrap();
        assert_eq!(o.native_counts().unwrap(),want);
        assert_eq!(o.read(&mut [0u8]).unwrap(),0);
        o.close().unwrap();
        assert!(Output::new(Cursor::new(encode(want)),None,false).native_counts().is_err());
        for n in 0..32{
            assert!(Output::new(Cursor::new(encode(want)[..n].to_vec()),None,true).native_counts().is_err());
        }
        for bad in [[0,2,0,0],[1,0,0,0],[1,2,0,4],[1,2,3,0],[3,2,0,0],[1,2,5,4]]{
            assert!(Output::new(Cursor::new(encode(bad)),None,true).native_counts().is_err());
        }
    }
    #[test]
    fn exact_limits_and_ticket_rollover(){
        assert!(ticket(u64::MAX).is_err());
        assert_eq!(ticket(u64::MAX-1).unwrap(),u64::MAX);
        assert!(checked_extent(1,1,MAX as u64).is_ok());
        for n in [0,1,19,MAX as u64+1,u64::MAX]{assert!(checked_extent(1,1,n).is_err())}
        for (a,b) in [(0,0),(1,2),(2,1)]{assert!(checked_extent(a,b,20).is_err());}
    }
    #[test]
    fn fixed_private_file_and_reentry(){
        let mut o=source(vec![]);
        assert!(o.publish(0,&[1;48]).is_err()&&o.publish(1,&[1;47]).is_err());
        for id in [1u64,2,1]{
            o.publish(id,&[id as u8;48]).unwrap();
            let f=o.file.as_ref().unwrap();
            assert!(f.set_len(CAP-1).is_err()&&f.set_len(CAP+1).is_err());
            assert!(f.write_at(&[1],CAP).is_err());
            let mut b=[0;56];f.read_exact_at(&mut b,0).unwrap();
            assert_eq!(&b[..8],&id.to_le_bytes());assert_eq!(&b[8..],&[id as u8;48]);
        }
        o.close().unwrap();assert!(o.publish(3,&[1;48]).is_err())
    }
    #[test]
    fn malformed_or_wrong_transport(){
        let mut off=Output::new(Cursor::new(token(1,20)),None,false);
        assert!(off.command(1).is_err());
        for v in [token(0,20),token(2,20),token(1,19),token(1,MAX as u64+1),token(1,20)[..19].to_vec(),
                  b"FIN1".to_vec(),b"ABRT".to_vec(),b"DONE".to_vec(),token(1,20)]{
            let mut x=source(v);
            assert!(x.command(1).is_err());
            assert!(x.frame.len()<=20)
        }
    }
    #[test]
    fn truncated_body_never_reads_the_next_control(){
        let mut o=source([token(5,20),token(6,20)].concat());
        o.file.as_ref().unwrap().write_all_at(b"FIN1",0).unwrap();
        assert_eq!(&o.command(5).unwrap(),b"FIN1");
        assert!(o.end().is_err()&&o.command(6).is_err()&&o.publish(6,&[1;48]).is_err());
        assert!(o.read_exact(&mut [0;17]).is_err());
        assert_eq!(o.pipe.position(),20);
    }
    #[test]
    fn nested_ticket_restores_outer_after_complete_consumption(){
        let mut o=source([token(5,20),token(6,20),token(5,20),b"PDA1".to_vec()].concat());
        for k in [5,6,5]{
            o.file.as_ref().unwrap().write_all_at(b"CPI1",0).unwrap();
            assert_eq!(&o.command(k).unwrap(),b"CPI1");
            o.read_exact(&mut [0;16]).unwrap();o.end().unwrap();
        }
        assert_eq!(&o.command(5).unwrap(),b"PDA1");
        o.end().unwrap();o.close().unwrap()
    }
}
