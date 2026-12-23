// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! Only in the programs that are built with the crates of Fang (feature "fang"): its start-up, and its check of several signatures at once.
//! The two modules come from fang/engine; ../engine/build.sh puts them beside this file.

#[path = "checker.rs"]
mod checker;
#[path = "hugetext.rs"]
mod hugetext;

use {
    agave_transaction_view::transaction_view::{TransactionView, UnsanitizedTransactionView},
    bytes::Bytes,
    serde_json::{Value, json},
    solana_program_runtime::solana_sbpf::{cross, jit::g2::checked, prof, program::BuiltinProgram, setup, sysc},
    solana_sdk_ids::bpf_loader_upgradeable,
};

/// First of all, while there is only one thread.
pub fn begin() {
    hugetext::init();
    *prof::IMAGE.lock().unwrap() = hugetext::SAVED.lock().unwrap().clone();
    sysc::opts();
    checker::install();
    // calls between programs go around the loader; for this the engine must know its entry point
    let loader = solana_builtins::BUILTINS.iter().find(|b| b.program_id == bpf_loader_upgradeable::id()).unwrap();
    let mut functions = BuiltinProgram::new_builtin();
    (loader.register_fn)(&mut functions, "entrypoint").unwrap();
    let entry = functions.get_function_registry().lookup_by_key(0x71E3CF81).map(|(_, (f, _))| f as *const () as usize).unwrap();
    cross::init(entry);
    setup::init();
    if setup::on(setup::TICKS) {
        solana_svm_measure::measure::calibrate();
    }
    prof::init();
}

/// Several threads will share the table of accounts; it cannot grow while they work, so it is made larger.
#[cfg(feature = "overlap")]
pub fn share_table() {
    SHARED.store(true, std::sync::atomic::Ordering::Relaxed);
}
#[cfg(feature = "overlap")]
static SHARED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Tables of constants, before the clock starts. Nothing in them depends on the blocks.
pub fn ready() {
    solana_program_runtime::cross::ready();
    solana_program_runtime::rsfast::ready();
    solana_syscalls::sysc_pda::ready();
    if several() {
        sig8::init();
    }
    #[cfg(feature = "overlap")]
    if SHARED.load(std::sync::atomic::Ordering::Relaxed) || std::env::var("RSX_WAVE").is_ok_and(|v| v != "0") {
        return solana_svm::flat::ready_with(1 << 16, 1 << 17);
    }
    solana_svm::flat::ready();
}

/// Memory of the machine code of all loaded programs and of its tables.
pub fn code_mb() -> usize {
    2 * prof::arena2_used()
}

/// What the proved checker says: how many programs it was asked about, accepted, refused (they run on Agave's compiler), and its time.
pub fn report() -> Value {
    let text = checked::report();
    let checker = serde_json::from_str(&text).unwrap_or(Value::String(text));
    json!({"code_mb": code_mb(), "checker": checker})
}

/// Eight signatures at a time, if the switches say so and the processor can.
pub fn several() -> bool {
    sig8::mode() & 3 != 0 && sig8::available()
}

/// For each transaction: are all its signatures right? They are checked together.
pub fn verdicts<const S: bool, D: AsRef<[u8]>>(transactions: &[TransactionView<S, D>]) -> Vec<bool> {
    let mut items = Vec::with_capacity(2 * transactions.len());
    let mut ends = Vec::with_capacity(transactions.len());
    for t in transactions {
        let msg = t.message_data();
        for (sig, key) in t.signatures().iter().zip(t.static_account_keys()) {
            items.push(sig8::Item { sig: sig.as_ref().try_into().unwrap(), key: key.as_ref().try_into().unwrap(), msg });
        }
        ends.push(items.len());
    }
    let mut right = vec![false; items.len()];
    sig8::verify_batch(&items, &mut right);
    let mut begin = 0;
    ends.into_iter().map(|end| right[std::mem::replace(&mut begin, end)..end].iter().all(|r| *r)).collect()
}

/// The verdicts for some transactions, each used where Agave checks the signatures of that transaction, so errors come in the same order.
pub struct Signatures(std::vec::IntoIter<bool>);

impl Signatures {
    pub fn check(transactions: &[UnsanitizedTransactionView<Bytes>]) -> Self {
        Self(if several() { verdicts(transactions) } else { vec![] }.into_iter())
    }
    /// The next transaction gets its verdict (without one it is checked in the usual way).
    pub fn next(&mut self) {
        sig8::set_next(self.0.next());
    }
    pub fn end(&self) {
        sig8::set_next(None);
    }
}
