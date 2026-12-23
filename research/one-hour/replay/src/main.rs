// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! Replays recorded blocks of Solana mainnet, up to an hour of them, and compares every bank hash and every receipt with the chain.
//!
//! The clock starts when the reading of the first block starts and stops when the bank hash of the last block has been compared. Before it only
//! the accounts are loaded; no program is known, none is compiled. Everything else is on the clock: reading, taking apart, all checks, signatures,
//! loading, verifying and compiling programs, execution, commit, hashes, making blocks final, flushing, cleaning, freeing memory.
//! This program is the same for every contestant. A contestant is an `Engine` (how the transactions of a block are checked and executed) and the
//! crates that this program is built with.

mod agave;
mod clock;
mod engine;
#[cfg(feature = "fang")]
mod fang;
#[cfg(feature = "footer")]
mod footer;
mod house;
mod hugecode;
mod judge;
#[cfg(feature = "later")]
mod later;
#[cfg(feature = "overlap")]
mod overlap;
mod plant;
mod reader;
#[cfg(feature = "refuse")]
mod refuse;
mod rehearse;
mod serial;
mod show;
mod start;
mod threads;
mod warm;
mod window;

use {
    crate::{
        clock::Laps,
        engine::Engine,
        judge::{FIELDS, Judge},
        plant::Plant,
        reader::{Block, Reader},
        show::{Programs, Progress},
        window::{Row, Window},
    },
    agave_votor_messages::migration::MigrationStatus,
    serde_json::json,
    solana_entry::{
        block_component::{BlockMarkerV1, ParsedBlockComponent, VersionedBlockMarker},
        entry::{EntrySliceTickCheck, EntryView, entry_views_to_verification_data},
    },
    solana_runtime::{bank::Bank, installed_scheduler_pool::BankWithScheduler, leader_schedule_utils::leader_schedule},
    solana_svm_timings::ExecuteTimings,
    std::{
        path::PathBuf,
        process::exit,
        sync::{Arc, atomic::Ordering::Relaxed},
    },
};

#[cfg(feature = "jemalloc")]
#[global_allocator]
static MEMORY: tikv_jemallocator::Jemalloc = tikv_jemallocator::Jemalloc;

const HELP: &str = "replay-hour FOLDER [options]
  --slots=N            replay only the first N slots
  --engine=agave       Agave's unified scheduler on several cores (default)
  --engine=serial      one transaction after the other on one core
  --threads=N          threads that execute transactions (agave; without it as Agave: a quarter of the processors)
  --checks=N           threads for signatures and the chain of hashes (agave; without it as Agave: one per processor)
  --whole-blocks       all entries of a block are handed over at once, not batch by batch as in Agave (agave)
  --original           Agave's own task handler; without receipts, only bank hashes are compared (agave)
  --judge=N            threads of the judge (2)
  --judge-cpus=A,B     processors for them
  --huge-code          the machine code of this program moves onto pages of 2 MB before anything else (Fang has a switch of its own for that)
  --numbers-only       record no logs, inner instructions and return data, as a validator that only votes; the judge compares the rest
  --warm               every program of the start is loaded and compiled before the clock starts, to see what everything else costs
  --rehearse[=N]       the blocks are replayed once before the clock starts (with N threads, default as --threads), and the programs of that
                       replay are kept, loaded and compiled; also for a compiler that works at the first call
  --show               a line per second for humans
  --rows=N             a row of numbers after every N blocks
  --clean=S            write all changed accounts into files and clean every S seconds of the chain (60, as a validator); less only for tests
  --files=DIR          folder for the account files (default: a new one in the temporary folder)
  --check-files        compare the recorded files with their SHA-256 first
  --audit              the judge also changes every field of every receipt once and must notice each change
  --record=FILE        for made-up chains: compare nothing; the leaders are those that the schedule has for the slots; write bank hash and leader of
                       every block and then every receipt (as in receipts.bin) into FILE
  --made-up-votes=N    for tests, needs the feature mistakes: N random footers for made-up vote accounts and no block
  --seeds=N            --made-up-votes so many times, with other numbers
  --refuse=SEED:N      for tests, needs the feature refuse: wrong versions of N blocks arrive before the right ones
  --plant=WHAT:SLOT:N  plant an error, to see that it is found. A field of the receipt of transaction N: error fee units payer log inner return
                       addresses. In the block: signature transaction entry hashes order tick notick header certificate clock bankhash;
                       or the first transaction from N on comes once more that lives by a blockhash (twice), that uses a nonce (nonce), that
                       was in the block before (again). In the state of the start: account
                       (one lamport; SLOT and N unused); the payer of transaction N is poor, gone, foreign; its lookup table is gone (table)";

