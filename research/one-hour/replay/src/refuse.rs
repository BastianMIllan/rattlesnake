// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! For tests (feature "refuse"): blocks that have to be refused in the middle of the chain.
//!
//! `--refuse=SEED:N`: before N of the blocks another version of the same slot arrives: other transactions, and a certificate in the footer that is
//! wrong in one bit, or a bank hash that is not that of the block. Behind it up to three blocks arrive that are built on it. The replay has to refuse
//! the first one, throw its bank away as Agave does when it gets another version of a slot, and go on with the right block as if nothing had
//! happened. All bank hashes and receipts are then still those of the chain. The errors stand in the result and have to be the same for everybody.

use {
    crate::{
        reader::{Block, Part, Spoil},
        window::Row,
    },
    bytes::Bytes,
    crossbeam_channel::{Receiver, Sender, bounded},
    serde_json::{Value, json},
    solana_entry::{
        block_component::{BlockFooterV1, BlockMarkerV1, ParsedBlockComponent, VersionedBlockFooter, VersionedBlockMarker},
        entry::{EntryView, hash_signatures},
    },
    solana_hash::Hash,
    std::sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering::SeqCst},
    },
};

const CONTENTS: [&str; 5] = ["same transactions", "cut off", "some left out", "transactions of the next block", "half, then the next block"];
const DAMAGES: [&str; 5] = ["signature", "bitmap", "block id", "bank hash", "nothing"];

#[derive(Clone)]
struct Order {
    slot: u64,
    later: usize,
    content: usize,
    damage: usize,
    seed: u64,
}

pub struct Refuse {
    orders: Vec<Order>,
    errors: Mutex<Vec<Value>>,
    go: (Sender<()>, Receiver<()>),
}

struct Rnd(u64);
impl Rnd {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % n
    }
}

/// The receipts of this slot do not count.
static IGNORED: AtomicU64 = AtomicU64::new(u64::MAX);
pub fn ignores(slot: u64) -> bool {
    slot == IGNORED.load(SeqCst)
}

