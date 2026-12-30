// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! The interface of the crate, with the known signatures. Without a card there is nothing to test.

use sigcard::Card;

const KNOWN: &[u8] = include_bytes!("../kernel/known.bin");

/// (bytes, rows, answers) of `n` signatures, beginning with the known one of this number
fn some(from: usize, n: usize) -> (Vec<u8>, Vec<[u32; 4]>, Vec<u8>) {
    let (mut list, mut rest) = (vec![], KNOWN);
    while !rest.is_empty() {
        let end = 99 + u16::from_le_bytes([rest[96], rest[97]]) as usize;
        list.push(&rest[..end]);
        rest = &rest[end..];
    }
    let (mut bytes, mut rows, mut want) = (vec![], vec![], vec![]);
    for case in list.iter().cycle().skip(from).take(n) {
        let at = bytes.len() as u32;
        rows.push([at, at + 64, at + 99, case.len() as u32 - 99]);
        want.push(case[98]);
        bytes.extend_from_slice(case);
    }
    (bytes, rows, want)
}

fn start(card: &mut Card, (bytes, rows, _): &(Vec<u8>, Vec<[u32; 4]>, Vec<u8>)) -> usize {
    let batch = card.free().expect("a free batch");
    let (to, places) = card.fill(batch);
    to[..bytes.len()].copy_from_slice(bytes);
    places[..rows.len()].copy_from_slice(rows);
    card.start(batch, bytes.len(), rows.len());
    batch
}

#[test]
fn one_card() {
    let most = 5000;
    let mut card = match Card::open(most, 2 << 20, 3) {
        Ok(card) => card,
        Err(e) => return println!("no card, nothing tested: {e}"),
    };
    assert!(card.wait().is_none() && card.poll().is_none() && card.running() == 0);

    // three batches at once: the answers come in the order of the starts, then their places are free again
    let work: Vec<_> = (0..60).map(|i| some(i * 7, [0, 1, 2, 15, 16, 17, 127, 128, 129, 1000, most][i % 11])).collect();
    let (mut started, mut taken) = (vec![], 0);
    for one in &work {
        if card.running() == 3 {
            assert!(card.free().is_none());
            let done = card.wait().unwrap();
            assert_eq!((done.batch, done.answers), (started[taken], &work[taken].2[..]));
            taken += 1;
        }
        started.push(start(&mut card, one));
    }
    while taken < work.len() {
        // without waiting, as often as it takes
        if let Some(done) = card.poll() {
            assert_eq!((done.batch, done.answers), (started[taken], &work[taken].2[..]));
            taken += 1;
        }
    }
    assert!(card.wait().is_none() && card.broken().is_none());

    // rows that point outside of the bytes are not right, and the others do not care
    let mut odd = some(0, 1000);
    let end = odd.0.len() as u32;
    for (i, row) in [[end - 63, 0, 0, 1], [0, end - 31, 0, 1], [0, 0, end, 1], [0, 0, 1, end], [!0; 4], [0, 0, !0, 2], [0, 0, 2, !0]].into_iter().enumerate() {
        odd.1[i * 100] = row;
        odd.2[i * 100] = 0;
    }
    start(&mut card, &odd);
    assert_eq!(card.wait().unwrap().answers, &odd.2[..]);

    // a card can work in another thread than the one that opened it
    let good = some(5, 3000);
    let mut card = std::thread::spawn(move || {
        start(&mut card, &good);
        assert_eq!(card.wait().unwrap().answers, &good.2[..]);
        card
    })
    .join()
    .unwrap();
    card.warm(std::time::Duration::from_millis(20)).unwrap();

    // two cards at once, and a card that is dropped while it works
    let mut second = Card::open(100, 1 << 16, 1).unwrap();
    start(&mut second, &some(0, 100));
    start(&mut card, &some(0, most));
    assert_eq!(second.wait().unwrap().answers, &some(0, 100).2[..]);
    drop(card);
    start(&mut second, &some(1, 99));
    assert_eq!(second.wait().unwrap().answers, &some(1, 99).2[..]);
}

#[test]
fn sizes() {
    for (signatures, bytes, batches) in [(0, 100, 1), (100, 0, 1), (100, 100, 0), ((1 << 18) + 1, 100, 1), (70_000, 25 << 20, 20), (1, usize::MAX, 1), (1, 1 << 30, usize::MAX)] {
        assert!(Card::open(signatures, bytes, batches).is_err(), "{signatures} {bytes} {batches}");
    }
}
