// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! The bank before the first block: slot `484,000,000` (epoch `1120`) of a made-up chain with the
//! features of mainnet, built with Agave 4.5.1's own `Bank` and `bank_to_full_snapshot_archive`.
//! Writes `parent/` and the sorted `accounts.{idx,bin}` of a window (../../one-hour/data/FORMAT.md).

use {
    crate::state::{
        BraidWorld, EPOCH, PARENT_SLOT, WHY_FEATURE, WHY_FIXED, WHY_LEADER, WHY_VOTE, det_seed,
    },
    agave_feature_set::FeatureSet,
    agave_snapshots::{
        snapshot_archive_info::SnapshotArchiveInfoGetter, snapshot_config::SnapshotConfig,
    },
    agave_votor_messages::migration::GENESIS_CERTIFICATE_ACCOUNT,
    serde::Deserialize,
    serde_json::{Value, json},
    sha2::{Digest, Sha256},
    solana_account::{Account, AccountSharedData, ReadableAccount},
    solana_epoch_schedule::EpochSchedule,
    solana_fee_calculator::FeeRateGovernor,
    solana_hash::Hash,
    solana_nonce::state::DurableNonce,
    solana_pubkey::Pubkey,
    solana_rent::Rent,
    solana_runtime::{
        bank::{Bank, BankStatusCache},
        genesis_utils::create_genesis_config_with_vote_accounts_and_cluster_type,
        leader_schedule_utils::leader_schedule,
        snapshot_bank_utils::bank_to_full_snapshot_archive,
    },
    solana_sdk_ids::{
        address_lookup_table, bpf_loader, bpf_loader_deprecated, bpf_loader_upgradeable,
        compute_budget, config, ed25519_program, feature, incinerator, loader_v4, native_loader,
        secp256k1_program, secp256r1_program, stake, system_program, sysvar, vote,
    },
    solana_signer::Signer,
    std::{
        collections::{BTreeMap, HashMap},
        fs::{self, File},
        io::{Cursor, Read, Write},
        path::Path,
        sync::Arc,
    },
};

const NANOSECOND_CLOCK: Pubkey = Pubkey::from_str_const("GaGQ2vyb3xuUwjKiq9tQQWoqhzWYh7LbiLXvqG2sUzzG");
const REWARD_STATE: Pubkey = Pubkey::from_str_const("3vJzniWALu2qGFJ1ZY6JD3Y2ZmA5zWqmVdDX7yBXHgu7");

#[derive(Deserialize)]
struct FeatureEntry {
    pubkey: String,
    activated_at: u64,
}

pub struct BuiltParent {
    pub parent_slot: u64,
    pub parent_of_parent_slot: u64,
    pub parent_bank_hash: Hash,
    pub parent_block_id: Hash,
    pub parent_blockhash: Hash,
    pub parent_height: u64,
    pub parent_time_secs: i64,
    pub parent_leader_rank: u16,
    pub parent_leader_pub_rank: u16,
    pub parent_leader_id: Pubkey,
    pub parent_leader_vote: Pubkey,
    /// `schedule[slot_in_epoch / 4]` -> rank in `ranks.json`
    pub schedule: Vec<u16>,
    /// `(vote_pubkey, identity_pubkey, published_rank)` indexed by `rank`
    pub leaders_by_rank: Vec<(Pubkey, Pubkey, u16)>,
    /// Initial `DurableNonce` stored in all 512 nonce accounts at `PARENT_SLOT`
    pub initial_durable_nonce: DurableNonce,
    /// Recent blockhash queue (301 hashes, oldest first, `last() == parent_blockhash`)
    pub blockhash_queue: Vec<Hash>,
    pub accounts_count: usize,
    pub accounts_absent: usize,
    pub accounts_bytes: u64,
    pub programs_count: usize,
    pub program_data_bytes: u64,
}

fn b58(b: &[u8]) -> String {
    bs58::encode(b).into_string()
}

fn sha256_hex(b: &[u8]) -> String {
    format!("{:x}", Sha256::digest(b))
}

