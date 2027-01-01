//! A chain of whole banks, from the genesis on, with validators of the test's choice. At the start of every epoch it compares the accounts with
//! the proposal (`text.rs`), so every test does that, whatever else it looks at.

use {
    crate::{Chance, text, way},
    agave_snapshots::{SnapshotArchiveKind, SnapshotKind, error::SnapshotError, snapshot_config::SnapshotConfig},
    solana_account::{Account, AccountSharedData, ReadableAccount, WritableAccount, state_traits::StateMutWincode as _},
    solana_accounts_db::accounts_db::ACCOUNTS_DB_CONFIG_FOR_TESTING,
    solana_bls_signatures::keypair::Keypair as BlsKeypair,
    solana_clock::{Epoch, Slot},
    solana_cluster_type::ClusterType,
    solana_epoch_schedule::EpochSchedule,
    solana_feature_gate_interface::{self as feature, Feature},
    solana_fee_calculator::FeeRateGovernor,
    solana_genesis_config::GenesisConfig,
    solana_inflation::Inflation,
    solana_instruction::Instruction,
    solana_keypair::Keypair,
    solana_leader_schedule::SlotLeader,
    solana_message::Message,
    solana_pubkey::Pubkey,
    solana_rent::Rent,
    solana_runtime::{
        bank::{Bank, test_utils::goto_end_of_slot},
        bank_forks::BankForks,
        epoch_stakes::VersionedEpochStakes,
        genesis_utils::{activate_all_features, activate_all_features_tower, create_genesis_config_with_leader_ex_no_features},
        leader_schedule_utils::leader_schedule,
        runtime_config::RuntimeConfig,
        snapshot_bank_utils::{
            bank_from_latest_snapshot_archives, bank_from_snapshot_dir, bank_to_full_snapshot_archive, bank_to_incremental_snapshot_archive,
        },
        snapshot_package::SnapshotPackage,
        snapshot_utils::{get_highest_bank_snapshot, serialize_snapshot},
        stake_utils::create_stake_account_with_activation_and_deactivation_epochs,
    },
    solana_signer::Signer,
    solana_system_interface::{instruction as system, program as system_program},
    solana_transaction::Transaction,
    solana_transaction_error::TransactionError,
    solana_vote_interface::{
        authorized_voters::AuthorizedVoters,
        state::{VoteStateV4, VoteStateVersions},
    },
    std::{
        collections::{BTreeMap, HashMap},
        sync::{Arc, RwLock},
    },
};

pub const SOL: u64 = 1_000_000_000;
/// Slots of an epoch: the fewest that are allowed
pub const EPOCH: Slot = 32;

// ---------------------------------------------------------------- validators

#[derive(Clone)]
pub struct Validator {
    pub vote: Pubkey,
    pub stake_account: Pubkey,
    /// what is delegated to it, 0 for none
    pub stake: u64,
    /// the balance of the vote account
    pub lamports: u64,
    pub state: VoteStateV4,
}
/// An address that says what it is, always the same
pub fn key(kind: &str, number: u64) -> Pubkey {
    Pubkey::new_from_array(solana_sha256_hasher::hashv(&[kind.as_bytes(), &number.to_le_bytes()]).to_bytes())
}
pub fn bls(number: u64) -> [u8; 48] {
    BlsKeypair::derive(solana_sha256_hasher::hashv(&[b"bls", &number.to_le_bytes()]).as_ref()).unwrap().public.to_bytes_compressed()
}
impl Validator {
    pub fn new(number: u64, stake: u64) -> Self {
        let (vote, node) = (key("vote", number), key("node", number));
        Self {
            vote,
            stake_account: key("stake", number),
            stake,
            lamports: 1_000 * SOL,
            state: VoteStateV4 {
                node_pubkey: node,
                authorized_withdrawer: key("withdrawer", number),
                inflation_rewards_collector: vote,
                block_revenue_collector: node,
                inflation_rewards_commission_bps: 500,
                block_revenue_commission_bps: 10_000,
                bls_pubkey_compressed: Some(bls(number)),
                authorized_voters: AuthorizedVoters::new(0, key("voter", number)),
                ..VoteStateV4::default()
            },
        }
    }
    pub fn with(mut self, change: impl FnOnce(&mut Self)) -> Self {
        change(&mut self);
        self
    }
    pub fn vote_account(&self) -> AccountSharedData {
        vote_account(self.lamports, VoteStateVersions::new_v4(self.state.clone()))
    }
    /// Delegated before the chain began, so all of it is active.
    pub fn stake_account(&self) -> AccountSharedData {
        stake_account(&self.vote, self.stake, u64::MAX, u64::MAX)
    }
}
pub fn vote_account(lamports: u64, state: VoteStateVersions) -> AccountSharedData {
    let mut account = AccountSharedData::new(lamports, VoteStateV4::size_of(), &solana_sdk_ids::vote::id());
    account.set_state(&state).unwrap();
    account
}
pub fn stake_account(vote: &Pubkey, stake: u64, activation: Epoch, deactivation: Epoch) -> AccountSharedData {
    let rent = Rent::default();
    // this function wants to know the credits that the stake has seen: none
    let empty = vote_account(1, VoteStateVersions::new_v4(VoteStateV4::default()));
    let lamports = rent.minimum_balance(solana_stake_interface::state::StakeStateV2::size_of()) + stake;
    create_stake_account_with_activation_and_deactivation_epochs(
        &key("staker", 0),
        vote,
        &empty,
        &rent,
        lamports,
        activation,
        deactivation,
    )
}

