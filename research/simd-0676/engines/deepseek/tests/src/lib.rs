// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! Helpers for the tests of SIMD-0676 (On-Chain Epoch Stakes): genesis configurations with chosen vote accounts, and whole chains of banks over
//! many epochs.
//!
//! The tests themselves are in `tests/`.

use {
    agave_feature_set::FeatureSet,
    solana_account::{Account, AccountSharedData, ReadableAccount, state_traits::StateMutWincode as _},
    solana_bls_signatures::keypair::Keypair as BLSKeypair,
    solana_clock::Epoch,
    solana_epoch_schedule::EpochSchedule,
    solana_feature_gate_interface::{Feature, state as feature},
    solana_genesis_config::GenesisConfig,
    solana_keypair::Keypair,
    solana_pubkey::Pubkey,
    solana_rent::Rent,
    solana_runtime::{
        bank::{Bank, SlotLeader},
        genesis_utils::{
            ValidatorVoteKeypairs, activate_feature, add_genesis_epoch_rewards_account,
            add_genesis_stake_config_account,
        },
        stake_utils,
    },
    solana_sdk_ids::{system_program, vote},
    solana_seed_derivable::SeedDerivable,
    solana_signer::Signer,
    solana_vote_interface::{
        authorized_voters::AuthorizedVoters,
        state::{VoteStateV4, VoteStateVersions},
    },
    std::sync::Arc,
};

/// Small epochs keep the chains short: eight slots to an epoch, and the leader schedule looks one whole epoch ahead, as SIMD-0676 requires.
pub const SLOTS_PER_EPOCH: u64 = 32;

pub const LAMPORTS_PER_SOL: u64 = 1_000_000_000;

/// When the feature of SIMD-0676 is switched on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Switch {
    /// No feature account at all: the feature is unknown to the chain.
    Off,
    /// A feature account whose activation is requested but pending: the feature turns on at the next epoch boundary.
    Pending,
    /// Activated at genesis, at slot zero.
    AtGenesis,
}

/// One validator of a test genesis.
#[derive(Debug)]
pub struct ValidatorSetup {
    pub keys: ValidatorVoteKeypairs,
    /// The stake delegated to the vote account by its stake account.
    pub stake_lamports: u64,
    /// The lamports of the vote account itself.
    pub vote_lamports: u64,
    pub inflation_rewards_commission_bps: u16,
    pub block_revenue_commission_bps: u16,
    pub pending_delegator_rewards: u64,
    /// The BLS public key of the vote state; `None` leaves the field empty.
    pub bls_pubkey_compressed: Option<[u8; 48]>,
    /// The validator identity written into the vote state.
    pub node_pubkey: Option<Pubkey>,
    pub inflation_rewards_collector: Option<Pubkey>,
    pub block_revenue_collector: Option<Pubkey>,
    pub epoch_credits: Vec<(Epoch, u64, u64)>,
    /// The epoch at which the stake account is delegated. `Epoch::MAX` is the bootstrap case of a genesis stake, which
    /// counts in full from the start; anything else warms up from that epoch.
    pub activation_epoch: Epoch,
}

fn seed_bytes(kind: u8, index: u64) -> [u8; 32] {
    let mut seed = [kind; 32];
    seed[0..8].copy_from_slice(&index.to_le_bytes());
    seed
}

impl ValidatorSetup {
    /// A validator with random keys; use [`Self::seeded`] to get the same validator in two chains.
    pub fn new(stake_lamports: u64) -> Self {
        let keys = ValidatorVoteKeypairs::new_rand();
        Self::with_keys(keys, stake_lamports)
    }

    /// A validator whose keys depend only on `index`: two chains built from the same indices have the same validators.
    pub fn seeded(index: u64, stake_lamports: u64) -> Self {
        let keys = ValidatorVoteKeypairs::new(
            Keypair::from_seed(&seed_bytes(1, index)).unwrap(),
            Keypair::from_seed(&seed_bytes(2, index)).unwrap(),
            Keypair::from_seed(&seed_bytes(3, index)).unwrap(),
        );
        Self::with_keys(keys, stake_lamports)
    }