fn load_mainnet_genesis_cert_account(here: &Path, rent: &Rent) -> Account {
    let cert_path = here.join("../../block-race/replay/chain/mainnet-genesis-cert.json");
    let v: Value = serde_json::from_slice(&fs::read(&cert_path).expect("mainnet-genesis-cert.json"))
        .expect("parse mainnet-genesis-cert.json");
    let c = &v["certificate"];
    let slot = c["block"]["slot"].as_u64().unwrap();
    let block_id: Vec<u8> = c["block"]["blockId"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_u64().unwrap() as u8)
        .collect();
    let sig: Vec<u8> = c["signature"]["signature"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_u64().unwrap() as u8)
        .collect();
    let bitmap: Vec<u8> = c["signature"]["bitmap"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_u64().unwrap() as u8)
        .collect();
    let mut data = Vec::with_capacity(8 + 32 + sig.len() + 8 + bitmap.len());
    data.extend_from_slice(&slot.to_le_bytes());
    data.extend_from_slice(&block_id);
    data.extend_from_slice(&sig);
    data.extend_from_slice(&(bitmap.len() as u64).to_le_bytes());
    data.extend_from_slice(&bitmap);
    Account {
        lamports: rent.minimum_balance(data.len()).max(5_000_000),
        data,
        owner: system_program::id(),
        executable: false,
        rent_epoch: u64::MAX,
    }
}

