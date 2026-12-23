// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! Turns a window of recorded blocks into a ledger folder like that of a validator: a snapshot archive of the slot in front of the first block,
//! and a block store (rocksdb) with the packets of all blocks. Everything in it is written by Agave itself. By hand is set only what the record
//! cannot give: see `BY_HAND`.

use {
    crate::window::{Row, Window},
    agave_feature_set::FeatureSet,
    agave_snapshots::snapshot_config::SnapshotConfig,
    solana_account::{Account, AccountSharedData, ReadableAccount},
    solana_accounts_db::{
        accounts::Accounts,
        accounts_db::{AccountsDb, AccountsDbConfig},
        ancestors::Ancestors,
    },
    solana_cluster_type::ClusterType,
    solana_genesis_config::GenesisConfig,
    solana_hash::Hash,
    solana_instruction_error::InstructionError,
    solana_keypair::Keypair,
    solana_ledger::{
        blockstore::Blockstore,
        blockstore_meta::BlockLocation,
        shred::{ProcessShredsStats, ShredType, Shredder},
    },
    solana_poh_config::PohConfig,
    solana_pubkey::Pubkey,
    solana_runtime::{
        bank::{Bank, BankRc, BankSlotDelta, BankStatusCache},
        epoch_stakes::VersionedEpochStakes,
        snapshot_bank_utils::{bank_fields_from_snapshot_archives, bank_to_full_snapshot_archive},
    },
    solana_sdk_ids::feature,
    solana_transaction_error::TransactionError,
    std::{
        collections::HashMap,
        fs::{self, File},
        os::unix::fs::FileExt,
        path::Path,
        sync::{Arc, Mutex},
        time::Duration,
    },
};

pub const BY_HAND: &str = "\
- the id of every block: the packets are signed with another key and hang on another packet of the block in front, so their fingerprints differ
- all blocks are marked as final, as in the ledger of a validator that has seen them
- only accounts that the blocks touch: the sum of all lamports and the hash of all accounts cannot be right";

/// The accounts go into storage files of about this size, one file per slot, as after unpacking a snapshot.
const FILE: usize = 4 << 20;

/// Ticks of a block, for a number in the packets that replay does not read.
const REFERENCE_TICK: u8 = 63;

/// A change of one bit somewhere, to see that the replay notices it: (what, slot, number).
pub type Plant = (String, u64, usize);

/// data_only: leaves out the packets for error correction, which replay never reads. The block store is half as large then.
pub fn ledger(window: &Window, ledger: &Path, genesis: Option<&Path>, data_only: bool, plant: Option<&Plant>) {
    fs::create_dir_all(ledger).unwrap();
    // packets that come for the second time would make their block dead
    assert!(!ledger.join("rocksdb").exists(), "{} has a block store already", ledger.display());
    // a snapshot that is already there (a link to that of another ledger) is taken as it is
    let archive = |e: fs::DirEntry| e.file_name().to_string_lossy().starts_with("snapshot-");
    if fs::read_dir(ledger).unwrap().any(|e| archive(e.unwrap())) {
        assert!(plant.is_none_or(|p| p.0 != "account"), "this error belongs into the snapshot, but there is one already");
    } else {
        snapshot(window, ledger, plant);
    }
    if let Some(genesis) = genesis {
        // the real one: with the hard forks in the bank it gives the version number of the chain
        fs::copy(genesis, ledger.join("genesis.new")).unwrap();
        fs::rename(ledger.join("genesis.new"), ledger.join("genesis.bin")).unwrap();
    }
    packets(window, ledger, data_only, plant);
}

