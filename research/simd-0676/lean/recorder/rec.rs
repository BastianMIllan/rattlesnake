// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! Writes down what an engine did with the accounts of SIMD-0676: raw bytes, balances, owners, the sum of all money, and the inputs that the rules name.
//! It never says what is right; `Judge.lean` does. The format is the one that `Format.lean` reads. Every step is in the file before the next one begins, so
//! that a recording ends where the engine ended, and only a recording whose test program came to its end has the line `end`.
//! Three things that are not the same have three words: `refused` (the engine's loader refused the file or stopped), `unsaved` (the engine did not manage to write
//! the file) and `broken` (the recorder or the test program failed between the two; such a recording is worth nothing).
use {
    solana_account::{AccountSharedData, ReadableAccount}, solana_pubkey::Pubkey, solana_runtime::{bank::Bank, epoch_stakes::{DeserializableVersionedEpochStakes, VersionedEpochStakes}},
    solana_vote_interface::state::VoteStateV4,
    std::{collections::{BTreeMap, BTreeSet, HashMap}, fmt::Write as _, io::{Read, Write as _}, panic::{catch_unwind, resume_unwind, AssertUnwindSafe}, path::Path, str::FromStr, sync::{atomic::{AtomicU8, Ordering}, Arc, LazyLock, Mutex, Weak}},
};
fn id(s: &str) -> Pubkey { Pubkey::from_str(s.trim()).unwrap() }
fn owner() -> Pubkey { id("EpochStakes11111111111111111111111111111111") }
fn rent() -> Pubkey { solana_sdk_ids::sysvar::rent::id() }
/// the addresses of `epoch_stakes(e)`; no chain of the tests comes near epoch 200
static ADDRESSES: LazyLock<HashMap<Pubkey, u64>> = LazyLock::new(|| (0..200u64).map(|e| (Pubkey::find_program_address(&[b"epoch_stakes", &e.to_le_bytes()], &owner()).0, e)).collect());
static NAME: Mutex<String> = Mutex::new(String::new());
static FILES: Mutex<usize> = Mutex::new(0);
static OPEN: Mutex<Vec<(usize, Weak<Mutex<Log>>)>> = Mutex::new(Vec::new());
/// What the test program is doing while it saves and loads: the engine saves, we read or change the file, the engine loads
static STAGE: AtomicU8 = AtomicU8::new(0);
pub const SAVING: u8 = 0;
pub const OURS: u8 = 1;
pub const LOADING: u8 = 2;
pub fn stage(s: u8) { STAGE.store(s, Ordering::Relaxed) }
pub fn name(n: &str) { *NAME.lock().unwrap() = n.into() }

fn hex(b: &[u8]) -> String { if b.is_empty() { return "-".into() } b.iter().fold(String::with_capacity(2 * b.len()), |mut s, x| { write!(s, "{x:02x}").unwrap(); s }) }
fn number(b: &[u8], at: usize) -> u64 { u64::from_le_bytes(b[at..at + 8].try_into().unwrap()) }
/// lamports per byte, from the bytes of the chain's own account about rent: the price of a byte and year, times the years
fn rate(d: &[u8]) -> u64 { let (price, years) = (number(d, 0), f64::from_le_bytes(d[8..16].try_into().unwrap())); let r = price as f64 * years; assert!(r.fract() == 0.0 && r < 1e15, "RECORDER: the price of rent is no whole number"); r as u64 }

