// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! The judge compares the result of every transaction with the one that the chain recorded: error, fee, balance of the payer, compute units, log,
//! inner instructions, return data and the addresses from lookup tables. It works on threads (and cores) of its own, so it costs the replay only
//! the handing over. The long fields are compared by the first 8 bytes of their SHA-256; `receipts.bin` holds these for every transaction.

use {
    crate::{
        engine::{ReplayTransaction, fetch},
        window::{RECEIPT, Window},
    },
    crossbeam_channel::{Receiver, Sender, bounded},
    sha2::{Digest, Sha256},
    solana_pubkey::Pubkey,
    solana_svm::transaction_commit_result::TransactionCommitResult,
    solana_transaction_error::TransactionError,
    std::{
        ops::Range,
        sync::{
            Arc, Mutex,
            atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering::Relaxed},
        },
        thread::JoinHandle,
    },
};

/// What an engine hands over for each transaction.
pub struct Receipt {
    slot: u64,
    index: usize,
    result: TransactionCommitResult,
    /// addresses from lookup tables: writable ones, readonly ones
    loaded: [Vec<Pubkey>; 2],
}

impl Receipt {
    pub fn new(slot: u64, index: usize, result: TransactionCommitResult, tx: &ReplayTransaction) -> Self {
        let loaded = tx.loaded_addresses_view().map(|l| [l.writable.to_vec(), l.readonly.to_vec()]).unwrap_or_default();
        Self { slot, index, result, loaded }
    }
}

/// Where the engines put the receipts.
#[derive(Clone, Debug)]
pub struct Sink {
    send: Sender<Receipt>,
    /// logs, inner instructions and return data are recorded and compared
    pub everything: bool,
    /// how often an engine had to wait because the judge was behind
    waits: Arc<AtomicU64>,
}

impl std::fmt::Debug for Receipt {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "receipt {} of slot {}", self.index, self.slot)
    }
}

impl Sink {
    pub fn give(&self, receipt: Receipt) {
        #[cfg(feature = "refuse")]
        if crate::refuse::ignores(receipt.slot) {
            return;
        }
        if let Err(crossbeam_channel::TrySendError::Full(receipt)) = self.send.try_send(receipt) {
            self.waits.fetch_add(1, Relaxed);
            let _ = self.send.send(receipt);
        }
    }
    pub fn waiting(&self) -> usize {
        self.send.len()
    }
}

/// A field of a receipt: its name and its place in receipts.bin. They are compared in this order.
pub const FIELDS: [(&str, Range<usize>); 8] =
    [("error", 0..16), ("fee", 16..24), ("units", 32..36), ("payer", 24..32), ("log", 40..48), ("inner", 48..56), ("return", 56..64), ("addresses", 64..72)];
/// These three only exist when they were recorded during the execution.
const LOG: usize = 4;
const INNER: usize = 5;
const RETURN: usize = 6;
/// Bits of the flags (bytes 36 to 40): the chain has no log, no inner instructions of this transaction.
const NO_LOG: u8 = 2;
const NO_INNER: u8 = 4;

pub fn field(name: &str) -> Option<usize> {
    FIELDS.iter().position(|f| f.0 == name)
}

struct Sha(Sha256);
impl Sha {
    fn number(&mut self, n: usize) {
        self.0.update((n as u32).to_le_bytes());
    }
    fn bytes(&mut self, b: &[u8]) {
        self.number(b.len());
        self.0.update(b);
    }
}

/// The receipt as receipts.bin holds it, 72 bytes: u8 length of the error (0 = success), 15 bytes error (bincode), u64 fee, u64 balance of the payer
/// afterwards, u32 units, u32 flags, then the first 8 bytes of the SHA-256 of log, inner instructions, return data, loaded addresses.
/// None: the transaction could not even be charged.
fn record(have: &Receipt) -> Option<[u8; RECEIPT]> {
    let r = have.result.as_ref().ok()?;
    let mut out = [0; RECEIPT];
    if let Err(e) = &r.status {
        let bytes = bincode::serialize(e).unwrap();
        out[0] = bytes.len() as u8;
        out[1..1 + bytes.len()].copy_from_slice(&bytes);
    }
    out[16..24].copy_from_slice(&r.fee_details.total_fee().to_le_bytes());
    out[24..32].copy_from_slice(&r.fee_payer_post_balance?.to_le_bytes());
    out[32..36].copy_from_slice(&(r.executed_units as u32).to_le_bytes());
    out[36] = if r.log_messages.is_none() { NO_LOG } else { 0 } | if r.inner_instructions.is_none() { NO_INNER } else { 0 };
    let mut digest = |field: usize, fill: &dyn Fn(&mut Sha)| {
        let mut sha = Sha(Sha256::new());
        fill(&mut sha);
        out[FIELDS[field].1.clone()].copy_from_slice(&sha.0.finalize()[..8]);
    };
    digest(LOG, &|sha| r.log_messages.iter().flatten().for_each(|line| sha.bytes(line.as_bytes())));
    digest(INNER, &|sha| {
        for (i, list) in r.inner_instructions.iter().flatten().enumerate().filter(|(_, list)| !list.is_empty()) {
            sha.number(i);
            sha.number(list.len());
            for x in list {
                sha.number(x.instruction.program_id_index.into());
                sha.bytes(&x.instruction.accounts);
                sha.bytes(&x.instruction.data);
                sha.number(x.stack_height.into());
            }
        }
    });
    digest(RETURN, &|sha| match &r.return_data {
        None => sha.0.update([0]),
        Some(data) => {
            sha.0.update([1]);
            sha.0.update(data.program_id);
            sha.bytes(&data.data);
        }
    });
    digest(RETURN + 1, &|sha| {
        for list in &have.loaded {
            sha.number(list.len());
            list.iter().for_each(|k| sha.0.update(k));
        }
    });
    Some(out)
}