    fn with_keys(keys: ValidatorVoteKeypairs, stake_lamports: u64) -> Self {
        let bls_pubkey_compressed = Some(keys.bls_keypair.public.to_bytes_compressed());
        Self {
            keys,
            stake_lamports,
            vote_lamports: stake_lamports.max(20 * LAMPORTS_PER_SOL),
            inflation_rewards_commission_bps: 0,
            block_revenue_commission_bps: 10_000,
            pending_delegator_rewards: 0,
            bls_pubkey_compressed,
            node_pubkey: None,
            inflation_rewards_collector: None,
            block_revenue_collector: None,
            epoch_credits: Vec::new(),
            activation_epoch: Epoch::MAX,
        }
    }

    pub fn vote_pubkey(&self) -> Pubkey {
        self.keys.vote_keypair.pubkey()
    }

    pub fn node_pubkey(&self) -> Pubkey {
        self.node_pubkey.unwrap_or_else(|| self.keys.node_keypair.pubkey())
    }

    /// The vote account of this validator as genesis writes it.
    pub fn vote_account(&self) -> AccountSharedData {
        let vote_pubkey = self.vote_pubkey();
        let node_pubkey = self.node_pubkey();
        let vote_state = VoteStateV4 {
            node_pubkey,
            authorized_withdrawer: node_pubkey,
            inflation_rewards_collector: self.inflation_rewards_collector.unwrap_or(vote_pubkey),
            block_revenue_collector: self.block_revenue_collector.unwrap_or(node_pubkey),
            inflation_rewards_commission_bps: self.inflation_rewards_commission_bps,
            block_revenue_commission_bps: self.block_revenue_commission_bps,
            pending_delegator_rewards: self.pending_delegator_rewards,
            bls_pubkey_compressed: self.bls_pubkey_compressed,
            votes: Default::default(),
            root_slot: None,
            authorized_voters: AuthorizedVoters::new(0, vote_pubkey),
            epoch_credits: self.epoch_credits.clone(),
            last_timestamp: Default::default(),
        };
        AccountSharedData::new_data_with_space(
            self.vote_lamports,
            &VoteStateVersions::V4(Box::new(vote_state)),
            VoteStateV4::size_of(),
            &vote::id(),
        )
        .unwrap()
    }
}

/// The accounts of a genesis configuration: a funded mint, one identity, vote and stake account per validator, the stake configuration, the epoch
/// rewards account, and the feature accounts.
pub struct TestGenesis {
    pub genesis_config: GenesisConfig,
    pub mint: Keypair,
    pub validators: Vec<ValidatorSetup>,
}

/// Build a genesis configuration.
///
/// `alpenglow` switches SIMD-0326 on at genesis (as its own tests do, with the genesis certificate and the epoch inflation account), and
/// `admission_ticket` switches SIMD-0357 on at genesis. `on_chain_epoch_stakes` says when SIMD-0676 turns on.
pub fn test_genesis(
    validators: Vec<ValidatorSetup>,
    alpenglow: bool,
    admission_ticket: bool,
    on_chain_epoch_stakes: Switch,
) -> TestGenesis {
    let rent = Rent::default();
    // A fixed mint, so that two chains built from the same validators have the same state from slot zero on.
    let mint = Keypair::from_seed(&seed_bytes(9, 0)).unwrap();
    let mut accounts: Vec<(Pubkey, AccountSharedData)> = Vec::new();
    accounts.push((
        mint.pubkey(),
        AccountSharedData::new(10_000 * LAMPORTS_PER_SOL, 0, &system_program::id()),
    ));
    for setup in &validators {
        let node_pubkey = setup.node_pubkey();
        let vote_account = setup.vote_account();
        let stake_account = stake_utils::create_stake_account_with_activation_and_deactivation_epochs(
            &node_pubkey,
            &setup.vote_pubkey(),
            &vote_account,
            &rent,
            setup.stake_lamports,
            setup.activation_epoch,
            Epoch::MAX,
        );
        accounts.push((node_pubkey, AccountSharedData::new(LAMPORTS_PER_SOL, 0, &system_program::id())));
        accounts.push((setup.vote_pubkey(), vote_account));
        accounts.push((setup.keys.stake_keypair.pubkey(), stake_account));
    }
    let mut genesis_config = GenesisConfig {
        accounts: accounts
            .into_iter()
            .map(|(pubkey, account)| (pubkey, Account::from(account)))
            .collect(),
        fee_rate_governor: solana_fee_calculator::FeeRateGovernor::new(0, 0),
        rent,
        cluster_type: solana_cluster_type::ClusterType::Development,
        ..GenesisConfig::default()
    };
    genesis_config.epoch_schedule = EpochSchedule::new(SLOTS_PER_EPOCH);
    add_genesis_stake_config_account(&mut genesis_config);
    add_genesis_epoch_rewards_account(&mut genesis_config);
    if alpenglow {
        solana_runtime::genesis_utils::activate_alpenglow_at_genesis(&mut genesis_config);
    }
    if admission_ticket {
        activate_feature(&mut genesis_config, agave_feature_set::validator_admission_ticket::id());
    }
    match on_chain_epoch_stakes {
        Switch::Off => {}
        Switch::AtGenesis => {
            activate_feature(&mut genesis_config, agave_feature_set::on_chain_epoch_stakes::id())
        }
        Switch::Pending => {
            genesis_config.accounts.insert(
                agave_feature_set::on_chain_epoch_stakes::id(),
                Account::from(feature::create_account(
                    &Feature { activated_at: None },
                    std::cmp::max(
                        genesis_config.rent.minimum_balance(Feature::size_of()),
                        1,
                    ),
                )),
            );
        }
    }
    TestGenesis {
        genesis_config,
        mint,
        validators,
    }
}

