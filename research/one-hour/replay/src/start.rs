// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! The state before the first block, from a public snapshot: the bank of the parent slot, the accounts that the blocks touch, the signatures of
//! the last 300 slots; and on top of it the bank of the first block. All of this happens before the clock starts. No program is loaded here.

use {
    crate::{rehearse::Known, window::Window},
    agave_feature_set::FeatureSet,
    agave_snapshots::snapshot_config::SnapshotConfig,
    agave_votor_messages::migration::GENESIS_CERTIFICATE_ACCOUNT,
    solana_account::{Account, AccountSharedData, ReadableAccount},
    solana_accounts_db::{
        accounts::Accounts,
        accounts_db::{AccountsDb, AccountsDbConfig},
        ancestors::Ancestors,
    },
    solana_hash::Hash,
    solana_instruction_error::InstructionError,
    solana_pubkey::Pubkey,
    solana_runtime::{
        bank::{Bank, BankRc, BankSlotDelta, BankStatusCache},
        bank_forks::BankForks,
        epoch_stakes::VersionedEpochStakes,
        snapshot_bank_utils::bank_fields_from_snapshot_archives,
        stakes::Stakes,
    },
    solana_sdk_ids::{feature, sysvar},
    solana_transaction_error::TransactionError,
    solana_vote::vote_account::{VoteAccount, VoteAccounts},
    std::{
        collections::HashMap,
        fs,
        path::Path,
        sync::{Arc, Mutex, RwLock},
    },
};

/// The accounts go into storage files of about this size, one file per slot, as after unpacking a snapshot.
const FILE: usize = 4 << 20;

/// Holds the time of the chain in nanoseconds (Alpenglow).
const NANOSECOND_CLOCK: Pubkey = Pubkey::from_str_const("GaGQ2vyb3xuUwjKiq9tQQWoqhzWYh7LbiLXvqG2sUzzG");

pub struct Start {
    /// the slot in front of the first block, frozen
    pub parent: Arc<Bank>,
    /// the first block, without transactions so far
    pub first: Arc<Bank>,
    pub forks: Arc<RwLock<BankForks>>,
}