// ---------------------------------------------------------------- the genesis

#[derive(Clone)]
pub struct Setup {
    pub validators: Vec<Validator>,
    /// whether the genesis has the feature, active
    pub active: bool,
    /// features that the genesis doesn't have
    pub without: Vec<Pubkey>,
    pub schedule: EpochSchedule,
    /// without inflation nobody is paid at the start of an epoch, so two chains can be compared account by account
    pub inflation: bool,
    pub rent: Rent,
    pub accounts: Vec<(Pubkey, AccountSharedData)>,
}
impl Setup {
    pub fn new(active: bool, validators: Vec<Validator>) -> Self {
        Self {
            validators,
            active,
            without: vec![],
            schedule: EpochSchedule::custom(EPOCH, EPOCH, false),
            inflation: true,
            rent: Rent::default(),
            accounts: vec![],
        }
    }
    /// A few ordinary validators with different stakes
    pub fn usual(active: bool) -> Self {
        Self::new(active, (0..5).map(|i| Validator::new(i, (10 + i) * 1_000 * SOL)).collect())
    }
    pub fn genesis(&self) -> GenesisConfig {
        let first = &self.validators[0];
        let mut genesis = create_genesis_config_with_leader_ex_no_features(
            1_000_000_000 * SOL,
            &payer().pubkey(),
            &first.state.node_pubkey,
            &first.vote,
            &first.stake_account,
            None,
            first.stake,
            SOL,
            FeeRateGovernor::new(5_000, 0),
            self.rent.clone(),
            ClusterType::Development,
            vec![],
        );
        genesis.creation_time = 1_700_000_000;
        genesis.epoch_schedule = self.schedule.clone();
        genesis.inflation = if self.inflation { Inflation::default() } else { Inflation::new_disabled() };
        for validator in &self.validators {
            genesis.accounts.insert(validator.vote, validator.vote_account().into());
            if validator.stake > 0 {
                genesis.accounts.insert(validator.stake_account, validator.stake_account().into());
            }
            genesis.accounts.entry(validator.state.node_pubkey).or_insert(Account::new(SOL, 0, &system_program::id()));
        }
        if self.without.contains(&agave_feature_set::alpenglow::id()) {
            activate_all_features_tower(&mut genesis);
        } else {
            // with what the chain has after the change to Alpenglow
            activate_all_features(&mut genesis);
        }
        // The engine before the change doesn't know the feature, so this is not its business.
        genesis.accounts.remove(&text::feature());
        if self.active {
            genesis.accounts.insert(text::feature(), feature_account(Some(0)).into());
        }
        for id in &self.without {
            genesis.accounts.remove(id);
        }
        for (key, account) in &self.accounts {
            genesis.accounts.insert(*key, account.clone().into());
        }
        genesis
    }
}
pub fn feature_account(activated_at: Option<Slot>) -> AccountSharedData {
    feature::create_account(&Feature { activated_at }, Rent::default().minimum_balance(Feature::size_of()))
}
pub fn payer() -> Keypair {
    Keypair::new_from_array([1; 32])
}

// ---------------------------------------------------------------- the chain

