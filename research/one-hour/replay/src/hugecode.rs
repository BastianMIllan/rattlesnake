// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! Machine code on pages of 2 MB: the processor has to look up fewer addresses. Fang moves its own code there when it starts (RS_HUGETEXT=2), and
//! `--huge-code` does the same for a program without Fang, so that no contestant has what another one cannot have. The report says for every
//! contestant how much code it had at the end and how much of it was on such pages.

use {
    serde_json::{Value, json},
    std::fs,
};

/// One line of /proc/self/maps.
#[cfg_attr(feature = "fang", allow(dead_code))]
struct Part {
    start: usize,
    end: usize,
    rights: i32,
    file: String,
}

fn part(line: &str) -> Part {
    let mut words = line.split_whitespace();
    let (start, end) = words.next().unwrap().split_once('-').unwrap();
    let address = |hex| usize::from_str_radix(hex, 16).unwrap();
    let rights = words.next().unwrap().bytes().zip([libc::PROT_READ, libc::PROT_WRITE, libc::PROT_EXEC]);
    Part { start: address(start), end: address(end), rights: rights.filter(|r| r.0 != b'-').map(|r| r.1).sum(), file: words.nth(3).unwrap_or("").into() }
}

/// First of all in main, while there is only one thread: between the copy and the move nobody may write. Whole pages of 2 MB that hold the code are copied, and the
/// copy takes their place. Every part keeps the rights that it had, so nothing that runs can be written.
#[cfg(not(feature = "fang"))]
pub fn begin() {
    const HUGE: usize = 2 << 20;
    let all: Vec<Part> = fs::read_to_string("/proc/self/maps").unwrap().lines().map(part).collect();
    let here = begin as *const () as usize;
    let code = all.iter().find(|p| p.start <= here && here < p.end).unwrap();
    let start = all.iter().filter(|p| p.file == code.file).map(|p| p.start).min().unwrap();
    let mut end = all.iter().filter(|p| p.file == code.file).map(|p| p.end).max().unwrap();
    // statics that begin as zeros follow without a name
    if let Some(p) = all.iter().find(|p| p.start == end && p.file.is_empty()) {
        end = p.end;
    }
    // the first and the last page of 2 MB may hold data of this program, too, but nothing else
    let mut from = code.start & !(HUGE - 1);
    if from < start {
        from += HUGE;
    }
    let mut to = code.end.next_multiple_of(HUGE);
    if to > end && all.iter().any(|p| p.start < to && p.end > end) {
        to -= HUGE;
    }
    if from >= to {
        return eprintln!("--huge-code: the code of this program fills no page of 2 MB");
    }
    let inside: Vec<_> = all.iter().filter(|p| p.end > from && p.start < to).map(|p| (p.start.max(from), p.end.min(to), p.rights)).collect();
    let size = to - from;
    unsafe {
        let (anywhere, both) = (libc::MAP_PRIVATE | libc::MAP_ANONYMOUS, libc::PROT_READ | libc::PROT_WRITE);
        let memory = libc::mmap(std::ptr::null_mut(), size + HUGE, both, anywhere, -1, 0).cast::<u8>();
        assert_ne!(memory as isize, -1, "no memory for the code");
        let copy = memory.add(memory.align_offset(HUGE));
        assert_eq!(libc::madvise(copy.cast(), size, libc::MADV_HUGEPAGE), 0);
        assert_eq!(libc::madvise(copy.cast(), size, libc::MADV_POPULATE_WRITE), 0);
        for (a, b, rights) in &inside {
            if rights & libc::PROT_READ != 0 {
                std::ptr::copy_nonoverlapping(*a as *const u8, copy.add(a - from), b - a);
            }
        }
        // for a moment everything has every right: this code runs on, in the copy
        assert_eq!(libc::mprotect(copy.cast(), size, both | libc::PROT_EXEC), 0);
        let moved = libc::mremap(copy.cast(), size, size, libc::MREMAP_MAYMOVE | libc::MREMAP_FIXED, from);
        assert_eq!(moved as usize, from);
        let mut at = from;
        for (a, b, rights) in inside.iter().copied().chain([(to, to, 0)]) {
            if a > at {
                assert_eq!(libc::mprotect(at as _, a - at, libc::PROT_NONE), 0);
            }
            if b > a {
                assert_eq!(libc::mprotect(a as _, b - a, rights), 0);
            }
            at = b;
        }
    }
}

/// MB of machine code in memory, that of the compiled programs included, and how much of it lies on pages of 2 MB.
pub fn report() -> Value {
    let (mut all, mut huge, mut code) = (0, 0, false);
    let kb = |text: &str| text.trim().trim_end_matches(" kB").parse::<usize>().unwrap();
    for line in fs::read_to_string("/proc/self/smaps").unwrap().lines() {
        match line.split_once(':') {
            Some(("Rss", n)) if code => all += kb(n),
            Some(("AnonHugePages", n)) if code => huge += kb(n),
            // the head of the next part
            _ if !line.split(' ').next().unwrap().ends_with(':') => code = part(line).rights & libc::PROT_EXEC != 0,
            _ => {}
        }
    }
    json!({"mb": all >> 10, "on_huge_pages_mb": huge >> 10})
}
