// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! What happens to a transaction in one of the old formats, legacy or v0, when it is sent in the new one, v1 (SIMD-0385)?
//!
//! The replay calls `before` when a transaction is about to run. Everything before it that touches its accounts is saved by then and nothing behind
//! it has run, so the state is the one that the transaction met on the chain. It is written again as v1, as bytes, read by Agave's own parser and
//! executed on that state; nothing is saved. Then the original runs as always, and `compare` looks at both results before the original is saved.
//! The judge still compares the original with the chain, and the bank hash of every block: the runs in between must not change anything.
//!
//! For tests: SWITCH_PLANT=fee, units or data makes a mistake in every transaction that is written again. SWITCH_WAYS=keep,drop runs only these ways.

use {
    crate::engine::{LOG_LIMIT, ReplayTransaction, recording},
    bytes::Bytes,
    serde_json::{Value, json},
    sha2::{Digest, Sha256},
    solana_account::ReadableAccount,
    solana_entry::entry::EntryView,
    solana_pubkey::Pubkey,
    solana_runtime::bank::Bank,
    solana_runtime_transaction::transaction_meta::{TransactionConfiguration, TransactionMeta},
    solana_sdk_ids::{compute_budget, ed25519_program, secp256k1_program, secp256r1_program, sysvar},
    solana_svm::{
        transaction_error_metrics::TransactionErrorMetrics,
        transaction_processing_result::{ProcessedTransaction, TransactionProcessingResult},
        transaction_processor::TransactionProcessingConfig,
    },
    solana_svm_timings::ExecuteTimings,
    solana_svm_transaction::{svm_message::{SVMMessage, SVMStaticMessage}, svm_transaction::SVMStaticTransaction},
    solana_transaction::{TransactionVerificationMode::HashOnly, versioned::TransactionVersion},
    solana_transaction_error::TransactionError,
    std::{
        collections::{BTreeMap, HashMap},
        fs::File,
        io::{BufWriter, Write},
        path::PathBuf,
        sync::{
            Mutex, OnceLock,
            atomic::{AtomicU64, Ordering::Relaxed},
        },
    },
};

/// How a transaction is written again.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Way {
    /// Every instruction stays in its place, also those for the compute budget. In v1 they run, but they set nothing.
    Keep = 0,
    /// The instructions for the compute budget are gone. Their values stand in the settings of the message; that is what the format has them for.
    Drop = 1,
    /// The same, and signature checks (Ed25519, secp256k1, secp256r1) that name an instruction by its number get the new number.
    Renumber = 2,
    /// Not a way to send anything, but a question: every instruction stays in its place, and the values in those for the compute budget are zero.
    /// The settings of the message are the same as before. What comes out different now has read these values out of the list of instructions.
    Blank = 3,
    /// Renumber, and where the instruction with the signed message says right behind it which instruction checks the signature, it gets the new number
    /// as well. The programs that take messages from Pyth Lazer want it there, as two bytes.
    Both = 4,
    /// Every instruction stays in its place, and the settings of the message hold only what the sender had set. The old formats have usual values for the
    /// rest. In v1 a limit that is not set is zero. Runs for whoever has not set the limit for units, or the one for the bytes of loaded accounts.
    Bare = 5,
}
const WAYS: [&str; 6] = ["keep", "drop", "renumber", "blank", "both", "bare"];

/// What came out, from the worst to nothing.
const CLASSES: [&str; 8] = [
    "same",
    "worked, now fails",
    "failed, now works",
    "fails with another error",
    "works, other accounts",
    "works, other return data or inner instructions",
    "other log or units",
    "not accepted",
];

struct Out {
    lines: Mutex<BufWriter<File>>,
    examples: Mutex<(BufWriter<File>, HashMap<String, u32>)>,
    /// way, class
    count: [[AtomicU64; CLASSES.len()]; WAYS.len()],
    /// seen, already v1, not converted
    seen: [AtomicU64; 3],
    why_not: Mutex<HashMap<String, u64>>,
    /// per slot: transactions that were written again (all ways) and the sum of the first 16 bytes of their SHA-256
    sums: Mutex<HashMap<u64, (u64, u128)>>,
    /// way, did the original work: how many
    before: [[AtomicU64; 2]; WAYS.len()],
    /// way: compute units of the originals and of the new ones, where both worked
    units: [[AtomicU64; 2]; WAYS.len()],
    /// way and a program that is given the list of instructions, or that checks signatures: classes
    programs: Mutex<HashMap<(u8, Pubkey), [u64; CLASSES.len()]>>,
    /// what came of the transactions without a limit
    bare: Mutex<BTreeMap<String, u64>>,
    /// a mistake on purpose, to see that it is found
    plant: Option<String>,
    only: Option<String>,
}