pub struct Chain {
    pub genesis: GenesisConfig,
    pub bank: Arc<Bank>,
    pub forks: Arc<RwLock<BankForks>>,
    /// who makes the blocks if the chain doesn't know it
    leader: SlotLeader,
    /// the first epoch that has published, if any
    pub first: Option<Epoch>,
    /// lamports that the publications have made, and that the closures have burned
    pub made: u64,
    pub burned: u64,
    /// every slot with the hash of its state
    pub hashes: Vec<(Slot, solana_hash::Hash)>,
    /// where the accounts of the snapshots are that it went on from. The last field, so the banks are gone before.
    folders: Vec<Arc<tempfile::TempDir>>,
}
/// A bank from a snapshot
pub struct Loaded {
    bank: Bank,
    folder: tempfile::TempDir,
}
impl std::ops::Deref for Loaded {
    type Target = Bank;
    fn deref(&self) -> &Bank {
        &self.bank
    }
}

impl Chain {
    pub fn new(setup: &Setup) -> Self {
        way();
        let genesis = setup.genesis();
        let (bank, forks) = Bank::new_for_tests(&genesis).wrap_with_bank_forks_for_tests();
        let leader = *bank.leader();
        let mut chain = Self {
            genesis,
            bank,
            forks,
            leader,
            first: setup.active.then_some(0),
            made: 0,
            burned: 0,
            hashes: vec![],
            folders: vec![],
        };
        chain.check_genesis();
        chain
    }
    /// The same chain from here on with the bank from the snapshot
    pub fn resume(&self, loaded: Loaded) -> Self {
        let (bank, forks) = loaded.bank.wrap_with_bank_forks_for_tests();
        Self {
            genesis: self.genesis.clone(),
            bank,
            forks,
            leader: self.leader,
            first: self.first,
            made: self.made,
            burned: self.burned,
            hashes: self.hashes.clone(),
            folders: self.folders.iter().cloned().chain([Arc::new(loaded.folder)]).collect(),
        }
    }
    /// Another view of the same chain: what happens in one doesn't happen in the other.
    pub fn fork(&self) -> Self {
        Self {
            genesis: self.genesis.clone(),
            bank: self.bank.clone(),
            forks: self.forks.clone(),
            leader: self.leader,
            first: self.first,
            made: self.made,
            burned: self.burned,
            hashes: self.hashes.clone(),
            folders: self.folders.clone(),
        }
    }

    pub fn slot(&self) -> Slot {
        self.bank.slot()
    }
    pub fn epoch(&self) -> Epoch {
        self.bank.epoch()
    }
    /// Ends this slot. The bank can't change any more.
    pub fn end(&mut self) {
        if !self.bank.is_frozen() {
            goto_end_of_slot(self.bank.clone());
            self.hashes.push((self.slot(), self.bank.hash()));
        }
    }
    /// The next block, in this slot
    pub fn go_to(&mut self, slot: Slot) {
        self.end();
        let parent = self.bank.clone();
        self.bank = Arc::new(Bank::new_from_parent(parent.clone(), self.leader(slot), slot));
        if self.bank.epoch() != parent.epoch() {
            self.check_start(&parent);
        }
    }
    /// The leader of this slot. After a jump over whole epochs nobody has stake for it: then the blocks can't have fees, see `has_leader`.
    fn leader(&self, slot: Slot) -> SlotLeader {
        let (epoch, index) = self.bank.get_epoch_and_slot_index(slot);
        leader_schedule(epoch, &self.bank).map_or(self.leader, |schedule| schedule[index])
    }
    pub fn has_leader(&self) -> bool {
        let stakes = self.bank.epoch_stakes(self.epoch());
        stakes.is_some_and(|stakes| stakes.stakes().vote_accounts().get(&self.bank.leader().vote_address).is_some())
    }
    /// The next block is the first one of this epoch, `late` slots after its first slot.
    pub fn start(&mut self, epoch: Epoch, late: Slot) {
        self.go_to(self.bank.epoch_schedule().get_first_slot_in_epoch(epoch) + late);
        assert_eq!(self.epoch(), epoch);
    }
    /// One block in each of these epochs, up to and with this one
    pub fn walk_to(&mut self, epoch: Epoch) {
        while self.epoch() < epoch {
            self.start(self.epoch() + 1, 0);
        }
    }
    /// The chain turns this feature on at the start of the next epoch.
    pub fn order(&self, id: &Pubkey) {
        self.store_and_count(id, &feature_account(None));
    }