pub fn build_parent_and_accounts(
    world: &BraidWorld,
    here: &Path,
    programs_dir: &Path,
    out_window: &Path,
    work_dir: &Path,
) -> BuiltParent {
    let rent = Rent::default();
    let feat_list: Vec<FeatureEntry> = serde_json::from_slice(
        &fs::read(here.join("mainnet-epoch-1120-features.json"))
            .expect("mainnet-epoch-1120-features.json"),
    )
    .expect("parse features");

    let mut feature_set = FeatureSet::default();
    let mut feature_accounts: Vec<(Pubkey, Account)> = Vec::with_capacity(feat_list.len());
    for f in &feat_list {
        let pk: Pubkey = f.pubkey.parse().expect("feature pubkey");
        feature_set.activate(&pk, f.activated_at);
        let mut d = vec![0u8; 9];
        d[0] = 1;
        d[1..9].copy_from_slice(&f.activated_at.to_le_bytes());
        feature_accounts.push((
            pk,
            Account {
                lamports: rent.minimum_balance(9).max(1_000_000),
                data: d,
                owner: feature::id(),
                executable: false,
                rent_epoch: u64::MAX,
            },
        ));
    }

    let mut ginfo = create_genesis_config_with_vote_accounts_and_cluster_type(
        500_000_000 * 1_000_000_000,
        &world.validators,
        world.validator_stakes.clone(),
        solana_cluster_type::ClusterType::MainnetBeta,
        feature_set,
    );
    ginfo.genesis_config.rent = rent.clone();
    // Static 5,000 lamports per signature (target_signatures_per_slot = 0 keeps fee at target / 2 = 5,000)
    ginfo.genesis_config.fee_rate_governor = FeeRateGovernor::new(10_000, 0);
    ginfo.genesis_config.epoch_schedule = EpochSchedule::custom(432_000, 432_000, false);
    ginfo.genesis_config.ticks_per_slot = 64;
    ginfo.genesis_config.poh_config.hashes_per_tick = None;
    ginfo.genesis_config.creation_time = 1_735_000_000;

    // The feature accounts are those of mainnet in epoch 1120, with their activation slots, and the genesis certificate of Alpenglow
    ginfo
        .genesis_config
        .accounts
        .retain(|_, acc| acc.owner != feature::id());
    for (pk, acc) in &feature_accounts {
        ginfo.genesis_config.accounts.insert(*pk, acc.clone());
    }
    let gen_cert_pk = Pubkey::new_from_array(GENESIS_CERTIFICATE_ACCOUNT.to_bytes());
    let gen_cert_acc = load_mainnet_genesis_cert_account(here, &rent);
    ginfo
        .genesis_config
        .accounts
        .insert(gen_cert_pk, gen_cert_acc.clone());

    // The identity accounts of the validators collect the fees, so they have to be rent-exempt
    for v in &world.validators {
        let id = v.node_keypair.pubkey();
        ginfo.genesis_config.accounts.insert(
            id,
            Account {
                lamports: 100 * 1_000_000_000,
                data: vec![],
                owner: system_program::id(),
                executable: false,
                rent_epoch: u64::MAX,
            },
        );
    }

    let snap_tmp = work_dir.join("parent-build");
    let _ = fs::remove_dir_all(&snap_tmp);
    fs::create_dir_all(&snap_tmp).unwrap();

    let bank0 = Arc::new(Bank::new_with_paths_for_tests(
        &ginfo.genesis_config,
        None,
        vec![snap_tmp.join("accounts-db")],
        None,
    ));
    bank0.set_block_id(Some(Hash::new_from_array(det_seed("block_id", 0)).into()));
    bank0.freeze();

    // Warp through end of epoch 1119 (`483_839_999`) -> `PARENT_SLOT - 300` (`483_999_700` in epoch 1120)
    // so `versioned_epoch_stakes` holds both `1120` (`epoch`) and `1121` (`epoch + 1`).
    let e1119_end = EPOCH * 432_000 - 1;
    let lead0 = *bank0.leader();
    let bank_1119 = Arc::new(Bank::warp_from_parent(bank0, lead0, e1119_end));
    bank_1119.set_block_id(Some(
        Hash::new_from_array(det_seed("block_id", e1119_end)).into(),
    ));

    let sched_1120 = leader_schedule(EPOCH, &bank_1119).expect("leader schedule for epoch 1120");
    let leader_for = |slot: u64| {
        let idx = (slot % 432_000) as usize;
        sched_1120.get_slot_leader_at_index(idx)
    };

    let start_300 = PARENT_SLOT - 300;
    let mut cur = Arc::new(Bank::warp_from_parent(
        bank_1119,
        leader_for(start_300),
        start_300,
    ));
    cur.set_block_id(Some(
        Hash::new_from_array(det_seed("block_id", start_300)).into(),
    ));

    // Step 300 slots (`PARENT_SLOT - 299 ..= PARENT_SLOT`), storing DeFi Braid accounts at `deploy_slot`
    let deploy_slot = PARENT_SLOT - 50;
    let mut initial_durable_nonce = DurableNonce::default();
    let mut deployed_accounts: Vec<(Pubkey, AccountSharedData, u16)> = Vec::new();
    let base_nanos: i64 = 1_735_000_000_000_000_000;

    for s in (PARENT_SLOT - 299)..=PARENT_SLOT {
        let child = Arc::new(Bank::new_from_parent(cur.clone(), leader_for(s), s));
        if s == deploy_slot {
            let prev_bh = child.last_blockhash();
            initial_durable_nonce = DurableNonce::from_blockhash(&prev_bh);
            deployed_accounts = world.build_accounts(programs_dir, deploy_slot, prev_bh);
            for (pk, acc, _) in &deployed_accounts {
                child.store_account(pk, acc);
            }
        }
        // Keep Alpenglow nanosecond clock monotonically advancing (400 ms per slot)
        let nanos = base_nanos + ((s - (PARENT_SLOT - 300)) as i64) * 400_000_000;
        let mut ns_acc = AccountSharedData::new(
            rent.minimum_balance(8).max(1_500_000),
            8,
            &sysvar::id(),
        );
        ns_acc.set_data_from_slice(&nanos.to_le_bytes());
        child.store_account(&NANOSECOND_CLOCK, &ns_acc);

        // Register 64 ticks so `blockhash_queue` records a distinct recent blockhash for every slot
        let mut h = child.last_blockhash();
        for tick in 0..child.ticks_per_slot() {
            h = Hash::new_from_array(
                Sha256::digest([h.as_ref(), &s.to_le_bytes(), &tick.to_le_bytes()].concat()).into(),
            );
            child.register_tick_for_test(&h);
        }
        child.set_block_id(Some(Hash::new_from_array(det_seed("block_id", s)).into()));
        child.freeze();
        cur = child;
    }

    assert_eq!(cur.slot(), PARENT_SLOT);
    assert!(cur.is_complete() && cur.is_frozen());

    // Prune `status_cache` to hold strictly the 300 roots `(PARENT_SLOT - 299)..=PARENT_SLOT`
    {
        let mut sc = BankStatusCache::default();
        for s in (PARENT_SLOT - 299)..=PARENT_SLOT {
            sc.add_root(s);
        }
        *cur.status_cache.write().unwrap() = sc;
    }

    // Export full snapshot archive via Agave 4.5.1's own `bank_to_full_snapshot_archive`
    let full_arch_dir = snap_tmp.join("full-arch");
    let inc_arch_dir = snap_tmp.join("inc-arch");
    let bank_snap_dir = snap_tmp.join("bank-snaps");
    fs::create_dir_all(&full_arch_dir).unwrap();
    fs::create_dir_all(&inc_arch_dir).unwrap();
    fs::create_dir_all(&bank_snap_dir).unwrap();

    let snap_cfg = SnapshotConfig {
        full_snapshot_archives_dir: full_arch_dir.clone(),
        incremental_snapshot_archives_dir: inc_arch_dir,
        bank_snapshots_dir: bank_snap_dir,
        use_direct_io: false,
        use_registered_io_uring_buffers: false,
        ..SnapshotConfig::default()
    };
    let arch_info = bank_to_full_snapshot_archive(&snap_cfg, &cur)
        .expect("bank_to_full_snapshot_archive");
    let arch_name = arch_info
        .path()
        .file_name()
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();

    // Extract `version`, `snapshots/<P>/<P>`, and `snapshots/status_cache` from the archive
    let raw_zst = fs::read(arch_info.path()).expect("read snapshot archive");
    let raw_tar = zstd::stream::decode_all(Cursor::new(&raw_zst)).expect("zstd decode snapshot");
    let bank_entry_name = format!("snapshots/{PARENT_SLOT}/{PARENT_SLOT}");
    let mut bank_header_bytes = Vec::new();
    let mut status_cache_bytes = Vec::new();
    let mut version_bytes = Vec::new();
    for entry in tar::Archive::new(Cursor::new(&raw_tar)).entries().unwrap() {
        let mut e = entry.unwrap();
        let path_s = e.path().unwrap().to_string_lossy().into_owned();
        if path_s == "version" {
            e.read_to_end(&mut version_bytes).unwrap();
        } else if path_s == bank_entry_name {
            e.read_to_end(&mut bank_header_bytes).unwrap();
        } else if path_s == "snapshots/status_cache" {
            e.read_to_end(&mut status_cache_bytes).unwrap();
        }
    }
    assert_eq!(version_bytes, b"1.2.0");
    assert!(!bank_header_bytes.is_empty() && !status_cache_bytes.is_empty());

    // Repack `parent/metadata-only/<arch_name>` with `version`, `snapshots/<P>/<P>` and `snapshots/status_cache` alone
    let parent_dir = out_window.join("parent");
    let meta_only_dir = parent_dir.join("metadata-only");
    fs::create_dir_all(&meta_only_dir).unwrap();

    let mut meta_tar = Vec::new();
    {
        let mut builder = tar::Builder::new(&mut meta_tar);
        let add_file = |b: &mut tar::Builder<&mut Vec<u8>>, name: &str, data: &[u8]| {
            let mut h = tar::Header::new_ustar();
            h.set_size(data.len() as u64);
            h.set_mode(0o644);
            h.set_cksum();
            b.append_data(&mut h, name, data).unwrap();
        };
        add_file(&mut builder, "version", &version_bytes);
        add_file(&mut builder, &bank_entry_name, &bank_header_bytes);
        add_file(&mut builder, "snapshots/status_cache", &status_cache_bytes);
        builder.finish().unwrap();
    }
    let meta_zst = zstd::bulk::compress(&meta_tar, 3).expect("compress metadata-only");
    fs::write(meta_only_dir.join(&arch_name), &meta_zst).unwrap();
    fs::write(parent_dir.join("bank-header.bin"), &bank_header_bytes).unwrap();
    fs::write(parent_dir.join("status_cache"), &status_cache_bytes).unwrap();

    // `parent/roots.bin`: 300 u64 roots, newest (`PARENT_SLOT`) first
    let mut roots_bin = Vec::with_capacity(300 * 8);
    for s in ((PARENT_SLOT - 299)..=PARENT_SLOT).rev() {
        roots_bin.extend_from_slice(&s.to_le_bytes());
    }
    fs::write(parent_dir.join("roots.bin"), &roots_bin).unwrap();

    // Parse the 301 blockhash queue entries directly from `bank_header_bytes` (oldest -> newest)
    let u64_le = |b: &[u8], i: usize| u64::from_le_bytes(b[i..i + 8].try_into().unwrap());
    assert_eq!(bank_header_bytes[8], 1);
    let q_len = u64_le(&bank_header_bytes, 41) as usize;
    assert_eq!(q_len, 301, "expected 301 entries in blockhash_queue");
    let mut q_rows: Vec<(u64, Hash, u64)> = Vec::with_capacity(q_len);
    for i in 0..q_len {
        let off = 49 + i * 56;
        let h = Hash::new_from_array(bank_header_bytes[off..off + 32].try_into().unwrap());
        let fee = u64_le(&bank_header_bytes, off + 32);
        let idx = u64_le(&bank_header_bytes, off + 40);
        q_rows.push((idx, h, fee));
    }
    q_rows.sort_by_key(|r| r.0);
    let hashes_json: Vec<Value> = q_rows
        .iter()
        .map(|(_, h, fee)| json!({"hash": h.to_string(), "fee": fee}))
        .collect();
    fs::write(
        parent_dir.join("hashes.json"),
        serde_json::to_vec(&hashes_json).unwrap(),
    )
    .unwrap();
    let blockhash_queue: Vec<Hash> = q_rows.iter().map(|r| r.1).collect();
    let parent_blockhash = *blockhash_queue.last().unwrap();
    assert_eq!(parent_blockhash, cur.last_blockhash());

    // Validator ranks sorted by `(stake, vote_pubkey)` descending, as the rank map and the schedule of a window have them
    let mut val_rows: Vec<(u64, Pubkey, Pubkey, [u8; 48])> = world
        .validators
        .iter()
        .zip(&world.validator_stakes)
        .map(|(vk, &st)| {
            (
                st,
                vk.vote_keypair.pubkey(),
                vk.node_keypair.pubkey(),
                vk.bls_keypair.public.to_bytes_compressed(),
            )
        })
        .collect();
    val_rows.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));

    let ranks_json: Vec<Value> = val_rows
        .iter()
        .enumerate()
        .map(|(i, (st, vote_pk, id_pk, _))| {
            json!({
                "rank": i,
                "vote": vote_pk.to_string(),
                "identity": id_pk.to_string(),
                "stake": st,
                "collector": id_pk.to_string(),
                "credits": 0
            })
        })
        .collect();
    fs::write(
        parent_dir.join("ranks.json"),
        serde_json::to_vec(&ranks_json).unwrap(),
    )
    .unwrap();

    let rank_map_entries: Vec<Value> = val_rows
        .iter()
        .enumerate()
        .map(|(i, (st, vote_pk, id_pk, bls))| {
            json!({
                "rank": i,
                "vote_pubkey": vote_pk.to_string(),
                "node_pubkey": id_pk.to_string(),
                "stake": st,
                "bls_pubkey": b58(bls)
            })
        })
        .collect();
    fs::write(
        parent_dir.join(format!("mainnet-rank-map-{EPOCH}.json")),
        serde_json::to_vec(&json!({"epoch": EPOCH, "entries": rank_map_entries})).unwrap(),
    )
    .unwrap();

    // `parent/schedule-<EPOCH>.bin`: u16 rank per 4-slot group (`432_000 / 4 = 108_000` u16 entries)
    let id_to_rank: HashMap<Pubkey, u16> = val_rows
        .iter()
        .enumerate()
        .map(|(i, (_, _, id_pk, _))| (*id_pk, i as u16))
        .collect();
    let mut schedule = Vec::with_capacity(432_000 / 4);
    let mut sched_bytes = Vec::with_capacity((432_000 / 4) * 2);
    for g in 0..(432_000 / 4) {
        let leader_id = sched_1120.get_slot_leader_at_index(g * 4).id;
        let r = id_to_rank[&leader_id];
        schedule.push(r);
        sched_bytes.extend_from_slice(&r.to_le_bytes());
    }
    fs::write(
        parent_dir.join(format!("schedule-{EPOCH}.bin")),
        &sched_bytes,
    )
    .unwrap();

    // Lattice hash checksum from the end of `bank_header_bytes` (`[-2081..-33]`)
    let n_bh = bank_header_bytes.len();
    assert_eq!(bank_header_bytes[n_bh - 2082], 1);
    assert_eq!(bank_header_bytes[n_bh - 33], 1);
    let lattice_slice = &bank_header_bytes[n_bh - 2081..n_bh - 33];
    let lattice_checksum = b58(blake3::hash(lattice_slice).as_bytes());
    assert!(
        arch_name.contains(&lattice_checksum),
        "archive {arch_name} must contain lattice checksum {lattice_checksum}"
    );

    let parent_bank_hash = cur.hash();
    let parent_of_parent_hash = cur.parent_hash();
    let parent_of_parent_slot = cur.parent_slot();
    let parent_block_id = cur.block_id().unwrap().to_hash();
    let parent_height = cur.block_height();
    let parent_time_secs = (base_nanos + 300 * 400_000_000) / 1_000_000_000;
    let parent_rank = schedule[((PARENT_SLOT % 432_000) / 4) as usize];
    let (parent_leader_vote, parent_leader_id) =
        (val_rows[parent_rank as usize].1, val_rows[parent_rank as usize].2);

    let parent_json = json!({
        "slot": PARENT_SLOT,
        "epoch": EPOCH,
        "index": PARENT_SLOT % 432_000,
        "bank_hash": parent_bank_hash.to_string(),
        "parent_hash": parent_of_parent_hash.to_string(),
        "parent_slot": parent_of_parent_slot,
        "block_id": parent_block_id.to_string(),
        "block_height": parent_height,
        "leader": parent_leader_id.to_string(),
        "transaction_count": cur.transaction_count(),
        "signature_count": cur.signature_count(),
        "capitalization": cur.capitalization(),
        "accounts_data_len": u64_le(&bank_header_bytes, 49 + 301 * 56 + 16 + 80 + 49 + 32),
        "ticks_per_slot": cur.ticks_per_slot(),
        "lamports_per_signature": 5000,
        "lattice_checksum": lattice_checksum,
        "archive": arch_name,
        "archive_size": meta_zst.len(),
        "archive_etag": "\"defi-braid-synthetic\"",
        "roots_without_gap": true
    });
    fs::write(
        parent_dir.join("parent.json"),
        serde_json::to_vec_pretty(&parent_json).unwrap(),
    )
    .unwrap();

    // Every account that the window can touch, taken from the frozen bank `cur`, so that each byte
    // (sysvars, vote and stake accounts, features, genesis certificate, the state of the pools) is the one behind `cur.hash()`
    let mut all_accts: BTreeMap<Pubkey, (Option<AccountSharedData>, u16, u64)> = BTreeMap::new();
    let mut mark = |pk: Pubkey, why: u16, sl: u64| {
        let acc = cur.get_account(&pk);
        all_accts
            .entry(pk)
            .and_modify(|e| {
                e.1 |= why;
                if e.0.is_none() && acc.is_some() {
                    e.0 = acc.clone();
                }
            })
            .or_insert((acc, why, sl));
    };

    for (pk, _, why) in &deployed_accounts {
        mark(*pk, *why, deploy_slot);
    }
    for (pk, _) in &feature_accounts {
        mark(*pk, WHY_FEATURE, 1);
    }
    for v in &world.validators {
        mark(v.vote_keypair.pubkey(), WHY_VOTE | WHY_LEADER, PARENT_SLOT);
        mark(v.node_keypair.pubkey(), WHY_LEADER, PARENT_SLOT);
        mark(v.stake_keypair.pubkey(), WHY_FIXED, 1);
    }
    for fixed_pk in [
        sysvar::clock::id(),
        sysvar::rent::id(),
        sysvar::slot_hashes::id(),
        sysvar::slot_history::id(),
        sysvar::recent_blockhashes::id(),
        sysvar::epoch_schedule::id(),
        sysvar::epoch_rewards::id(),
        sysvar::stake_history::id(),
        sysvar::last_restart_slot::id(),
        sysvar::instructions::id(),
        sysvar::id(),
        NANOSECOND_CLOCK,
        REWARD_STATE,
        gen_cert_pk,
        system_program::id(),
        native_loader::id(),
        bpf_loader_deprecated::id(),
        bpf_loader::id(),
        bpf_loader_upgradeable::id(),
        loader_v4::id(),
        vote::id(),
        stake::id(),
        config::id(),
        compute_budget::id(),
        address_lookup_table::id(),
        ed25519_program::id(),
        secp256k1_program::id(),
        secp256r1_program::id(),
        feature::id(),
        incinerator::id(),
    ] {
        // Builtin program IDs named directly by transactions also get `WHY_TX`
        let extra = if fixed_pk == system_program::id()
            || fixed_pk == compute_budget::id()
            || fixed_pk == sysvar::recent_blockhashes::id()
            || fixed_pk == sysvar::clock::id()
        {
            1
        } else {
            0
        };
        mark(fixed_pk, WHY_FIXED | extra, PARENT_SLOT);
    }

    // Write `accounts.idx` (104 bytes per row, sorted by address) and `accounts.bin` (8-byte padded)
    let mut idx_bytes = Vec::with_capacity(all_accts.len() * 104);
    let mut bin_file = File::create(out_window.join("accounts.bin")).unwrap();
    let mut bin_hasher = Sha256::new();
    let mut bin_offset = 0u64;
    let mut present_cnt = 0usize;
    let mut programs_cnt = 0usize;
    let mut prog_data_bytes = 0u64;

    for (pk, (maybe_acc, why, sl)) in &all_accts {
        let mut row = [0u8; 104];
        row[0..32].copy_from_slice(pk.as_ref());
        row[94..96].copy_from_slice(&why.to_le_bytes());
        if let Some(acc) = maybe_acc.as_ref().filter(|a| a.lamports() > 0) {
            present_cnt += 1;
            let data = acc.data();
            if *acc.owner() == bpf_loader_upgradeable::id() {
                if data.len() == 36 && data.starts_with(&[2, 0, 0, 0]) {
                    programs_cnt += 1;
                } else if data.len() >= 45 && data.starts_with(&[3, 0, 0, 0]) {
                    prog_data_bytes += data.len() as u64;
                }
            }
            row[32..64].copy_from_slice(acc.owner().as_ref());
            row[64..72].copy_from_slice(&acc.lamports().to_le_bytes());
            row[72..80].copy_from_slice(&acc.rent_epoch().to_le_bytes());
            row[80..88].copy_from_slice(&bin_offset.to_le_bytes());
            row[88..92].copy_from_slice(&(data.len() as u32).to_le_bytes());
            row[92] = u8::from(acc.executable());
            row[93] = 1;
            row[96..104].copy_from_slice(&sl.to_le_bytes());

            bin_file.write_all(data).unwrap();
            bin_hasher.update(data);
            bin_offset += data.len() as u64;
            let pad = ((8 - (bin_offset % 8)) % 8) as usize;
            if pad > 0 {
                let zeros = [0u8; 8];
                bin_file.write_all(&zeros[..pad]).unwrap();
                bin_hasher.update(&zeros[..pad]);
                bin_offset += pad as u64;
            }
        }
        idx_bytes.extend_from_slice(&row);
    }
    bin_file.flush().unwrap();
    let _ = (sha256_hex(&idx_bytes), bin_hasher.finalize());
    fs::write(out_window.join("accounts.idx"), &idx_bytes).unwrap();

    let leaders_by_rank: Vec<(Pubkey, Pubkey, u16)> = val_rows
        .iter()
        .enumerate()
        .map(|(i, (_, vote_pk, id_pk, _))| (*vote_pk, *id_pk, i as u16))
        .collect();

    let _ = fs::remove_dir_all(&snap_tmp);

    BuiltParent {
        parent_slot: PARENT_SLOT,
        parent_of_parent_slot,
        parent_bank_hash,
        parent_block_id,
        parent_blockhash,
        parent_height,
        parent_time_secs,
        parent_leader_rank: parent_rank,
        parent_leader_pub_rank: parent_rank,
        parent_leader_id,
        parent_leader_vote,
        schedule,
        leaders_by_rank,
        initial_durable_nonce,
        blockhash_queue,
        accounts_count: present_cnt,
        accounts_absent: all_accts.len() - present_cnt,
        accounts_bytes: bin_offset,
        programs_count: programs_cnt,
        program_data_bytes: prog_data_bytes,
    }
}