type Set = Vec<(u64, VersionedEpochStakes)>;
fn sets(b: &Bank) -> Vec<(u64, &VersionedEpochStakes)> { let mut v: Vec<_> = b.epoch_stakes_map().iter().map(|(e, s)| (*e, s)).collect(); v.sort_by_key(|x| x.0); v }
fn refs(s: &Set) -> Vec<(u64, &VersionedEpochStakes)> { s.iter().map(|(e, s)| (*e, s)).collect() }
/// What a set of stakes has besides vote accounts' data, sums, identities and authorized voters: its epoch, the stake history, and all else about the vote
/// accounts (balance, owner, flag, rent epoch). Read from the bytes that the engine itself writes into a manifest.
fn more(s: &VersionedEpochStakes) -> Option<Vec<u8>> {
    let d = wincode::serialize(s).ok()?; let mut at = 4usize; let mut take = |n: usize| -> Option<&[u8]> { let x = d.get(at..at.checked_add(n)?)?; at += n; Some(x) }; let n64 = |b: &[u8]| u64::from_le_bytes(b.try_into().unwrap()) as usize;
    let mut all = BTreeMap::new();
    for _ in 0..n64(take(8)?) { let k = take(32)?.to_vec(); take(8)?; let l = take(8)?.to_vec(); let n = n64(take(8)?); take(n)?; all.insert(k, [&l[..], take(32 + 1 + 8)?].concat()); }
    if n64(take(8)?) != 0 { return None } take(8)?; let epoch = take(8)?.to_vec(); let n = n64(take(8)?); let history = take(n.checked_mul(32)?)?.to_vec();
    // here the sum has to come, otherwise this is another layout
    if n64(take(8)?) as u64 != s.total_stake() { return None }
    Some([epoch, history, all.into_values().flatten().collect()].concat())
}