static OUT: OnceLock<Out> = OnceLock::new();

pub fn start(folder: PathBuf) {
    std::fs::create_dir_all(&folder).unwrap();
    let file = |name| BufWriter::with_capacity(1 << 20, File::create(folder.join(name)).unwrap());
    let mut lines = file("differences.tsv");
    writeln!(lines, "slot\tindex\tway\tclass\tsignature\tversion\tbefore\tafter\tfailed_program\tat\tpayer\tgone\tlist\tchecks\tprograms\tfirst_difference\tsays\tdigest").unwrap();
    let out = Out {
        lines: Mutex::new(lines),
        examples: Mutex::new((file("examples.txt"), HashMap::new())),
        count: Default::default(),
        seen: Default::default(),
        why_not: Default::default(),
        sums: Default::default(),
        before: Default::default(),
        units: Default::default(),
        programs: Default::default(),
        bare: Default::default(),
        plant: std::env::var("SWITCH_PLANT").ok(),
        only: std::env::var("SWITCH_WAYS").ok(),
    };
    assert!(OUT.set(out).is_ok());
}

pub fn report(folder: Option<&str>) -> Value {
    let Some(out) = OUT.get() else { return Value::Null };
    out.lines.lock().unwrap().flush().unwrap();
    out.examples.lock().unwrap().0.flush().unwrap();
    let mut sums: Vec<_> = out.sums.lock().unwrap().iter().map(|(s, x)| (*s, *x)).collect();
    sums.sort_unstable();
    let text: String = sums.iter().map(|(s, (n, x))| format!("{s},{n},{x:032x}\n")).collect();
    std::fs::write(PathBuf::from(folder.unwrap()).join("bytes.csv"), text).unwrap();
    let number = |x: &AtomicU64| x.load(Relaxed);
    let mut ways = serde_json::Map::new();
    for (w, name) in WAYS.iter().enumerate() {
        let classes: serde_json::Map<_, _> = CLASSES.iter().zip(&out.count[w]).map(|(c, n)| (c.to_string(), json!(number(n)))).collect();
        ways.insert(name.to_string(), json!({"original_worked": number(&out.before[w][1]), "original_failed": number(&out.before[w][0]), "units_where_both_worked": [number(&out.units[w][0]), number(&out.units[w][1])], "result": classes}));
    }
    let mut programs: Vec<_> = out.programs.lock().unwrap().iter().map(|(k, v)| (*k, *v)).collect();
    programs.sort_unstable_by_key(|((way, p), v)| (*way, std::cmp::Reverse(v.iter().sum::<u64>()), *p));
    let head = format!("way\tprogram\t{}\n", CLASSES.join("\t"));
    let text: String = programs.iter().map(|((way, p), v)| format!("{}\t{p}\t{}\n", WAYS[*way as usize], v.map(|n| n.to_string()).join("\t"))).collect();
    std::fs::write(PathBuf::from(folder.unwrap()).join("programs.tsv"), head + &text).unwrap();
    let result = json!({
        "transactions": number(&out.seen[0]), "already_v1": number(&out.seen[1]), "not_converted": number(&out.seen[2]),
        "why_not": *out.why_not.lock().unwrap(), "ways": ways, "without_limits": *out.bare.lock().unwrap(), "plant": out.plant,
    });
    std::fs::write(PathBuf::from(folder.unwrap()).join("summary.json"), serde_json::to_string_pretty(&result).unwrap()).unwrap();
    result
}

/// A transaction written again.
struct New {
    bytes: Vec<u8>,
    /// where every instruction, every address of the old one is now
    place: Vec<Option<u8>>,
    account: Vec<Option<u8>>,
    gone: usize,
}

fn is_check(program: &Pubkey) -> bool {
    [ed25519_program::ID, secp256k1_program::ID, secp256r1_program::ID].contains(program)
}

