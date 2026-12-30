// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! Compares the card with the processor: the parts of the program alone, signatures at the edges of the rule, the signatures of recorded blocks, and the same
//! ones with a bit changed. And measures it.

mod blocks;
mod cases;
mod parts;
mod small;
mod walk;

use {
    blocks::Input,
    ed25519_dalek::{Signature, Verifier, VerifyingKey},
    rand::{Rng, SeedableRng, rngs::StdRng},
    sigcard::Card,
    std::{
        collections::BTreeMap,
        path::Path,
        time::{Duration, Instant},
    },
};

const USAGE: &str = "check parts | walk | edges | known FILE | blocks WINDOW FROM TO | broken WINDOW FROM TO ROUNDS | faults WINDOW | idle WINDOW | speed WINDOW BLOCKS BLOCKS_IN_A_BATCH...";

fn open(signatures: usize, bytes: usize, batches: usize) -> Card {
    Card::open(signatures, bytes, batches).unwrap_or_else(|e| {
        println!("no card: {e}");
        std::process::exit(1)
    })
}

/// What sig8 says on the processor, with 8 threads
fn processor(input: &Input) -> Vec<bool> {
    let mut out = vec![false; input.rows.len()];
    let part = input.rows.len().div_ceil(8 * 8).max(1) * 8;
    std::thread::scope(|s| {
        for (rows, out) in input.rows.chunks(part).zip(out.chunks_mut(part)) {
            s.spawn(move || {
                let b = &input.bytes;
                let items: Vec<sig8::Item> = rows
                    .iter()
                    .map(|r| {
                        let [sig, key, message, len] = r.map(|x| x as usize);
                        sig8::Item { sig: b[sig..sig + 64].try_into().unwrap(), key: b[key..key + 32].try_into().unwrap(), msg: &b[message..message + len] }
                    })
                    .collect();
                sig8::verify_batch(&items, out);
            });
        }
    });
    out
}

fn give(card: &mut Card, input: &Input) {
    let batch = card.free().expect("a free batch");
    let (bytes, rows) = card.fill(batch);
    bytes[..input.bytes.len()].copy_from_slice(&input.bytes);
    rows[..input.rows.len()].copy_from_slice(&input.rows);
    card.start(batch, input.bytes.len(), input.rows.len());
}

/// Both answers for a batch, compared: (signatures, right ones, right on the card only, right on the processor only)
fn compare(card: &mut Card, input: &Input) -> [usize; 4] {
    give(card, input);
    let want = processor(input);
    let done = card.wait().unwrap();
    assert!(done.answers.len() == want.len() && done.answers.iter().all(|a| *a < 2));
    let mut sum = [want.len(), 0, 0, 0];
    for (card, want) in done.answers.iter().zip(&want) {
        match (*card == 1, *want) {
            (true, true) => sum[1] += 1,
            (true, false) => sum[2] += 1,
            (false, true) => sum[3] += 1,
            _ => (),
        }
    }
    assert_eq!(card.broken(), None);
    sum
}