/// A chain of banks, one per slot, over epochs.
pub struct Chain {
    pub bank: Arc<Bank>,
    pub genesis_config: GenesisConfig,
    pub mint: Keypair,
}

impl Chain {
    pub fn new(test_genesis: &TestGenesis) -> Self {
        let bank = Bank::new_for_tests(&test_genesis.genesis_config);
        Self {
            bank: Arc::new(bank),
            genesis_config: test_genesis.genesis_config.clone(),
            mint: test_genesis.mint.insecure_clone(),
        }
    }

    /// The leader of `slot`, from the epoch stakes the bank has: the same leader a validator replaying this chain computes.
    pub fn leader_of(&self, slot: u64) -> SlotLeader {
        let (epoch, index) = self.bank.get_epoch_and_slot_index(slot);
        solana_runtime::leader_schedule_utils::leader_schedule(epoch, &self.bank)
            .map(|schedule| schedule[index])
            .unwrap_or_default()
    }

    /// The next slot of the chain: a bank whose parent is the last one.
    pub fn next(&mut self) -> Arc<Bank> {
        let slot = self.bank.slot() + 1;
        let leader = self.leader_of(slot);
        let bank = Arc::new(Bank::new_from_parent(self.bank.clone(), leader, slot));
        self.bank = bank.clone();
        bank
    }

    /// Advance to `slot`, one bank per slot.
    pub fn advance_to(&mut self, slot: u64) {
        while self.bank.slot() < slot {
            self.next();
        }
    }

    /// Jump straight to `slot`, leaving all the slots between without a bank: they have no blocks.
    pub fn jump_to(&mut self, slot: u64) {
        assert!(slot > self.bank.slot());
        let leader = self.leader_of(slot);
        let bank = Arc::new(Bank::new_from_parent(self.bank.clone(), leader, slot));
        self.bank = bank;
    }

    /// Advance to the first slot of `epoch`.
    pub fn advance_to_epoch(&mut self, epoch: Epoch) {
        let slot = self
            .genesis_config
            .epoch_schedule
            .get_first_slot_in_epoch(epoch);
        self.advance_to(slot);
    }

    pub fn epoch(&self) -> Epoch {
        self.bank.epoch()
    }

    pub fn slots_per_epoch(&self) -> u64 {
        self.genesis_config.epoch_schedule.slots_per_epoch
    }
}

/// The owner of the epoch stakes accounts of SIMD-0676.
pub const EPOCH_STAKES_OWNER: Pubkey =
    solana_pubkey::pubkey!("EpochStakes11111111111111111111111111111111");