    pub fn store(&self, key: &Pubkey, account: &AccountSharedData) {
        self.bank.store_account(key, account);
    }
    /// The same, and nothing is lost or made: the capitalization follows.
    pub fn store_and_count(&self, key: &Pubkey, account: &AccountSharedData) {
        let before = self.balance(key);
        self.store(key, account);
        self.bank.set_capitalization_for_tests(self.bank.capitalization() - before + account.lamports());
    }
    pub fn account(&self, key: &Pubkey) -> Option<AccountSharedData> {
        self.bank.get_account(key)
    }
    pub fn balance(&self, key: &Pubkey) -> u64 {
        self.bank.get_balance(key)
    }
    pub fn change_vote(&self, vote: &Pubkey, change: impl FnOnce(&mut VoteStateV4)) {
        let mut account = self.account(vote).expect("the vote account");
        let VoteStateVersions::V4(mut state) = account.state().unwrap() else { panic!("not in the newest format") };
        change(&mut state);
        account.set_state(&VoteStateVersions::V4(state)).unwrap();
        self.store(vote, &account);
    }

    pub fn run(&self, instructions: &[Instruction], signers: &[&Keypair]) -> Result<(), TransactionError> {
        let payer = payer();
        let all: Vec<&Keypair> = [&payer].into_iter().chain(signers.iter().copied()).collect();
        let message = Message::new(instructions, Some(&payer.pubkey()));
        self.bank.process_transaction(&Transaction::new(&all, message, self.bank.last_blockhash()))
    }
    pub fn transfer(&self, to: &Pubkey, lamports: u64) -> Result<(), TransactionError> {
        self.run(&[system::transfer(&payer().pubkey(), to, lamports)], &[])
    }
    /// The accounts whose owner is the address of the epoch stakes: all epochs that the chain has now
    pub fn published(&self) -> Vec<Epoch> {
        (0..self.epoch() + 20).filter(|epoch| self.is_published(*epoch)).collect()
    }
    pub fn is_published(&self, epoch: Epoch) -> bool {
        self.account(&text::address(epoch)).is_some_and(|account| account.owner() == &text::owner())
    }

    // ---- the proposal