/// The first field that differs, and what it is. `everything`: also those that only exist when they were recorded during the execution.
fn differ(want: &[u8; RECEIPT], have: &Receipt, everything: bool) -> Option<(usize, String)> {
    let Some(here) = record(have) else { return Some((0, format!("here it could not even be charged: {:?}", have.result.as_ref().err()))) };
    let missing = |field| match field {
        LOG => (want[36] ^ here[36]) & NO_LOG != 0,
        INNER => (want[36] ^ here[36]) & NO_INNER != 0,
        _ => false,
    };
    let compared = |field: &usize| everything || !(LOG..=RETURN).contains(field);
    let field = (0..FIELDS.len()).filter(compared).find(|f| want[FIELDS[*f].1.clone()] != here[FIELDS[*f].1.clone()] || missing(*f))?;
    let show = |r: &[u8; RECEIPT]| {
        let bytes = &r[FIELDS[field].1.clone()];
        match field {
            0 if r[0] == 0 => "success".into(),
            0 => bincode::deserialize::<TransactionError>(&bytes[1..]).map_or_else(|_| format!("{bytes:?}"), |e| format!("{e:?}")),
            1..LOG => bytes.iter().rfold(0, |n, b| n << 8 | u64::from(*b)).to_string(),
            _ => format!("SHA-256 {:02x?}.. flags {}", bytes, r[36]),
        }
    };
    let r = have.result.as_ref().unwrap();
    let content = match field {
        LOG => format!("{:?}", r.log_messages),
        INNER => format!("{:?}", r.inner_instructions),
        RETURN => format!("{:?}", r.return_data),
        f if f > RETURN => format!("{:?}", have.loaded),
        _ => String::new(),
    };
    Some((field, format!("the chain has {}, here {} {content}", show(want), show(&here))))
}

/// Changes one field of a result, to see that the judge notices it. false: this result has nothing of the kind to change.
pub fn change(have: &mut Receipt, field: usize) -> bool {
    let Ok(r) = &mut have.result else { return false };
    match field {
        0 => r.status = if r.status.is_ok() { Err(TransactionError::AccountInUse) } else { Ok(()) },
        1 => r.fee_details = solana_fee_structure::FeeDetails::new(r.fee_details.total_fee() ^ 1, 0),
        2 => r.executed_units ^= 1,
        3 => match &mut r.fee_payer_post_balance {
            Some(b) => *b ^= 1,
            None => return false,
        },
        LOG => match r.log_messages.iter_mut().flatten().last() {
            Some(line) => line.push(' '),
            None => return false,
        },
        INNER => match r.inner_instructions.iter_mut().flatten().flatten().last() {
            Some(x) => x.instruction.data.push(0),
            None => return false,
        },
        RETURN => match &mut r.return_data {
            Some(data) => data.data.push(0),
            none => *none = Some(Default::default()),
        },
        _ => have.loaded[1].push(Pubkey::default()),
    }
    true
}

/// A planted error: this field of this transaction is changed before the judge sees it.
#[derive(Clone, Copy)]
pub struct Plant {
    pub field: usize,
    pub slot: u64,
    pub index: usize,
}

pub struct Settings {
    pub threads: usize,
    /// processors for these threads; empty: wherever the replay may run
    pub cpus: Vec<usize>,
    pub everything: bool,
    /// also change every field of every receipt once and see that this is noticed
    pub audit: bool,
    pub plant: Option<Plant>,
    /// keep the receipts of this run instead of comparing them
    pub record: bool,
}

struct Shared {
    window: Arc<Window>,
    settings: Settings,
    /// the receipts of this run, if they are to be kept
    records: Vec<Mutex<[u8; RECEIPT]>>,
    /// how often each transaction was compared
    seen: Vec<AtomicU8>,
    failed: AtomicU64,
    /// processor time of the judge, nanoseconds
    busy: AtomicU64,
    wrong: AtomicBool,
    /// the first difference: number of the transaction and the text
    first: Mutex<Option<(u64, String)>>,
    noticed: [AtomicU64; 8],
}

pub struct Judge {
    shared: Arc<Shared>,
    threads: Vec<JoinHandle<()>>,
    waits: Arc<AtomicU64>,
}

/// So many receipts may wait for the judge.
const QUEUE: usize = 1 << 17;

