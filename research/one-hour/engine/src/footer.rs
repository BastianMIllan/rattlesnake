// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! Fang only: the certificates in the footers of the next blocks are checked before these blocks are replayed. RSX_FOOTER says how (see
//! `solana_runtime::certificates_ahead`): 1 on the thread of the replay, many at once, when the first of them is needed; 3 on a thread of their own.
//! RSX_FOOTER_CPUS: processors for this thread.
//! The rewards for the vote accounts are computed ahead, too, on another thread (RSX_VOTES, see `solana_runtime::votes_ahead`).

use {
    crate::{clock, engine::Look, window::Window},
    serde_json::{Map, Value, json},
    solana_entry::block_component::{BlockMarkerV1, ParsedBlockComponent, VersionedBlockFooter, VersionedBlockMarker},
    solana_pubkey::Pubkey,
    solana_runtime::{
        bank::Bank,
        certificates_ahead::{AHEAD, CERTIFICATES, announce, counts, help, on, reached},
        votes_ahead,
    },
    std::{
        collections::HashMap,
        sync::{Arc, OnceLock},
        thread::{Builder, Thread, park, park_timeout},
        time::Duration,
    },
};

static HELPER: OnceLock<Thread> = OnceLock::new();
/// computes the rewards
static VOTES: OnceLock<Thread> = OnceLock::new();
/// ticks of the processor and nanoseconds before the clock starts
static BEGIN: OnceLock<(u64, u64)> = OnceLock::new();

fn now() -> (u64, u64) {
    (unsafe { std::arch::x86_64::_rdtsc() }, clock::now())
}

/// Adds the footers to what the engine looks at.
pub fn look(engine: Option<Look>, window: &Window) -> Option<Look> {
    let certificates = on(CERTIFICATES);
    if !certificates && !votes_ahead::is_on() {
        return engine;
    }
    let shred_version = window.shred_version();
    let leaders: HashMap<u64, Pubkey> = window.blocks().map(|row| (row.slot, row.leader_vote)).collect();
    Some(Box::new(move |block| {
        for part in &block.parts {
            if let ParsedBlockComponent::BlockMarker(VersionedBlockMarker::V1(BlockMarkerV1::BlockFooter(footer))) = &part.content {
                let VersionedBlockFooter::V1(footer) = footer.inner();
                if certificates {
                    announce(footer, block.slot, shred_version);
                }
                if let Some(leader) = leaders.get(&block.slot) {
                    votes_ahead::announce(block.slot, *leader, footer);
                }
            }
        }
        [&HELPER, &VOTES].into_iter().filter_map(|helper| helper.get()).for_each(Thread::unpark);
        engine.as_ref().and_then(|look| look(block))
    }))
}

/// Before the clock starts: only starts the threads. They wake up with the first block that is read.
pub fn start(bank: Arc<Bank>) {
    BEGIN.set(now()).unwrap();
    let first = bank.clone();
    if on(CERTIFICATES) && on(AHEAD) {
        let cpus: Vec<usize> = std::env::var("RSX_FOOTER_CPUS").map_or(vec![], |l| l.split(',').map(|c| c.parse().unwrap()).collect());
        let run = move || {
            crate::pin(&cpus);
            park();
            reached(&bank);
            drop(bank);
            help()
        };
        let helper = Builder::new().name("certificates".into()).spawn(run).unwrap();
        HELPER.set(helper.thread().clone()).unwrap();
    }
    if votes_ahead::is_on() {
        let run = move || {
            park();
            votes_ahead::begin(&first);
            drop(first);
            loop {
                if votes_ahead::work() {
                    continue;
                }
                // nobody says when a footer is over
                if votes_ahead::is_waiting() { park_timeout(Duration::from_micros(200)) } else { park() }
            }
        };
        let helper = Builder::new().name("votes".into()).spawn(run).unwrap();
        VOTES.set(helper.thread().clone()).unwrap();
    }
}

/// What has become of the certificates. `right_after_all` has to be 0, else certificates were checked twice.
pub fn report() -> Value {
    let (begin, end) = (BEGIN.get().unwrap(), now());
    let ticks_per_us = (end.0 - begin.0) as f64 / (end.1 - begin.1) as f64 * 1e3;
    let mut row = Map::new();
    for (name, n) in counts() {
        match name.strip_suffix("_ticks") {
            Some(name) => row.insert(format!("{name}_us"), json!((n as f64 / ticks_per_us).round())),
            None => row.insert(name.into(), json!(n)),
        };
    }
    Value::Object(row)
}