    fn check_genesis(&mut self) {
        let bank = self.bank.clone();
        assert_eq!(bank.calculate_capitalization_for_tests(), bank.capitalization());
        let there = bank.get_account(&text::address(0));
        let given = self.genesis.accounts.get(&text::address(0)).cloned().map(AccountSharedData::from);
        if self.first.is_none() {
            assert!(there == given);
            return;
        }
        let there = there.expect("epoch_stakes(0)");
        let rows = text::admitted(&bank, &bank, ticket(&bank));
        self.check_account(&bank, &there, &text::data(0, &rows), given.map_or(0, |given| given.lamports()));
    }
    /// What the first block of an epoch has done, before any transaction
    fn check_start(&mut self, parent: &Bank) {
        let bank = self.bank.clone();
        let epoch = bank.epoch();
        let name = format!("start of epoch {epoch} in slot {} after epoch {}", bank.slot(), parent.epoch());
        assert_eq!(bank.calculate_capitalization_for_tests(), bank.capitalization(), "{name}: capitalization");
        if self.first.is_none() && bank.feature_set.is_active(&text::feature()) {
            self.first = Some(epoch);
        }

        // the stakes for the next epoch, and what the chain says about them
        let rows = text::admitted(parent, &bank, ticket(&bank));
        let next = bank.epoch_stakes(bank.get_leader_schedule_epoch(bank.slot())).expect("the stakes of the next epoch");
        let selected: BTreeMap<Pubkey, u64> = rows.iter().map(|row| (row.vote, row.stake)).collect();
        let used: BTreeMap<Pubkey, u64> = next.stakes().vote_accounts().as_ref().iter().map(|(vote, (stake, _))| (*vote, *stake)).collect();
        for row in &rows {
            let (vote, all) = (row.vote, bank.vote_accounts());
            let cached = all.get(&vote).map(|(stake, account)| (*stake, account.lamports()));
            let state = text::state(&vote, &row.account).unwrap();
            assert!(
                used.contains_key(&vote),
                "{name}: {vote} is not selected: stake {}, balance {}, pending {}, ticket {}, now {:?}, cached {cached:?}",
                row.stake,
                row.account.lamports(),
                state.pending,
                ticket(&bank),
                bank.get_account(&vote)
            );
        }
        assert_eq!(selected, used, "{name}: the selected vote accounts");
        let data = text::data(epoch, &rows);

        // every address that this chain could have touched, and some that it must not
        for snapshot in 0..epoch + 10 {
            let address = text::address(snapshot);
            let (before, after) = (parent.get_account(&address), bank.get_account(&address));
            let name = format!("{name}: account of epoch {snapshot}");
            let Some(first) = self.first else {
                assert!(before == after, "{name} without the feature");
                continue;
            };
            // The address of an epoch to come can be one where somebody gets his commission.
            let is_collector = || {
                let all = parent.vote_accounts();
                let mut collectors = all.values().map(|(_, vote)| vote.vote_state_view().inflation_rewards_collector().copied());
                collectors.any(|collector| collector == Some(address)).then(|| before.clone().unwrap_or_default())
            };
            let was_ours = before.as_ref().is_some_and(|account| account.owner() == &text::owner());
            if snapshot == epoch {
                let after = after.unwrap_or_else(|| panic!("{name} is missing"));
                self.check_account(&bank, &after, &data, before.map_or(0, |account| account.lamports()));
            } else if was_ours && snapshot < epoch && !text::is_retained(first, epoch, snapshot) {
                // The commissions come after the closure: then it is an account of the system, and all of it is commission.
                let is_gone = after.as_ref().is_none_or(|after| is_collector().is_some() && is_plain(Some(after.clone()), after.lamports()));
                assert!(is_gone, "{name} is still there: {after:?}");
                self.burned += before.as_ref().unwrap().lamports();
            } else if let Some(more) = (!was_ours).then(is_collector).flatten() {
                let after = after.unwrap_or_default();
                assert!(is_plain(Some(more.clone()), more.lamports()) && is_plain(Some(after.clone()), after.lamports()));
                assert!(after.lamports() >= more.lamports(), "{name} has less");
            } else {
                assert!(before == after, "{name} has changed");
            }
        }
        let owner = |bank: &Bank| bank.get_account(&text::owner());
        assert!(owner(parent) == owner(&bank), "{name}: the owner's address");
        self.check_all();
    }
    fn check_account(&mut self, bank: &Bank, account: &AccountSharedData, data: &[u8], before: u64) {
        let epoch = bank.epoch();
        let minimum = (128 + data.len() as u64) * bank.rent_collector().rent.lamports_per_byte;
        assert_eq!(account.owner(), &text::owner());
        assert!(!account.executable());
        assert!(account.data() == data, "epoch {epoch}: {}", difference(account.data(), data));
        assert_eq!(account.lamports(), before.max(minimum), "epoch {epoch}: balance, before it was {before}");
        self.made += account.lamports() - before;
    }
    /// At any time: no account is there that shouldn't be, and each one names its epoch.
    pub fn check_all(&self) {
        for (address, account) in self.bank.get_program_accounts(&text::owner()).unwrap() {
            if account.data().iter().all(|byte| *byte == 0) {
                continue; // somebody has made an account of his own with this owner
            }
            if self.genesis.accounts.get(&address).is_some_and(|given| AccountSharedData::from(given.clone()) == account) {
                continue; // from the genesis, and nobody has changed it; `check_start` knows when it has to go
            }
            let epoch = u64::from_le_bytes(account.data()[8..16].try_into().unwrap());
            assert_eq!(address, text::address(epoch));
            let first = self.first.expect("nothing is published without the feature");
            assert!(text::is_retained(first, self.epoch(), epoch), "epoch {epoch} in epoch {}", self.epoch());
        }
    }
    /// All accounts
    pub fn accounts(&self) -> HashMap<Pubkey, AccountSharedData> {
        let mut accounts = HashMap::new();
        self.bank
            .scan_all_accounts(|found| {
                if let Some((key, account, _)) = found.filter(|(_, account, _)| account.lamports() > 0) {
                    accounts.insert(*key, account);
                }
            })
            .unwrap();
        accounts
    }
}
/// What a vote account has to have for the admission at the start of this epoch, besides its rent
pub fn ticket(bank: &Bank) -> u64 {
    bank.minimum_vote_account_balance_for_vat() - text::minimum_balance(3_762)
}
/// 1.6 SOL for slots of 400 ms, so half of it for the 200 ms that this chain has after its first epoch
pub const TICKET: u64 = 800_000_000;

/// An account without data that belongs to the system. (A transaction that pays into one changes the epoch of its rent, which means nothing.)
pub fn is_plain(account: Option<AccountSharedData>, lamports: u64) -> bool {
    account.is_some_and(|account| {
        account.lamports() == lamports && account.owner() == &system_program::id() && account.data().is_empty() && !account.executable()
    })
}

fn difference(is: &[u8], should: &[u8]) -> String {
    if is.len() != should.len() {
        return format!("{} bytes instead of {}", is.len(), should.len());
    }
    let Some(at) = is.iter().zip(should).position(|(a, b)| a != b) else { return "none".into() };
    let Some(in_entries) = at.checked_sub(text::HEADER) else { return format!("byte {at} of the header") };
    let (entry, at) = (in_entries / text::ENTRY, in_entries % text::ENTRY);
    let (name, from, len) = text::FIELDS.iter().find(|(_, from, len)| (*from..from + len).contains(&at)).unwrap();
    let here = text::HEADER + entry * text::ENTRY + from;
    format!("entry {entry}, {name}: {:?} instead of {:?}", &is[here..here + len], &should[here..here + len])
}