fn edges(random: &mut StdRng) -> usize {
    let list = cases::all(random);
    let mut input = Input::default();
    for c in &list {
        input.bytes.resize(input.bytes.len() + random.gen_range(0..5), 0xaa);
        let at = input.bytes.len() as u32;
        input.bytes.extend(c.sig);
        input.bytes.extend(c.key);
        input.bytes.extend(&c.message);
        input.rows.push([at, at + 64, at + 96, c.message.len() as u32]);
    }
    let mut card = open(input.rows.len(), input.bytes.len(), 1);
    let eight = processor(&input);
    give(&mut card, &input);
    let answers = card.wait().unwrap().answers.to_vec();
    assert_eq!(card.broken(), None);
    // name -> cases, right on the card, right for the plain check of dalek (which takes points of small order), wrong
    let mut table: BTreeMap<&str, [usize; 4]> = BTreeMap::new();
    for ((c, card), eight) in list.iter().zip(&answers).zip(&eight) {
        let key = VerifyingKey::from_bytes(&c.key).ok();
        let sig = Signature::from_bytes(&c.sig);
        let strict = key.as_ref().is_some_and(|k| k.verify_strict(&c.message, &sig).is_ok());
        let plain = key.as_ref().is_some_and(|k| k.verify(&c.message, &sig).is_ok());
        assert_eq!((strict, strict), (*eight, c.want.unwrap_or(strict)), "the processor itself: {}", c.name);
        let row = table.entry(c.name).or_default();
        row[0] += 1;
        row[1] += *card as usize;
        row[2] += plain as usize;
        row[3] += ((*card == 1) != strict) as usize;
    }
    println!("{:45} {:>8} {:>8} {:>12} {:>6}", "case", "number", "right", "dalek plain", "wrong");
    for (name, [n, right, plain, wrong]) in &table {
        println!("{name:45} {n:>8} {right:>8} {plain:>12} {wrong:>6}");
    }
    // rows that point outside of the bytes
    let n = input.bytes.len() as u32;
    for row in [[n - 63, 0, 0, 1], [0, n - 31, 0, 1], [0, 0, n, 1], [0, 0, 1, n], [!0, 0, 0, 1], [0, !0, 0, 1], [0, 0, !0, 1], [0, 0, 0, !0], [0, 0, !0, !0], [!0 - 63, 0, 0, 0]] {
        let mut one = input.clone();
        one.rows = vec![row, input.rows[0]];
        give(&mut card, &one);
        assert_eq!(card.wait().unwrap().answers, [0, 1], "{row:?}");
    }
    table.values().map(|r| r[3]).sum()
}

/// One bit of every signature is changed: in R, S, the key or the message. A key is changed where it stands (then the message changes too) or in a copy.
fn spoil(input: &Input, random: &mut StdRng) -> (Input, [usize; 6]) {
    let mut out = input.clone();
    let mut kinds = [0; 6];
    for (i, row) in input.rows.iter().enumerate() {
        let kind = random.gen_range(0..5);
        kinds[kind] += 1;
        let bit = |random: &mut StdRng, len: usize| (random.gen_range(0..len), 1u8 << random.gen_range(0..8));
        let [sig, key, message, len] = row.map(|x| x as usize);
        let (at, one) = match kind {
            0 => { let (at, one) = bit(random, 32); (sig + at, one) }
            1 => { let (at, one) = bit(random, 32); (sig + 32 + at, one) }
            2 => { let (at, one) = bit(random, 32); (key + at, one) }
            3 => {
                let place = out.bytes.len();
                out.bytes.extend_from_within(key..key + 32);
                out.rows[i][1] = place as u32;
                let (at, one) = bit(random, 32);
                (place + at, one)
            }
            _ => { let (at, one) = bit(random, len); (message + at, one) }
        };
        out.bytes[at] ^= one;
    }
    // Several signatures of a transaction share its message: two changes can hit the same bit and undo each other. Then all is as it was.
    for (old, new) in input.rows.iter().zip(&out.rows) {
        let part = |i: &Input, at: u32, len: u32| i.bytes[at as usize..][..len as usize].to_vec();
        kinds[5] += [(0, 64), (1, 32), (2, old[3])].iter().all(|(i, len)| part(input, old[*i], *len) == part(&out, new[*i], *len)) as usize;
    }
    (out, kinds)
}

/// One step of a start is left out, as if the driver had not done it, with the bytes of other signatures in place of those of the launch before: nothing
/// may be right.
fn faults(window: &Path) -> usize {
    let blocks = blocks::read(window, 0, 6);
    let bytes = blocks.iter().map(|b| b.bytes.len()).max().unwrap();
    let mut wrong = 0;
    for step in 1..=5 {
        let mut card = open(blocks[0].rows.len(), bytes, 1);
        give(&mut card, &blocks[0]);
        assert!(card.wait().unwrap().answers.iter().all(|a| *a == 1));
        for b in &blocks[1..] {
            card.leave_out = step;
            give(&mut card, b);
            let right = card.wait().unwrap().answers.iter().filter(|a| **a != 0).count();
            wrong += right;
            // the answers were not copied: this the crate notices, and it gives up the card
            assert_eq!(card.broken().is_some(), step >= 4, "{:?}", card.broken());
            card.leave_out = 0;
            give(&mut card, b);
            let after = card.wait().unwrap().answers.iter().filter(|a| **a == 1).count();
            assert_eq!(after, if step >= 4 { 0 } else { b.rows.len() });
        }
        println!("step {step} left out: {wrong} of {} signatures right, {}", blocks[1..].iter().map(|b| b.rows.len()).sum::<usize>(), card.broken().unwrap_or("the next launch is as always"));
    }
    wrong
}