/// The address of the snapshot of `epoch`: `PDA(owner, [b"epoch_stakes", epoch.to_le_bytes()])`.
pub fn epoch_stakes_address(epoch: Epoch) -> Pubkey {
    Pubkey::find_program_address(
        &[b"epoch_stakes", &epoch.to_le_bytes()],
        &EPOCH_STAKES_OWNER,
    )
    .0
}

/// Whether the feature is active in this bank.
pub fn feature_active(bank: &Bank) -> bool {
    bank.feature_set
        .is_active(&agave_feature_set::on_chain_epoch_stakes::id())
}

/// The epoch stakes account of `epoch`, if it holds a published snapshot (owned by the epoch stakes owner, with lamports).
pub fn published(bank: &Bank, epoch: Epoch) -> Option<AccountSharedData> {
    let account = bank.get_account(&epoch_stakes_address(epoch))?;
    (account.lamports() != 0 && account.owner() == &EPOCH_STAKES_OWNER).then_some(account)
}

/// The data length of a snapshot with `entries` entries.
pub fn data_len(entries: usize) -> usize {
    32 + 248 * entries
}

/// One entry of a snapshot account, as the layout of SIMD-0676 defines it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub vote_pubkey: Pubkey,
    pub node_pubkey: Pubkey,
    pub delegated_stake: u64,
    pub accumulated_lamports: u64,
    pub inflation_rewards_commission_bps: u16,
    pub block_revenue_commission_bps: u16,
    pub bls_signer_index: u16,
    pub bls_pubkey_compressed: [u8; 48],
    pub pending_delegator_rewards: u64,
    pub last_reward_epoch: u64,
    pub previous_accumulated_lamports: u64,
    pub inflation_rewards_collector: Pubkey,
    pub block_revenue_collector: Pubkey,
    pub location: [i32; 3],
}

/// What the header of a snapshot account says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    pub version: u32,
    pub num_entries: u32,
    pub epoch: u64,
    pub total_stake: u64,
}

pub fn parse_header(data: &[u8]) -> Header {
    Header {
        version: u32::from_le_bytes(data[0..4].try_into().unwrap()),
        num_entries: u32::from_le_bytes(data[4..8].try_into().unwrap()),
        epoch: u64::from_le_bytes(data[8..16].try_into().unwrap()),
        total_stake: u64::from_le_bytes(data[16..24].try_into().unwrap()),
    }
}

pub fn parse_entry(data: &[u8], index: usize) -> Entry {
    let at = 32 + 248 * index;
    let d = &data[at..at + 248];
    let u64_at = |at: usize| u64::from_le_bytes(d[at..at + 8].try_into().unwrap());
    let u16_at = |at: usize| u16::from_le_bytes(d[at..at + 2].try_into().unwrap());
    let pubkey_at = |at: usize| Pubkey::try_from(&d[at..at + 32]).unwrap();
    Entry {
        vote_pubkey: pubkey_at(0),
        node_pubkey: pubkey_at(32),
        delegated_stake: u64_at(64),
        accumulated_lamports: u64_at(72),
        inflation_rewards_commission_bps: u16_at(80),
        block_revenue_commission_bps: u16_at(82),
        bls_signer_index: u16_at(84),
        bls_pubkey_compressed: d[96..144].try_into().unwrap(),
        pending_delegator_rewards: u64_at(144),
        last_reward_epoch: u64_at(152),
        previous_accumulated_lamports: u64_at(160),
        inflation_rewards_collector: pubkey_at(168),
        block_revenue_collector: pubkey_at(200),
        location: [
            i32::from_le_bytes(d[232..236].try_into().unwrap()),
            i32::from_le_bytes(d[236..240].try_into().unwrap()),
            i32::from_le_bytes(d[240..244].try_into().unwrap()),
        ],
    }
}

/// All entries of a snapshot account.
pub fn parse_entries(data: &[u8]) -> Vec<Entry> {
    let header = parse_header(data);
    (0..header.num_entries as usize)
        .map(|index| parse_entry(data, index))
        .collect()
}

/// The padding of a snapshot account: header, the ten bytes of each entry, and the four bytes at the end of each entry.
pub fn padding_is_zero(data: &[u8]) -> bool {
    if data.len() < 32 || data[24..32] != [0u8; 8] {
        return false;
    }
    let num_entries = u32::from_le_bytes(data[4..8].try_into().unwrap()) as usize;
    if data.len() != data_len(num_entries) {
        return false;
    }
    (0..num_entries).all(|i| {
        let d = &data[32 + 248 * i..32 + 248 * i + 248];
        d[86..96] == [0u8; 10] && d[244..248] == [0u8; 4]
    })
}