fn snapshot(window: &Window, ledger: &Path, plant: Option<&Plant>) {
    let work = ledger.join("work");
    fs::create_dir_all(work.join("accounts")).unwrap();
    fs::create_dir_all(work.join("nothing")).unwrap();
    let mut f = bank_fields_from_snapshot_archives(&SnapshotConfig {
        full_snapshot_archives_dir: window.dir.join("parent/metadata-only"),
        incremental_snapshot_archives_dir: work.join("nothing"),
        bank_snapshots_dir: work.join("nothing"),
        use_direct_io: false,
        use_registered_io_uring_buffers: false,
        ..Default::default()
    })
    .expect("the bank in the snapshot");
    let before = &window.start;
    assert_eq!((f.slot, f.hash, f.block_height), (before.slot, before.bank_hash, before.height), "snapshot and blocks do not fit");
    let epochs: HashMap<_, VersionedEpochStakes> = std::mem::take(&mut f.versioned_epoch_stakes).into_iter().map(|(e, s)| (e, s.into())).collect();
    println!(
        "bank of slot {}: {} ns per slot, {} ticks, hashes per tick {:?}, accounts {} bytes, capitalization {}",
        f.slot, f.ns_per_slot, f.ticks_per_slot, f.hashes_per_tick, f.accounts_data_len, f.capitalization
    );

    // the values that a bank from a snapshot is compared with, and the clock rate with which mainnet began
    let genesis = GenesisConfig {
        creation_time: f.genesis_creation_time,
        ticks_per_slot: f.ticks_per_slot,
        epoch_schedule: f.epoch_schedule.clone(),
        poh_config: PohConfig {
            target_tick_duration: Duration::from_nanos(6_250_000),
            target_tick_count: None,
            hashes_per_tick: Some(12_500),
        },
        fee_rate_governor: f.fee_rate_governor.clone(),
        inflation: f.inflation,
        cluster_type: ClusterType::MainnetBeta,
        ..Default::default()
    };
    genesis.write(ledger).unwrap();

    let db = Arc::new(AccountsDb::new_with_config(vec![work.join("accounts")], AccountsDbConfig::default(), None, Arc::default()));
    let rc = BankRc::new(Accounts::new(db));
    let mut features = FeatureSet::default();
    // every full file counts more than FILE bytes, so the last one is not behind the parent
    let mut slot = before.slot - window.size_of_accounts() / FILE as u64 - 1;
    let mut list: Vec<(Pubkey, AccountSharedData)> = vec![];
    let (mut bytes, mut count) = (0, 0);
    let first_leader = window.blocks().next().unwrap().leader;
    window.accounts(|a| {
        let mut account =
            Account { lamports: a.lamports, data: a.data.to_vec(), owner: a.owner, executable: a.executable, rent_epoch: a.rent_epoch };
        // the smallest possible error in the state: one lamport more on the account of the first leader, who earns the fees
        if a.address == first_leader && plant.is_some_and(|p| p.0 == "account") {
            account.lamports += 1;
        }
        if a.owner == feature::id() && account.data.first() == Some(&1) && features.inactive().contains(&a.address) {
            features.activate(&a.address, u64::from_le_bytes(account.data[1..9].try_into().unwrap()));
        }
        let account = AccountSharedData::from(account);
        bytes += account.data().len() + 136;
        if bytes > FILE {
            store(&rc, slot, &std::mem::take(&mut list));
            (slot, bytes) = (slot + 1, 0);
        }
        list.push((a.address, account));
        count += 1;
    });
    store(&rc, slot, &list);
    drop(list);
    rc.accounts.accounts_db.finish_startup();
    let size = f.accounts_data_len;
    let mut bank = Bank::new_for_txn_tests(rc, f.clone(), features, epochs);
    bank.set_accounts_data_size_initial_for_tests(size);
    bank.set_block_id(f.block_id);
    *bank.status_cache.write().unwrap() = signatures(window);
    assert_eq!((bank.hash(), bank.block_id()), (before.bank_hash, Some(before.block_id.into())));
    let config = SnapshotConfig {
        full_snapshot_archives_dir: ledger.to_path_buf(),
        incremental_snapshot_archives_dir: ledger.to_path_buf(),
        bank_snapshots_dir: work.clone(),
        use_direct_io: false,
        use_registered_io_uring_buffers: false,
        ..SnapshotConfig::new_generate_snapshots_externally()
    };
    let archive = bank_to_full_snapshot_archive(&config, &bank).expect("the snapshot archive");
    assert_eq!(bank.hash(), before.bank_hash, "writing the snapshot changed the bank");
    println!("{count} accounts in the snapshot {archive:?}");
}