#[derive(Default)]
struct Log { file: Option<std::fs::File>, text: String, blobs: HashMap<Vec<u8>, usize>, stakes: HashMap<String, usize>, last: String, others: HashMap<Pubkey, u64>, payees: BTreeSet<Pubkey>, fees: Option<u64>, stopped: bool, busy: bool }
impl Drop for Log { fn drop(&mut self) { if self.file.is_some() && !self.busy && (self.stopped || !std::thread::panicking()) { self.put("end\n") } } }
impl Log {
    fn open(&mut self, kind: &str) {
        let mut n = FILES.lock().unwrap(); let Ok(dir) = std::env::var("REC") else { return };
        let mut f = std::fs::File::create(format!("{dir}{n}.txt")).unwrap(); *n += 1; write!(f, "chain {}{kind}\n{}", NAME.lock().unwrap(), self.text).unwrap(); self.file = Some(f);
    }
    fn put(&mut self, s: &str) { if let Some(f) = &mut self.file { f.write_all(s.as_bytes()).unwrap() } self.text.push_str(s) }
    /// long byte strings are written once, and then named by their number
    fn blob(&mut self, b: &[u8]) -> String {
        if b.is_empty() { return "-".into() } let n = self.blobs.len();
        if let Some(i) = self.blobs.get(b) { return format!("#{i}") } self.put(&format!("b {}\n", hex(b))); self.blobs.insert(b.to_vec(), n); format!("#{n}")
    }
    fn account(&mut self, a: &impl ReadableAccount) -> String {
        let whose = if *a.owner() == owner() { "ours" } else if *a.owner() == solana_sdk_ids::system_program::id() { "system" } else { "other" };
        format!("{} {whose} {} {}", a.lamports(), if a.executable() { "yes" } else { "no" }, self.blob(a.data()))
    }
    /// From all accounts that exist, each one with its newest state; `features` are SIMD-0676, SIMD-0326 and SIMD-0357, read from their accounts. Also by how
    /// much the other accounts fell since the last time, added up; and for each payee whose balance changed, what it gained and lost. Payees are all vote
    /// accounts, their identities, and every address that was ever seen as a collector in one of them, so also each one in a set of stakes or a published account.
    /// (With more than 100 vote accounts only those, and what belongs to them, that ever had a collector other than the vote account itself and its identity.)
    fn accounts(&mut self, capitalization: u64, all: &[(Pubkey, AccountSharedData)], features: [String; 3], rate: u64) -> (String, u128, String) {
        let (mut epochs, mut elsewhere, mut own, mut rest, mut others) = (BTreeMap::new(), BTreeMap::new(), None, 0u128, HashMap::new());
        for (k, a) in all { if let Some(e) = ADDRESSES.get(k) { epochs.insert(*e, a); } else if *k == owner() { own = Some(a) } else if *a.owner() == owner() { elsewhere.insert(*k, a); } else { rest += a.lamports() as u128; others.insert(*k, a.lamports()); } }
        let fell = self.others.iter().map(|(k, l)| l.saturating_sub(others.get(k).copied().unwrap_or(0)) as u128).sum(); let mut moved = vec![];
        // of a vote account: its address, its identity (byte 4), its collectors for inflation (68) and for block revenue (100)
        let of: Vec<(Pubkey, [Pubkey; 3])> = all.iter().filter(|x| { let d = x.1.data(); *x.1.owner() == solana_sdk_ids::vote::id() && d.len() >= 132 && d[..4] == [3, 0, 0, 0] }).map(|(k, a)| (*k, [4, 68, 100].map(|at| Pubkey::try_from(&a.data()[at..at + 32]).unwrap()))).collect();
        for (k, [node, inflation, block]) in &of { if of.len() <= 100 || inflation != k || block != node { self.payees.extend([*k, *node, *inflation, *block]) } }
        for k in &self.payees { let (x, y) = (self.others.get(k).copied().unwrap_or(0), others.get(k).copied().unwrap_or(0)); if x != y { moved.push(format!(" {} {} {}", hex(k.as_ref()), y.saturating_sub(x), x.saturating_sub(y))) } }
        let moved = format!("{}{}", moved.len(), moved.concat()); self.others = others; let active = all.iter().find(|x| x.0 == solana_sdk_ids::sysvar::epoch_rewards::id() && x.1.lamports() > 0).is_some_and(|x| { assert_eq!(x.1.data().len(), 81, "RECORDER: the account about the rewards has another layout"); x.1.data()[80] != 0 });
        let mut s = format!("state {capitalization} {rest} {} {} {} {rate} {}", features[0], features[1], features[2], if active { "yes" } else { "no" });
        match own { None => s += " 0", Some(a) => { let t = self.account(a); write!(s, " 1 {t}").unwrap() } }
        write!(s, " {}", epochs.len()).unwrap(); for (e, a) in epochs { let t = self.account(a); write!(s, " {e} {t}").unwrap() }
        write!(s, " {}", elsewhere.len()).unwrap(); for (k, a) in elsewhere { let t = self.account(a); write!(s, " {} {t}", hex(k.as_ref())).unwrap() } (s, fell, moved)
    }
    fn state(&mut self, bank: &Bank) -> (String, u128, String) {
        self.busy = true; // if the recorder itself stops here, the recording gets no `end`
        // an account without money counts as gone, unless something else is left of it at an address that the rules are about
        let left = |k: &Pubkey, a: &AccountSharedData| (ADDRESSES.contains_key(k) || *k == owner() || *a.owner() == owner()) && (!a.data().is_empty() || *a.owner() != Pubkey::default() || a.executable());
        let mut all = vec![]; bank.scan_all_accounts(|x| if let Some((k, a, _)) = x { if a.lamports() > 0 || left(k, &a) { all.push((*k, a)) } }).unwrap();
        // the scan and the engine's own reading of an account have to agree, otherwise the recording is worth nothing
        for (k, a) in &all { if a.lamports() > 0 && ADDRESSES.contains_key(k) { assert!(bank.get_account(k).is_some_and(|b| b.lamports() == a.lamports() && b.data() == a.data() && b.owner() == a.owner()), "RECORDER: two states of one account") } }
        for (k, e) in ADDRESSES.iter() { assert_eq!(bank.get_account(k).is_some_and(|a| a.lamports() > 0), all.iter().any(|x| x.0 == *k && x.1.lamports() > 0), "RECORDER: epoch {e} is not in the scan") }
        let f = features().map(|k| feature(bank.get_account(&k).as_ref())); let r = rate(bank.get_account(&rent()).expect("RECORDER: no account about rent").data());
        for n in [0u64, 32, 280, 496_032] { let x = bank.get_minimum_balance_for_rent_exemption(n as usize); if x != ((128 + n) * r).max(1) { eprintln!("RECORDER: the engine asks for {x} lamports for {n} bytes, and the account about rent says {r} for a byte") } }
        let r = self.accounts(bank.capitalization(), &all, f, r); self.busy = false; r
    }
    fn voters(&mut self, v: BTreeMap<Pubkey, (u64, Vec<u8>)>) -> String { let mut s = v.len().to_string(); for (k, (stake, d)) in v { let t = self.blob(&d); write!(s, " {} {stake} {t}", hex(k.as_ref())).unwrap() } s }
    /// Each set of stakes is a line of its own, written once; here are their numbers. `ranks`: ask the engine for its signer indices as well (a manifest has none).
    fn stakes(&mut self, all: &[(u64, &VersionedEpochStakes)], ranks: bool) -> String {
        let mut s = all.len().to_string();
        for (e, x) in all {
            let v = self.voters(x.stakes().vote_accounts().as_ref().iter().map(|(k, (stake, a))| (*k, (*stake, a.account().data().to_vec()))).collect());
            let nodes: BTreeMap<_, _> = x.node_id_to_vote_accounts().iter().collect(); let mut who: Vec<[u8; 64]> = x.epoch_authorized_voters().iter().map(|(k, v)| [k.to_bytes(), v.to_bytes()].concat().try_into().unwrap()).collect(); who.sort(); let who = self.blob(&who.concat());
            let more = more(x).unwrap_or_else(|| { eprintln!("RECORDER: the stakes of epoch {e} have another layout"); vec![] }); let more = self.blob(&more);
            let mut t = format!("s {} {who} {more} {v} {}", x.total_stake(), nodes.len());
            for (k, n) in nodes { let mut own = n.vote_accounts.clone(); own.sort(); write!(t, " {} {} {}", hex(k.as_ref()), n.total_stake, own.len()).unwrap(); for v in own { write!(t, " {}", hex(v.as_ref())).unwrap() } }
            // the engine stops here if nobody may sign; then it has no index for anybody
            let map: BTreeMap<Pubkey, u16> = if ranks { catch_unwind(AssertUnwindSafe(|| x.bls_pubkey_to_rank_map().iter().map(|(r, y)| (y.vote_account_pubkey, r)).collect())).unwrap_or_default() } else { BTreeMap::new() };
            write!(t, " {}", map.len()).unwrap(); for (k, r) in map { write!(t, " {} {r}", hex(k.as_ref())).unwrap() }
            let n = self.stakes.len(); let n = if let Some(i) = self.stakes.get(&t) { *i } else { self.put(&format!("{t}\n")); self.stakes.insert(t, n); n }; write!(s, " {e} ${n}").unwrap();
        } s
    }
}
fn features() -> [Pubkey; 3] { [id(include_str!("key.in")), agave_feature_set::alpenglow::id(), agave_feature_set::validator_admission_ticket::id()] }
fn feature(a: Option<&AccountSharedData>) -> String { match a.and_then(solana_feature_gate_interface::state::from_account) { None => "absent".into(), Some(f) => f.activated_at.map_or("asked".into(), |s| s.to_string()) } }
/// "a nonidentity point in the BLS12-381 prime-order subgroup G1"
fn good(k: &[u8; 48]) -> bool { k[0] & 0x40 == 0 && solana_bls_signatures::pubkey::PubkeyAffine::try_from(solana_bls_signatures::PubkeyCompressed(*k)).is_ok() }
fn goods(all: impl Iterator<Item = [u8; 48]>) -> String { let s: BTreeSet<[u8; 48]> = all.filter(good).collect(); let mut t = s.len().to_string(); for k in s { write!(t, " {}", hex(&k)).unwrap() } t }
fn bls(k: &Pubkey, d: &[u8]) -> Option<[u8; 48]> { VoteStateV4::deserialize(d, k).ok()?.bls_pubkey_compressed }