impl Refuse {
    pub fn new(text: &str, rows: &[&Row]) -> Self {
        let (seed, n) = text.split_once(':').expect("--refuse=SEED:N");
        let mut r = Rnd(seed.parse::<u64>().unwrap().wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let n: usize = n.parse().unwrap();
        // the bank of the first block is made before the clock starts
        let mut places: Vec<usize> = (1..rows.len()).collect();
        while places.len() > n {
            places.remove(r.below(places.len()));
        }
        let orders = places.into_iter().map(|i| {
            let content = r.below(CONTENTS.len());
            // the same block with nothing wrong would be right
            let damage = r.below(if content == 0 { 4 } else { 5 });
            Order { slot: rows[i].slot, later: r.below(4).min(rows.len() - 1 - i), content, damage, seed: r.0 }
        });
        Self { orders: orders.collect(), errors: Mutex::default(), go: bounded(1) }
    }
    /// How many blocks arrive behind the wrong version of this slot, if there is one.
    pub fn later(&self, slot: u64) -> Option<usize> {
        let order = self.orders.iter().find(|o| o.slot == slot)?;
        IGNORED.store(slot, SeqCst);
        Some(order.later)
    }
    /// The wrong block is gone: the reader goes on with the right one.
    pub fn done(&self, slot: u64, error: Option<String>) {
        let o = self.orders.iter().find(|o| o.slot == slot).unwrap();
        let error = match error {
            None => "NOT REFUSED".into(),
            // every engine has its own words for this
            Some(e) if !e.starts_with("marker") && !e.starts_with("bank hash") => "the transactions are not valid".into(),
            Some(e) => e,
        };
        self.errors.lock().unwrap().push(json!([slot, CONTENTS[o.content], DAMAGES[o.damage], o.later, error]));
        IGNORED.store(u64::MAX, SeqCst);
        self.go.0.send(()).unwrap();
    }
    pub fn wait(&self) {
        let _ = self.go.1.recv();
    }
    pub fn report(&self) -> Value {
        json!(*self.errors.lock().unwrap())
    }

    /// The blocks that arrive before the one at place `i`: another version of it, and what is built on that.
    pub fn before(&self, rows: &[&Row], i: usize, read: impl Fn(&Row, Option<&Spoil>) -> Block) -> Vec<Block> {
        let Some(o) = self.orders.iter().find(|o| o.slot == rows[i].slot) else { return vec![] };
        let mut r = Rnd(o.seed | 1);
        let footer = {
            let block = read(rows[i], None);
            block.parts.iter().find_map(|p| footer(p).cloned()).expect("a footer")
        };
        let spoil: Spoil = {
            let (damage, seed) = (o.damage, r.below(1 << 30) as u64);
            Arc::new(move |_, parts: &mut Vec<Vec<u8>>| {
                let n = parts.len() - 2;
                harm(&footer, &mut parts[n], damage, &mut Rnd(seed | 1));
            })
        };
        let own = entries(&read(rows[i], None));
        let next = rows.get(i + 1).map_or(vec![], |row| entries(&read(row, None)));
        let list: Vec<_> = match o.content {
            0 => own,
            1 => {
                let n = r.below(own.len() + 1);
                own.into_iter().take(n).collect()
            }
            2 => own.into_iter().filter(|_| r.below(8) != 0).collect(),
            3 => next,
            _ => {
                let n = own.len() / 2;
                own.into_iter().take(n).chain(next).collect()
            }
        };
        let mut last = rows[i - 1].blockhash;
        let mut out = vec![chain(read(rows[i], Some(&spoil)), list, &mut last)];
        for row in &rows[i + 1..=i + o.later] {
            let block = read(row, None);
            let list = entries(&block);
            out.push(chain(block, list, &mut last));
        }
        out
    }
}

fn footer(part: &Part) -> Option<&BlockFooterV1> {
    match &part.content {
        ParsedBlockComponent::BlockMarker(VersionedBlockMarker::V1(BlockMarkerV1::BlockFooter(footer))) => {
            let VersionedBlockFooter::V1(footer) = footer.inner();
            Some(footer)
        }
        _ => None,
    }
}

/// Changes one bit in the bytes of a footer.
fn harm(footer: &BlockFooterV1, bytes: &mut [u8], damage: usize, r: &mut Rnd) {
    // signature, bitmap, whether the block id stands before the signature
    let mut list: Vec<([u8; 96], Vec<u8>, bool)> = vec![];
    if let Some(c) = &footer.skip_reward_cert {
        list.push((c.signature.0, c.to_bitmap().to_vec(), false));
    }
    if let Some(c) = &footer.notar_reward_cert {
        list.push((c.signature.0, c.bitmap().to_vec(), true));
    }
    if let Some(c) = &footer.block_final_cert {
        list.push((c.final_aggregate.signature().0, c.final_aggregate.bitmap().to_vec(), true));
        if let Some(c) = &c.notar_aggregate {
            list.push((c.signature().0, c.bitmap().to_vec(), false));
        }
    }
    let bit = 1 << r.below(8);
    if damage == 3 || damage < 3 && list.is_empty() {
        // 8 zero bytes, u16 version, u8 kind, u16 length, u8 version, then the bank hash
        bytes[14 + r.below(32)] ^= bit;
        return;
    }
    if damage > 3 {
        return;
    }
    let (signature, bitmap, has_id) = &list[r.below(list.len())];
    let find = |what: &[u8], from: usize| from + bytes[from..].windows(what.len()).position(|w| w == what).expect("the bytes of the certificate");
    let at = find(signature, 0);
    let place = match damage {
        // not the three highest bits, which are flags
        0 => at + 1 + r.below(95),
        2 if *has_id => at - 32 + r.below(32),
        // u8 version, u16 count, then the bits
        _ => find(bitmap, at + 96) + 3 + r.below(bitmap.len() - 3),
    };
    bytes[place] ^= bit;
}

/// All entries but the last tick.
fn entries(block: &Block) -> Vec<EntryView<Bytes>> {
    let batches = block.parts[..block.parts.len() - 1].iter().filter_map(|p| match &p.content {
        ParsedBlockComponent::EntryBatch(batch) => Some(batch),
        _ => None,
    });
    batches.flatten().map(|e| EntryView { num_hashes: e.num_hashes, hash: e.hash, transactions: e.transactions.clone() }).collect()
}

/// The markers of `block` around these entries, with a chain of hashes that begins with `last`.
fn chain(block: Block, mut list: Vec<EntryView<Bytes>>, last: &mut Hash) -> Block {
    for e in &mut list {
        assert_eq!(e.num_hashes, 1);
        let signatures: Vec<_> = e.transactions.iter().flat_map(|t| t.signatures().iter().copied()).collect();
        *last = match e.transactions.is_empty() {
            true => solana_sha256_hasher::hash(last.as_ref()),
            false => solana_sha256_hasher::hashv(&[last.as_ref(), hash_signatures(&signatures).as_ref()]),
        };
        e.hash = *last;
    }
    let mut list = Some(list).filter(|l| !l.is_empty());
    let mut parts = vec![];
    for part in block.parts {
        match &part.content {
            ParsedBlockComponent::EntryBatch(_) => {}
            ParsedBlockComponent::BlockMarker(marker) => {
                if marker.is_footer()
                    && let Some(list) = list.take()
                {
                    parts.push(Part { content: ParsedBlockComponent::EntryBatch(list) });
                }
                parts.push(part);
            }
        }
    }
    *last = solana_sha256_hasher::hash(last.as_ref());
    let tick = EntryView { num_hashes: 1, hash: *last, transactions: vec![] };
    parts.push(Part { content: ParsedBlockComponent::EntryBatch(vec![tick]) });
    Block { slot: block.slot, parts, prepared: None }
}