/// Stores the accounts as a final slot and writes them to a file.
fn store(rc: &BankRc, slot: u64, accounts: &[(Pubkey, AccountSharedData)]) {
    let id = rc.next_bank_id();
    let list: Vec<_> = accounts.iter().map(|(k, a)| (k, a)).collect();
    rc.accounts.store_accounts((slot, &list[..]), id, None, &Ancestors::from(vec![(slot, id)]));
    let db = &rc.accounts.accounts_db;
    db.mark_bank_frozen(id);
    db.add_root(id);
    db.flush_accounts_cache(true, Some(slot));
}

/// The blocks, cut into packets as their leaders did it: each part by itself, with the error correction, one chain of fingerprints.
fn packets(window: &Window, ledger: &Path, data_only: bool, plant: Option<&Plant>) {
    let store = Blockstore::open(ledger).expect("a new block store");
    let key = Keypair::new_from_array([7; 32]);
    let file = File::open(window.dir.join("blocks.bin")).unwrap();
    let mut chained = Hash::default();
    let mut stats = ProcessShredsStats::default();
    let (mut packets, mut own_ids) = ([0usize; 2], 0);
    for row in window.blocks() {
        let mut parts = parts(&file, row);
        if let Some(plant) = plant {
            spoil(plant, row.slot, &mut parts);
        }
        let shredder = Shredder::new(row.slot, row.parent, REFERENCE_TICK, window.shred_version()).unwrap();
        let (mut data, mut code) = (0, 0);
        let mut all = vec![];
        for (i, part) in parts.iter().enumerate() {
            let last = i + 1 == parts.len();
            let new = shredder.make_shreds_from_data_slice(&key, part, last, chained, data, code, &mut stats).expect("packets");
            for p in &new {
                match p.shred_type() {
                    ShredType::Data => (data, packets[0]) = (data.max(p.index() + 1), packets[0] + 1),
                    ShredType::Code => (code, packets[1]) = (code.max(p.index() + 1), packets[1] + 1),
                }
            }
            chained = new.iter().max_by_key(|p| p.fec_set_index()).unwrap().merkle_root().unwrap();
            all.extend(new.into_iter().filter(|p| !data_only || p.shred_type() == ShredType::Data));
        }
        store.insert_shreds(all, /* is_trusted */ true).unwrap();
        assert!(store.is_full(row.slot), "slot {} is not complete", row.slot);
        let own = store.get_double_merkle_root(row.slot, BlockLocation::Original).unwrap().expect("a complete block has an id");
        own_ids += (own == row.block_id) as usize;
        store.set_double_merkle_root(row.slot, BlockLocation::Original, row.block_id).unwrap();
    }
    let slots: Vec<_> = std::iter::once(window.start.slot).chain(window.blocks().map(|r| r.slot)).collect();
    store.set_roots(slots.iter()).unwrap();
    let code = if data_only { "left out" } else { "stored" };
    println!(
        "{} blocks, {} packets with data, {} for error correction ({code}); {own_ids} blocks have their old id by themselves",
        slots.len() - 1,
        packets[0],
        packets[1]
    );
    drop(store);
    // opened once more, so that what is still in the log of the database goes into its files
    drop(Blockstore::open(ledger).unwrap());
}

/// The parts of a block as its leader sent them.
pub fn parts(file: &File, row: &Row) -> Vec<Vec<u8>> {
    let mut bytes = vec![0; row.len];
    file.read_exact_at(&mut bytes, row.at).unwrap();
    if row.packed {
        bytes = zstd::bulk::decompress(&bytes, row.unpacked).unwrap();
    }
    // u32 number of parts, u32 length of each, zeros up to a multiple of 8, then the parts
    let number = |i: usize| u32::from_le_bytes(bytes[4 * i..4 * i + 4].try_into().unwrap()) as usize;
    let count = number(0);
    assert_eq!(count, row.parts);
    let mut at = (4 + 4 * count).next_multiple_of(8);
    (1..=count)
        .map(|i| {
            at += number(i);
            bytes[at - number(i)..at].to_vec()
        })
        .collect()
}