// ---------------------------------------------------------------- snapshots

/// A folder with the archives of one chain
pub struct Archive {
    folder: tempfile::TempDir,
    genesis: GenesisConfig,
}
impl Archive {
    pub fn new(chain: &Chain) -> Self {
        let folder = tempfile::tempdir().unwrap();
        for name in ["full", "incremental", "banks"] {
            std::fs::create_dir(folder.path().join(name)).unwrap();
        }
        Self { folder, genesis: chain.genesis.clone() }
    }
    fn config(&self) -> SnapshotConfig {
        let path = |name: &str| self.folder.path().join(name);
        SnapshotConfig {
            full_snapshot_archives_dir: path("full"),
            incremental_snapshot_archives_dir: path("incremental"),
            bank_snapshots_dir: path("banks"),
            use_direct_io: false,
            use_registered_io_uring_buffers: false,
            ..SnapshotConfig::default()
        }
    }
    /// The state at the end of this slot
    pub fn full(&self, chain: &mut Chain) -> Slot {
        chain.end();
        Bank::calculate_and_set_block_id_for_dcou(&chain.bank);
        bank_to_full_snapshot_archive(&self.config(), &chain.bank).unwrap();
        chain.slot()
    }
    /// What has changed since the full one
    pub fn incremental(&self, chain: &mut Chain, since: Slot) {
        chain.end();
        Bank::calculate_and_set_block_id_for_dcou(&chain.bank);
        bank_to_incremental_snapshot_archive(&self.config(), &chain.bank, since).unwrap();
    }
    pub fn load(self) -> Result<Loaded, SnapshotError> {
        let bank = self.load_part(None)?;
        Ok(Loaded { bank, folder: self.folder })
    }
    /// `limit`: only so many slots, a switch for debugging
    pub fn load_part(&self, limit: Option<usize>) -> Result<Bank, SnapshotError> {
        let accounts = self.folder.path().join("accounts");
        let _ = std::fs::remove_dir_all(&accounts);
        std::fs::create_dir(&accounts).unwrap();
        bank_from_latest_snapshot_archives(
            &[accounts],
            &self.config(),
            &self.genesis,
            &RuntimeConfig::default(),
            None,
            limit,
            false,
            ACCOUNTS_DB_CONFIG_FOR_TESTING,
            None,
            Arc::default(),
        )
        .map(|(bank, ..)| bank)
    }
}
/// What a validator leaves in its folders when it is stopped, to start from without an archive. The chain can't go on after that, because the files of
/// its accounts are taken away.
pub struct Stopped {
    folder: tempfile::TempDir,
    genesis: GenesisConfig,
}
impl Stopped {
    pub fn new(chain: &mut Chain) -> Self {
        chain.end();
        let bank = &chain.bank;
        Bank::calculate_and_set_block_id_for_dcou(bank);
        bank.squash();
        bank.rehash();
        bank.force_flush_accounts_cache();
        let deltas = bank.status_cache.read().unwrap().root_slot_deltas();
        let package = SnapshotPackage::new(SnapshotKind::Archive(SnapshotArchiveKind::Full), bank, bank.get_snapshot_storages(None), deltas);
        let folder = tempfile::tempdir().unwrap();
        let banks = folder.path().join("banks");
        std::fs::create_dir(&banks).unwrap();
        let (version, storages) = (Default::default(), &package.snapshot_storages[..]);
        serialize_snapshot(&banks, version, package.bank_snapshot_package, storages, true, &package.startup_hints, &Default::default()).unwrap();
        copy(&bank.rc.accounts.accounts_db.paths, &folder.path().join("kept"));
        Self { folder, genesis: chain.genesis.clone() }
    }
    pub fn load_part(&self, limit: Option<usize>) -> Result<Bank, SnapshotError> {
        // Every start has its own files of accounts: it may change them.
        let accounts = self.folder.path().join("accounts");
        let _ = std::fs::remove_dir_all(&accounts);
        copy(&[self.folder.path().join("kept")], &accounts);
        let snapshot = get_highest_bank_snapshot(self.folder.path().join("banks")).unwrap();
        bank_from_snapshot_dir(
            &[accounts],
            &snapshot,
            &self.genesis,
            &RuntimeConfig::default(),
            None,
            None,
            limit,
            false,
            ACCOUNTS_DB_CONFIG_FOR_TESTING,
            None,
            Arc::default(),
        )
    }
}
fn copy(from: &[std::path::PathBuf], to: &std::path::Path) {
    std::fs::create_dir(to).unwrap();
    for file in from.iter().flat_map(|path| std::fs::read_dir(path).unwrap()) {
        let file = file.unwrap();
        std::fs::copy(file.path(), to.join(file.file_name())).unwrap();
    }
}
/// A snapshot of this bank, loaded again
pub fn reload(chain: &mut Chain) -> Result<Loaded, SnapshotError> {
    let archive = Archive::new(chain);
    archive.full(chain);
    archive.load()
}
/// The two banks have the same state and, for the epochs that both know, the same stakes.
pub fn same_bank(a: &Bank, b: &Bank) {
    assert_eq!((a.slot(), a.hash(), a.capitalization()), (b.slot(), b.hash(), b.capitalization()));
    let (x, y) = (a.epoch_stakes_map(), b.epoch_stakes_map());
    let mut epochs: Vec<_> = x.keys().copied().collect();
    epochs.sort_unstable();
    assert!(epochs.iter().all(|epoch| y.contains_key(epoch)) && x.len() == y.len());
    for epoch in epochs {
        same_stakes(epoch, &x[&epoch], &y[&epoch]);
    }
}
/// The same for the blocks, the votes and the rewards, whether the signers are counted already or not
pub fn same_stakes(epoch: Epoch, a: &VersionedEpochStakes, b: &VersionedEpochStakes) {
    assert!(a.stakes() == b.stakes(), "stakes of epoch {epoch}");
    assert_eq!(a.total_stake(), b.total_stake());
    assert_eq!(a.epoch_authorized_voters(), b.epoch_authorized_voters());
    let sorted = |stakes: &VersionedEpochStakes| {
        let mut nodes: Vec<_> = stakes.node_id_to_vote_accounts().iter().map(|(node, votes)| (*node, votes.clone())).collect();
        nodes.sort_by_key(|(node, _)| *node);
        nodes.iter_mut().for_each(|(_, votes)| votes.vote_accounts.sort());
        nodes
    };
    assert_eq!(sorted(a), sorted(b), "identities of epoch {epoch}");
    // the engine panics if nobody is in the map
    let map = |stakes: &VersionedEpochStakes| {
        let rows = stakes.stakes();
        let admitted: Vec<_> = rows
            .vote_accounts()
            .as_ref()
            .iter()
            .map(|(vote, (stake, account))| (*stake, text::state(vote, account.account()).unwrap()))
            .collect();
        let any = text::signer_indices(&admitted).iter().any(|index| *index != text::NO_INDEX);
        any.then(|| stakes.bls_pubkey_to_rank_map().clone())
    };
    assert!(map(a) == map(b), "signer indices of epoch {epoch}");
}