/// What the sender had set with instructions for the compute budget: price, units, bytes of loaded accounts, heap.
fn asked(tx: &ReplayTransaction) -> [bool; 4] {
    let keys = tx.account_keys();
    [3, 2, 4, 1].map(|kind| {
        SVMStaticMessage::instructions_iter(tx).any(|x| keys[x.program_id_index as usize] == compute_budget::ID && x.data.first() == Some(&kind))
    })
}

/// The places in the data of a signature check that hold the number of an instruction, with the size of the number.
fn numbers(program: &Pubkey, data: &[u8]) -> Vec<(usize, usize)> {
    let n = data.first().copied().unwrap_or(0) as usize;
    let (start, row, places, size) = if *program == secp256k1_program::ID { (1, 11, [2, 5, 10], 1) } else { (2, 14, [2, 6, 12], 2) };
    (0..n).flat_map(|j| places.map(|p| (start + row * j + p, size))).filter(|(at, size)| at + size <= data.len()).collect()
}

/// `Err`: why the transaction has no place in the new format.
fn convert(tx: &ReplayTransaction, config: &TransactionConfiguration, way: Way, plant: Option<&str>) -> Result<New, String> {
    let keys = tx.account_keys();
    let fixed = SVMStaticMessage::static_account_keys(tx).len();
    let signers = SVMStaticMessage::num_transaction_signatures(tx) as usize;
    let readonly_signers = SVMStaticMessage::num_readonly_signed_static_accounts(tx);
    let readonly_fixed = SVMStaticMessage::num_readonly_unsigned_static_accounts(tx) as usize;
    let (w, r) = tx.loaded_addresses_view().map_or((0, 0), |l| (l.writable.len(), l.readonly.len()));
    // the signers and the writable addresses of the message, the writable ones from tables, the readonly ones of the message, those from tables
    let middle = fixed - readonly_fixed;
    let mut order: Vec<usize> = (0..middle).chain(fixed..fixed + w).chain(middle..fixed).chain(fixed + w..fixed + w + r).collect();
    assert_eq!(order.len(), keys.len());
    let mut readonly = readonly_fixed + r;

    let old: Vec<_> = SVMStaticMessage::instructions_iter(tx).collect();
    let is_budget = |i: usize| keys[old[i].program_id_index as usize] == compute_budget::ID;
    let gone = |i: usize| matches!(way, Way::Drop | Way::Renumber | Way::Both) && is_budget(i);
    if let Some(first) = (0..old.len()).find(|i| gone(*i)) {
        // the address of that program is not needed any more, if no other instruction names it
        let at = old[first].program_id_index;
        if !(0..old.len()).any(|i| !gone(i) && old[i].accounts.contains(&at)) {
            order.retain(|i| *i != at as usize);
            readonly -= usize::from(at as usize >= middle);
        }
    }
    let mut account = vec![None; keys.len()];
    order.iter().enumerate().for_each(|(new, i)| account[*i] = Some(new as u8));
    let mut next = 0;
    let place: Vec<Option<u8>> = (0..old.len())
        .map(|i| {
            (!gone(i)).then(|| {
                next += 1;
                next - 1
            })
        })
        .collect();

    // the instruction with a signed message, the place behind the message, and the check whose number stands there
    let mut behind = vec![];
    if way == Way::Both {
        for (i, x) in old.iter().enumerate().filter(|(_, x)| keys[x.program_id_index as usize] == ed25519_program::ID) {
            for row in x.data.get(2..).unwrap_or_default().chunks_exact(14).take(x.data.first().copied().unwrap_or(0) as usize) {
                let word = |p: usize| u16::from_le_bytes([row[p], row[p + 1]]) as usize;
                let (end, message) = (word(8) + word(10), word(12));
                if old.get(message).is_some_and(|m| m.data.get(end..end + 2) == Some(&(i as u16).to_le_bytes()[..])) {
                    behind.push((message, end, i));
                }
            }
        }
    }

    let mut out = Vec::with_capacity(4096);
    out.extend([0x81, signers as u8, readonly_signers, readonly as u8]);
    // the settings that follow: priority fee (two words), units, bytes of loaded accounts, heap
    let set = if way == Way::Bare { asked(tx) } else { [true; 4] };
    let mask: u32 = [0b11, 0b100, 0b1000, 0b1_0000].iter().zip(set).filter(|(_, set)| *set).map(|(bits, _)| bits).sum();
    out.extend(mask.to_le_bytes());
    out.extend(SVMStaticMessage::recent_blockhash(tx).as_ref());
    out.extend([next, order.len() as u8]);
    order.iter().for_each(|i| out.extend(keys[*i].as_ref()));
    let planted = |name: &str| (plant == Some(name)) as u64;
    if set[0] {
        out.extend((config.priority_fee_lamports + planted("fee")).to_le_bytes());
    }
    if set[1] {
        out.extend((config.compute_unit_limit - 200 * planted("units") as u32).to_le_bytes());
    }
    if set[2] {
        out.extend(config.loaded_accounts_data_size_limit.to_le_bytes());
    }
    if set[3] {
        out.extend(config.updated_heap_bytes.to_le_bytes());
    }
    let new = |i: &u8| account[*i as usize].unwrap();
    for (_, x) in old.iter().enumerate().filter(|(i, _)| !gone(*i)) {
        let accounts = u8::try_from(x.accounts.len()).map_err(|_| "an instruction with more than 255 accounts")?;
        let data = u16::try_from(x.data.len()).unwrap();
        out.extend([new(&x.program_id_index), accounts]);
        out.extend(data.to_le_bytes());
    }
    for (i, x) in old.iter().enumerate().filter(|(i, _)| !gone(*i)) {
        out.extend(x.accounts.iter().map(new));
        let mut data = x.data.to_vec();
        let program = &keys[old[i].program_id_index as usize];
        if matches!(way, Way::Renumber | Way::Both) && is_check(program) {
            for (at, size) in numbers(program, &data) {
                let number = if size == 1 { data[at] as usize } else { u16::from_le_bytes([data[at], data[at + 1]]) as usize };
                if size == 2 && number == u16::MAX as usize {
                    continue;
                }
                // a number that names nothing stays as it is
                let Some(place) = place.get(number) else { continue };
                data[at] = place.ok_or("a signature check that names an instruction for the compute budget")?;
            }
        }
        for (_, at, check) in behind.iter().filter(|b| b.0 == i) {
            data[*at] = place[*check].unwrap();
        }
        if way == Way::Blank && is_budget(i) {
            data.iter_mut().skip(1).for_each(|b| *b = 0);
        }
        if plant == Some("data") && !data.is_empty() && !is_check(program) {
            let end = data.len() - 1;
            data[end] ^= 1;
        }
        out.extend(data);
    }
    // nobody can sign for the owners. The old signatures stand in their place, and nothing here checks them
    SVMStaticTransaction::signatures(tx).iter().for_each(|s| out.extend(s.as_ref()));
    if out.len() > 4096 {
        return Err(format!("larger than 4,096 bytes, {}", WAYS[way as usize]));
    }
    Ok(New { bytes: out, gone: old.len() - next as usize, place, account })
}