struct Options {
    folder: PathBuf,
    values: Vec<(String, String)>,
}

impl Options {
    fn read() -> Self {
        let mut values = vec![];
        let mut folder = None;
        for a in std::env::args().skip(1) {
            match a.strip_prefix("--") {
                None if folder.is_none() => folder = Some(a.into()),
                Some(a) if HELP.contains(&format!("  --{}", a.split('=').next().unwrap())) => {
                    let (name, value) = a.split_once('=').unwrap_or((a, ""));
                    values.push((name.into(), value.into()));
                }
                _ => {
                    eprintln!("{HELP}");
                    exit(2);
                }
            }
        }
        let Some(folder) = folder else {
            eprintln!("{HELP}");
            exit(2);
        };
        Self { folder, values }
    }
    fn get(&self, name: &str) -> Option<&str> {
        self.values.iter().rfind(|v| v.0 == name).map(|v| v.1.as_str())
    }
    fn has(&self, name: &str) -> bool {
        self.get(name).is_some()
    }
    fn number(&self, name: &str) -> Option<usize> {
        self.get(name).map(|v| v.parse().unwrap_or_else(|_| panic!("--{name}={v} is not a number")))
    }
}

/// The threads of the caller run only on these processors.
pub fn pin(cpus: &[usize]) {
    if cpus.is_empty() {
        return;
    }
    unsafe {
        let mut set: libc::cpu_set_t = std::mem::zeroed();
        cpus.iter().for_each(|c| libc::CPU_SET(*c, &mut set));
        assert_eq!(libc::sched_setaffinity(0, size_of_val(&set), &set), 0, "no such processors: {cpus:?}");
    }
}