// ---------------------------------------------------------------- chance

/// Something that could happen to validators and to the addresses within an epoch. The same steps for the same seed, with and without the feature.
pub struct Robot {
    pub chance: Chance,
    pub validators: Vec<Validator>,
    /// whether stake can end
    pub stake_ends: bool,
    next: u64,
}
impl Robot {
    pub fn new(seed: u64) -> Self {
        let mut chance = Chance::new(seed);
        let count = 3 + chance.below(12);
        let validators = (0..count).map(|i| Validator::new(i, (1 + chance.below(40)) * 1_000 * SOL)).collect();
        Self { chance, validators, stake_ends: true, next: 1_000 }
    }
    pub fn step(&mut self, chain: &Chain) {
        let what = self.chance.below(20);
        self.act(chain, what);
    }
    /// Nothing for the addresses of the epoch stakes
    pub fn step_without_money(&mut self, chain: &Chain) {
        let what = 6 + self.chance.below(14);
        self.act(chain, what);
    }
    fn act(&mut self, chain: &Chain, what: u64) {
        let n = self.validators.len() as u64;
        // the first one is the leader of every block and has to stay
        let (i, j) = (1 + self.chance.below(n - 1) as usize, self.chance.below(n) as usize);
        let vote = self.validators[i].vote;
        let is_there = chain.account(&vote).is_some();
        let number = self.chance.next();
        match what {
            // money for the addresses of all kinds of epochs: too little, enough or too much
            0..=5 => {
                let epoch = (chain.epoch() + self.chance.below(16)).saturating_sub(10);
                let lamports = match self.chance.below(5) {
                    0 => 1 + self.chance.below(1_000),
                    1 => text::minimum_balance(0),
                    2 => text::minimum_balance(32 + 248 * (n as usize)),
                    3 => text::minimum_balance(0) + self.chance.below(SOL / 100),
                    _ => SOL + self.chance.below(10 * SOL),
                };
                let address = text::address(epoch);
                if chain.has_leader() {
                    // this fails if an empty address gets too little for an account without data
                    let _ = chain.transfer(&address, lamports);
                } else {
                    let mut account = chain.account(&address).unwrap_or_default();
                    account.set_lamports(account.lamports() + lamports);
                    chain.store_and_count(&address, &account);
                }
            }
            6 if is_there => chain.change_vote(&vote, |v| v.inflation_rewards_commission_bps = number as u16),
            7 if is_there => chain.change_vote(&vote, |v| v.block_revenue_commission_bps = number as u16),
            8 if is_there => chain.change_vote(&vote, |v| v.inflation_rewards_collector = key("collector", number % 3)),
            9 if is_there => chain.change_vote(&vote, |v| v.block_revenue_collector = key("collector", number % 3)),
            // two with one identity, and their own ones again
            10 if is_there => chain.change_vote(&vote, |v| v.node_pubkey = key("node", number % 8)),
            // two with one key, or with none, or with one that isn't a key
            11 if is_there => chain.change_vote(&vote, |v| v.bls_pubkey_compressed = Some(bls(number % 8))),
            12 if is_there => chain.change_vote(&vote, |v| {
                v.bls_pubkey_compressed = match number % 4 {
                    0 => None,
                    1 => Some([0; 48]),
                    2 => Some([7; 48]),
                    _ => Some(identity()),
                }
            }),
            13 if is_there => {
                let account = chain.account(&vote).unwrap();
                let pending = number % account.lamports().saturating_sub(text::minimum_balance(3_762)).max(1);
                chain.change_vote(&vote, |v| v.pending_delegator_rewards = pending);
            }
            // just enough for the ticket, or a lamport too little, or plenty
            14 if is_there => {
                let mut account = chain.account(&vote).unwrap();
                account.set_lamports(text::minimum_balance(3_762) + TICKET - 1 + [0, 1, 500 * SOL][(number % 3) as usize]);
                chain.store_and_count(&vote, &account);
                chain.change_vote(&vote, |v| v.pending_delegator_rewards = 0);
            }
            // more stake, as much as another one, or an end of it
            15 | 16 => {
                let stake = if number % 2 == 0 { self.validators[j].stake } else { (number % 100) * 100 * SOL };
                let epoch = if number % 3 == 0 { u64::MAX } else { chain.epoch() };
                self.next += 1;
                chain.store_and_count(&key("stake", self.next), &stake_account(&vote, stake.max(SOL), epoch, u64::MAX));
            }
            17 if self.stake_ends => {
                let stake = self.validators[i].stake;
                chain.store_and_count(&self.validators[i].stake_account, &stake_account(&vote, stake, u64::MAX, chain.epoch()));
            }
            // one goes, one comes
            18 if is_there && i > 1 => {
                // withdrawn to the last lamport; the engine's list of vote accounts wants to see the owner
                let mut account = chain.account(&vote).unwrap();
                account.set_lamports(0);
                account.set_data_from_slice(&[]);
                chain.store_and_count(&vote, &account);
            }
            19 => {
                self.next += 1;
                let new = Validator::new(self.next, self.chance.below(50) * 1_000 * SOL);
                chain.store_and_count(&new.vote, &new.vote_account());
                if new.stake > 0 {
                    chain.store_and_count(&new.stake_account, &new.stake_account());
                }
                self.validators.push(new);
            }
            _ => {}
        }
    }
    /// What the footers of the blocks would have written by now: the lamports that everybody has earned in this epoch
    pub fn earn(&mut self, chain: &Chain) {
        let epoch = chain.epoch();
        for validator in &self.validators {
            let lamports = self.chance.below(SOL / 10);
            if chain.account(&validator.vote).is_none() || self.chance.below(5) == 0 {
                continue;
            }
            chain.change_vote(&validator.vote, |v| {
                let before = v.epoch_credits.last().map_or(0, |last| last.1);
                if v.epoch_credits.last().is_none_or(|last| last.0 != epoch) {
                    v.epoch_credits.push((epoch, before + lamports, before));
                }
                if v.epoch_credits.len() > 64 {
                    v.epoch_credits.remove(0);
                }
            });
        }
    }
}
/// The point that is not a key although it is on the curve
pub fn identity() -> [u8; 48] {
    let mut bytes = [0; 48];
    bytes[0] = 0xc0;
    bytes
}