fn together(blocks: &[Input]) -> Input {
    let mut all = Input::default();
    for b in blocks {
        let at = all.bytes.len() as u32;
        all.bytes.extend(&b.bytes);
        all.rows.extend(b.rows.iter().map(|r| [r[0] + at, r[1] + at, r[2] + at, r[3]]));
        all.transactions += b.transactions;
    }
    all
}

/// seconds of the processor that this process has used
fn used() -> f64 {
    let stat = std::fs::read_to_string("/proc/self/schedstat").unwrap();
    let mut sum = stat.split(' ').next().unwrap().parse::<f64>().unwrap();
    for t in std::fs::read_dir("/proc/self/task").unwrap().flatten() {
        if t.file_name().to_string_lossy() != std::process::id().to_string() {
            sum += std::fs::read_to_string(t.path().join("schedstat")).ok().and_then(|s| s.split(' ').next().unwrap().parse::<f64>().ok()).unwrap_or(0.0);
        }
    }
    sum / 1e9
}

fn speed(window: &Path, count: usize, sizes: &[usize]) {
    let blocks = blocks::read(window, 0, count);
    println!("{} blocks, {} signatures, {:.0} bytes for each transaction", blocks.len(), blocks.iter().map(|b| b.rows.len()).sum::<usize>(), blocks.iter().map(|b| b.bytes.len()).sum::<usize>() as f64 / blocks.iter().map(|b| b.transactions).sum::<usize>() as f64);
    for &size in sizes {
        let batches: Vec<Input> = blocks.chunks(size).filter(|c| c.len() == size).map(together).collect();
        let (n, bytes) = (batches.iter().map(|b| b.rows.len()).max().unwrap(), batches.iter().map(|b| b.bytes.len()).max().unwrap());
        let flying = if n > 150_000 { 2 } else { 4 };
        let mut card = open(n, bytes, flying);
        // one after the other: from the start (the bytes are in place) to the answers
        let mut times = vec![];
        for turn in 0..3 {
            for b in &batches {
                let batch = card.free().unwrap();
                let (to, rows) = card.fill(batch);
                to[..b.bytes.len()].copy_from_slice(&b.bytes);
                rows[..b.rows.len()].copy_from_slice(&b.rows);
                let clock = Instant::now();
                card.start(batch, b.bytes.len(), b.rows.len());
                assert!(card.wait().unwrap().answers.iter().all(|a| *a == 1));
                if turn > 0 {
                    times.push(clock.elapsed().as_secs_f64() * 1e3);
                }
            }
        }
        times.sort_by(f64::total_cmp);
        println!("{n:>6} signatures: one alone {:.2} ms (middle of {}, {:.2} to {:.2})", times[times.len() / 2], times.len(), times[0], times[times.len() - 1]);
        // as many as the card takes, for a second: with the copy into its memory, and without (the four batches stay as they are)
        for copy in [true, false] {
            let (mut given, mut taken, mut right, mut start, mut longest) = (0, 0, 0, 0.0, 0f64);
            // what stands in each batch of the card
            let mut inside = vec![(0, 0); flying];
            for i in 0..flying {
                let (batch, b) = (card.free().unwrap(), &batches[i % batches.len()]);
                give(&mut card, b);
                inside[batch] = (b.bytes.len(), b.rows.len());
            }
            while card.wait().is_some() {}
            let (clock, before) = (Instant::now(), used());
            while clock.elapsed().as_secs_f64() < 1.0 || card.running() > 0 {
                while clock.elapsed().as_secs_f64() < 1.0 && card.free().is_some() {
                    let one = Instant::now();
                    if copy {
                        give(&mut card, &batches[given % batches.len()]);
                    } else {
                        let batch = card.free().unwrap();
                        card.start(batch, inside[batch].0, inside[batch].1);
                    }
                    start += one.elapsed().as_secs_f64();
                    longest = longest.max(one.elapsed().as_secs_f64());
                    given += 1;
                }
                let done = card.wait().unwrap();
                taken += done.answers.len();
                right += done.answers.iter().filter(|a| **a == 1).count();
            }
            let (s, cpu) = (clock.elapsed().as_secs_f64(), used() - before);
            assert_eq!(taken, right);
            println!(
                "       {flying} in flight, {}: {:.2} million a second for {s:.2} s, {given} batches, all right; processor {:.0}% of one core; {:.0} us for each batch until it is started (at most {:.0})",
                if copy { "copied from other memory" } else { "bytes already in place" },
                taken as f64 / s / 1e6,
                cpu / s * 100.0,
                start / given as f64 * 1e6,
                longest * 1e6,
            );
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let number = |i: usize| args.get(i).and_then(|a| a.parse::<usize>().ok()).unwrap_or_else(|| panic!("{USAGE}"));
    let mut random = StdRng::seed_from_u64(std::env::var("SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(1));
    assert!(sig8::available(), "sig8 needs AVX-512");
    let probe = |card: &Card| card.other(&std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/probe.ptx")).unwrap()).unwrap();
    let clock = Instant::now();
    let wrong = match args.first().map(|a| a.as_str()) {
        Some("parts") => {
            let card = open(1, 1024, 1);
            let probe = probe(&card);
            parts::speed(&card, probe);
            parts::run(&card, probe, &mut random)
        }
        Some("walk") => {
            let card = open(1, 1024, 1);
            let probe = probe(&card);
            walk::run(&card, probe, &mut random)
        }
        Some("edges") => edges(&mut random),
        // the cases that the crate itself checks whenever a card is opened: eight of each kind, right ones and wrong ones
        Some("known") => {
            let (mut out, mut table) = (vec![], BTreeMap::<(&str, bool), usize>::new());
            for c in cases::all(&mut random) {
                let right = VerifyingKey::from_bytes(&c.key).is_ok_and(|k| k.verify_strict(&c.message, &Signature::from_bytes(&c.sig)).is_ok());
                let n = table.entry((c.name, right)).or_default();
                if *n < 8 && (c.name != "length of the message" || c.message.len() % 128 == 47 || c.message.len() % 128 == 48) {
                    *n += 1;
                    out.extend(c.sig);
                    out.extend(c.key);
                    out.extend((c.message.len() as u16).to_le_bytes());
                    out.push(right as u8);
                    out.extend(c.message);
                }
            }
            println!("{} cases, {} bytes: {table:?}", table.values().sum::<usize>(), out.len());
            std::fs::write(&args[1], out).unwrap();
            0
        }
        Some(what @ ("blocks" | "broken")) => {
            let (mut from, to) = (number(2), number(3));
            let mut card = open(80_000, 60 << 20, 1);
            let (mut sum, mut kinds, mut transactions, mut longest, mut many) = ([0; 4], [0; 6], 0, 0, 0);
            while from < to {
                let part = blocks::read(Path::new(&args[1]), from, (from + 400).min(to));
                if part.is_empty() {
                    break;
                }
                from += 400;
                let mut group = vec![];
                let mut groups = vec![];
                for b in part {
                    if group.iter().map(|b: &Input| b.rows.len()).sum::<usize>() + b.rows.len() > 70_000 || group.iter().map(|b: &Input| b.bytes.len()).sum::<usize>() + b.bytes.len() > 50 << 20 {
                        groups.push(together(&group));
                        group.clear();
                    }
                    group.push(b);
                }
                groups.push(together(&group));
                for g in &groups {
                    transactions += g.transactions;
                    many += g.rows.len() - g.transactions;
                    longest = longest.max(g.rows.iter().map(|r| r[3]).max().unwrap_or(0));
                    for _ in 0..if what == "blocks" { 1 } else { number(4) } {
                        let r = if what == "blocks" {
                            compare(&mut card, g)
                        } else {
                            let (g, k) = spoil(g, &mut random);
                            (0..6).for_each(|i| kinds[i] += k[i]);
                            compare(&mut card, &g)
                        };
                        (0..4).for_each(|i| sum[i] += r[i]);
                    }
                }
            }
            println!("{what}: {transactions} transactions, {many} further signatures, longest message {longest}");
            if what == "broken" {
                println!("changed bit in R {}, S {}, the key and the message {}, the key alone {}, the message {}; changes that undid each other left {} signatures as they were", kinds[0], kinds[1], kinds[2], kinds[3], kinds[4], kinds[5]);
                assert_eq!(kinds[5], sum[1], "right although something is changed");
            }
            println!("{} signatures, right for both {}, right only on the card {}, right only on the processor {}", sum[0], sum[1], sum[2], sum[3]);
            sum[2] + sum[3]
        }
        // the first launches after the card has done nothing for a while
        Some("idle") => {
            let blocks = blocks::read(Path::new(&args[1]), 0, 2);
            let b = together(&blocks);
            let clock = Instant::now();
            let mut card = open(b.rows.len(), b.bytes.len(), 1);
            println!("open: {:.2} s; {:?}", clock.elapsed().as_secs_f64(), card.compiled());
            give(&mut card, &b);
            while card.wait().is_some() {}
            for (pause, warm) in [(1, 0), (10, 0), (10, 300), (10, 400)] {
                std::thread::sleep(Duration::from_secs(pause));
                card.warm(Duration::from_millis(warm)).unwrap();
                let batch = card.free().unwrap(); // the bytes are still there
                card.fill(batch).0[..b.bytes.len()].copy_from_slice(&b.bytes);
                card.fill(batch).1[..b.rows.len()].copy_from_slice(&b.rows);
                let mut times = vec![];
                let start = Instant::now();
                for _ in 0..200 {
                    let batch = card.free().unwrap();
                    let clock = Instant::now();
                    card.start(batch, b.bytes.len(), b.rows.len());
                    assert!(card.wait().unwrap().answers.iter().all(|a| *a == 1));
                    times.push((start.elapsed().as_secs_f64() * 1e3, clock.elapsed().as_secs_f64() * 1e3));
                }
                println!("after {pause} s of rest and {warm} ms of `warm`, {} signatures: {}", b.rows.len(), [0, 1, 2, 4, 8, 16, 32, 64, 128, 199].map(|i| format!("{:.2} ms (at {:.0})", times[i].1, times[i].0)).join(", "));
            }
            // a batch now and then, as a replay asks for them
            for pace in [35, 17, 8] {
                let (mut times, clock) = (vec![], Instant::now());
                while clock.elapsed().as_secs() < 3 {
                    let batch = card.free().unwrap();
                    let one = Instant::now();
                    card.start(batch, b.bytes.len(), b.rows.len());
                    card.wait().unwrap();
                    times.push(one.elapsed().as_secs_f64() * 1e3);
                    std::thread::sleep(Duration::from_millis(pace).saturating_sub(one.elapsed()));
                }
                times.sort_by(f64::total_cmp);
                println!("one batch every {pace} ms for 3 s: middle {:.2} ms, the slowest of 100 {:.2}, the slowest {:.2}", times[times.len() / 2], times[times.len() * 99 / 100], times[times.len() - 1]);
            }
            0
        }
        Some("faults") => faults(Path::new(&args[1])),
        Some("speed") => {
            speed(Path::new(&args[1]), number(2), &args[3..].iter().map(|a| a.parse().unwrap()).collect::<Vec<usize>>());
            0
        }
        _ => panic!("{USAGE}"),
    };
    println!("{wrong} wrong, {:.1} s", clock.elapsed().as_secs_f64());
    std::process::exit((wrong > 0) as i32);
}