fn main() {
    #[cfg(feature = "fang")]
    fang::begin();
    let options = Options::read();
    if options.has("huge-code") {
        #[cfg(not(feature = "fang"))]
        hugecode::begin();
        #[cfg(feature = "fang")]
        panic!("Fang does this itself: RS_HUGETEXT=2");
    }
    let window = Arc::new(Window::open(&options.folder, options.number("slots")));
    if options.has("check-files") {
        window.check();
    }
    let blocks = window.blocks().count() as u64;
    let transactions = window.transactions() as u64;
    let plant = options.get("plant").map(Plant::read);

    let temporary = std::env::temp_dir().join(format!("replay-hour-{}", std::process::id()));
    let files = options.get("files").map_or(temporary, PathBuf::from);
    let _ = std::fs::remove_dir_all(files.join("accounts"));
    let mut programs = vec![];
    let mut change = plant.as_ref().and_then(|p| p.of_state(&window));
    let processors = std::thread::available_parallelism().unwrap().get();
    let threads = options.number("threads").unwrap_or(processors.div_ceil(4));
    let checks = options.number("checks").unwrap_or(processors);
    let known = options.get("rehearse").map(|n| rehearse::run(&window, &files.join("rehearsal"), n.parse().unwrap_or(threads), checks));
    let start = start::load(&window, &files, known, |key, account| {
        if account.executable {
            programs.push(*key);
        }
        if let Some((_, change)) = change.take_if(|c| c.0 == *key) {
            change(account);
        }
    });
    assert!(change.is_none(), "the account for the planted error is not there");

    let recorded = !options.has("original");
    let (judge, sink) = Judge::start(
        window.clone(),
        judge::Settings {
            threads: options.number("judge").unwrap_or(2),
            cpus: options.get("judge-cpus").map_or(vec![], |l| l.split(',').map(|c| c.parse().unwrap()).collect()),
            everything: !options.has("numbers-only"),
            audit: options.has("audit"),
            plant: plant.as_ref().and_then(Plant::of_receipt),
            record: options.has("record"),
        },
    );
    let name = options.get("engine").unwrap_or("agave").to_string();
    let mut engine: Box<dyn Engine> = match name.as_str() {
        "serial" => Box::new(serial::Serial::new(sink.clone())),
        "agave" => {
            let pool = agave::Pool::new(threads, checks, recorded.then(|| sink.clone()), !options.has("whole-blocks"));
            start.forks.write().unwrap().install_scheduler_pool(pool.schedulers());
            Box::new(pool)
        }
        #[cfg(feature = "overlap")]
        "overlap" => Box::new(overlap::Overlap::new(options.number("threads").unwrap_or(8), sink.clone())),
        other => panic!("no engine {other}"),
    };

    let progress = Arc::new(Progress::default());
    let (go, wait) = crossbeam_channel::bounded(1);
    let look = engine.look();
    #[cfg(feature = "footer")]
    let look = footer::look(look, &window);
    #[cfg(feature = "refuse")]
    let refuse = options.get("refuse").map(|text| Arc::new(refuse::Refuse::new(text, &window.blocks().collect::<Vec<_>>())));
    let reader = Reader::start(window.clone(), wait, look, plant.and_then(Plant::of_block), #[cfg(feature = "refuse")] refuse.clone());
    let clean = options.number("clean").map_or(house::CLEAN, |s| s as i64);
    let rows = options.number("rows").map(|n| n as u64);
    let mut house = house::House::start(window.clone(), start.forks.clone(), progress.clone(), clean, rows, engine.columns());
    let migration = start.forks.read().unwrap().migration_status();
    let mut steps = Laps::new(&["wait_for_block", "new_bank", "transactions", "footer", "freeze", "hand_over"]);
    let mut timings = ExecuteTimings::default();
    let mut counts = Programs::default();
    let mut per_block = Vec::with_capacity(blocks as usize);
    let mut recorded_banks = vec![];
    let mut parent = start.parent;
    let schedule = options.has("record").then(|| {
        let bank = &start.first;
        (leader_schedule(bank.epoch(), bank).expect("stakes of this epoch"), bank.epoch_schedule().clone())
    });
    let leader = |row: &Row| match &schedule {
        None => (row.leader, row.leader_vote),
        Some((schedule, epochs)) => {
            let leader = schedule.get_slot_leader_at_index(epochs.get_epoch_and_slot_index(row.slot).1 as usize);
            (leader.id, leader.vote_address)
        }
    };
    #[cfg(all(feature = "mistakes", feature = "footer"))]
    if let Some(rounds) = options.number("made-up-votes") {
        for seed in 1..=options.number("seeds").unwrap_or(1) {
            match solana_runtime::made_up_votes(&start.first, seed as u64, rounds as u64) {
                Ok((n, accounts)) => println!("RIGHT made-up votes, seed {seed}: {n} footers, {accounts} new versions; {:?}", solana_runtime::bank::known_votes::counts()),
                Err(e) => {
                    println!("WRONG made-up votes: {e}");
                    exit(1);
                }
            }
        }
        exit(0);
    }
    let row = window.blocks().next().unwrap();
    assert_eq!((start.first.leader().id, start.first.leader().vote_address), leader(row), "leader of slot {}", row.slot);
    let first = engine.first_bank(BankWithScheduler::new_without_scheduler(start.first));
    if options.has("warm") {
        warm::load(&first, &programs);
        #[cfg(feature = "later")]
        later::warm();
    }
    let mut first = Some(first);
    #[cfg(feature = "footer")]
    footer::start(first.as_ref().unwrap().clone_without_scheduler());

    #[cfg(feature = "fang")]
    fang::ready();
    let gate = Gate::open();
    let show = options.has("show").then(|| progress.show(window.clone()));
    let threads_before = threads::read();
    let processor = clock::processor();
    let begin = clock::now();
    progress.start.store(begin, Relaxed);
    go.send(()).unwrap();
    steps.start();
    let mut last = begin;
    for row in window.blocks() {
        #[cfg(feature = "refuse")]
        if let Some(refuse) = &refuse
            && let Some(later) = refuse.later(row.slot)
        {
            let block = reader.next().unwrap().unwrap();
            let mut slot_leader = *parent.leader();
            (slot_leader.id, slot_leader.vote_address) = leader(row);
            let bank = house.insert(|| Bank::new_from_parent(parent.clone(), slot_leader, row.slot));
            let error = replay(&bank, &parent, block, row, window.shred_version(), &migration, engine.as_mut(), &mut steps, &mut timings)
                .and_then(|_| verify(&bank, &parent, row))
                .err();
            (0..later).for_each(|_| drop(reader.next().unwrap().unwrap()));
            engine.refused(&bank);
            drop(bank);
            house.remove(row.slot);
            refuse.done(row.slot, error);
        }
        let result = reader.next().unwrap_or_else(|| Err("the reader has stopped".into())).and_then(|block| {
            assert_eq!(block.slot, row.slot);
            steps.lap(0);
            let bank = first.take().unwrap_or_else(|| {
                counts.add(&parent);
                let mut slot_leader = *parent.leader();
                (slot_leader.id, slot_leader.vote_address) = leader(row);
                house.insert(|| Bank::new_from_parent(parent.clone(), slot_leader, row.slot))
            });
            steps.lap(1);
            replay(&bank, &parent, block, row, window.shred_version(), &migration, engine.as_mut(), &mut steps, &mut timings)?;
            match options.get("record") {
                None => verify(&bank, &parent, row)?,
                Some(_) => {
                    bank.freeze();
                    let leader = bank.leader();
                    recorded_banks.extend([bank.hash().to_bytes(), leader.id.to_bytes(), leader.vote_address.to_bytes()]);
                }
            }
            steps.lap(4);
            Ok(bank.clone_without_scheduler())
        });
        let bank = match result {
            Ok(bank) if !judge.found_something() => bank,
            other => {
                progress.wrong.store(true, Relaxed);
                let difference = judge.finish(sink).first_difference;
                let error = other.err().map(|e| format!("slot {}: {e}", row.slot));
                println!("WRONG {}", [error, difference].into_iter().flatten().collect::<Vec<_>>().join(" | "));
                exit(1);
            }
        };
        progress.blocks.fetch_add(1, Relaxed);
        progress.transactions.fetch_add(row.transactions as u64, Relaxed);
        progress.slot.store(row.slot, Relaxed);
        house.is_final(bank.clone(), std::mem::replace(&mut parent, bank));
        steps.lap(5);
        let now = clock::now();
        per_block.push(now - last);
        last = now;
    }
    let time = clock::now() - begin;
    progress.end.store(begin + time, Relaxed);
    let processor_time = clock::processor() - processor;
    let by_thread = threads::since(&threads_before);
    house.finish();
    let time_with_house = clock::now() - begin;
    gate.close();
    if let Some(show) = show {
        show.join().unwrap();
    }

    counts.add(&parent);
    let report = engine.report();
    #[cfg(feature = "fang")]
    let fang = fang::report();
    #[cfg(not(feature = "fang"))]
    let fang = serde_json::Value::Null;
    let verdict = judge.finish(sink);
    let (memory, most) = show::memory();
    let mut sorted = per_block.clone();
    sorted.sort_unstable();
    let ms = |ns: u64| (ns as f64 / 1e3).round() / 1e3;
    let at = |share: f64| ms(sorted[((sorted.len() - 1) as f64 * share) as usize]);
    // the first blocks hold most of the compiling, so the time of a block falls along the run
    let quarter = |i: usize| ms(per_block[per_block.len() * i / 4..per_block.len() * (i + 1) / 4].iter().sum());
    let us = |us: u64| us as f64 / 1e3;
    let programs = &timings.details;
    // what the closing parts of the blocks have gone through
    #[cfg(feature = "footer")]
    let closing = json!(solana_runtime::bank::known_votes::counts().into_iter().collect::<std::collections::BTreeMap<_, _>>());
    #[cfg(not(feature = "footer"))]
    let closing = serde_json::Value::Null;
    #[cfg(feature = "refuse")]
    let refused = refuse.map(|r| r.report());
    #[cfg(not(feature = "refuse"))]
    let refused = serde_json::Value::Null;
    #[cfg(feature = "footer")]
    let certificates = footer::report();
    #[cfg(not(feature = "footer"))]
    let certificates = serde_json::Value::Null;
    println!(
        "RESULT {}",
        json!({
            "refused": refused, "engine": name, "blocks": blocks, "transactions": transactions, "compute_units": window.blocks().map(|r| r.units).sum::<u64>(), "ms": ms(time), "ms_until_all_is_cleaned": ms(time_with_house),
            "processor_ms": ms(processor_time), "ms_per_block": {"half": at(0.5), "of_100": at(0.99), "worst": at(1.0)},
            "ms_of_quarters": [quarter(0), quarter(1), quarter(2), quarter(3)], "ms_of_blocks": per_block.iter().map(|ns| ms(*ns)).collect::<Vec<_>>(),
            "steps_ms": steps.sums.iter().map(|(name, ns)| (name.to_string(), json!(ms(*ns)))).collect::<serde_json::Map<_, _>>(),
            // of the threads of Agave's scheduler, added up
            "programs_ms": {"read": us(programs.create_executor_load_elf_us.0), "verify": us(programs.create_executor_verify_code_us.0),
                "compile": us(programs.create_executor_jit_compile_us.0)},
            "programs": counts.json(),
            "behind_the_replay_ms": house.busy.iter().map(|b| ms(b.load(Relaxed))).collect::<Vec<_>>(),
            "memory_mb": memory, "most_memory_mb": most, "machine_code": hugecode::report(), "engine_report": report, "fang": fang, "certificates": certificates, "closing": closing, "threads": by_thread,
            "judge": {"receipts": verdict.transactions, "failed": verdict.failed, "waited_for_it": verdict.waits, "processor_ms": ms(verdict.busy),
                "changes_noticed": FIELDS.iter().map(|f| f.0.to_string()).zip(verdict.changes_noticed.map(|n| json!(n))).collect::<serde_json::Map<_, _>>()},
        })
    );
    if let Some(difference) = verdict.first_difference {
        println!("WRONG {difference}");
        exit(1);
    }
    if let Some(file) = options.get("record") {
        std::fs::write(file, [recorded_banks.concat(), verdict.records.concat()].concat()).unwrap();
        println!("RECORDED {blocks} bank hashes and {transactions} receipts");
        exit(0);
    }
    let expected = if recorded { (transactions, window.blocks().map(|r| r.failed as u64).sum()) } else { (0, 0) };
    if (verdict.transactions, verdict.failed) != expected {
        println!("WRONG {} receipts compared, {} of them failed; it should be {expected:?}", verdict.transactions, verdict.failed);
        exit(1);
    }
    println!("RIGHT {blocks} bank hashes and {} receipts are those of the chain", verdict.transactions);
    let _ = std::fs::remove_dir_all(files.join("accounts"));
    // nothing after this line is part of the replay; the state is not taken apart
    exit(0);
}

/// One block up to its last tick: every check that Agave makes on its parts, its transactions, its footer.
#[allow(clippy::too_many_arguments)]
fn replay(
    bank: &BankWithScheduler, parent: &Arc<Bank>, block: Block, row: &Row, shred_version: u16, migration: &MigrationStatus, engine: &mut dyn Engine,
    steps: &mut Laps, timings: &mut ExecuteTimings,
) -> Result<(), String> {
    bank.set_tick_height(bank.max_tick_height() - 1);
    let mut order = bank.block_component_processor.write().unwrap();
    let (count, mut prepared) = (block.parts.len(), block.prepared);
    let mut entries: Vec<EntryView<_>> = vec![];
    let mut last_hash = bank.last_blockhash();
    for (i, part) in block.parts.into_iter().enumerate() {
        let is_last = i + 1 == count;
        match part.content {
            ParsedBlockComponent::EntryBatch(batch) => {
                order.on_entry_batch(migration, bank.slot(), &batch, is_last).map_err(|e| format!("parts of the block: {e}"))?;
                ticks(bank, &batch, is_last)?;
                if is_last {
                    bank.set_accounts_lt_hash_async_progress_is_at_end();
                    for tick in entry_views_to_verification_data(&batch) {
                        if !tick.verify(&last_hash) {
                            return Err("the chain of hashes is broken at the last tick".into());
                        }
                        last_hash = tick.hash;
                    }
                } else {
                    last_hash = batch.last().map_or(last_hash, |e| e.hash);
                    if engine.in_batches() {
                        engine.run(bank, batch, None)?;
                    } else {
                        entries.extend(batch);
                    }
                }
            }
            ParsedBlockComponent::BlockMarker(marker) => {
                let footer = matches!(&marker, VersionedBlockMarker::V1(BlockMarkerV1::BlockFooter(_)));
                if footer {
                    if !engine.in_batches() {
                        engine.run(bank, std::mem::take(&mut entries), prepared.take())?;
                    }
                    steps.lap(2);
                }
                // the footer checks its certificates, waits until all transactions are committed, and then changes accounts itself
                order.on_marker(bank, parent.clone(), shred_version, marker, false, None, migration, timings).map_err(|e| format!("marker: {e:?}"))?;
                if footer {
                    if let Some(t) = engine.last_commit() {
                        steps.lap_until(2, t);
                    }
                    engine.finish(bank)?;
                    steps.lap(3);
                }
            }
        }
    }
    order.on_final(migration, bank.slot(), parent.slot()).map_err(|e| format!("parts of the block: {e}"))?;
    drop(order);
    if !entries.is_empty() {
        return Err("entries behind the footer".into());
    }
    bank.register_tick(&last_hash);
    if !bank.is_complete() {
        return Err("ticks are missing".into());
    }
    bank.set_block_id(Some(row.block_id.into()));
    Ok(())
}

/// Freezes the bank and compares its hash with the footer of the block, and what the bank says about itself with slots.idx.
fn verify(bank: &Bank, parent: &Bank, row: &Row) -> Result<(), String> {
    bank.freeze_and_verify_bank_hash().map_err(|(footer, here)| format!("bank hash: the footer says {footer}, here {here}"))?;
    let counted = (bank.hash(), bank.last_blockhash(), bank.transaction_count() - parent.transaction_count(), bank.signature_count());
    if counted != (row.bank_hash, row.blockhash, row.transactions as u64, row.signatures) {
        return Err(format!("bank hash, blockhash, transactions, signatures: here {counted:?}"));
    }
    Ok(())
}

/// The ticks of a block, as Agave's replay checks them (`verify_ticks`): since Alpenglow a block has one tick, at its end, and every entry is one hash.
fn ticks(bank: &Bank, entries: &[EntryView<bytes::Bytes>], is_last: bool) -> Result<(), String> {
    let (after, most) = (bank.tick_height() + entries.tick_count(), bank.max_tick_height());
    let ends_with_tick = entries.last().is_none_or(|e| e.is_tick());
    if after > most {
        return Err("too many ticks".into());
    }
    if is_last && after < most {
        return Err("too few ticks".into());
    }
    if after == most && !(is_last && ends_with_tick) {
        return Err("the last tick is not the end of the block".into());
    }
    if entries.iter().any(|e| e.num_hashes != 1) {
        return Err("an entry has more or less than one hash".into());
    }
    Ok(())
}

/// The runner may load several contestants side by side and time them one after the other, each alone. RS_GATE=A,D: two pipes. This program writes R
/// into D when everything is loaded, waits for a byte from A, and writes D when the clock has stopped.
struct Gate(Option<i32>);

impl Gate {
    fn open() -> Self {
        let Ok(pipes) = std::env::var("RS_GATE") else { return Self(None) };
        let (a, d) = pipes.split_once(',').expect("RS_GATE=A,D");
        let (a, d): (i32, i32) = (a.parse().unwrap(), d.parse().unwrap());
        let mut byte = 0u8;
        unsafe {
            assert_eq!(libc::write(d, b"R".as_ptr().cast(), 1), 1);
            assert_eq!(libc::read(a, (&raw mut byte).cast(), 1), 1);
        }
        Self(Some(d))
    }
    fn close(&self) {
        if let Some(d) = self.0 {
            unsafe { libc::write(d, b"D".as_ptr().cast(), 1) };
        }
    }
}