/// A transaction written again, and what came of it.
pub struct Ran {
    way: Way,
    new: New,
    tx: Option<ReplayTransaction>,
    result: TransactionProcessingResult,
}

fn run(bank: &Bank, way: Way, new: New) -> Ran {
    let view = solana_entry_view(Bytes::from(new.bytes.clone()));
    let tx = match view.and_then(|v| bank.verify_transaction(v, HashOnly)) {
        Ok(tx) => tx,
        Err(e) => return Ran { way, new, tx: None, result: Err(e) },
    };
    let batch = bank.prepare_unlocked_batch_from_single_tx(&tx);
    let guard = bank.try_enter_transaction_execution().expect("the bank is closed");
    let mut output = guard.load_and_execute_transactions(
        &batch,
        bank.max_processing_age(),
        &mut ExecuteTimings::default(),
        &mut TransactionErrorMetrics::default(),
        TransactionProcessingConfig {
            account_overrides: None,
            log_messages_bytes_limit: LOG_LIMIT,
            limit_to_load_programs: false,
            recording_config: recording(true),
            drop_on_failure: false,
            all_or_nothing: false,
            strict_nonce_size_check: false,
            drop_noop_transactions: false,
            drop_bail_out_transactions: false,
        },
    );
    drop(guard);
    drop(batch);
    Ran { way, new, tx: Some(tx), result: output.processing_results.pop().unwrap() }
}

