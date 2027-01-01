// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! 130 chains for unusual situations, most of them places where SIMD-0676 (On-Chain Epoch Stakes) says nothing or can be read in more than one way.
//! The program is built once with each engine, and the outputs are compared. They don't say who is right.
//!
//!   open list       the names of the chains
//!   open NAME       runs this chain
//!   open            runs all of them
//!
//! Most chains print lines with `control`, which show that the chain got to the place that it's made for. If one of them says NO, the chain shows nothing.
//! The first 102 were written when two of the three engines were finished, mostly for the open places that their reports named. The others came later:
//! 103 to 112 for epochs as long as on mainnet, 113 to 126 for places that none of the first ones reached, 127 to 130 for chains that are loaded several times.
use {
    agave_snapshots::snapshot_archive_info::SnapshotArchiveInfoGetter,
    chains::*,
    solana_account::{Account, AccountSharedData, ReadableAccount, WritableAccount},
    solana_instruction::Instruction,
    solana_leader_schedule::SlotLeader,
    solana_message::Message,
    solana_pubkey::Pubkey,
    solana_runtime::{
        bank::Bank, bank_forks::BankForks, runtime_config::RuntimeConfig, snapshot_bank_utils, snapshot_minimizer::SnapshotMinimizer,
    },
    solana_sha256_hasher::hashv,
    solana_signer::Signer,
    solana_svm::transaction_processor::ExecutionRecordingConfig,
    solana_transaction::Transaction,
    solana_vote_interface::state::{VoteStateV4, VoteStateVersions},
    std::{
        collections::HashMap,
        io::Read,
        panic::{AssertUnwindSafe, catch_unwind},
        path::Path,
        sync::{
            Arc, RwLock,
            atomic::{AtomicBool, Ordering},
        },
    },
};

/// a commission: all rewards of an epoch of 32 slots are a little more than twice as much, and an empty account needs 890,880
const PAID: u64 = 1_000_000;

const MARK: (u64, u64, u64) = agave_votor_messages::migration::AG_MIGRATION_EPOCH_CREDIT;

/// Set while a chain runs that is only there to compare with
static MUTE: AtomicBool = AtomicBool::new(false);

macro_rules! say { ($($x:tt)*) => { if !MUTE.load(Ordering::Relaxed) { println!($($x)*) } } }

fn quietly<T>(f: impl FnOnce() -> T) -> Option<T> {
    let before = MUTE.swap(true, Ordering::Relaxed);
    let r = catch_unwind(AssertUnwindSafe(f));
    MUTE.store(before, Ordering::Relaxed);
    r.map_err(|e| eprintln!("  (the chain to compare with: {:?})", text(&e))).ok()
}

fn sure(what: &str, yes: bool) {
    say!("  control: {what}: {}", if yes { "yes" } else { "NO" })
}

fn number(b: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(b[at..at + 8].try_into().unwrap())
}

fn alpenglow() -> Pubkey {
    agave_feature_set::alpenglow::id()
}

fn vat() -> Pubkey {
    agave_feature_set::validator_admission_ticket::id()
}

fn rents() -> Vec<Pubkey> {
    use agave_feature_set::*;
    vec![
        set_lamports_per_byte_to_6333::id(),
        set_lamports_per_byte_to_5080::id(),
        set_lamports_per_byte_to_2575::id(),
        set_lamports_per_byte_to_1322::id(),
        set_lamports_per_byte_to_696::id(),
        set_lamports_per_byte_to_6960::id(),
    ]
}

/// three ordinary ones; what the first two earn goes to their collectors only
fn few() -> Vec<Val> {
    let all = |s: &mut VoteStateV4| {
        s.inflation_rewards_commission_bps = 10_000;
        s.block_revenue_commission_bps = 10_000
    };
    vec![
        Val { state: all, ..val("a", 5000 * SOL) },
        Val { state: all, ..val("b", 3000 * SOL) },
        val("c", 2000 * SOL),
    ]
}

fn with(more: Vec<Val>) -> Vec<Val> {
    few().into_iter().chain(more).collect()
}

/// an account that says it is one of SIMD-0676
fn ours(lamports: u64, data: Vec<u8>) -> Account {
    Account { lamports, data, owner: id(OWNER), executable: false, rent_epoch: u64::MAX }
}

/// What an inflation reward of `lamports` leaves behind
fn earn(s: &mut VoteStateV4, epoch: u64, lamports: u64) {
    match s.epoch_credits.last_mut() {
        Some(l) if l.0 == epoch => l.1 += lamports,
        last => {
            let c = last.map_or(0, |l| l.1);
            s.epoch_credits.push((epoch, c + lamports, c))
        }
    }
}

fn ask(bank: &Bank, feature: Pubkey, since: Option<u64>) {
    store(
        bank,
        &feature,
        &solana_feature_gate_interface::state::create_account(&solana_feature_gate_interface::Feature { activated_at: since }, SOL),
    )
}

fn gone(bank: &Bank, k: &Pubkey) {
    store(bank, k, &AccountSharedData::default())
}

/// the published account of another epoch with this epoch in its header
fn copied(bank: &Bank, from: u64, epoch: u64) -> AccountSharedData {
    let mut a: AccountSharedData = bank.get_account(&pda(from)).unwrap();
    let mut d = a.data().to_vec();
    d[8..16].copy_from_slice(&epoch.to_le_bytes());
    a.set_data_from_slice(&d);
    a
}

/// one more lamport for the first entry and for the sum: wrong, but well-formed
fn lie(bank: &Bank, epoch: u64) {
    let mut a: AccountSharedData = bank.get_account(&pda(epoch)).unwrap();
    let mut d = a.data().to_vec();
    for at in [16, 32 + 64] {
        let n = number(&d, at) + 1;
        d[at..at + 8].copy_from_slice(&n.to_le_bytes())
    }
    a.set_data_from_slice(&d);
    store(bank, &pda(epoch), &a)
}

fn find(all: &[u8], part: &[u8]) -> usize {
    let n = all.windows(part.len()).filter(|w| *w == part).count();
    assert_eq!(n, 1, "found {n} times");
    all.windows(part.len()).position(|w| w == part).unwrap()
}

/// Changes the manifest in the archive of a snapshot
fn rewrite(archive: &Path, slot: u64, f: impl FnOnce(&mut Vec<u8>)) {
    let raw = zstd::stream::decode_all(std::fs::File::open(archive).unwrap()).unwrap();
    let mut out = tar::Builder::new(Vec::new());
    let mut f = Some(f);
    for e in tar::Archive::new(&raw[..]).entries().unwrap() {
        let mut e = e.unwrap();
        let mut h = e.header().clone();
        let is_it = e.path().unwrap().ends_with(format!("snapshots/{slot}/{slot}"));
        let mut d = vec![];
        e.read_to_end(&mut d).unwrap();
        if is_it {
            f.take().unwrap()(&mut d)
        }
        h.set_size(d.len() as u64);
        h.set_cksum();
        out.append(&h, &d[..]).unwrap();
    }
    assert!(f.is_none(), "no manifest in the archive");
    std::fs::write(archive, zstd::stream::encode_all(&out.into_inner().unwrap()[..], 1).unwrap()).unwrap();
}

/// The manifest without its stakes of one epoch
fn without_entry(bank: &Bank, archive: &Path, epoch: u64) {
    rewrite(archive, bank.slot(), |d| {
        let at: HashMap<u64, (usize, usize)> = bank
            .epoch_stakes_map()
            .iter()
            .map(|(e, s)| {
                let b = wincode::serialize(s).unwrap();
                (*e, (find(d, &b), b.len()))
            })
            .collect();
        let first = at.values().map(|x| x.0).min().unwrap() - 16;
        assert_eq!(number(d, first), at.len() as u64, "not the number of entries");
        let (from, n) = at[&epoch];
        assert_eq!(number(d, from - 8), epoch);
        d.drain(from - 8..from + n);
        d[first..first + 8].copy_from_slice(&(at.len() as u64 - 1).to_le_bytes());
    })
}

/// The manifest with one byte changed in a part of the stakes of one epoch
fn other_byte(bank: &Bank, archive: &Path, epoch: u64, part: &[u8], at: usize) {
    rewrite(archive, bank.slot(), |d| {
        let whole = wincode::serialize(bank.epoch_stakes(epoch).unwrap()).unwrap();
        let from = find(d, &whole) + find(&whole, part) + at;
        d[from] ^= 1
    })
}

/// What is done to a snapshot on its way
struct How<'a> {
    step: bool,
    harm: Box<dyn FnOnce(&Bank) + 'a>,
    frozen: Box<dyn FnOnce(&Bank) + 'a>,
    archive: Box<dyn FnOnce(&Bank, &Path) + 'a>,
    loaded: Box<dyn FnOnce(&mut Bank) + 'a>,
    limit: Option<usize>,
}

impl Default for How<'_> {
    fn default() -> Self {
        How {
            step: true,
            harm: Box::new(|_| ()),
            frozen: Box::new(|_| ()),
            archive: Box::new(|_, _| ()),
            loaded: Box::new(|_| ()),
            limit: None,
        }
    }
}

struct Chain {
    forks: Arc<RwLock<BankForks>>,
    bank: Arc<Bank>,
    leader: SlotLeader,
    n: u64,
    names: HashMap<Pubkey, String>,
    detail: bool,
    kept: Vec<tempfile::TempDir>,
}

