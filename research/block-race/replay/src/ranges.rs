// Unselected private bytes stay with the suspended invocation.
use super::{R,Regions,get,read_n};
use std::{borrow::Cow, io::Read};
pub(super) const STACK:u64=2<<32;
pub(super) const HEAP:u64=3<<32;
pub(super) const N:usize=262144;
pub(super) struct View {
    pub used:bool, pub terminal:bool, pub audit:bool, pub full:[Option<Vec<u8>>;2],
}
impl View{
    pub(super) fn new(terminal:bool,audit:bool)->Self{
        Self{used:false,terminal,audit,full:[None,None]}
    }
    pub(super) fn take(&mut self,s:&mut impl Read,index:usize,start:u64,heap:usize)->R<(u64,usize,Vec<u8>)>{
        let cap=match (index,start,self.terminal,self.used) {
            (0,STACK,_,false)=>N,
            (1,HEAP,true,true) if (32768..=N).contains(&heap)=>heap,
            _=>return Err("invalid projection target".into()),
        };
        let len=get(s)?;
        let lo=get(s)?;
        let n=get(s)?;
        if len!=cap as u64 || lo>len || n>len-lo || lo%64!=0 || n%64!=0 ||
            (self.terminal && (lo!=0||n!=0)) || (!self.terminal && n==0) {
            return Err("invalid projected interval".into())
        }
        let mut data=vec![0;n as usize];
        s.read_exact(&mut data)?;
        if self.audit{
            let mut all=vec![0;cap];
            s.read_exact(&mut all)?;
            if all[lo as usize..(lo+n)as usize]!=data{return Err("projected bytes differ".into())}
            self.full[index]=Some(all);
        }
        self.used=true;
        Ok((start+lo,cap,data))
    }
    pub(super) fn original(&self,i:usize)->Option<(u64,&[u8])>{
        self.full.get(i)?.as_ref().map(|x|(if i==0{STACK}else{HEAP},x.as_slice()))
    }
}
// The same ticket, meter and program counter must return before entering a child.
pub(super) fn receive(s:&mut impl Read,regs:&mut Regions<'_>,view:&View,binding:[u64;3])->R<()>{
    if !view.used || view.terminal || binding[0]==0 || read_n::<4>(s)?!=*b"STK1" {return Err("not a stack supplement".into())}
    for expected in binding{if get(s)?!=expected{return Err("wrong suspended call".into())}}
    if get(s)?!=N as u64{return Err("incomplete stack extent".into())}
    let mut all=vec![0;N];
    s.read_exact(&mut all)?;
    let (a,w,b)=regs.first().ok_or("no stack")?;
    let off=a.checked_sub(STACK).ok_or("stack start")? as usize;
    if !w || b.is_empty() || off>N || b.len()>N-off || &all[off..off+b.len()]!=b.as_ref() ||
        view.full[0].as_ref().is_some_and(|saved|saved!=&all){return Err("stack supplement mismatch".into())}
    // Only publish the replacement after the full payload, binding,
    // projection and optional audit image have all matched.
    regs[0]=(STACK,true,Cow::Owned(all));
    Ok(())
}
#[cfg(test)]
mod tests{
    use super::*;use std::io::Cursor;
    fn put(b:&mut Vec<u8>,a:u64){b.extend_from_slice(&a.to_le_bytes())}
    fn frame(size:u64,lo:u64,len:u64)->Vec<u8>{
        let mut b=Vec::new();
        for x in [size,lo,len]{put(&mut b,x)}
        b.extend([7u8;64]);b
    }
    #[test] fn interval(){
        for raw in [frame(0,0,64),frame(N as u64,0,0),frame(N as u64,33,64),frame(N as u64,0,63),frame(N as u64,64,N as u64),frame(N as u64,u64::MAX,1),frame(N as u64,0,u64::MAX)]{
            assert!(View::new(false,false).take(&mut Cursor::new(raw),0,STACK,32768).is_err())
        }
        let mut raw=frame(N as u64,(N-64)as u64,64);
        for i in 0..raw.len(){assert!(View::new(false,false).take(&mut &raw[..i],0,STACK,32768).is_err());}
        assert!(View::new(false,false).take(&mut raw.as_slice(),1,HEAP,32768).is_err());
        assert!(View::new(true,false).take(&mut raw.as_slice(),0,STACK,32768).is_err());
        raw.resize(raw.len()+N,7);
        assert!(View::new(false,true).take(&mut raw.as_slice(),0,STACK,32768).is_ok());
        *raw.last_mut().unwrap()=2;
        assert!(View::new(false,true).take(&mut raw.as_slice(),0,STACK,32768).is_err());
    }
    #[test] fn supplement(){
        let mut v=View::new(false,false);
        let (a,_,b)=v.take(&mut frame(N as u64,64,64).as_slice(),0,STACK,32768).unwrap();
        let mut reg: Regions<'_>=vec![(a,true,Cow::Owned(b))];
        let mut wire=b"STK1".to_vec();
        for x in [7,6,5,N as u64]{put(&mut wire,x)}
        wire.resize(wire.len()+N,7);
        for i in [0,4,12,20,28,100]{
            wire[i]^=1;
            assert!(receive(&mut wire.as_slice(),&mut reg,&v,[7,6,5]).is_err());
            wire[i]^=1;
        }
        assert!(receive(&mut &wire[..wire.len()-1],&mut reg,&v,[7,6,5]).is_err());
        receive(&mut wire.as_slice(),&mut reg,&v,[7,6,5]).unwrap();
        assert_eq!(reg[0],(STACK,true,Cow::<[u8]>::Owned(vec![7;N])));
    }

    #[test]
    fn recovery_replaces_only_a_fully_checked_borrow() {
        let mut view = View::new(false, true);
        let mut preview = frame(N as u64, 64, 64);
        preview.resize(preview.len() + N, 7);
        let (a, _, b) = view.take(&mut preview.as_slice(), 0, STACK, 32768).unwrap();
        let mut regs = vec![(a, true, Cow::Borrowed(b.as_slice()))];
        let mut wire = b"STK1".to_vec();
        for x in [7, 6, 5, N as u64] { put(&mut wire, x); }
        let header = wire.len();
        wire.resize(header + N, 7);
        // Exercise ticket, PC, charge, projected bytes and the omitted suffix.
        for offset in [4, 12, 20, header + 64, header + N - 1] {
            wire[offset] ^= 1;
            assert!(receive(&mut wire.as_slice(), &mut regs, &view, [7, 6, 5]).is_err());
            assert_eq!((regs[0].0, regs[0].1), (a, true));
            assert!(matches!(&regs[0].2, Cow::Borrowed(s) if std::ptr::eq(*s, b.as_slice())));
            wire[offset] ^= 1;
        }
        receive(&mut wire.as_slice(), &mut regs, &view, [7, 6, 5]).unwrap();
        assert!(matches!(&regs[0].2, Cow::Owned(v) if v.len() == N));
        assert_eq!(regs[0].0, STACK);
        assert_eq!(regs[0].2.as_ref(), &wire[header..]);
        assert_eq!(b, vec![7; 64]);
    }
}
