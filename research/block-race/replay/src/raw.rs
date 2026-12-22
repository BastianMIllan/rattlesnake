//! The clock of the replay: CLOCK_MONOTONIC_RAW. The clock behind std::time::Instant follows the corrections of the time service: under WSL2 it ran
//! up to 10 % too fast here (adjtimex: tick 11000 instead of 10000), and the rate changed within minutes. The same file in every arm.
use std::time::Duration;
unsafe extern "C" {fn clock_gettime(id:i32,t:*mut [i64;2])->i32;}
#[derive(Clone,Copy)]
pub struct Raw([i64;2]);
impl Raw {
    #[inline(always)]
    pub fn now()->Raw {let mut t=[0;2];unsafe{clock_gettime(4,&mut t);}Raw(t)}
    #[inline(always)]
    pub fn elapsed(&self)->Duration {let n=Raw::now().0;Duration::from_nanos(((n[0]-self.0[0])*1_000_000_000+n[1]-self.0[1]) as u64)}
}
/// processor time (ns) that the whole program (id 2) or this thread alone (id 3) has used
pub fn cpu(id:i32)->i64 {let mut t=[0;2];unsafe{clock_gettime(id,&mut t);}t[0]*1_000_000_000+t[1]}
/// how many cycles of the time stamp counter a true nanosecond has, and how fast std::time::Instant ran meanwhile
pub struct Rate(u64,Raw,std::time::Instant);
impl Rate {
    pub fn start()->Rate {Rate(unsafe{core::arch::x86_64::_rdtsc()},Raw::now(),std::time::Instant::now())}
    pub fn report(&self)->serde_json::Value {
        let (c,t,i)=(unsafe{core::arch::x86_64::_rdtsc()}-self.0,self.1.elapsed().as_nanos() as f64,self.2.elapsed().as_nanos() as f64);
        serde_json::json!({"tsc_ghz":c as f64/t,"instant_rate":i/t})
    }
}
