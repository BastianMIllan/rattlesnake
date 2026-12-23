// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! Who has used the processors: time of every thread on a processor, and time that it was ready but had none (Linux, /proc/self/task/*/schedstat).

use {
    serde_json::{Value, json},
    std::{collections::BTreeMap, fs},
};

/// by number of the thread: its name without the number at the end; nanoseconds on a processor and waiting for one, how often it got one
pub type Threads = BTreeMap<u32, (String, [u64; 3])>;

pub fn read() -> Threads {
    let one = |folder: std::path::PathBuf| {
        let numbers = fs::read_to_string(folder.join("schedstat")).ok()?;
        let numbers: Vec<u64> = numbers.split_whitespace().filter_map(|n| n.parse().ok()).collect();
        let name = fs::read_to_string(folder.join("comm")).ok()?;
        let name = name.trim().trim_end_matches(|c: char| c.is_ascii_digit());
        Some((folder.file_name()?.to_str()?.parse().ok()?, (name.to_string(), numbers.try_into().ok()?)))
    };
    fs::read_dir("/proc/self/task").map_or(Threads::new(), |all| all.flatten().filter_map(|d| one(d.path())).collect())
}

/// What the threads that still live have done since `before`, those with the same name together: number of threads, milliseconds on a processor,
/// milliseconds waiting for one, how often they got one. Threads without any work are left out.
pub fn since(before: &Threads) -> Value {
    let mut sums = BTreeMap::<String, (u64, [u64; 3])>::new();
    for (id, (name, now)) in read() {
        let then = before.get(&id).map_or([0; 3], |(_, n)| *n);
        let gone: [u64; 3] = std::array::from_fn(|i| now[i].saturating_sub(then[i]));
        if gone[0] > 0 {
            let sum = sums.entry(name).or_default();
            sum.0 += 1;
            (0..3).for_each(|i| sum.1[i] += gone[i]);
        }
    }
    let ms = |ns: u64| (ns as f64 / 1e4).round() / 1e2;
    json!(sums.into_iter().map(|(name, (n, [on, waited, times]))| (name, json!([n, ms(on), ms(waited), times]))).collect::<BTreeMap<_, _>>())
}