/// A feature set with everything on but the feature of SIMD-0676.
pub fn features_without_on_chain_epoch_stakes() -> FeatureSet {
    let mut feature_set = FeatureSet::all_enabled();
    feature_set.deactivate(&agave_feature_set::on_chain_epoch_stakes::id());
    feature_set
}

/// The BLS public key bytes of a fresh keypair.
pub fn new_bls_pubkey() -> [u8; 48] {
    BLSKeypair::new().public.to_bytes_compressed()
}

/// A directory for one snapshot archive, and the paths a restored bank's accounts-db needs.
pub struct SnapshotHarness {
    pub dir: tempfile::TempDir,
    pub snapshot_config: agave_snapshots::snapshot_config::SnapshotConfig,
    pub account_paths: Vec<std::path::PathBuf>,
}

impl SnapshotHarness {
    pub fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let account_paths = vec![dir.path().join("accounts")];
        std::fs::create_dir_all(&account_paths[0]).unwrap();
        let snapshot_config = agave_snapshots::snapshot_config::SnapshotConfig {
            full_snapshot_archives_dir: dir.path().join("full"),
            incremental_snapshot_archives_dir: dir.path().join("incremental"),
            bank_snapshots_dir: dir.path().join("snapshots"),
            ..Default::default()
        };
        std::fs::create_dir_all(&snapshot_config.full_snapshot_archives_dir).unwrap();
        std::fs::create_dir_all(&snapshot_config.incremental_snapshot_archives_dir).unwrap();
        std::fs::create_dir_all(&snapshot_config.bank_snapshots_dir).unwrap();
        Self {
            dir,
            snapshot_config,
            account_paths,
        }
    }
}

impl Default for SnapshotHarness {
    fn default() -> Self {
        Self::new()
    }
}

/// Fill the ticks of a bank to the end of its slot with fixed hashes.
///
/// `Bank::fill_bank_with_ticks_for_tests` fills them with fresh random hashes, so the block hash a bank gets at the end of its slot
/// - and with it the bank hash - differs from run to run. Two banks of the same state can only be compared when the ticks are the
/// same, which is what this is for.
pub fn fill_ticks_deterministically(bank: &Arc<Bank>) {
    let mut tick = 1u64;
    while bank.tick_height() < bank.max_tick_height() {
        let mut bytes = [0u8; 32];
        bytes[..8].copy_from_slice(&tick.to_le_bytes());
        bank.register_tick_for_test(&solana_hash::Hash::new_from_array(bytes));
        tick += 1;
    }
}

/// Make a full snapshot archive of `bank` and load it again, in a fresh accounts directory.
///
/// `damage` runs on the bank before the snapshot is taken, so that a test can spoil an account of the state the snapshot carries.
pub fn snapshot_and_load(
    bank: &Arc<Bank>,
    genesis_config: &solana_genesis_config::GenesisConfig,
    damage: impl FnOnce(&Arc<Bank>),
) -> Result<Bank, String> {
    let harness = SnapshotHarness::new();
    // Before anything is frozen: a test spoils the state the snapshot will carry.
    damage(bank);
    if !bank.freeze_started() {
        fill_ticks_deterministically(bank);
        bank.freeze();
    }
    if bank.block_id().is_none() {
        Bank::calculate_and_set_block_id_for_dcou(bank);
    }
    let archive = solana_runtime::snapshot_bank_utils::bank_to_full_snapshot_archive(
        &harness.snapshot_config,
        bank,
    )
    .map_err(|e| format!("making the snapshot: {e}"))?;
    let exit = Arc::new(std::sync::atomic::AtomicBool::new(false));
    solana_runtime::snapshot_bank_utils::bank_from_snapshot_archives(
        &harness.account_paths,
        &archive,
        None,
        &harness.snapshot_config,
        genesis_config,
        &solana_runtime::runtime_config::RuntimeConfig::default(),
        None,
        None,
        None,
        false,
        solana_accounts_db::accounts_db::ACCOUNTS_DB_CONFIG_FOR_TESTING,
        None,
        exit,
    )
    .map_err(|e| format!("loading the snapshot: {e}"))
    .inspect(|_bank| {
        // The loaded bank reads its accounts from the directory of the harness: keep it as long as the bank may be used.
        std::mem::forget(harness.dir);
    })
}