#[derive(Clone)]
pub struct Rec(Arc<Mutex<Log>>);
impl Rec {
    /// the genesis block
    pub fn start(g: &solana_genesis_config::GenesisConfig, compare: bool, make: impl FnOnce() -> Bank) -> (Bank, Self) {
        let mut log = Log::default(); log.open(if compare { " [to compare with]" } else { "" }); let s = &g.epoch_schedule; log.put(&format!("schedule {} {} {}\n", s.slots_per_epoch, s.leader_schedule_slot_offset, s.first_normal_epoch));
        let all: Vec<(Pubkey, AccountSharedData)> = g.accounts.iter().filter(|x| x.1.lamports > 0).map(|(k, a)| (*k, a.clone().into())).collect(); let find = |k: &Pubkey| all.iter().find(|x| x.0 == *k).map(|x| &x.1);
        let (s, _, _) = log.accounts(all.iter().map(|x| x.1.lamports()).sum(), &all, features().map(|k| feature(find(&k))), rate(&wincode::serialize(&g.rent).unwrap())); log.put(&format!("{s}\n")); let r = Self(Arc::new(Mutex::new(log)));
        match catch_unwind(AssertUnwindSafe(make)) {
            Ok(b) => { r.boundary(0, 0, false, |k| find(k).map(|a| a.data().to_vec()), Some(&b)); (b, r) }
            Err(e) => { r.boundary(0, 0, false, |_| None, None); resume_unwind(e) }
        }
    }
    /// this recording goes on with this block: changes by the test program to it belong here
    pub fn at(&self, bank: &Bank) { let p = bank as *const Bank as usize; let mut o = OPEN.lock().unwrap(); o.retain(|x| x.0 != p && x.1.strong_count() > 0 && !x.1.ptr_eq(&Arc::downgrade(&self.0))); o.push((p, Arc::downgrade(&self.0))) }
    fn of(bank: &Bank) -> Option<Self> { let p = bank as *const Bank as usize; OPEN.lock().unwrap().iter().find(|x| x.0 == p).and_then(|x| x.1.upgrade()).map(Self) }
    fn boundary(&self, slot: u64, epoch: u64, forced: bool, before: impl Fn(&Pubkey) -> Option<Vec<u8>>, after: Option<&Bank>) {
        let mut log = self.0.lock().unwrap();
        let Some(b) = after else { log.stopped = true; return log.put(&format!("boundary {slot} {epoch} no no 0 0 0 0 0 0 stopped\n")) };
        // without such a set the list is empty, and the list of all sets shows that there is none
        let set: BTreeMap<Pubkey, (u64, Vec<u8>)> = b.epoch_stakes(epoch + 1).map(|s| s.stakes().vote_accounts().as_ref().iter().map(|(k, (stake, _))| (*k, (*stake, before(k).unwrap_or_default()))).collect()).unwrap_or_default();
        let good = goods(set.iter().filter_map(|(k, x)| bls(k, &x.1))); let keys = b.get_reserved_account_keys(); let reserved = keys.contains(&owner()) || ADDRESSES.keys().any(|k| keys.contains(k));
        let (mut paid, mut own) = (BTreeMap::new(), 0); for (k, r) in b.rewards.read().unwrap().iter() { let l = r.lamports.max(0) as u64; if let (Some(e), true) = (ADDRESSES.get(k), l > 0) { *paid.entry(*e).or_insert(0) += l } if *k == owner() { own += l } }
        let (v, m, (s, _, moved)) = (log.voters(set), log.stakes(&sets(b), true), log.state(b)); let p = paid.iter().fold(paid.len().to_string(), |t, (e, l)| format!("{t} {e} {l}"));
        let yes = |b: bool| if b { "yes" } else { "no" }; log.put(&format!("boundary {slot} {epoch} {} {} {own} {p} {v} {good} {m} {moved} after {s}\n", yes(reserved), yes(forced))); log.last = s;
    }
    /// What the accounts are now; nothing but transactions, fees and the like may have changed them since the last step. Also which fees of this block the engine
    /// says that it paid to an address of the rules, once for each block: they are paid when it is complete.
    pub fn within(&self, bank: &Bank) {
        let mut log = self.0.lock().unwrap(); if log.stopped { return } let (s, fell, moved) = log.state(bank); let mut fees = BTreeMap::new();
        if bank.is_frozen() && log.fees != Some(bank.slot()) { log.fees = Some(bank.slot()); for (k, r) in bank.rewards.read().unwrap().iter() { if let (Some(e), "Fee", true) = (ADDRESSES.get(k), format!("{:?}", r.reward_type).as_str(), r.lamports > 0) { *fees.entry(*e).or_insert(0) += r.lamports as u64 } } }
        if s != log.last || moved != "0" || !fees.is_empty() { let f = fees.iter().fold(fees.len().to_string(), |t, (e, l)| format!("{t} {e} {l}")); log.put(&format!("within {fell} {f} {moved} after {s}\n")); log.last = s }
    }
    /// the test program changed something itself
    pub fn hand(&self, bank: &Bank, published: Option<Vec<u64>>) {
        let mut log = self.0.lock().unwrap(); let (s, _, _) = log.state(bank); if s == log.last && published.is_none() { return }
        let p = published.map_or("0".into(), |l| l.iter().fold(format!("1 {}", l.len()), |t, e| format!("{t} {e}"))); log.put(&format!("hand {p} {s}\n")); log.last = s
    }
    /// the engine's own tool cut the chain down to a few accounts
    pub fn reduced(&self, bank: &Bank) { let mut log = self.0.lock().unwrap(); if log.stopped { return } let (s, _, _) = log.state(bank); if s != log.last { log.put(&format!("reduced {s}\n")); log.last = s } }
    /// a transaction that transfers money; only one to an address of the rules is written down
    pub fn transfer<T>(&self, bank: &Bank, to: &Pubkey, lamports: u64, f: impl FnOnce() -> T) -> T {
        let place = match ADDRESSES.get(to) { Some(e) => e.to_string(), None if *to == owner() => "owner".into(), None => return f() };
        self.within(bank); let has = || bank.get_account(to).map_or(0, |a| a.lamports()); let before = has(); let r = f();
        self.0.lock().unwrap().put(&format!("transfer {place} {lamports} {}\n", if has() == before + lamports { "yes" } else { "no" })); r
    }
    /// something that the engine does inside of a block; if it stops there, that is a step
    pub fn inside<T>(&self, f: impl FnOnce() -> T) -> T { catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|e| { { let mut log = self.0.lock().unwrap(); if !log.stopped { log.stopped = true; log.put("within 0 0 0 stopped\n") } } resume_unwind(e) }) }
    /// the next block
    pub fn child(&self, parent: &Arc<Bank>, slot: u64, make: impl FnOnce() -> Arc<Bank>) -> Arc<Bank> { self.next(parent, slot, false, make) }
    /// the same with the engine's own tool that sets a chain forward by hand
    pub fn forced(&self, parent: &Arc<Bank>, slot: u64, make: impl FnOnce() -> Arc<Bank>) -> Arc<Bank> { self.next(parent, slot, true, make) }
    fn next(&self, parent: &Arc<Bank>, slot: u64, forced: bool, make: impl FnOnce() -> Arc<Bank>) -> Arc<Bank> {
        self.within(parent); let epoch = parent.epoch_schedule().get_epoch(slot);
        if epoch == parent.epoch() { let b = self.inside(make); self.within(&b); self.at(&b); return b }
        match catch_unwind(AssertUnwindSafe(make)) {
            Ok(b) => { assert_eq!((b.slot(), b.epoch()), (slot, epoch)); self.boundary(slot, epoch, forced, |k| parent.get_account(k).map(|a| a.data().to_vec()), Some(&b)); self.at(&b); b }
            Err(e) => { self.boundary(slot, epoch, forced, |_| None, None); resume_unwind(e) }
        }
    }
    /// a second chain with the same past
    pub fn fork(&self) -> Self { let l = self.0.lock().unwrap(); let mut n = Log { file: None, text: l.text.clone(), blobs: l.blobs.clone(), stakes: l.stakes.clone(), last: l.last.clone(), others: l.others.clone(), payees: l.payees.clone(), fees: l.fees, stopped: l.stopped, busy: l.busy }; n.open(" [the other fork]"); Self(Arc::new(Mutex::new(n))) }
    /// `saved` was written to this file, and loaded again or refused (or one of the two never happened, see `stage`); `partly`: with a limit for the slots whose accounts are read
    pub fn load(&self, saved: &Bank, file: Option<File>, partly: bool, loaded: Option<&Bank>) {
        let mut log = self.0.lock().unwrap(); if log.stopped { return } let had = sets(saved);
        if loaded.is_none() { match STAGE.load(Ordering::Relaxed) { LOADING => (), SAVING => return log.put(&format!("unsaved {}\n", saved.slot())), _ => { eprintln!("RECORDER: reading or changing the saved file failed"); return log.put(&format!("broken {}\n", saved.slot())) } } }
        let file = file.expect("RECORDER: a file was loaded, and its manifest was not read");
        let mut keys = vec![]; for k in ADDRESSES.keys() { if let Some(a) = saved.get_account(k).filter(|a| *a.owner() == owner()) { let d = a.data(); if d.len() > 32 { keys.extend(d[32..].chunks_exact(248).map(|x| <[u8; 48]>::try_from(&x[96..144]).unwrap())) } } }
        for (_, s) in &file.manifest { keys.extend(s.stakes().vote_accounts().as_ref().iter().filter_map(|(k, (_, a))| bls(k, a.account().data()))) }
        let (m, h, good) = (log.stakes(&refs(&file.manifest), false), log.stakes(&had, true), goods(keys.into_iter())); let left = file.left.iter().fold(file.left.len().to_string(), |t, e| format!("{t} {e}"));
        let end = match loaded { None => "refused".into(), Some(b) => { let (s, _, _) = log.state(b); let x = log.stakes(&sets(b), true); log.last = s.clone(); format!("taken {s} {x}") } };
        log.put(&format!("load {} {} {left} {m} {h} {good} {end}\n", saved.slot(), if partly { "yes" } else { "no" }));
    }
}
/// The test program puts an account there. If that is one that the rules are about, it is a step of its own.
pub fn store(bank: &Bank, k: &Pubkey, a: &AccountSharedData, f: impl FnOnce()) {
    let about = ADDRESSES.contains_key(k) || *k == owner() || *a.owner() == owner() || features().contains(k) || *k == rent() || bank.get_account(k).is_some_and(|a| *a.owner() == owner()); let r = if about { Rec::of(bank) } else { None };
    if about && r.is_none() { eprintln!("RECORDER: a change by hand in a block that belongs to no recording") }
    if let Some(r) = &r { r.within(bank) } f(); if let Some(r) = &r { r.hand(bank, None) }
}
/// The test program says itself which epochs count as published.
pub fn published(bank: &Bank, epochs: Vec<u64>) { if let Some(r) = Rec::of(bank) { r.hand(bank, Some(epochs)) } }