type View = agave_transaction_view::transaction_view::UnsanitizedTransactionView<Bytes>;
fn solana_entry_view(bytes: Bytes) -> Result<View, TransactionError> {
    // the type of the transactions of an entry: what the replay reads from a block
    let list: Vec<View> = EntryView::<Bytes> { num_hashes: 1, hash: Default::default(), transactions: vec![View::try_new_unsanitized(bytes).map_err(|_| TransactionError::SanitizeFailure)?] }.transactions;
    Ok(list.into_iter().next().unwrap())
}

/// Writes the transaction again in every way that makes a difference and runs these versions. Nothing is saved.
pub fn before(bank: &Bank, tx: &ReplayTransaction) -> Vec<Ran> {
    let Some(out) = OUT.get() else { return vec![] };
    out.seen[0].fetch_add(1, Relaxed);
    if SVMStaticMessage::version(tx) == TransactionVersion::Number(1) {
        out.seen[1].fetch_add(1, Relaxed);
        return vec![];
    }
    let not = |why: String| {
        out.seen[2].fetch_add(1, Relaxed);
        *out.why_not.lock().unwrap().entry(why).or_default() += 1;
    };
    let config = match tx.transaction_configuration(&bank.feature_set) {
        Ok(c) => c,
        Err(e) => {
            not(format!("settings that are not valid: {e:?}"));
            return vec![];
        }
    };
    let keys = tx.account_keys();
    let programs: Vec<&Pubkey> = SVMStaticMessage::instructions_iter(tx).map(|x| &keys[x.program_id_index as usize]).collect();
    let mut ways = vec![Way::Keep];
    if programs.contains(&&compute_budget::ID) {
        ways.push(Way::Drop);
        if programs.iter().any(|p| is_check(p)) {
            ways.extend([Way::Renumber, Way::Both]);
        }
        if keys.iter().any(|k| *k == sysvar::instructions::ID) {
            ways.push(Way::Blank);
        }
    }
    let [_, units, loaded, _] = asked(tx);
    if !units || !loaded {
        ways.push(Way::Bare);
    }
    // SWITCH_WAYS=blank: only that one
    let wanted = |w: Way| out.only.as_ref().is_none_or(|only| only.split(',').any(|o| o == WAYS[w as usize]));
    let mut ran: Vec<Ran> = vec![];
    let mut last = vec![];
    for way in ways {
        match convert(tx, &config, way, out.plant.as_deref()) {
            Err(why) => not(why),
            Ok(new) => {
                // no other number than in the way before: nothing else to run
                if matches!(way, Way::Renumber | Way::Both) && last == new.bytes {
                    continue;
                }
                last.clone_from(&new.bytes);
                if wanted(way) {
                    ran.push(run(bank, way, new));
                }
            }
        }
    }
    ran
}

/// What an instruction for the compute budget costs.
const UNITS: u64 = 150;
const BUDGET_STARTS: &str = "Program ComputeBudget111111111111111111111111111111 invoke [1]";
const BUDGET_ENDS: &str = "Program ComputeBudget111111111111111111111111111111 success";

/// The log of the old transaction as the new one should have it: without the lines of the instructions that are gone, and with the units that they
/// have not cost.
fn expected(old: &[String], gone: bool) -> Vec<String> {
    let mut saved = 0;
    let mut out = Vec::with_capacity(old.len());
    for line in old {
        if gone && line == BUDGET_STARTS {
            saved += UNITS;
        } else if gone && line == BUDGET_ENDS {
        } else {
            out.push(if saved > 0 { with_more_units(line, saved).unwrap_or_else(|| line.clone()) } else { line.clone() });
        }
    }
    out
}

fn with_more_units(line: &str, more: u64) -> Option<String> {
    if let Some(n) = line.strip_prefix("Program consumption: ").and_then(|l| l.strip_suffix(" units remaining")) {
        return Some(format!("Program consumption: {} units remaining", n.parse::<u64>().ok()? + more));
    }
    if line.starts_with("Program log: ") || line.starts_with("Program data: ") || !line.starts_with("Program ") {
        return None;
    }
    let (start, n) = line.strip_suffix(" compute units")?.rsplit_once(" of ")?;
    start.contains(" consumed ").then_some(())?;
    Some(format!("{start} of {} compute units", n.parse::<u64>().ok()? + more))
}