impl Chain {
    fn start(s: &Setup) -> Self {
        let g = genesis(s);
        let (bank, forks) = Bank::new_for_tests(&g).wrap_with_bank_forks_for_tests();
        let names = s.vals.iter().map(|v| (vote(&v.name), v.name.clone())).collect();
        let mut c = Self {
            forks,
            bank,
            leader: SlotLeader { id: Pubkey::default(), vote_address: Pubkey::default() },
            n: 0,
            names,
            detail: false,
            kept: vec![],
        };
        c.lead(&s.vals[0]);
        c
    }
    fn lead(&mut self, v: &Val) {
        self.leader = SlotLeader { id: key(&format!("node {}", v.node)), vote_address: vote(&v.name) }
    }
    /// a chain at this epoch, with two blocks in each one before
    fn at(s: &Setup, epoch: u64) -> Self {
        let mut c = Self::start(s);
        for e in 1..=epoch {
            c.next();
            c.pass(e)
        }
        c
    }
    fn done(&self) {
        let mut hash = self.bank.last_blockhash();
        while !self.bank.is_complete() {
            hash = hashv(&[hash.as_ref(), b"tick"]);
            self.bank.register_tick_for_test(&hash);
        }
        self.bank.freeze();
        say!(
            "  slot {} epoch {} hash {} capitalization {} (counted {})",
            self.bank.slot(),
            self.bank.epoch(),
            self.bank.hash(),
            self.bank.capitalization(),
            self.bank.calculate_capitalization_for_tests()
        );
    }
    fn to(&mut self, slot: u64) {
        self.done();
        self.bank = Bank::new_from_parent_with_bank_forks(&self.forks, self.bank.clone(), self.leader, slot);
    }
    fn next(&mut self) {
        self.to(self.bank.slot() + 1)
    }
    fn pass(&mut self, e: u64) {
        let s = self.bank.epoch_schedule().get_first_slot_in_epoch(e);
        self.to(s)
    }
    /// the first block of an epoch, and a look at the accounts in it
    fn epoch(&mut self, e: u64) {
        self.pass(e);
        self.look();
    }
    fn epochs(&mut self, all: impl IntoIterator<Item = u64>) {
        for e in all {
            self.epoch(e);
            self.next()
        }
    }
    fn on(&self, feature: &Pubkey) -> bool {
        self.bank.feature_set.is_active(feature)
    }
    fn is_on(&self) -> bool {
        self.on(&id(KEY))
    }
    fn money(&self, k: &Pubkey) -> u64 {
        self.bank.get_account(k).map_or(0, |a| a.lamports())
    }
    fn is_ours(&self, k: &Pubkey) -> bool {
        self.bank.get_account(k).is_some_and(|a| *a.owner() == id(OWNER))
    }
    fn rent(&self, n: usize) -> u64 {
        self.bank.get_minimum_balance_for_rent_exemption(n)
    }
    fn live(&self, name: &str) -> VoteStateV4 {
        vote_of(&self.bank.get_account(&vote(name)).unwrap(), &vote(name)).unwrap()
    }
    /// the stake that consensus uses for it in this epoch
    fn stake(&self, epoch: u64, name: &str) -> Option<u64> {
        self.bank.epoch_stakes(epoch)?.stakes().vote_accounts().as_ref().get(&vote(name)).map(|x| x.0)
    }
    fn members(&self, epoch: u64) -> Option<usize> {
        Some(self.bank.epoch_stakes(epoch)?.stakes().vote_accounts().as_ref().len())
    }
    fn signers(&self, epoch: u64) -> Option<usize> {
        Some(self.bank.get_account(&pda(epoch))?.data()[32..].chunks(248).filter(|x| x[84..86] != [255, 255]).count())
    }
    fn place(&self, what: &str, k: &Pubkey) {
        match self.bank.get_account(k) {
            None => say!("    {what}: nothing there"),
            Some(a) => say!(
                "    {what}: {} lamports, owner {}, {} bytes {}",
                a.lamports(),
                a.owner(),
                a.data().len(),
                hashv(&[a.data()])
            ),
        }
    }
    fn look(&self) {
        let now = self.bank.epoch();
        say!("  in slot {}, epoch {now}:", self.bank.slot());
        for e in 0..=now + 2 {
            let Some(a) = self.bank.get_account(&pda(e)) else { continue };
            let d = a.data();
            let ours = *a.owner() == id(OWNER);
            say!(
                "    stakes of {e}: {} lamports, owner {}, executable {}, rent epoch {}, {} bytes {}",
                a.lamports(),
                if ours { "right" } else { "another" },
                a.executable(),
                a.rent_epoch(),
                d.len(),
                hashv(&[d])
            );
            if ours && e == now {
                match want(&self.bank, e) {
                    None => say!("      no stakes known to compare with"),
                    Some(w) => say!("      as the text says: {}, least for rent {}", w == d, self.rent(d.len())),
                }
                if self.detail && d.len() >= 32 {
                    for x in d[32..].chunks(248).filter(|x| x.len() == 248) {
                        say!("      {}", entry(x, &self.names))
                    }
                }
            }
        }
        if let Some(a) = self.bank.get_account(&id(OWNER)) {
            say!("    the owner's address: {} lamports, owner {}, {} bytes", a.lamports(), a.owner(), a.data().len())
        }
    }
    /// A transaction that only moves money; whether it went through
    fn send(&mut self, to: &Pubkey, lamports: u64) -> bool {
        self.n += 1;
        let payer = pair("payer");
        let list = [
            solana_system_interface::instruction::transfer(&payer.pubkey(), to, lamports),
            solana_system_interface::instruction::transfer(&payer.pubkey(), &key("sink"), SOL + self.n),
        ];
        let tx = Transaction::new(&[&payer], Message::new(&list, Some(&payer.pubkey())), self.bank.last_blockhash());
        let r = self.bank.process_transaction(&tx);
        if let Err(e) = &r {
            say!("    a transfer: {e:?}")
        }
        r.is_ok()
    }
    /// A transaction that pays the leader `tip` lamports
    fn tip(&mut self, tip: u64) {
        self.n += 1;
        let payer = pair("payer");
        let budget = |data: Vec<u8>| Instruction { program_id: solana_sdk_ids::compute_budget::id(), accounts: vec![], data };
        let list = [
            budget([&[2u8][..], &100_000u32.to_le_bytes()].concat()),
            budget([&[3u8][..], &(tip * 10).to_le_bytes()].concat()),
            solana_system_interface::instruction::transfer(&payer.pubkey(), &key("sink"), SOL + self.n),
        ];
        let tx = Transaction::new(&[&payer], Message::new(&list, Some(&payer.pubkey())), self.bank.last_blockhash());
        let batch = match self.bank.prepare_entry_batch([tx.into()]) {
            Ok(b) => b,
            Err(e) => return say!("    a tip: refused, {e:?}"),
        };
        let set = ExecutionRecordingConfig {
            enable_cpi_recording: false,
            enable_log_recording: false,
            enable_return_data_recording: false,
            enable_transaction_balance_recording: false,
        };
        let (mut r, _) = self.bank.load_execute_and_commit_transactions(&batch, set, &mut Default::default(), None);
        match r.pop().unwrap() {
            Ok(c) => say!("    a tip: {:?}, fee {:?}", c.status, c.fee_details),
            Err(e) => say!("    a tip: not in the block, {e:?}"),
        }
    }
    /// a vote account gets another state or another balance, as its owner could have made it by then
    fn change(&self, name: &str, f: impl FnOnce(&mut VoteStateV4, &mut u64)) {
        let k = vote(name);
        let mut a: AccountSharedData = self.bank.get_account(&k).unwrap();
        let mut s = vote_of(&a, &k).unwrap();
        let mut l = a.lamports();
        f(&mut s, &mut l);
        let mut d = vec![0; a.data().len()];
        VoteStateV4::serialize(&VoteStateVersions::new_v4(s), &mut d).unwrap();
        a.set_data_from_slice(&d);
        a.set_lamports(l);
        store(&self.bank, &k, &a);
    }
    /// Saves the chain at the next block, or at this one, and loads it again
    fn reload(&mut self, s: &Setup, what: &str, how: How) -> bool {
        if how.step {
            self.next()
        }
        (how.harm)(&self.bank);
        self.done();
        (how.frozen)(&self.bank);
        let (dir, work, accounts) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let g = genesis(s);
        let config = agave_snapshots::snapshot_config::SnapshotConfig {
            full_snapshot_archives_dir: dir.path().into(),
            incremental_snapshot_archives_dir: dir.path().into(),
            bank_snapshots_dir: work.path().into(),
            ..Default::default()
        };
        let (hash, leader) = (self.bank.hash(), self.leader);
        let r = catch_unwind(AssertUnwindSafe(|| {
            Bank::calculate_and_set_block_id_for_dcou(&self.bank);
            let info = snapshot_bank_utils::bank_to_full_snapshot_archive(&config, &self.bank).map_err(|e| format!("saving: {e:?}"))?;
            (how.archive)(&self.bank, info.path());
            snapshot_bank_utils::bank_from_snapshot_archives(
                &[accounts.path().into()],
                &info,
                None,
                &config,
                &g,
                &RuntimeConfig::default(),
                None,
                Some(leader),
                how.limit,
                false,
                solana_accounts_db::accounts_db::ACCOUNTS_DB_CONFIG_FOR_TESTING,
                None,
                Arc::default(),
            )
            .map_err(|e| format!("loading: {e:?}"))
        }));
        self.taken(what, r, hash, how.loaded, accounts)
    }
    fn taken(
        &mut self,
        what: &str,
        r: std::thread::Result<Result<Bank, String>>,
        hash: solana_hash::Hash,
        loaded: impl FnOnce(&mut Bank),
        accounts: tempfile::TempDir,
    ) -> bool {
        match r {
            Ok(Ok(mut b)) => {
                say!("    saved and loaded, {what}: taken, the same hash {}", b.hash() == hash);
                loaded(&mut b);
                let (bank, forks) = b.wrap_with_bank_forks_for_tests();
                self.bank = bank;
                self.forks = forks;
                self.kept.push(accounts);
                true
            }
            Ok(Err(e)) => {
                say!("    saved and loaded, {what}: refused");
                eprintln!("  {what}: {e}");
                false
            }
            Err(e) => {
                say!("    saved and loaded, {what}: refused");
                eprintln!("  {what}: stopped: {:?}", text(&e));
                false
            }
        }
    }
    /// the same without any damage: what comes after it is refused because of the damage only
    fn plain(&mut self, s: &Setup) {
        let ok = quietly(|| self.reload(s, "nothing wrong", How::default())) == Some(true);
        sure("without the change the snapshot of this chain is taken", ok)
    }
    fn harmed<'a>(&mut self, s: &Setup, what: &str, harm: impl FnOnce(&Bank) + 'a) -> bool {
        self.reload(s, what, How { harm: Box::new(harm), ..How::default() })
    }
    /// Full snapshot here, then `go`, then an incremental one on top of it; both are loaded
    fn incremental(&mut self, s: &Setup, what: &str, go: impl FnOnce(&mut Self)) -> bool {
        self.next();
        self.done();
        let (dir, work, accounts) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let g = genesis(s);
        let config = agave_snapshots::snapshot_config::SnapshotConfig {
            full_snapshot_archives_dir: dir.path().into(),
            incremental_snapshot_archives_dir: dir.path().into(),
            bank_snapshots_dir: work.path().into(),
            ..Default::default()
        };
        Bank::calculate_and_set_block_id_for_dcou(&self.bank);
        let full = snapshot_bank_utils::bank_to_full_snapshot_archive(&config, &self.bank).unwrap();
        let base = self.bank.slot();
        go(self);
        self.next();
        self.done();
        let (hash, leader) = (self.bank.hash(), self.leader);
        let r = catch_unwind(AssertUnwindSafe(|| {
            Bank::calculate_and_set_block_id_for_dcou(&self.bank);
            let more = snapshot_bank_utils::bank_to_incremental_snapshot_archive(&config, &self.bank, base)
                .map_err(|e| format!("saving: {e:?}"))?;
            snapshot_bank_utils::bank_from_snapshot_archives(
                &[accounts.path().into()],
                &full,
                Some(&more),
                &config,
                &g,
                &RuntimeConfig::default(),
                None,
                Some(leader),
                None,
                false,
                solana_accounts_db::accounts_db::ACCOUNTS_DB_CONFIG_FOR_TESTING,
                None,
                Arc::default(),
            )
            .map_err(|e| format!("loading: {e:?}"))
        }));
        self.taken(what, r, hash, |_| (), accounts)
    }
}