fn raw(archive: &Path, slot: u64) -> Vec<u8> {
    let all = zstd::stream::decode_all(std::fs::File::open(archive).unwrap()).unwrap();
    for e in tar::Archive::new(&all[..]).entries().unwrap() { let mut e = e.unwrap(); if e.path().unwrap().ends_with(format!("snapshots/{slot}/{slot}")) { let mut d = vec![]; e.read_to_end(&mut d).unwrap(); return d } }
    panic!("RECORDER: no manifest in the archive")
}
/// The stakes in a manifest, and the epochs whose stakes the engine had and did not write there
pub struct File { manifest: Set, left: Vec<u64> }
/// Where the list of stakes begins in the manifest of this block: 16 bytes before the first one, whose bytes are searched for. And what is not in it.
pub struct Spot { first: Option<usize>, left: Vec<u64> }
pub fn place(bank: &Bank, archive: &Path) -> Spot {
    let d = raw(archive, bank.slot()); let find = |b: &[u8]| d.windows(b.len()).position(|w| w == b); let (mut first, mut left) = (None::<usize>, vec![]);
    for (e, s) in sets(bank) { match find(&wincode::serialize(s).unwrap()) { None => left.push(e), Some(x) => first = Some(first.map_or(x, |f| f.min(x))) } }
    if !left.is_empty() { eprintln!("RECORDER: the stakes in memory for the epochs {left:?} are not in the manifest") } Spot { first: first.map(|x| x - 16), left }
}
/// the stakes in the manifest, as the file has them now
pub fn manifest(bank: &Bank, archive: &Path, at: Spot) -> Option<File> {
    let d = raw(archive, bank.slot()); let mut all = vec![];
    if let Some(first) = at.first { let mut rest = &d[first + 8..]; for _ in 0..number(&d, first) { let e = number(rest, 0); rest = &rest[8..]; let s: DeserializableVersionedEpochStakes = wincode::deserialize_from(&mut rest).expect("RECORDER: stakes in the manifest"); all.push((e, s.into())) } }
    all.sort_by_key(|x: &(u64, VersionedEpochStakes)| x.0); Some(File { manifest: all, left: at.left })
}