/// The error with the new number of the instruction or account that it names. None: that instruction is gone.
fn moved(error: &TransactionError, new: &New) -> Option<TransactionError> {
    let at = |list: &[Option<u8>], i: u8| list.get(i as usize).copied().flatten();
    Some(match error {
        TransactionError::InstructionError(i, e) => TransactionError::InstructionError(at(&new.place, *i)?, e.clone()),
        TransactionError::DuplicateInstruction(i) => TransactionError::DuplicateInstruction(at(&new.place, *i)?),
        TransactionError::InsufficientFundsForRent { account_index } => TransactionError::InsufficientFundsForRent { account_index: at(&new.account, *account_index)? },
        TransactionError::ProgramExecutionTemporarilyRestricted { account_index } => {
            TransactionError::ProgramExecutionTemporarilyRestricted { account_index: at(&new.account, *account_index)? }
        }
        e => e.clone(),
    })
}

/// The class, and the first thing that is different.
fn difference(old: &ProcessedTransaction, ran: &Ran) -> (usize, String) {
    let new = match &ran.result {
        Err(e) => return (7, format!("{e:?}")),
        Ok(new) => new,
    };
    let map = &ran.new;
    let (before, after) = (old.status(), new.status());
    match (&before, &after) {
        (Ok(()), Err(_)) => return (1, "status".into()),
        (Err(_), Ok(())) => return (2, "status".into()),
        (Err(a), Err(b)) if moved(a, map).as_ref() != Some(b) => return (3, "status".into()),
        _ => {}
    }
    if old.fee_details() != new.fee_details() {
        return (4, format!("fee {:?} {:?}", old.fee_details(), new.fee_details()));
    }
    let (ProcessedTransaction::Executed(a), ProcessedTransaction::Executed(b)) = (old, new) else {
        let same = matches!((old, new), (ProcessedTransaction::FeesOnly(_), ProcessedTransaction::FeesOnly(_)) | (ProcessedTransaction::NoOp(_), ProcessedTransaction::NoOp(_)));
        return if same { (0, String::new()) } else { (3, "kind".into()) };
    };
    if before.is_ok() {
        let (x, y) = (&a.loaded_transaction.accounts, &b.loaded_transaction.accounts);
        for (i, (key, account)) in x.iter().enumerate() {
            // the list of instructions is made anew for every transaction and never saved
            if *key == sysvar::instructions::ID {
                continue;
            }
            let Some(at) = map.account[i] else { continue };
            let (other_key, other) = &y[at as usize];
            assert_eq!(key, other_key);
            let same_data = account.data().as_ptr() == other.data().as_ptr() && account.data().len() == other.data().len() || account.data() == other.data();
            if !same_data || account.lamports() != other.lamports() || account.owner() != other.owner() || account.executable() != other.executable() || account.rent_epoch() != other.rent_epoch() {
                return (4, format!("account {key}"));
            }
        }
        if a.execution_details.accounts_deltas != b.execution_details.accounts_deltas {
            return (4, "sizes of the accounts".into());
        }
    }
    let (a, b) = (&a.execution_details, &b.execution_details);
    let returned = |d: &solana_svm::transaction_execution_result::TransactionExecutionDetails| d.return_data.as_ref().map(|r| (r.program_id, r.data.clone()));
    if returned(a) != returned(b) {
        return (5, "return data".into());
    }
    let (x, y) = (a.inner_instructions.as_ref().unwrap(), b.inner_instructions.as_ref().unwrap());
    for (i, list) in x.iter().enumerate() {
        let empty = vec![];
        let other = map.place.get(i).copied().flatten().map_or(&empty, |at| y.get(at as usize).unwrap_or(&empty));
        let same = list.len() == other.len()
            && list.iter().zip(other).all(|(p, q)| {
                let at = |i: &u8| map.account[*i as usize];
                p.stack_height == q.stack_height
                    && at(&p.instruction.program_id_index) == Some(q.instruction.program_id_index)
                    && p.instruction.data == q.instruction.data
                    && p.instruction.accounts.len() == q.instruction.accounts.len()
                    && p.instruction.accounts.iter().zip(&q.instruction.accounts).all(|(a, b)| at(a) == Some(*b))
            });
        if !same {
            return (5, format!("inner instructions of instruction {i}"));
        }
    }
    let (x, y) = (a.log_messages.as_ref().unwrap(), b.log_messages.as_ref().unwrap());
    // instructions behind the one that failed have not run
    let end = if let Err(TransactionError::InstructionError(i, _)) = &before { *i as usize } else { map.place.len() };
    let saved = UNITS * map.place[..end].iter().filter(|p| p.is_none()).count() as u64;
    if a.executed_units != b.executed_units + saved {
        return (6, format!("units {} {}, {saved} less expected", a.executed_units, b.executed_units));
    }
    let mut want = expected(x, map.gone > 0);
    let cut = |l: &[String]| l.iter().position(|s| s == "Log truncated");
    let mut have = &y[..];
    if let Some(end) = cut(&want).into_iter().chain(cut(have)).min() {
        want.truncate(end);
        have = &have[..end.min(have.len())];
    }
    if let Some(i) = (0..want.len().max(have.len())).find(|i| want.get(*i) != have.get(*i)) {
        return (6, format!("log line {i}: {:?} | {:?}", want.get(i), have.get(i)));
    }
    (0, String::new())
}