/// `files`: folder for the storage files of the accounts. `known`: programs that are loaded already. `look` sees every account of the start and may
/// change it, to see that the replay notices it.
pub fn load(window: &Window, files: &Path, known: Option<Known>, mut look: impl FnMut(&Pubkey, &mut Account)) -> Start {
    let row = window.blocks().next().unwrap();
    let archives = window.dir.join("parent/metadata-only");
    let nothing = files.join("no-incremental-snapshot");
    fs::create_dir_all(&nothing).unwrap();
    let mut f = bank_fields_from_snapshot_archives(&SnapshotConfig {
        full_snapshot_archives_dir: archives,
        incremental_snapshot_archives_dir: nothing.clone(),
        bank_snapshots_dir: nothing,
        use_direct_io: false,
        use_registered_io_uring_buffers: false,
        ..Default::default()
    })
    .expect("the bank in the snapshot");
    let before = &window.start;
    assert_eq!((f.slot, f.hash, f.block_height), (before.slot, before.bank_hash, before.height), "snapshot and blocks do not fit");
    let epoch = f.epoch_schedule.get_epoch(row.slot);
    assert_eq!((epoch, epoch), (window.epoch(), f.epoch_schedule.get_epoch(window.rows.last().unwrap().slot)), "the blocks cross an epoch");
    let epochs: HashMap<_, VersionedEpochStakes> = std::mem::take(&mut f.versioned_epoch_stakes).into_iter().map(|(e, s)| (e, s.into())).collect();

    // the accounts, and what the bank itself has to know about them
    let paths = vec![files.join("accounts")];
    fs::create_dir_all(&paths[0]).unwrap();
    let db = Arc::new(AccountsDb::new_with_config(paths, AccountsDbConfig::default(), None, Arc::default()));
    let rc = BankRc::new(Accounts::new(db));
    let mut features = FeatureSet::default();
    let mut unknown = vec![];
    let mut votes = vec![];
    let mut kept = vec![];
    // every full file counts more than FILE bytes, so the last one is not behind the parent
    let mut slot = before.slot - window.size_of_accounts() / FILE as u64 - 1;
    let mut list: Vec<(Pubkey, AccountSharedData)> = vec![];
    let mut bytes = 0;
    let absent = window.accounts(|a| {
        let mut account =
            Account { lamports: a.lamports, data: a.data.to_vec(), owner: a.owner, executable: a.executable, rent_epoch: a.rent_epoch };
        look(&a.address, &mut account);
        if a.owner == feature::id() && account.data.first() == Some(&1) {
            if features.inactive().contains(&a.address) {
                features.activate(&a.address, u64::from_le_bytes(account.data[1..9].try_into().unwrap()));
            } else if !features.active().contains_key(&a.address) {
                unknown.push(a.address);
            }
        }
        let account = AccountSharedData::from(account);
        let stake = epochs[&epoch].vote_account_stake(&a.address);
        if stake > 0 {
            votes.push((a.address, (stake, VoteAccount::try_from(account.clone()).expect("a vote account"))));
        }
        if [sysvar::rent::id(), sysvar::clock::id(), NANOSECOND_CLOCK, *GENESIS_CERTIFICATE_ACCOUNT].contains(&a.address) {
            kept.push((a.address, account.clone()));
        }
        bytes += account.data().len() + 136;
        if bytes > FILE {
            store(&rc, slot, &std::mem::take(&mut list));
            (slot, bytes) = (slot + 1, 0);
        }
        list.push((a.address, account));
    });
    store(&rc, slot, &list);
    drop(list);
    if !unknown.is_empty() {
        eprintln!("active on the chain but unknown to this version of Agave: {unknown:?}");
    }
    // a vote account with stake may have been closed since the epoch began, but then the list has to say so
    let staked = epochs[&epoch].stakes().vote_accounts().as_ref().iter().filter(|(_, (stake, _))| *stake > 0);
    let unknown: Vec<_> = staked.map(|(k, _)| k).filter(|k| votes.iter().all(|v| v.0 != **k) && absent.binary_search(k).is_err()).collect();
    assert!(unknown.is_empty(), "accounts.idx says nothing about these vote accounts: {unknown:?}");
    rc.accounts.accounts_db.finish_startup();

    // the parent only answers questions about itself; it gets a small database of its own
    let small = BankRc::new(Accounts::new(Arc::new(AccountsDb::new_with_config(
        vec![files.join("no-incremental-snapshot")],
        solana_accounts_db::accounts_db::ACCOUNTS_DB_CONFIG_FOR_TESTING,
        None,
        Arc::default(),
    ))));
    store(&small, before.slot, &kept);
    let parent = Bank::new_for_txn_tests(small, f.clone(), features.clone(), epochs.clone());
    parent.set_block_id(f.block_id);
    assert_eq!((parent.hash(), parent.block_id()), (before.bank_hash, Some(before.block_id.into())));
    assert_eq!(parent.clock().slot, before.slot);
    assert!(parent.is_frozen() && parent.get_nanosecond_clock().is_some());

    // the first block: its bank is the parent's, one block further
    f.slot = row.slot;
    f.parent_slot = before.slot;
    f.block_height += 1;
    f.parent_hash = f.hash;
    f.hash = Hash::default();
    f.max_tick_height = (f.slot + 1) * f.ticks_per_slot;
    f.tick_height = f.max_tick_height - 1;
    f.signature_count = 0;
    f.bank_hash_stats = Default::default();
    f.block_id = None;
    f.is_delta = false;
    let size = f.accounts_data_len;
    let mut bank = Bank::new_for_block_tests(rc, f, features, epochs, Stakes::new(votes.into_iter().collect::<VoteAccounts>(), epoch), size);
    *bank.status_cache.write().unwrap() = signatures(window);
    if let Some(known) = known {
        known.give(&mut bank);
    }
    let forks = BankForks::new_rw_arc(bank);
    let first = forks.read().unwrap().root_bank();
    assert!(forks.read().unwrap().migration_status().is_full_alpenglow_epoch() && first.is_alpenglow());
    Start { parent: Arc::new(parent), first, forks }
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
