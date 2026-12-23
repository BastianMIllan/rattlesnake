// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! Only for measurements, RSX_STREAM_SAMPLE=PERIOD:FILE[:TYPE.EVENT]: every thread notes its instruction pointer and the time after PERIOD events in
//! user mode. The default is 0.0 = cycles; 1.2 = page faults, 0.3 = misses of the last cache, 3.65539 = misses of the page table cache (see
//! perf_event_open). FILE.maps gets the memory map, FILE.use the processor time of every thread: user, kernel, page faults.

use std::{
    cell::Cell,
    sync::atomic::{AtomicUsize, Ordering::Relaxed},
};

const N: usize = 1 << 20;
static mut SAMPLES: [(u64, u64, u32); N] = [(0, 0, 0); N];
static AT: AtomicUsize = AtomicUsize::new(0);
thread_local! {
    static ME: Cell<u32> = const { Cell::new(0) };
}

extern "C" fn on(_: i32, _: *mut libc::siginfo_t, context: *mut libc::c_void) {
    unsafe {
        let k = AT.fetch_add(1, Relaxed);
        if k < N {
            let at = (*context.cast::<libc::ucontext_t>()).uc_mcontext.gregs[libc::REG_RIP as usize] as u64;
            SAMPLES[k] = (at, std::arch::x86_64::_rdtsc(), ME.get());
        }
    }
}
fn wanted() -> Option<(u64, String, u32, u64)> {
    let v = std::env::var("RSX_STREAM_SAMPLE").ok()?;
    let mut parts = v.split(':');
    let (period, file) = (parts.next().unwrap().parse().unwrap(), parts.next().unwrap().into());
    let (kind, event) = parts.next().unwrap_or("0.0").split_once('.').unwrap();
    Some((period, file, kind.parse().unwrap(), event.parse().unwrap()))
}
/// name, processor time in user mode and in the kernel (ms), page faults of every thread
fn used() -> String {
    let mut out = String::new();
    for t in std::fs::read_dir("/proc/self/task").unwrap() {
        let Ok(s) = std::fs::read_to_string(t.unwrap().path().join("stat")) else { continue };
        let (name, rest) = (s.split(&['(', ')']).nth(1).unwrap(), s.rsplit(") ").next().unwrap());
        let v: Vec<&str> = rest.split(' ').collect();
        let ms = |i: usize| v[i].parse::<u64>().unwrap() * 10;
        out += &format!("{name} {} {} {}\n", ms(11), ms(12), v[7]);
    }
    out
}
/// `workerNN` has the number NN, the main thread 255
pub fn start() {
    let Some((period, _, kind, event)) = wanted() else { return };
    ME.set(std::thread::current().name().and_then(|n| n.strip_prefix("worker")?.parse().ok()).unwrap_or(255));
    unsafe {
        let mut action: libc::sigaction = std::mem::zeroed();
        action.sa_sigaction = on as *const () as usize;
        action.sa_flags = libc::SA_SIGINFO | libc::SA_RESTART;
        assert_eq!(libc::sigaction(libc::SIGPROF, &action, std::ptr::null_mut()), 0);
        // perf_event_attr: size, period, sample the instruction pointer, start now, neither kernel nor hypervisor, a signal for every sample
        let mut attr = [0u64; 16];
        (attr[0], attr[1], attr[2], attr[3], attr[5], attr[6]) = (128 << 32 | u64::from(kind), event, period, 1, 1 | 1 << 5 | 1 << 6, 1);
        let fd = libc::syscall(298, attr.as_ptr(), 0, -1, -1, 0) as i32;
        assert!(fd >= 0, "perf_event_open");
        let own = [0i32, libc::syscall(libc::SYS_gettid) as i32];
        assert_eq!(libc::fcntl(fd, 15, own.as_ptr()), 0);
        assert_eq!(libc::fcntl(fd, 10, libc::SIGPROF), 0);
        assert_eq!(libc::fcntl(fd, libc::F_SETFL, libc::fcntl(fd, libc::F_GETFL) | libc::O_ASYNC), 0);
        assert_eq!(libc::ioctl(fd, 0x2400, 0), 0);
    }
}
pub fn write() {
    let Some((_, file, ..)) = wanted() else { return };
    std::fs::write(format!("{file}.use"), used()).unwrap();
    let maps = std::fs::read_to_string("/proc/self/maps").unwrap();
    let base = u64::from_str_radix(maps.split('-').next().unwrap(), 16).unwrap();
    std::fs::write(format!("{file}.maps"), &maps).unwrap();
    let n = AT.load(Relaxed).min(N);
    let line = |k: usize| {
        let (at, time, who) = unsafe { SAMPLES[k] };
        format!("{:x} {time} {who}\n", at.wrapping_sub(base))
    };
    std::fs::write(file, (0..n).map(line).collect::<String>()).unwrap();
}