/// The innermost program that the log says has failed.
fn failed_program(done: &TransactionProcessingResult) -> String {
    let Ok(ProcessedTransaction::Executed(x)) = done else { return "-".into() };
    let log = x.execution_details.log_messages.as_deref().unwrap_or_default();
    let failed = log.iter().find_map(|l| l.strip_prefix("Program ")?.split_once(" failed: ").map(|x| x.0.to_string()));
    failed.unwrap_or("-".into())
}

/// The last line that a program wrote before the first one failed.
fn last_words(done: &TransactionProcessingResult) -> String {
    let Ok(ProcessedTransaction::Executed(x)) = done else { return "-".into() };
    let log = x.execution_details.log_messages.as_deref().unwrap_or_default();
    let end = log.iter().position(|l| l.starts_with("Program ") && l.contains(" failed: ") && !l.starts_with("Program log: ")).unwrap_or(log.len());
    let line = log[..end].iter().rev().find_map(|l| l.strip_prefix("Program log: ")).unwrap_or("-");
    line.chars().map(|c| if c.is_control() { ' ' } else { c }).take(200).collect()
}

/// Everything that came of a run in 16 digits, to compare the runs of two engines.
fn digest(ran: &Ran) -> String {
    let mut sha = Sha256::new();
    match &ran.result {
        Err(e) => sha.update(format!("{e:?}")),
        Ok(done) => {
            sha.update(format!("{:?} {:?}", done.status(), done.fee_details()));
            if let ProcessedTransaction::Executed(x) = done {
                let d = &x.execution_details;
                sha.update(format!("{} {:?} {:?} {:?}", d.executed_units, d.log_messages, d.return_data, d.inner_instructions));
                if done.status().is_ok() {
                    let tx = ran.tx.as_ref().unwrap();
                    for (i, (key, account)) in x.loaded_transaction.accounts.iter().enumerate().filter(|(i, _)| tx.is_writable(*i)) {
                        sha.update((i as u64).to_le_bytes());
                        sha.update(key);
                        sha.update(account.lamports().to_le_bytes());
                        sha.update(account.owner());
                        sha.update(account.data());
                    }
                }
            }
        }
    }
    sha.finalize()[..8].iter().map(|b| format!("{b:02x}")).collect()
}