pub struct Verdict {
    pub transactions: u64,
    pub failed: u64,
    pub busy: u64,
    pub first_difference: Option<String>,
    pub waits: u64,
    pub changes_noticed: [u64; 8],
    pub records: Vec<[u8; RECEIPT]>,
}

impl Judge {
    pub fn start(window: Arc<Window>, settings: Settings) -> (Self, Sink) {
        let seen = (0..window.transactions()).map(|_| AtomicU8::new(0)).collect();
        let records = (0..if settings.record { window.transactions() } else { 0 }).map(|_| Mutex::new([0; RECEIPT])).collect();
        let (everything, count) = (settings.everything, settings.threads);
        let shared = Arc::new(Shared {
            window,
            settings,
            records,
            seen,
            failed: AtomicU64::new(0),
            busy: AtomicU64::new(0),
            wrong: AtomicBool::new(false),
            first: Mutex::new(None),
            noticed: Default::default(),
        });
        let (send, receive) = bounded(QUEUE);
        let threads = (0..count)
            .map(|i| {
                let (shared, receive) = (shared.clone(), receive.clone());
                std::thread::Builder::new().name(format!("judge{i}")).spawn(move || work(&shared, &receive)).unwrap()
            })
            .collect();
        let waits = Arc::new(AtomicU64::new(0));
        (Self { shared, threads, waits: waits.clone() }, Sink { send, everything, waits })
    }
    /// true as soon as something differs
    pub fn found_something(&self) -> bool {
        self.shared.wrong.load(Relaxed)
    }
    /// Waits until everything is compared. All engines must have dropped their `Sink`s or be done: `sink` is the last one.
    pub fn finish(self, sink: Sink) -> Verdict {
        while sink.waiting() > 0 {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        for _ in &self.threads {
            // an empty receipt ends one thread
            let _ = sink.send.send(Receipt { slot: 0, index: 0, result: Err(TransactionError::CommitCancelled), loaded: Default::default() });
        }
        for t in self.threads {
            t.join().expect("a thread of the judge failed");
        }
        let s = &self.shared;
        Verdict {
            transactions: s.seen.iter().filter(|n| n.load(Relaxed) == 1).count() as u64,
            failed: s.failed.load(Relaxed),
            busy: s.busy.load(Relaxed),
            first_difference: s.first.lock().unwrap().take().map(|(_, text)| text),
            waits: self.waits.load(Relaxed),
            changes_noticed: std::array::from_fn(|i| s.noticed[i].load(Relaxed)),
            records: s.records.iter().map(|r| *r.lock().unwrap()).collect(),
        }
    }
}

fn work(shared: &Shared, receive: &Receiver<Receipt>) {
    let Settings { everything, audit, plant, record: keep, .. } = shared.settings;
    crate::pin(&shared.settings.cpus);
    while let Some(mut have) = fetch(receive) {
        if have.slot == 0 {
            shared.busy.fetch_add(crate::clock::processor_of_thread(), Relaxed);
            return;
        }
        if let Some(p) = plant.filter(|p| (p.slot, p.index) == (have.slot, have.index)) {
            assert!(change(&mut have, p.field), "this transaction has no {} that could be changed", FIELDS[p.field].0);
        }
        let row = shared.window.row(have.slot);
        let n = row.first + have.index as u64;
        let recorded = shared.window.receipt(n);
        let mut difference = None;
        if have.index >= row.transactions || shared.seen[n as usize].fetch_add(1, Relaxed) != 0 {
            difference = Some((0, "handed over twice, or not in the block".into()));
        } else if keep {
            match record(&have) {
                Some(r) => *shared.records[n as usize].lock().unwrap() = r,
                None => difference = differ(recorded, &have, everything),
            }
        } else {
            difference = differ(recorded, &have, everything);
        }
        if let Some((field, text)) = difference {
            let mut text = format!("slot {} transaction {}: {} differs: {text}", have.slot, have.index, FIELDS[field].0);
            if let Some((end, _)) = text.char_indices().nth(1500) {
                text.truncate(end);
            }
            let mut first = shared.first.lock().unwrap();
            if first.as_ref().is_none_or(|(m, _)| n < *m) {
                *first = Some((n, text));
            }
            shared.wrong.store(true, Relaxed);
            continue;
        }
        shared.failed.fetch_add(u64::from(have.result.as_ref().is_ok_and(|r| r.status.is_err())), Relaxed);
        if audit {
            audit_one(shared, recorded, &have, everything);
        }
    }
}

/// Changes every field once. Each change has to be noticed, and as a change of that field.
fn audit_one(shared: &Shared, recorded: &[u8; RECEIPT], have: &Receipt, everything: bool) {
    for field in 0..FIELDS.len() {
        if !everything && (LOG..=RETURN).contains(&field) {
            continue;
        }
        let mut changed = Receipt { slot: have.slot, index: have.index, result: have.result.clone(), loaded: have.loaded.clone() };
        if change(&mut changed, field) {
            let found = differ(recorded, &changed, everything).map(|d| d.0);
            assert_eq!(found, Some(field), "slot {} transaction {}: a changed {} is not noticed", have.slot, have.index, FIELDS[field].0);
            shared.noticed[field].fetch_add(1, Relaxed);
        }
    }
}