type Body<'a> = Box<dyn Fn() + 'a>;

fn main() {
    let base = setup(few());
    let off = Setup { on: false, ..base.clone() };
    let feature = id(KEY);
    // these come first, as the list below holds on to them
    let goes_on = |s: Setup, e: u64| {
        quietly(|| {
            let mut c = Chain::start(&s);
            for x in 1..=e {
                c.pass(x)
            }
            c.done();
            c.is_on()
        }) == Some(true)
    };
    let gap = |on: bool, list: &[u64]| {
        let s = Setup { on, ..base.clone() };
        let mut c = Chain::start(&s);
        for e in list {
            c.next();
            c.pass(*e)
        }
        (s, c)
    };
    // by hand: the feature on since the start of this epoch, and the account that belongs to it
    let by_hand = |b: &Bank| {
        let e = b.epoch();
        ask(b, feature, Some(b.epoch_schedule().get_first_slot_in_epoch(e)));
        let d = want(b, e).unwrap();
        store(b, &pda(e), &ours(b.get_minimum_balance_for_rent_exemption(d.len()), d).into())
    };
    let mut all: Vec<(String, Body)> = vec![];
    macro_rules! chain {
        ($name:expr, $f:expr) => {
            all.push(($name.to_string(), Box::new($f)))
        };
    }

    // --- genesis and epoch 0
    chain!("genesis: epoch 0", || {
        let bad = Val { state: |s| s.bls_pubkey_compressed = None, ..val("no bls", 900 * SOL) };
        let s = setup(with(vec![bad, Val { poor: true, ..val("poor", 800 * SOL) }, val("no stake", 0)]));
        let mut c = Chain::start(&s);
        c.detail = true;
        c.look();
        sure("the feature is on in slot 0", c.is_on() && c.bank.slot() == 0);
        sure("3 of 6 vote accounts are admitted for epoch 1", c.members(1) == Some(3));
        say!("    consensus uses in epoch 0: {:?} vote accounts, in epoch 1: {:?}", c.members(0), c.members(1));
        c.epochs(1..=2);
        c.done()
    });
    chain!("genesis: stake that is not active yet", || {
        let s = setup(with(vec![Val { since: Some(0), ..val("new", 100 * SOL) }]));
        let mut c = Chain::start(&s);
        c.detail = true;
        c.look();
        for e in 0..=1 {
            say!("    stake of the new one in epoch {e}: {:?}", c.stake(e, "new"))
        }
        c.epochs(1..=3);
        say!("    later: {:?} {:?} {:?}", c.stake(2, "new"), c.stake(3, "new"), c.stake(4, "new"));
        sure(
            "it is not active at genesis and active later",
            c.stake(1, "new").unwrap_or(0) == 0 && c.stake(3, "new") == Some(100 * SOL),
        );
        c.done()
    });
    chain!("genesis: balances around the minimum for the ticket", || {
        let s = setup(with(["edge", "below", "promised"].iter().map(|n| val(n, 500 * SOL)).collect()));
        let mut c = Chain::start(&s);
        c.detail = true;
        let least = c.bank.minimum_vote_account_balance_for_vat();
        c.change("edge", |_, l| *l = least);
        c.change("below", |_, l| *l = least - 1);
        c.change("promised", |s, l| {
            *l = least + 5;
            s.pending_delegator_rewards = 10
        });
        c.epoch(1);
        say!(
            "    least {least}; edge {:?}, below {:?}, promised {:?}",
            c.stake(2, "edge"),
            c.stake(2, "below"),
            c.stake(2, "promised")
        );
        sure(
            "consensus takes the one at the edge and not the one below",
            c.stake(2, "edge").is_some() && c.stake(2, "below").is_none(),
        );
        c.done()
    });

    // --- the activation epoch
    chain!("activation: the epoch itself", || {
        let mut c = Chain::at(&off, 2);
        ask(&c.bank, feature, None);
        c.look();
        sure("it is not on in epoch 2", !c.is_on());
        c.epoch(3);
        sure("it is on in epoch 3", c.is_on());
        sure("nothing at the addresses of 0 to 2", (0..3).all(|e| c.money(&pda(e)) == 0));
        c.next();
        c.epochs([4, 10, 11, 12]);
        c.done()
    });
    chain!("activation: over epochs without blocks", || {
        let mut c = Chain::at(&off, 2);
        ask(&c.bank, feature, None);
        c.epoch(6);
        sure("it is on since slot 192", c.bank.feature_set.activated_slot(&feature) == Some(192));
        c.next();
        c.epochs([7, 14, 15]);
        c.done()
    });
    chain!("activation: together with Alpenglow", || {
        let mut c = Chain::at(&Setup { alpenglow: false, ..off.clone() }, 2);
        sure("Alpenglow is not on in epoch 2", !c.on(&alpenglow()));
        let cert = c.bank.get_alpenglow_genesis_certificate().is_some();
        ask(&c.bank, feature, None);
        ask(&c.bank, alpenglow(), None);
        c.detail = true;
        c.epoch(3);
        sure("both are on in epoch 3", c.on(&alpenglow()) && c.is_on());
        say!(
            "    a certificate that the migration is over: before {cert}, now {}",
            c.bank.get_alpenglow_genesis_certificate().is_some()
        );
        c.next();
        c.epochs(4..=5);
        c.done()
    });
    chain!("activation: together with the ticket", || {
        let mut c = Chain::at(&Setup { without: vec![vat()], ..off.clone() }, 2);
        sure("SIMD-0357 is not on in epoch 2", !c.on(&vat()));
        ask(&c.bank, feature, None);
        ask(&c.bank, vat(), None);
        c.epoch(3);
        sure("both are on in epoch 3", c.on(&vat()) && c.is_on());
        c.next();
        c.epochs(4..=5);
        c.done()
    });
    chain!("activation: a feature account that says it is on since an earlier slot", || {
        let mut c = Chain::at(&off, 3);
        ask(&c.bank, feature, Some(64));
        c.epoch(4);
        say!("    on since {:?}", c.bank.feature_set.activated_slot(&feature));
        sure("it was not on before", c.money(&pda(3)) == 0);
        c.next();
        c.epochs(5..=6);
        c.done()
    });

    // --- what it needs
    chain!("needs: Alpenglow missing at genesis", || {
        sure("with it the chain starts", goes_on(base.clone(), 1));
        let mut c = Chain::start(&Setup { alpenglow: false, ..base.clone() });
        c.look();
        c.epochs(1..=2);
        c.done()
    });
    chain!("needs: Alpenglow missing at the boundary", || {
        let s = Setup { alpenglow: false, ..off.clone() };
        let twin = quietly(|| {
            let mut c = Chain::at(&s, 2);
            c.pass(3);
            c.done()
        });
        sure("without this feature the chain goes on to epoch 3", twin.is_some());
        let mut c = Chain::at(&s, 2);
        ask(&c.bank, feature, None);
        c.epochs(3..=4);
        c.done()
    });
    chain!("needs: the ticket missing at genesis", || {
        sure("with it the chain starts", goes_on(base.clone(), 1));
        let s = Setup { without: vec![vat()], ..base.clone() };
        sure(
            "without this feature the chain starts as well",
            quietly(|| Chain::at(&Setup { on: false, ..s.clone() }, 1).on(&vat())) == Some(false),
        );
        let mut c = Chain::start(&s);
        c.look();
        c.epochs(1..=2);
        c.done()
    });
    chain!("needs: the ticket missing at the boundary", || {
        let s = Setup { without: vec![vat()], ..off.clone() };
        let mut c = Chain::at(&s, 2);
        ask(&c.bank, feature, None);
        sure("SIMD-0357 is not on, and this one is asked for", !c.on(&vat()) && c.money(&feature) > 0);
        c.epochs(3..=4);
        c.done()
    });
    for (what, offset) in [("half an epoch", 16u64), ("two epochs", 64)] {
        chain!(format!("needs: schedule offset {what} at genesis"), {
            let off = off.clone();
            move || {
                let s = Setup { offset, ..off.clone() };
                sure("without this feature the chain starts", quietly(|| Chain::at(&s, 1)).is_some());
                let mut c = Chain::start(&Setup { on: true, ..s });
                c.look();
                c.epochs(1..=2);
                c.done()
            }
        });
        chain!(format!("needs: schedule offset {what} at the boundary"), {
            let off = off.clone();
            move || {
                let s = Setup { offset, ..off.clone() };
                sure("without this feature the chain goes on to epoch 3", quietly(|| Chain::at(&s, 3)).is_some());
                let mut c = Chain::at(&s, 2);
                ask(&c.bank, feature, None);
                c.epochs(3..=4);
                c.done()
            }
        });
    }
    chain!("needs: short epochs at the start", || {
        let mut c = Chain::start(&Setup { epoch: 256, offset: 256, warmup: true, ..base.clone() });
        c.look();
        sure(
            "epoch 0 has 32 slots and epoch 4 has 256",
            c.bank.epoch_schedule().get_slots_in_epoch(0) == 32 && c.bank.epoch_schedule().get_slots_in_epoch(4) == 256,
        );
        c.epochs(1..=5);
        c.done()
    });
    chain!("needs: Alpenglow missing in a snapshot", || {
        let s = Setup { alpenglow: false, ..off.clone() };
        let mut c = Chain::at(&s, 3);
        sure("Alpenglow is not on", !c.on(&alpenglow()));
        c.plain(&s);
        sure(
            "with Alpenglow the same is taken",
            quietly(|| Chain::at(&off, 3).harmed(&off, "turned on by hand", by_hand)) == Some(true),
        );
        let ok = c.harmed(&s, "turned on by hand", by_hand);
        if ok {
            c.epochs(4..=5);
            c.done()
        }
    });
    chain!("needs: the ticket missing in a snapshot", || {
        let s = Setup { without: vec![vat()], ..off.clone() };
        let mut c = Chain::at(&s, 3);
        sure("SIMD-0357 is not on", !c.on(&vat()));
        c.plain(&s);
        sure(
            "with it the same is taken",
            quietly(|| Chain::at(&off, 3).harmed(&off, "turned on by hand", by_hand)) == Some(true),
        );
        let ok = c.harmed(&s, "turned on by hand", by_hand);
        if ok {
            c.epochs(4..=5);
            c.done()
        }
    });
    for (what, offset) in [("half an epoch", 16u64), ("two epochs", 64)] {
        chain!(format!("needs: schedule offset {what} in a snapshot"), {
            let off = off.clone();
            move || {
                let run = |offset: u64, harm: bool| {
                    let s = Setup { offset, ..off.clone() };
                    let mut c = Chain::at(&s, 3);
                    c.to(c.bank.slot() + 20);
                    let ok = c.harmed(&s, if harm { "turned on by hand" } else { "nothing wrong" }, |b| {
                        if harm {
                            by_hand(b)
                        }
                    });
                    (c, ok)
                };
                sure(
                    "without the change the snapshot of this chain is taken",
                    quietly(|| run(offset, false).1) == Some(true),
                );
                sure("with an offset of one epoch the same is taken", quietly(|| run(32, true).1) == Some(true));
                let (mut c, ok) = run(offset, true);
                if ok {
                    c.epochs(4..=5);
                    c.done()
                }
            }
        })
    }

    // --- a collector that is the address of an epoch account
    for (what, to) in [
        ("published at this boundary", pda(10)),
        ("published later", pda(11)),
        ("there already", pda(7)),
        ("closed at this boundary", pda(2)),
        ("the owner itself", id(OWNER)),
    ] {
        chain!(format!("commission to an address: {what}"), {
            let base = base.clone();
            move || {
                let mut c = Chain::at(&base, 9);
                c.change("a", |s, _| {
                    s.inflation_rewards_collector = to;
                    earn(s, 9, PAID)
                });
                c.change("b", |s, _| {
                    s.inflation_rewards_collector = key("plain");
                    earn(s, 9, PAID)
                });
                c.next();
                c.place("the collector in epoch 9", &to);
                c.epoch(10);
                c.place("the collector after the boundary", &to);
                sure("the same commission gets to an ordinary collector", c.money(&key("plain")) == PAID);
                c.next();
                c.epochs(11..=12);
                c.place("the collector in the end", &to);
                c.done()
            }
        });
        chain!(format!("block fees to an address: {what}"), {
            let base = base.clone();
            move || {
                let s = Setup { fees: true, ..base.clone() };
                let mut c = Chain::at(&s, 7);
                c.change("a", |s, _| s.block_revenue_collector = to);
                c.change("b", |s, _| s.block_revenue_collector = key("plain"));
                c.pass(8);
                c.pass(9);
                c.next();
                c.epoch(10);
                c.tip(2 * SOL);
                c.place("the collector before the block ends", &to);
                c.lead(&s.vals[1]);
                c.next();
                c.place("the collector after the block", &to);
                c.tip(2 * SOL);
                c.lead(&s.vals[0]);
                c.next();
                sure("the same fees get to an ordinary collector", c.money(&key("plain")) >= 2 * SOL);
                c.epochs(11..=12);
                c.place("the collector in the end", &to);
                c.done()
            }
        });
    }

    // --- rent
    chain!("rent: falls at the boundary of the activation", || {
        let mut c = Chain::at(&Setup { without: rents(), ..off.clone() }, 2);
        let before = c.rent(776);
        ask(&c.bank, feature, None);
        ask(&c.bank, rents()[4], None);
        c.epoch(3);
        let after = c.rent(776);
        say!("    776 bytes: {before} before, {after} now");
        sure("the rate falls in the block that publishes first", after < before && c.is_on());
        c.next();
        c.epochs(4..=5);
        c.done()
    });
    chain!("rent: falls and rises while accounts are there", || {
        let s = Setup { without: rents(), start: vec![(pda(2), money(3_000_000))], ..base.clone() };
        let mut c = Chain::at(&s, 1);
        let before = c.rent(776);
        ask(&c.bank, rents()[4], None);
        c.epoch(2);
        let low = c.rent(776);
        c.next();
        c.epoch(3);
        c.next();
        ask(&c.bank, rents()[5], None);
        c.epoch(4);
        let high = c.rent(776);
        say!("    776 bytes: {before}, {low}, {high}");
        sure("it falls at 2 and rises at 4", low < before && high > low);
        c.next();
        c.epochs([5, 9, 10, 11, 12]);
        c.done()
    });
    chain!("rent: free", || {
        let s = Setup { free_rent: true, without: rents(), start: vec![(pda(2), money(9))], ..base.clone() };
        let mut c = Chain::start(&s);
        c.look();
        sure("rent is free: one lamport is enough for any length", c.rent(1000) == 1);
        c.epochs(1..=3);
        c.pass(8);
        c.epochs(9..=10);
        c.done()
    });

    // --- inflation and the sum of all money
    for extra in [0, 500 * SOL] {
        chain!(format!("inflation: {} SOL in the account that is closed", extra / SOL), {
            let base = base.clone();
            move || {
                let mut c = Chain::at(&base, 9);
                if extra > 0 {
                    let mut a: AccountSharedData = c.bank.get_account(&pda(2)).unwrap();
                    a.set_lamports(a.lamports() + extra);
                    store(&c.bank, &pda(2), &a)
                }
                c.change("b", |s, _| earn(s, 9, PAID));
                c.next();
                let (before, closed) = (c.bank.capitalization(), c.money(&pda(2)));
                c.epoch(10);
                let state = c.bank.get_account(&id("3vJzniWALu2qGFJ1ZY6JD3Y2ZmA5zWqmVdDX7yBXHgu7")).unwrap();
                let d = state.data();
                say!(
                    "    capitalization {before} -> {}, closed {closed}, published {}; the inflation of epoch {} starts from: reward {}",
                    c.bank.capitalization(),
                    c.money(&pda(10)),
                    number(d, 16),
                    number(d, 0)
                );
                sure(
                    "one is closed and one is published here",
                    closed > extra && c.money(&pda(2)) == 0 && c.money(&pda(10)) > 0,
                );
                c.next();
                c.epochs(11..=11);
                c.done()
            }
        })
    }

    chain!("inflation: the activation with very expensive rent", || {
        let s = Setup { rate: Some(6960 * 10_000), without: rents(), ..off.clone() };
        let run = |feature: Pubkey| {
            let mut c = Chain::at(&s, 2);
            ask(&c.bank, feature, None);
            c.next();
            let before = c.bank.capitalization();
            c.epoch(3);
            let state = c.bank.get_account(&id("3vJzniWALu2qGFJ1ZY6JD3Y2ZmA5zWqmVdDX7yBXHgu7")).unwrap();
            (before, number(state.data(), 0), c)
        };
        let (a, without, _) = quietly(|| run(key("no feature"))).unwrap();
        let (b, with, mut c) = run(feature);
        say!(
            "    money before {a} and {b}, published {}; reward of epoch 3: {without} without the feature, {with} with it",
            c.money(&pda(3))
        );
        sure(
            "the same money before, and the rent of the new account would change the reward",
            a == b && c.money(&pda(3)) as u128 * without as u128 / b as u128 > 10,
        );
        c.next();
        c.epochs(4..=5);
        c.done()
    });

    // --- who is in it
    chain!("set: nobody is admitted", || {
        let mut c = Chain::at(&base, 2);
        for v in ["a", "b", "c"] {
            c.change(v, |s, _| s.bls_pubkey_compressed = None)
        }
        c.epoch(3);
        say!("    consensus uses in epoch 4: {:?} vote accounts", c.members(4));
        sure("the set is empty", c.members(4) == Some(0));
        c.next();
        c.epochs(4..=6);
        c.done()
    });
    chain!("set: nobody is admitted for one epoch only", || {
        let mut c = Chain::at(&base, 2);
        let old: Vec<u64> = ["a", "b", "c"].iter().map(|v| c.money(&vote(v))).collect();
        for v in ["a", "b", "c"] {
            c.change(v, |_, l| *l = 30_000_000)
        }
        c.epoch(3);
        sure("the set is empty", c.members(4) == Some(0));
        c.next();
        for (v, l) in ["a", "b", "c"].iter().zip(&old) {
            c.change(v, |_, x| *x = *l)
        }
        c.epochs(4..=5);
        c.done()
    });
    for (what, node, bls) in [("one BLS key for all", false, true), ("one identity for all", true, false)] {
        chain!(format!("set: {what}, nobody can sign"), move || {
            let vals = few()
                .into_iter()
                .map(|v| Val {
                    node: if node { "shared".into() } else { v.node },
                    bls: if bls { "shared".into() } else { v.bls },
                    ..v
                })
                .collect();
            let mut c = Chain::start(&setup(vals));
            c.detail = true;
            c.look();
            c.epoch(1);
            sure("three are admitted", c.members(2) == Some(3));
            say!("    with an index: {:?}", c.signers(1));
            c.done()
        })
    }
    chain!("set: a BLS key that is no point", || {
        let s = setup(with(vec![Val { state: |s| s.bls_pubkey_compressed = Some([0xff; 48]), ..val("bad", 6000 * SOL) }]));
        let mut c = Chain::start(&s);
        c.detail = true;
        c.look();
        c.epoch(1);
        sure("it is admitted", c.stake(2, "bad") == Some(6000 * SOL));
        say!("    with an index: {:?}", c.signers(1));
        c.done()
    });
    chain!("set: a BLS key that is the point at infinity", || {
        let s = setup(with(vec![Val {
            state: |s| {
                let mut k = [0u8; 48];
                k[0] = 0xc0;
                s.bls_pubkey_compressed = Some(k)
            },
            ..val("infinity", 6000 * SOL)
        }]));
        let mut c = Chain::start(&s);
        c.detail = true;
        c.look();
        c.epoch(1);
        sure("it is admitted", c.stake(2, "infinity") == Some(6000 * SOL));
        say!("    with an index: {:?}", c.signers(1));
        c.done()
    });
    chain!("set: a BLS key of zeros", || {
        let s = setup(with(vec![Val { state: |s| s.bls_pubkey_compressed = Some([0; 48]), ..val("zeros", 6000 * SOL) }]));
        let mut c = Chain::start(&s);
        c.detail = true;
        c.look();
        c.epoch(1);
        sure("it is admitted", c.stake(2, "zeros") == Some(6000 * SOL));
        say!("    with an index: {:?}", c.signers(1));
        c.done()
    });
    chain!("set: an identity shared with a BLS key that is no point", || {
        let s = setup(with(vec![
            Val { node: "pair".into(), ..val("good half", 700 * SOL) },
            Val {
                node: "pair".into(),
                state: |s| s.bls_pubkey_compressed = Some([0xff; 48]),
                ..val("bad half", 800 * SOL)
            },
        ]));
        let mut c = Chain::start(&s);
        c.detail = true;
        c.look();
        c.epoch(1);
        sure("both are admitted", c.stake(2, "good half").is_some() && c.stake(2, "bad half").is_some());
        say!("    with an index: {:?}", c.signers(1));
        c.done()
    });
    chain!("set: an identity and a key shared with one that is not admitted", || {
        let s = setup(with(vec![
            Val { node: "pair".into(), bls: "pair".into(), ..val("in", 700 * SOL) },
            Val { node: "pair".into(), bls: "pair".into(), poor: true, ..val("out", 800 * SOL) },
        ]));
        let mut c = Chain::start(&s);
        c.detail = true;
        c.look();
        c.epoch(1);
        sure("one is admitted, the other is not", c.stake(2, "in").is_some() && c.stake(2, "out").is_none());
        say!("    with an index: {:?}", c.signers(1));
        c.done()
    });
    chain!("set: the mark of the migration is the last reward entry", || {
        let s = setup(with(vec![
            Val { state: |s| s.epoch_credits = vec![(0, 70_000, 0), MARK], ..val("marked", 700 * SOL) },
            Val {
                state: |s| s.epoch_credits = vec![(0, 70_000, 0), MARK, (1, 80_000, 70_000)],
                ..val("marked before", 701 * SOL)
            },
            Val { state: |s| s.epoch_credits = vec![], ..val("no entry", 702 * SOL) },
        ]));
        let mut c = Chain::start(&s);
        c.detail = true;
        c.look();
        c.epoch(1);
        sure(
            "the set of consensus has the mark in it",
            c.bank
                .epoch_stakes(2)
                .unwrap()
                .stakes()
                .vote_accounts()
                .as_ref()
                .get(&vote("marked"))
                .is_some_and(|x| vote_of(x.1.account(), &vote("marked")).unwrap().epoch_credits.last() == Some(&MARK)),
        );
        c.next();
        c.epochs(2..=2);
        c.done()
    });
    chain!("set: vote accounts in the old formats", || {
        let s = setup(with(vec![
            Val { format: 3, ..val("version 3", 700 * SOL) },
            Val { format: 1, ..val("version 1.14.11", 701 * SOL) },
            val("version 4", 702 * SOL),
        ]));
        let mut c = Chain::start(&s);
        c.detail = true;
        c.look();
        c.epoch(1);
        let tag = |n: &str| c.bank.get_account(&vote(n)).unwrap().data()[0];
        say!("    the formats on the chain: {} {} {}", tag("version 3"), tag("version 1.14.11"), tag("version 4"));
        say!(
            "    consensus has them in epoch 2: {:?} {:?} {:?}",
            c.stake(2, "version 3"),
            c.stake(2, "version 1.14.11"),
            c.stake(2, "version 4")
        );
        sure(
            "the accounts are in the old formats, and the same validator in the new one is admitted",
            tag("version 3") == 2 && tag("version 1.14.11") == 1 && c.stake(2, "version 4") == Some(702 * SOL),
        );
        c.done()
    });
    chain!("set: a vote account that is gone", || {
        let mut c = Chain::at(&base, 2);
        c.detail = true;
        sure("b is in the set before", c.stake(3, "b").is_some());
        let mut a: AccountSharedData = c.bank.get_account(&vote("b")).unwrap();
        a.set_lamports(0);
        store(&c.bank, &vote("b"), &a);
        c.epoch(3);
        say!("    b in epoch 4: {:?}", c.stake(4, "b"));
        sure("and not after it", c.stake(4, "b").is_none());
        c.done()
    });
    chain!("data: a commission that changes", || {
        let mut c = Chain::at(&Setup { start: vec![(key("plain"), money(SOL))], ..base.clone() }, 2);
        c.detail = true;
        c.change("a", |s, _| {
            s.inflation_rewards_commission_bps = 4321;
            s.block_revenue_commission_bps = 1234;
            s.inflation_rewards_collector = key("plain")
        });
        for e in 3..=6 {
            c.change("a", |s, _| earn(s, e - 1, 2 * PAID));
            let before = c.money(&key("plain"));
            c.epoch(e);
            say!("    paid to the collector at this boundary: {}", c.money(&key("plain")) - before)
        }
        sure("the collector was paid", c.money(&key("plain")) > SOL);
        c.done()
    });
    chain!("data: rewards for delegators that are paid out at the same boundary", || {
        let mut c = Chain::at(&base, 2);
        c.detail = true;
        c.change("a", |s, _| s.pending_delegator_rewards = 7 * SOL);
        c.epoch(3);
        let now = c.live("a").pending_delegator_rewards;
        say!("    in the vote account after the boundary: {now}");
        sure("they are taken out in this block", now == 0);
        c.next();
        c.epochs(4..=4);
        c.done()
    });

    // --- accounts that were there before
    for (what, a) in [
        ("of this owner", ours(3 * SOL, vec![7; 32])),
        ("of this owner, without data", ours(3 * SOL, vec![])),
        ("with money only", money(3 * SOL)),
    ] {
        chain!(format!("before: an account {what} at an epoch before the activation"), {
            let off = off.clone();
            move || {
                let mut c = Chain::at(&Setup { start: vec![(pda(5), a.clone())], ..off.clone() }, 9);
                sure(
                    "the feature is off in epoch 9, and the account of 5 is there",
                    !c.is_on() && c.money(&pda(5)) == 3 * SOL,
                );
                ask(&c.bank, feature, None);
                c.pass(10);
                c.next();
                sure("the feature is on in epoch 10", c.is_on());
                say!("    the account of 5 is still there: {}", c.money(&pda(5)) == 3 * SOL);
                c.epochs(12..=14);
                c.place("the address of 5 in the end", &pda(5));
                c.done()
            }
        })
    }
    chain!("before: an account of this owner at an epoch that comes later", || {
        let mut c = Chain::start(&Setup { start: vec![(pda(4), ours(3 * SOL, vec![7; 2000]))], ..base.clone() });
        for e in 1..=3 {
            c.pass(e)
        }
        sure("it is there in epoch 3", c.is_ours(&pda(4)));
        c.epochs([4, 5, 11, 12, 13]);
        c.done()
    });
    chain!("before: an account of this owner at an epoch without blocks, closed on time", || {
        let mut c = Chain::start(&Setup { start: vec![(pda(3), ours(3 * SOL, vec![7; 32]))], ..base.clone() });
        c.epochs([1, 2, 4, 5]);
        sure("nothing was published for epoch 3", c.money(&pda(3)) == 3 * SOL);
        for e in 6..=9 {
            c.pass(e)
        }
        c.epochs(10..=12);
        c.place("the address of 3 in the end", &pda(3));
        c.done()
    });
    chain!("before: an account of this owner at an epoch without blocks, and no blocks when it expires", || {
        let mut c = Chain::start(&Setup { start: vec![(pda(3), ours(3 * SOL, vec![7; 32]))], ..base.clone() });
        c.epochs([1, 2]);
        sure("it is there, and the next block is in epoch 12", c.money(&pda(3)) == 3 * SOL);
        c.epochs([12, 13, 14]);
        c.place("the address of 3 in the end", &pda(3));
        c.done()
    });
    chain!("before: an account of this owner at epoch 0", || {
        let mut c = Chain::start(&Setup { start: vec![(pda(0), ours(3 * SOL, vec![7; 2000]))], ..base.clone() });
        c.look();
        sure(
            "the account of the genesis block had 3 SOL and 2000 bytes, and now it is the published one",
            c.money(&pda(0)) == 3 * SOL && c.bank.get_account(&pda(0)).unwrap().data().len() == 776,
        );
        c.epochs(1..=1);
        c.pass(7);
        c.epochs(8..=9);
        c.done()
    });
    chain!("before: an account of another owner with data", || {
        let other = Account { lamports: 7 * SOL, data: vec![5; 100], owner: key("someone"), executable: false, rent_epoch: 0 };
        let mut c = Chain::start(&Setup { start: vec![(pda(3), other)], ..base.clone() });
        c.epochs(1..=2);
        sure("it is there in epoch 2", c.money(&pda(3)) == 7 * SOL && !c.is_ours(&pda(3)));
        c.epochs([3, 4, 10, 11]);
        c.done()
    });
    chain!("before: accounts of this owner at addresses that are no epoch", || {
        let big = Pubkey::find_program_address(&[b"epoch_stakes", &1u64.to_be_bytes()], &id(OWNER)).0;
        let half = Pubkey::find_program_address(&[b"epoch_stakes", &1u32.to_le_bytes()], &id(OWNER)).0;
        let none = Pubkey::find_program_address(&[b"epoch_stakes"], &id(OWNER)).0;
        let list = [big, half, none, key("imitation")];
        let mut d = vec![0u8; 32];
        d[0] = 1;
        d[8] = 1;
        let mut c = Chain::start(&Setup { start: list.iter().map(|k| (*k, ours(2 * SOL, d.clone()))).collect(), ..base.clone() });
        c.epochs(1..=2);
        c.pass(8);
        sure("the account of epoch 1 is there in epoch 8", c.is_ours(&pda(1)));
        c.epochs(9..=10);
        sure("it is closed in epoch 9", c.money(&pda(1)) == 0);
        for (i, k) in list.iter().enumerate() {
            c.place(&format!("imitation {i}"), k)
        }
        c.done()
    });
    for (what, executable, rent_epoch) in [
        ("executable", true, u64::MAX),
        ("with another rent epoch", false, 5),
        ("with both", true, 5),
    ] {
        chain!(format!("before: the right account is there already, {what}"), {
            let base = base.clone();
            move || {
                let real = quietly(|| Chain::at(&base, 3).bank.get_account(&pda(3)).unwrap()).unwrap();
                let a = Account { lamports: real.lamports(), data: real.data().to_vec(), owner: *real.owner(), executable, rent_epoch };
                let mut c = Chain::start(&Setup { start: vec![(pda(3), a.clone())], ..base.clone() });
                c.epochs(1..=2);
                c.epoch(3);
                let now = c.bank.get_account(&pda(3)).unwrap();
                sure(
                    "what is published has the same data and balance",
                    now.data() == &a.data[..] && now.lamports() == a.lamports,
                );
                sure(
                    "what the engine publishes itself has another flag or rent epoch than this account",
                    real.executable() != executable || real.rent_epoch() != rent_epoch,
                );
                c.next();
                c.epochs(4..=4);
                c.done()
            }
        })
    }
    chain!("before: money at the addresses, less and more than needed", || {
        let mut c = Chain::start(&Setup {
            start: vec![(pda(1), money(1)), (pda(2), money(500 * SOL)), (id(OWNER), money(2 * SOL))],
            ..base.clone()
        });
        c.look();
        c.epochs(1..=2);
        sure("both are published", c.is_ours(&pda(1)) && c.is_ours(&pda(2)));
        c.pass(8);
        c.epochs(9..=10);
        c.done()
    });
    chain!("gap: epochs without blocks", || {
        let mut c = Chain::start(&base);
        c.look();
        c.epochs([1, 2, 5, 6]);
        sure("nothing at 3 and 4", c.money(&pda(3)) + c.money(&pda(4)) == 0);
        c.epochs([13, 14, 40, 41]);
        c.done()
    });

    chain!("forks: an epoch that begins twice", || {
        let mut c = Chain::at(&base, 8);
        c.done();
        let parent = c.bank.clone();
        let first = Bank::new_from_parent_with_bank_forks(&c.forks, parent.clone(), c.leader, 9 * 32);
        let second = Bank::new_from_parent_with_bank_forks(&c.forks, parent, c.leader, 9 * 32 + 1);
        let mut seen = vec![];
        // the two forks make different slots, as a set of forks holds each slot only once
        for (i, b) in [second, first].into_iter().enumerate() {
            c.bank = b;
            c.look();
            seen.push((c.is_ours(&pda(9)), c.money(&pda(1))));
            c.to(c.bank.slot() + 4);
            c.to(10 * 32 + 10 * i as u64);
            c.look();
            c.next();
            c.done()
        }
        sure("both forks publish 9 and close 1", seen == [(true, 0), (true, 0)])
    });

    // --- snapshots
    chain!("snapshot: in epoch 0", || {
        let mut c = Chain::start(&base);
        sure("epoch 0", c.bank.epoch() == 0 && c.is_ours(&pda(0)));
        if c.harmed(&base, "nothing wrong", |_| ()) {
            c.epochs(1..=2);
            c.done()
        }
    });
    chain!("snapshot: in the activation epoch", || {
        let mut c = Chain::at(&off, 3);
        ask(&c.bank, feature, None);
        c.pass(4);
        sure(
            "stakes of older epochs in the manifest, and no accounts for them",
            c.bank.epoch_stakes(4).is_some() && c.money(&pda(3)) == 0 && c.is_ours(&pda(4)),
        );
        if c.harmed(&off, "nothing wrong", |_| ()) {
            c.epochs(5..=6);
            c.done()
        }
    });
    chain!("snapshot: an account of this owner from before the activation", || {
        let mut c = Chain::at(&off, 3);
        ask(&c.bank, feature, None);
        c.pass(4);
        c.pass(5);
        c.plain(&off);
        if c.harmed(&off, "something at 3", |b| store(b, &pda(3), &ours(SOL, vec![7; 32]).into())) {
            c.epochs(6..=6);
            c.pass(10);
            c.epochs(11..=12);
            c.place("the address of 3 in the end", &pda(3));
            c.done()
        }
    });
    for (what, e) in [
        ("the oldest", 2u64),
        ("the third oldest", 4),
        ("the fourth oldest", 5),
        ("the newest", 9),
    ] {
        chain!(format!("snapshot: an account is missing, {what}"), {
            let base = base.clone();
            move || {
                let mut c = Chain::at(&base, 9);
                say!("    stakes in the manifest: {:?}", {
                    let mut k: Vec<u64> = c.bank.epoch_stakes_map().keys().copied().collect();
                    k.sort();
                    k
                });
                sure("it was published", c.is_ours(&pda(e)));
                c.plain(&base);
                if c.harmed(&base, "one is missing", |b| gone(b, &pda(e))) {
                    c.epochs(10..=12);
                    c.done()
                }
            }
        });
        chain!(format!("snapshot: an account with another stake in it, {what}"), {
            let base = base.clone();
            move || {
                let mut c = Chain::at(&base, 9);
                sure("it was published", c.is_ours(&pda(e)));
                c.plain(&base);
                if c.harmed(&base, "one lies", |b| lie(b, e)) {
                    c.epochs(10..=12);
                    c.done()
                }
            }
        });
    }
    chain!("snapshot: an old account of which only 32 bytes are right", || {
        let mut c = Chain::at(&base, 9);
        c.plain(&base);
        if c.harmed(&base, "no entries", |b| {
            let mut a: AccountSharedData = b.get_account(&pda(3)).unwrap();
            let d = a.data()[..32].to_vec();
            a.set_data_from_slice(&d);
            store(b, &pda(3), &a)
        }) {
            c.epochs(10..=12);
            c.done()
        }
    });
    chain!("snapshot: an old account of another owner", || {
        let mut c = Chain::at(&base, 9);
        c.plain(&base);
        if c.harmed(&base, "money only", |b| store(b, &pda(3), &money(3 * SOL).into())) {
            c.epochs(10..=12);
            c.done()
        }
    });
    chain!("snapshot: an expired account was left", || {
        let mut c = Chain::at(&base, 10);
        sure("the account of 1 is closed", c.money(&pda(1)) == 0);
        c.plain(&base);
        let ok = c.harmed(&base, "one is left", |b| {
            let a = copied(b, 5, 1);
            store(b, &pda(1), &a)
        });
        if ok {
            c.epochs(11..=13);
            c.place("the address of 1 in the end", &pda(1));
            c.done()
        }
    });
    chain!("snapshot: an account of an epoch that comes later", || {
        let mut c = Chain::at(&base, 4);
        c.plain(&base);
        let ok = c.harmed(&base, "one too many", |b| {
            let a = copied(b, 4, 5);
            store(b, &pda(5), &a)
        });
        if ok {
            c.epochs(5..=6);
            c.done()
        }
    });
    chain!("snapshot: more money and less money than needed", || {
        let mut c = Chain::at(&base, 4);
        c.plain(&base);
        for (what, e, l) in [("more", 4u64, 5i64), ("less", 3, -5)] {
            if c.harmed(&base, what, |b| {
                let mut a: AccountSharedData = b.get_account(&pda(e)).unwrap();
                a.set_lamports(a.lamports().wrapping_add_signed(l));
                store(b, &pda(e), &a)
            }) {
                c.look()
            }
        }
        c.done()
    });
    chain!("snapshot: in the epoch right after a gap", || {
        let (s, mut c) = gap(true, &[1, 2, 5]);
        say!("    stakes of epoch 5 known: {:?}", c.members(5));
        let (o, mut d) = gap(false, &[1, 2, 5]);
        let other = quietly(|| d.harmed(&o, "feature off", |_| ()));
        say!("    without the feature it is taken: {other:?}");
        let (p, mut q) = gap(true, &[1, 2, 3]);
        sure("without the gap it is taken", quietly(|| q.harmed(&p, "no gap", |_| ())) == Some(true));
        if c.harmed(&s, "right after a gap", |_| ()) {
            c.epochs(6..=7);
            c.done()
        }
    });
    chain!("snapshot: one epoch later", || {
        let (s, mut c) = gap(true, &[1, 2, 5, 6]);
        sure("no accounts for 3 and 4", c.money(&pda(3)) + c.money(&pda(4)) == 0);
        if c.harmed(&s, "after a gap", |_| ()) {
            c.epochs(7..=8);
            c.pass(12);
            c.epochs(13..=14);
            c.done()
        }
    });
    chain!("snapshot: an account of an epoch without blocks", || {
        let (s, mut c) = gap(true, &[1, 2, 5, 6]);
        c.plain(&s);
        if c.harmed(&s, "one for epoch 4", |b| {
            let a = copied(b, 2, 4);
            store(b, &pda(4), &a)
        }) {
            c.epochs(7..=8);
            c.pass(11);
            c.epochs(12..=13);
            c.place("the address of 4 in the end", &pda(4));
            c.done()
        }
    });
    chain!("snapshot: an old account of an epoch without blocks", || {
        let (s, mut c) = gap(true, &[1, 2, 5, 6, 7, 8, 9]);
        c.plain(&s);
        if c.harmed(&s, "one for epoch 3", |b| {
            let a = copied(b, 2, 3);
            store(b, &pda(3), &a)
        }) {
            c.epochs(10..=12);
            c.place("the address of 3 in the end", &pda(3));
            c.done()
        }
    });
    chain!("snapshot: money at the address of an epoch without blocks", || {
        let (s, mut c) = gap(true, &[1, 2, 5, 6]);
        c.plain(&s);
        if c.harmed(&s, "money at 4", |b| store(b, &pda(4), &money(SOL).into())) {
            c.epochs(7..=7);
            c.pass(11);
            c.epochs(12..=13);
            c.done()
        }
    });
    for (what, e) in [("for the epoch now", 9u64), ("for the next epoch", 10), ("the oldest one", 6)] {
        chain!(format!("snapshot: a manifest without stakes, {what}"), {
            let (base, off) = (base.clone(), off.clone());
            move || {
                let run = |s: &Setup| {
                    let mut c = Chain::at(s, 9);
                    c.next();
                    let ok = c.reload(s, "one entry less", How { archive: Box::new(move |b, p| without_entry(b, p, e)), ..How::default() });
                    (c, ok)
                };
                let other = quietly(|| {
                    let (c, ok) = run(&off);
                    if ok {
                        c.done()
                    }
                    (ok, c.members(e).is_none())
                });
                say!("    without the feature it is taken: {:?}", other.map(|x| x.0));
                {
                    let mut c = Chain::at(&base, 9);
                    c.plain(&base)
                }
                let (mut c, ok) = run(&base);
                if ok {
                    say!("    in the loaded chain: {:?} vote accounts for epoch {e}", c.members(e));
                    c.epochs(10..=11);
                    c.done()
                }
            }
        })
    }
    for (what, which) in [
        ("the sum of all stakes", 0),
        ("the stake of an identity", 1),
        ("the voter of a vote account", 2),
    ] {
        for e in [9u64, 10] {
            chain!(format!("snapshot: a manifest with another value for {what}, epoch {e}"), {
                let (base, off) = (base.clone(), off.clone());
                move || {
                    let run = |s: &Setup| {
                        let mut c = Chain::at(s, 9);
                        let ok = c.reload(
                            s,
                            "one byte of the manifest",
                            How {
                                archive: Box::new(move |b, p| {
                                    let x = b.epoch_stakes(e).unwrap();
                                    match which {
                                        0 => {
                                            let (sum, nodes) = (
                                                wincode::serialize(&x.total_stake()).unwrap(),
                                                wincode::serialize(&**x.node_id_to_vote_accounts()).unwrap(),
                                            );
                                            other_byte(b, p, e, &[sum, nodes].concat(), 0)
                                        }
                                        1 => {
                                            let part = wincode::serialize(&**x.node_id_to_vote_accounts()).unwrap();
                                            let at = part.len() - 8;
                                            other_byte(b, p, e, &part, at)
                                        }
                                        _ => {
                                            let part = wincode::serialize(&**x.epoch_authorized_voters()).unwrap();
                                            let at = part.len() - 1;
                                            other_byte(b, p, e, &part, at)
                                        }
                                    }
                                }),
                                ..How::default()
                            },
                        );
                        (c, ok)
                    };
                    let other = quietly(|| {
                        let (c, ok) = run(&off);
                        ok.then(|| {
                            let (x, y) = (Chain::at(&off, 9), e);
                            let (x, c) = (x.bank.epoch_stakes(y).unwrap(), c.bank.epoch_stakes(y).unwrap());
                            x != c
                        })
                    })
                    .flatten();
                    say!("    without the feature it is taken, and the stakes are others: {other:?}");
                    let (mut c, ok) = run(&base);
                    if ok {
                        let right = quietly(|| Chain::at(&base, 9)).unwrap();
                        let (x, y) = (c.bank.epoch_stakes(e).unwrap(), right.bank.epoch_stakes(e).unwrap());
                        say!(
                            "    in the loaded chain: sum right {}, identities right {}, voters right {}",
                            x.total_stake() == y.total_stake(),
                            x.node_id_to_vote_accounts() == y.node_id_to_vote_accounts(),
                            x.epoch_authorized_voters() == y.epoch_authorized_voters()
                        );
                        c.epochs(10..=11);
                        c.done()
                    }
                }
            })
        }
    }
    {
        let limit = 1000usize;
        for missing in [false, true] {
            chain!(format!("snapshot: loaded with a limit for its slots, an account missing {missing}"), {
                let (base, off) = (base.clone(), off.clone());
                move || {
                    let run = |s: &Setup| {
                        let mut c = Chain::at(s, 9);
                        let ok = c.reload(
                            s,
                            "a part of it",
                            How {
                                limit: Some(limit),
                                harm: Box::new(move |b| {
                                    if missing && s.on {
                                        gone(b, &pda(8))
                                    }
                                }),
                                ..How::default()
                            },
                        );
                        (c, ok)
                    };
                    say!("    without the feature it is taken: {:?}", quietly(|| run(&off).1));
                    let whole = quietly(|| {
                        Chain::at(&base, 9).harmed(&base, "all of it", |b| {
                            if missing {
                                gone(b, &pda(8))
                            }
                        })
                    });
                    say!("    without the limit the same is taken: {whole:?}");
                    sure("the chain had an account for each epoch", quietly(|| Chain::at(&base, 9)).unwrap().is_ours(&pda(8)));
                    let (c, ok) = run(&base);
                    if ok {
                        c.look()
                    }
                }
            })
        }
    }
    chain!("snapshot: of a chain that was set forward by hand", || {
        let run = |s: &Setup| {
            let mut c = Chain::at(s, 2);
            c.done();
            let b = Bank::warp_from_parent(c.bank.clone(), c.leader, 6 * 32);
            c.bank = c.forks.write().unwrap().insert(b).clone_without_scheduler();
            c.look();
            say!("    stakes known for 6: {:?}, for 7: {:?}", c.members(6), c.members(7));
            for _ in 0..6 {
                c.next()
            }
            say!("    the account of 6: {}, of 5: {}", c.money(&pda(6)), c.money(&pda(5)));
            let ok = c.reload(s, "set forward from 2 to 6", How::default());
            (c, ok)
        };
        let other = quietly(|| run(&off).1);
        sure("without the feature it is taken", other == Some(true));
        let (mut c, ok) = run(&base);
        if ok {
            c.epochs(7..=8);
            c.done()
        }
    });
    chain!("snapshot: reduced to what a few blocks need", || {
        let small = |b: &Bank| {
            b.squash();
            b.force_flush_accounts_cache();
            SnapshotMinimizer::minimize(b, b.slot(), dashmap::DashSet::from_iter([key("payer"), key("reserve")]), true)
        };
        let run = |s: &Setup| {
            let mut c = Chain::at(s, 9);
            store(&c.bank, &key("not needed"), &money(SOL).into());
            let ok = c.reload(s, "reduced", How { frozen: Box::new(small), ..How::default() });
            (c, ok)
        };
        let other = quietly(|| {
            let (c, ok) = run(&off);
            ok && c.money(&key("not needed")) == 0
        });
        sure("without the feature it is taken, and smaller", other == Some(true));
        let (mut c, ok) = run(&base);
        c.look();
        if ok {
            c.epochs(10..=11);
            c.done()
        }
    });
    chain!("snapshot: a second one on top of the first, with accounts closed between", || {
        let mut c = Chain::at(&base, 3);
        let ok = c.incremental(&base, "two snapshots", |c| {
            for e in 4..=10 {
                c.pass(e)
            }
        });
        sure("the account of 2 is gone, which the first one has", c.money(&pda(2)) == 0);
        if ok {
            c.epochs(11..=12);
            c.done()
        }
    });
    chain!("snapshot: while rewards are paid", || {
        let mut c = Chain::at(&base, 4);
        c.change("c", |s, _| earn(s, 4, 2 * PAID));
        c.pass(5);
        let active =
            |c: &Chain| c.bank.get_account(&solana_sdk_ids::sysvar::epoch_rewards::id()).is_some_and(|a| a.data().get(80) == Some(&1));
        sure("rewards are being paid in this block", active(&c));
        if c.reload(&base, "in the first block of the epoch", How { step: false, ..How::default() }) {
            c.look();
            c.epochs(6..=7);
            c.done()
        }
    });

    // --- epochs as long as on mainnet (432,000 slots), with a few blocks in each and 310 in the last one: a snapshot has a list of the 300 latest blocks, and all
    // of them must be in the slot history
    let long = Setup { epoch: 432_000, offset: 432_000, ..base.clone() };
    chain!("snapshot, long epochs: nothing wrong", {
        let long = long.clone();
        move || {
            let mut c = Chain::at(&long, 9);
            for _ in 0..310 {
                c.next()
            }
            sure("accounts of 2 to 9", (2..=9).all(|e| c.is_ours(&pda(e))) && c.money(&pda(1)) == 0);
            if c.harmed(&long, "nothing wrong", |_| ()) {
                c.epochs(10..=12);
                c.done()
            }
        }
    });
    for e in 2u64..=9 {
        chain!(format!("snapshot, long epochs: the account of {e} is missing in epoch 9"), {
            let long = long.clone();
            move || {
                let mut c = Chain::at(&long, 9);
                for _ in 0..310 {
                    c.next()
                }
                sure("it was published", c.is_ours(&pda(e)));
                c.plain(&long);
                if c.harmed(&long, "one is missing", |b| gone(b, &pda(e))) {
                    c.epochs(10..=10);
                    c.done()
                }
            }
        });
    }
    chain!("snapshot, long epochs: a skipped epoch has no account", {
        let long = long.clone();
        move || {
            let mut c = Chain::start(&long);
            for e in [1, 2, 3, 5, 6, 7, 8, 9] {
                c.next();
                c.pass(e)
            }
            for _ in 0..310 {
                c.next()
            }
            sure("none of 4", c.money(&pda(4)) == 0 && c.is_ours(&pda(3)));
            if c.harmed(&long, "nothing wrong", |_| ()) {
                c.epochs(10..=12);
                c.done()
            }
        }
    });

    // --- written last: places that no chain above reaches
    for (what, from, now, e, has) in [
        ("in epoch 0, for the epoch now", 0u64, 0u64, 0u64, false),
        ("in the activation epoch, for the epoch now", 4, 4, 4, false),
        ("in the activation epoch, for the next epoch", 4, 4, 5, true),
        ("one epoch after the activation, for the epoch before", 4, 5, 4, false),
    ] {
        chain!(format!("snapshot: a manifest without stakes {what}"), {
            let (base, off) = (base.clone(), off.clone());
            move || {
                let make = |on: bool| {
                    if from == 0 {
                        let s = if on { base.clone() } else { off.clone() };
                        let c = Chain::at(&s, now);
                        return (s, c);
                    }
                    let mut c = Chain::at(&off, from - 1);
                    if on {
                        ask(&c.bank, feature, None)
                    }
                    for x in from..=now {
                        c.next();
                        c.pass(x)
                    }
                    (off.clone(), c)
                };
                let (s, mut c) = make(true);
                sure("the feature is on", c.is_on());
                sure(
                    if has { "an account has these stakes" } else { "no account has these stakes" },
                    (e > 0 && c.is_ours(&pda(e - 1))) == has,
                );
                sure("the chain itself knows them", c.members(e) == Some(3));
                c.plain(&s);
                let run = |on: bool| {
                    let (s, mut c) = make(on);
                    let ok = c.reload(
                        &s,
                        "one entry less",
                        How { archive: Box::new(move |b, p| without_entry(b, p, e)), ..How::default() },
                    );
                    (c, ok)
                };
                let other = quietly(|| run(false).1);
                say!("    without the feature it is taken: {other:?}");
                let (mut c, ok) = run(true);
                if ok {
                    say!("    in the loaded chain: {:?} vote accounts for epoch {e}", c.members(e));
                    c.epochs(now + 1..=now + 2);
                    c.done()
                }
            }
        })
    }
    for (what, which) in [
        ("without one identity", 0),
        ("without any identity", 1),
        ("with an identity that lacks its vote account", 2),
    ] {
        for e in [9u64, 10] {
            chain!(format!("snapshot: a manifest {what}, epoch {e}"), {
                let (base, off) = (base.clone(), off.clone());
                move || {
                    let run = |s: &Setup| {
                        let mut c = Chain::at(s, 9);
                        let ok = c.reload(
                            s,
                            "other identities",
                            How {
                                archive: Box::new(move |b, p| {
                                    rewrite(p, b.slot(), |d| {
                                        let x = b.epoch_stakes(e).unwrap();
                                        let mut all = (**x.node_id_to_vote_accounts()).clone();
                                        let (whole, part) = (wincode::serialize(x).unwrap(), wincode::serialize(&all).unwrap());
                                        let from = find(d, &whole) + find(&whole, &part);
                                        let k = key("node b");
                                        match which {
                                            0 => {
                                                all.remove(&k).unwrap();
                                            }
                                            1 => all.clear(),
                                            _ => all.get_mut(&k).unwrap().vote_accounts.clear(),
                                        }
                                        d.splice(from..from + part.len(), wincode::serialize(&all).unwrap());
                                    })
                                }),
                                ..How::default()
                            },
                        );
                        (c, ok)
                    };
                    {
                        let mut c = Chain::at(&base, 9);
                        sure(
                            "the chain itself has three identities",
                            c.bank.epoch_stakes(e).unwrap().node_id_to_vote_accounts().len() == 3,
                        );
                        c.plain(&base)
                    }
                    let other = quietly(|| run(&off).1);
                    say!("    without the feature it is taken: {other:?}");
                    let (mut c, ok) = run(&base);
                    if ok {
                        say!(
                            "    in the loaded chain: {} identities, stake of b's {:?}",
                            c.bank.epoch_stakes(e).unwrap().node_id_to_vote_accounts().len(),
                            c.bank.epoch_stakes(e).unwrap().node_id_to_stake(&key("node b"))
                        );
                        c.epochs(10..=11);
                        c.done()
                    }
                }
            })
        }
    }
    for (what, lamports) in [("with too little money", 5u64), ("with more money than needed", 3 * SOL)] {
        chain!(format!("before: the right account is there already, {what}"), {
            let base = base.clone();
            move || {
                let real = quietly(|| Chain::at(&base, 3).bank.get_account(&pda(3)).unwrap()).unwrap();
                let mut c = Chain::start(&Setup { start: vec![(pda(3), ours(lamports, real.data().to_vec()))], ..base.clone() });
                c.epochs(1..=2);
                sure("it is there before the boundary", c.money(&pda(3)) == lamports && c.is_ours(&pda(3)));
                c.epoch(3);
                sure(
                    "what is published has the same data",
                    c.bank.get_account(&pda(3)).is_some_and(|a| a.data() == real.data()),
                );
                c.next();
                c.epochs(4..=4);
                c.epoch(11);
                c.done()
            }
        })
    }
    chain!("commission to two addresses: one published and one closed at this boundary", || {
        let run = |x: Pubkey, y: Pubkey| {
            let mut c = Chain::at(&base, 9);
            for (v, to) in [("a", x), ("b", y)] {
                c.change(v, |s, _| {
                    s.inflation_rewards_collector = to;
                    earn(s, 9, PAID)
                })
            }
            c.next();
            c.epoch(10);
            c
        };
        let twin = quietly(|| {
            let c = run(key("plain"), key("another"));
            (c.money(&key("plain")), c.money(&key("another")))
        });
        sure("the same commissions get to ordinary collectors", twin == Some((PAID, PAID)));
        let mut c = run(pda(10), pda(2));
        c.place("the one that was published", &pda(10));
        c.place("the one that was closed", &pda(2));
        c.next();
        c.epochs(11..=12);
        c.place("the closed one in the end", &pda(2));
        c.done()
    });
    chain!("transactions: money for every kind of address in the first block", || {
        let mut c = Chain::at(&base, 9);
        c.next();
        c.pass(10);
        for round in 0..2 {
            for (what, k) in [
                ("just published", pda(10)),
                ("just closed", pda(2)),
                ("retained", pda(7)),
                ("to be published", pda(11)),
                ("closed long ago", pda(0)),
                ("the owner", id(OWNER)),
            ] {
                let before = c.money(&k);
                let went = c.send(&k, SOL);
                c.place(what, &k);
                sure(&format!("the transfer got there, {what}"), went && c.money(&k) == before + SOL)
            }
            c.look();
            if round == 0 {
                c.next()
            }
        }
        c.next();
        c.epochs(11..=12);
        c.place("closed in 10, paid and left alone", &pda(2));
        c.done()
    });

    for (what, now, lost) in [
        ("nothing wrong", 9u64, None),
        ("nothing wrong, one epoch after a gap", 6, None),
        ("the first time without the oldest stakes", 9, Some(6u64)),
    ] {
        chain!(format!("snapshot: saved and loaded four times in a row, {what}"), {
            let base = base.clone();
            move || {
                let mut c = if now == 6 { gap(true, &[1, 2, 5, 6]).1 } else { Chain::at(&base, now) };
                let mut ok = true;
                for round in 1..=4 {
                    ok = ok
                        && match lost {
                            Some(e) if round == 1 => c.reload(
                                &base,
                                "one entry less",
                                How { archive: Box::new(move |b, p| without_entry(b, p, e)), ..How::default() },
                            ),
                            _ => c.harmed(&base, "nothing wrong", |_| ()),
                        };
                    say!("    round {round}: {ok}");
                    if round == 2 && ok {
                        c.next();
                        c.epoch(now + 1)
                    }
                }
                if lost.is_none() {
                    sure("loaded all four times", ok)
                }
                if ok {
                    c.epochs(now + 2..=now + 3);
                    c.done()
                }
            }
        })
    }
    chain!("snapshot: a loaded chain and one that never was loaded", || {
        let run = |loaded: bool| {
            let mut c = Chain::at(&base, 9);
            if loaded {
                let ok = c.harmed(&base, "nothing wrong", |_| ());
                sure("it is taken", ok)
            } else {
                c.next();
                c.done()
            }
            c.epoch(10);
            c.next();
            c.pass(17);
            c.done();
            (
                c.bank.hash(),
                c.bank.epoch_stakes_map().keys().copied().collect::<std::collections::BTreeSet<u64>>(),
            )
        };
        let (x, y) = (run(true), run(false));
        sure("the same hash eight epochs later", x.0 == y.0);
        say!("    stakes in memory: {:?} and {:?}", x.1, y.1)
    });

    let only = std::env::args().nth(1);
    if only.as_deref() == Some("list") {
        return all.iter().for_each(|(n, _)| println!("{n}"));
    }
    for (name, f) in &all {
        if only.as_ref().is_some_and(|o| o != name) {
            continue;
        }
        println!("chain: {name}");
        eprintln!("chain: {name}");
        if let Err(e) = catch_unwind(AssertUnwindSafe(f)) {
            println!("  refused");
            eprintln!("  stopped: {:?}", text(&e))
        }
    }
}