/// Planted errors in the bytes of a block.
fn spoil((what, slot, index): &Plant, s: u64, parts: &mut Vec<Vec<u8>>) {
    if s != *slot {
        return;
    }
    let first = (0..parts.len()).find(|i| parts[*i][..8] != [0; 8]).unwrap();
    let footer = parts.len() - 2;
    // an entry batch: u64 number of entries, then for each u64 hashes, hash, u64 number of transactions, and these: u8 signatures, 64 bytes each ...
    match what.as_str() {
        "signature" => parts[first][8 + 48 + 1 + index] ^= 1,
        "transaction" => parts[first][8 + 48 + 1 + 64 + 40 + index] ^= 1,
        "entry" => parts[first][8 + 8 + index] ^= 1,
        "order" => parts.swap(first, first + 1),
        "tick" => parts[footer + 1][8 + 8 + index] ^= 1,
        "header" => parts[0][14 + index] ^= 1,
        // near the end of the footer is the list of the voters whose signature the last certificate holds
        "certificate" => *parts[footer].iter_mut().nth_back(20 + index).unwrap() ^= 1,
        // the footer: 8 zero bytes, u16 version, u8 kind, u16 length, u8 version, then bank hash (32) and time (8)
        "bankhash" => parts[footer][14 + index] ^= 1,
        "clock" => parts[footer][14 + 32 + index] ^= 1,
        "account" => {} // that one is in the snapshot
        other => panic!("no error of the kind {other}"),
    }
}

/// The signatures (and message hashes) of the last 300 slots, so that no transaction can run twice.
fn signatures(window: &Window) -> BankStatusCache {
    let read = |name: &str| fs::read(window.dir.join("parent").join(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
    let bytes = read("status_cache");
    let mut b = &bytes[..];
    let mut slots: Vec<BankSlotDelta> = (0..number(&mut b)).map(|_| signatures_of_slot(&mut b)).collect();
    assert!(b.is_empty(), "status_cache");
    slots.sort_by_key(|s| s.0);
    let mut roots: Vec<_> = read("roots.bin").chunks_exact(8).map(|r| u64::from_le_bytes(r.try_into().unwrap())).collect();
    roots.sort();
    assert!(roots.len() == 300 && slots.iter().all(|s| s.1) && slots.iter().map(|s| s.0).eq(roots), "status_cache and roots do not fit");
    let mut cache = BankStatusCache::default();
    cache.append(&slots);
    cache
}

fn take<const N: usize>(b: &mut &[u8]) -> [u8; N] {
    let (x, rest) = b.split_at(N);
    *b = rest;
    x.try_into().unwrap()
}
fn number(b: &mut &[u8]) -> u64 {
    u64::from_le_bytes(take(b))
}

/// The file is what Agave writes into a snapshot (bincode): slot, "is final", and for each blockhash an offset and the keys with their results.
fn signatures_of_slot(b: &mut &[u8]) -> BankSlotDelta {
    let (slot, root) = (number(b), take(b) == [1]);
    let of_blockhash = |b: &mut &[u8]| {
        let (hash, offset) = (Hash::new_from_array(take(b)), number(b) as usize);
        let keys = (0..number(b))
            .map(|_| {
                let key: [u8; 20] = take(b);
                let result = bincode::deserialize_from::<_, Result<(), TransactionError>>(&mut *b).expect("a result in status_cache");
                if let Err(TransactionError::InstructionError(_, InstructionError::BorshIoError)) = result {
                    // a text that newer versions of the error do not hold any more
                    let len = number(b) as usize;
                    *b = &b[len..];
                }
                (key, result)
            })
            .collect();
        (hash, (offset, keys))
    };
    let map = (0..number(b)).map(|_| of_blockhash(b)).collect();
    (slot, root, Arc::new(Mutex::new(map)))
}