/// Replace the data of the epoch stakes account of `epoch` with what `f` makes of it, keeping balance and owner.
pub fn damage_epoch_stakes_account(bank: &Arc<Bank>, epoch: Epoch, f: impl FnOnce(&mut Vec<u8>)) {
    let address = epoch_stakes_address(epoch);
    let account = bank.get_account(&address).expect("the epoch stakes account to damage");
    let mut data = account.data().to_vec();
    let lamports = account.lamports();
    let owner = *account.owner();
    f(&mut data);
    let mut damaged = AccountSharedData::new(lamports, data.len(), &owner);
    damaged.set_data_from_slice(&data);
    bank.store_account(&address, &damaged);
}

/// Put a system-owned placeholder with the same balance at the address of `epoch`, as a user's transfer would, and remove the snapshot.
pub fn replace_epoch_stakes_account_with_placeholder(bank: &Arc<Bank>, epoch: Epoch) {
    let address = epoch_stakes_address(epoch);
    let account = bank.get_account(&address).expect("the epoch stakes account to replace");
    let placeholder = AccountSharedData::new(account.lamports(), 0, &system_program::id());
    bank.store_account(&address, &placeholder);
}

/// Remove the epoch stakes account of `epoch` the way a closed account is removed: zero lamports, no data.
pub fn remove_epoch_stakes_account(bank: &Arc<Bank>, epoch: Epoch) {
    let address = epoch_stakes_address(epoch);
    let account = bank.get_account(&address).expect("the epoch stakes account to remove");
    // The capitalization keeps counting the balance, so the books stay balanced for the state that remains.
    bank.set_capitalization_for_tests(bank.capitalization() - account.lamports());
    let empty = AccountSharedData::new(0, 0, &system_program::id());
    bank.store_account(&address, &empty);
}

/// Make a full snapshot of `full_bank` and an incremental one of `incremental_bank` on top of it, and load both again.
pub fn snapshot_and_load_incremental(
    full_bank: &Arc<Bank>,
    incremental_bank: &Arc<Bank>,
    genesis_config: &solana_genesis_config::GenesisConfig,
) -> Result<Bank, String> {
    let harness = SnapshotHarness::new();
    for bank in [full_bank, incremental_bank] {
        if !bank.freeze_started() {
            fill_ticks_deterministically(bank);
            bank.freeze();
        }
        if bank.block_id().is_none() {
            Bank::calculate_and_set_block_id_for_dcou(bank);
        }
    }
    let full = solana_runtime::snapshot_bank_utils::bank_to_full_snapshot_archive(
        &harness.snapshot_config,
        full_bank,
    )
    .map_err(|e| format!("making the full snapshot: {e}"))?;
    use agave_snapshots::snapshot_archive_info::SnapshotArchiveInfoGetter as _;
    let incremental = solana_runtime::snapshot_bank_utils::bank_to_incremental_snapshot_archive(
        &harness.snapshot_config,
        incremental_bank,
        full.slot(),
    )
    .map_err(|e| format!("making the incremental snapshot: {e}"))?;
    let exit = Arc::new(std::sync::atomic::AtomicBool::new(false));
    solana_runtime::snapshot_bank_utils::bank_from_snapshot_archives(
        &harness.account_paths,
        &full,
        Some(&incremental),
        &harness.snapshot_config,
        genesis_config,
        &solana_runtime::runtime_config::RuntimeConfig::default(),
        None,
        None,
        None,
        false,
        solana_accounts_db::accounts_db::ACCOUNTS_DB_CONFIG_FOR_TESTING,
        None,
        exit,
    )
    .map_err(|e| format!("loading the snapshots: {e}"))
    .inspect(|_bank| {
        // The loaded bank reads its accounts from the directory of the harness: keep it as long as the bank may be used.
        std::mem::forget(harness.dir);
    })
}
