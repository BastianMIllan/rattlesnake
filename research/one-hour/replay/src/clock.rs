// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! True time. `std::time::Instant` follows the corrections of the time service; inside a virtual machine it was wrong by up to 10 %.

/// Nanoseconds of the clock that nobody corrects (CLOCK_MONOTONIC_RAW).
pub fn now() -> u64 {
    read(libc::CLOCK_MONOTONIC_RAW)
}

/// Nanoseconds of processor time that all threads of this program have used.
pub fn processor() -> u64 {
    read(libc::CLOCK_PROCESS_CPUTIME_ID)
}

/// The same for the calling thread alone.
pub fn processor_of_thread() -> u64 {
    read(libc::CLOCK_THREAD_CPUTIME_ID)
}

fn read(clock: libc::clockid_t) -> u64 {
    let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    let rc = unsafe { libc::clock_gettime(clock, &mut t) };
    assert_eq!(rc, 0);
    t.tv_sec as u64 * 1_000_000_000 + t.tv_nsec as u64
}

/// Sums the time that the steps of a block take: every call books the time since the last one.
pub struct Laps {
    last: u64,
    pub sums: Vec<(&'static str, u64)>,
}

impl Laps {
    pub fn new(names: &[&'static str]) -> Self {
        Self { last: now(), sums: names.iter().map(|n| (*n, 0)).collect() }
    }
    pub fn start(&mut self) {
        self.last = now();
    }
    pub fn lap(&mut self, step: usize) {
        self.lap_until(step, now());
    }
    /// The step ended at `t`, or, if that was before the last call, it took no time.
    pub fn lap_until(&mut self, step: usize, t: u64) {
        self.sums[step].1 += t.saturating_sub(self.last);
        self.last = self.last.max(t);
    }
}