pub fn compare(slot: u64, index: usize, tx: &ReplayTransaction, old: &TransactionProcessingResult, ran: &[Ran]) {
    let Some(out) = OUT.get() else { return };
    if ran.is_empty() {
        return;
    }
    let mut sum = 0u128;
    for r in ran {
        let mut sha = Sha256::new();
        sha.update((index as u32).to_le_bytes());
        sha.update([r.way as u8]);
        sha.update(&r.new.bytes);
        sum = sum.wrapping_add(u128::from_be_bytes(sha.finalize()[..16].try_into().unwrap()));
    }
    let mut sums = out.sums.lock().unwrap();
    let entry = sums.entry(slot).or_default();
    *entry = (entry.0 + ran.len() as u64, entry.1.wrapping_add(sum));
    drop(sums);
    // a transaction that cannot be charged makes the block invalid; the replay stops at it
    let Ok(done) = old else { return };
    for r in ran {
        let (class, what) = difference(done, r);
        out.count[r.way as usize][class].fetch_add(1, Relaxed);
        out.before[r.way as usize][done.status().is_ok() as usize].fetch_add(1, Relaxed);
        if let (ProcessedTransaction::Executed(a), Ok(ProcessedTransaction::Executed(b))) = (done, &r.result) {
            if done.status().is_ok() && b.was_successful() {
                out.units[r.way as usize][0].fetch_add(a.execution_details.executed_units, Relaxed);
                out.units[r.way as usize][1].fetch_add(b.execution_details.executed_units, Relaxed);
            }
        }
        if r.way == Way::Bare {
            // millions that end alike: counted, not written down one by one
            let [_, units, loaded, _] = asked(tx);
            let without = ["no limit for units and loaded accounts", "no limit for units", "no limit for loaded accounts"][if units { 2 } else { loaded as usize }];
            let after = match &r.result {
                Err(e) => format!("refused {e:?}"),
                Ok(p) => p.status().map_or_else(|e| if let TransactionError::InstructionError(_, e) = e { format!("{e:?}") } else { format!("{e:?}") }, |_| "works".into()),
            };
            let before = if done.status().is_ok() { "worked" } else { "failed" };
            *out.bare.lock().unwrap().entry(format!("{without}, {before} before: {after}")).or_default() += 1;
            continue;
        }
        let keys = tx.account_keys();
        let list = keys.iter().position(|k| *k == sysvar::instructions::ID);
        let mut readers: Vec<Pubkey> = SVMStaticMessage::instructions_iter(tx)
            .filter(|x| list.is_some_and(|i| x.accounts.contains(&(i as u8))) || is_check(&keys[x.program_id_index as usize]))
            .map(|x| keys[x.program_id_index as usize])
            .collect();
        if !readers.is_empty() {
            readers.sort_unstable();
            readers.dedup();
            let mut programs = out.programs.lock().unwrap();
            readers.iter().for_each(|p| programs.entry((r.way as u8, *p)).or_default()[class] += 1);
        }
        if class == 0 {
            continue;
        }
        let programs: Vec<&Pubkey> = SVMStaticMessage::instructions_iter(tx).map(|x| &keys[x.program_id_index as usize]).collect();
        let status = |r: &TransactionProcessingResult| match r {
            Err(e) => format!("refused {e:?}"),
            Ok(p) => p.status().map_or_else(|e| format!("{e:?}"), |_| "ok".into()),
        };
        let gone: Vec<String> = r.new.place.iter().enumerate().filter(|(_, p)| p.is_none()).map(|(i, _)| i.to_string()).collect();
        let version = match SVMStaticMessage::version(tx) {
            TransactionVersion::Number(n) => format!("v{n}"),
            _ => "legacy".into(),
        };
        let failed = [failed_program(old), failed_program(&r.result)];
        // the program of the instruction that fails now
        let at = match (&r.tx, &r.result) {
            (Some(new), Ok(p)) => match p.status() {
                Err(TransactionError::InstructionError(i, _)) => {
                    SVMStaticMessage::program_instructions_iter(new).nth(i as usize).map_or("-".into(), |x| x.0.to_string())
                }
                _ => "-".into(),
            },
            _ => "-".into(),
        };
        let line = [
            slot.to_string(),
            index.to_string(),
            WAYS[r.way as usize].into(),
            CLASSES[class].into(),
            SVMStaticTransaction::signature(tx).to_string(),
            version,
            status(old),
            status(&r.result),
            failed.join(" "),
            at,
            keys[0].to_string(),
            gone.join(","),
            list.is_some().to_string(),
            programs.iter().filter(|p| is_check(p)).count().to_string(),
            programs.iter().map(|p| p.to_string()).collect::<Vec<_>>().join(","),
            what.replace(['\t', '\n'], " "),
            last_words(&r.result),
            digest(r),
        ]
        .join("\t");
        writeln!(out.lines.lock().unwrap(), "{line}").unwrap();
        // the first three of every kind with both logs
        let kind = format!("{} {} {} {} {}", WAYS[r.way as usize], CLASSES[class], failed[1], status(old), status(&r.result));
        let mut examples = out.examples.lock().unwrap();
        let n = examples.1.entry(kind.clone()).or_default();
        *n += 1;
        if *n <= 3 {
            let log = |r: &TransactionProcessingResult| match r {
                Ok(ProcessedTransaction::Executed(x)) => x.execution_details.log_messages.as_deref().unwrap_or_default().join("\n    "),
                _ => String::new(),
            };
            let text = format!("== {kind}\n{line}\n  before:\n    {}\n  after:\n    {}\n", log(old), log(&r.result));
            examples.0.write_all(text.as_bytes()).unwrap();
        }
    }
}
