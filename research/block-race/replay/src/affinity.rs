use rustix::thread::{CpuSet,Pid,sched_getaffinity,sched_setaffinity};

const GROUP:[usize;6]=[14,16,18,20,22,24];
fn expected(cpu:usize)->CpuSet {
    let mut mask=CpuSet::new();
    if cpu==0 {
        for c in GROUP {mask.set(c);}
    } else {
        assert!(GROUP.contains(&cpu)); // timed runs use 18, checks may use the others
        mask.set(cpu);
    }
    mask
}
pub(crate) fn child(c:&std::process::Child,cpu:usize) {
    let pid=Pid::from_raw(i32::try_from(c.id()).unwrap()).unwrap();
    assert_eq!(sched_getaffinity(Some(pid)).unwrap(),expected(cpu));
}
pub(crate) struct Slot {
    original:CpuSet,
    pub(crate) cpu:usize,
}
impl Slot{
 pub(crate) fn enter()->Self{
    let original=sched_getaffinity(None).unwrap();
    assert_eq!(original,expected(0));
    let cpu=match std::env::var("C87_CPU"){
        Ok(s)=>s.parse().ok().filter(|c|GROUP.contains(c)).expect("unsupported CPU"),
        Err(std::env::VarError::NotPresent)=>0,
        Err(_)=>panic!("bad CPU"),
    };
    if cpu!=0{sched_setaffinity(None,&expected(cpu)).unwrap();}
    assert_eq!(sched_getaffinity(None).unwrap(),expected(cpu));
    Slot{original,cpu}
 }
 pub(crate) fn finish(self,slot:u64) {
    assert_eq!(sched_getaffinity(None).unwrap(),expected(self.cpu));
    let p=crate::pump::child_check(self.cpu);
    let a=crate::router::child_check(self.cpu);
    let n=usize::from(crate::pump::enabled());
    assert_eq!((p,a),(n,n));
    let cpu=self.cpu;
    drop(self);
    assert_eq!(sched_getaffinity(None).unwrap(),expected(0));
    eprintln!("C87 {slot} {cpu} {p} {a}");
 }
}
impl Drop for Slot{
 fn drop(&mut self){
    if self.cpu!=0{sched_setaffinity(None,&self.original).unwrap();}
 }
}
#[cfg(test)]
mod tests{
 use super::*;
 #[test] fn both_supported_masks_are_subsets(){
  for cpu in [18,24]{
   assert_eq!(expected(0).count(),6);
   assert!(expected(0).is_set(cpu));
   assert_eq!(expected(cpu).count(),1);
   assert!(expected(cpu).is_set(cpu));
  }
 }
 #[test] #[should_panic] fn reject_other_cpu(){let _=expected(28);}
}
