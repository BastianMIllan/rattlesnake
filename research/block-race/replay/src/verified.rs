//! Slot-local signature verification. No guest execution occurs in these threads.
use super::{Bank, Case, SVMMessage, UnsanitizedTransactionView, TransactionVerificationMode, VersionedTransaction, Pubkey};
use agave_transaction_view::resolved_transaction_view::ResolvedTransactionView;
use solana_runtime_transaction::runtime_transaction::RuntimeTransaction;
use solana_transaction_error::TransactionResult;
use std::{collections::BTreeSet,thread};

pub(super) type Checked = RuntimeTransaction<ResolvedTransactionView<Vec<u8>>>;

pub(super) fn one(bank:&Bank,tx:&VersionedTransaction)->TransactionResult<Checked> {
    let wire = wincode::serialize(tx).expect("signed message encoding");
    let view = UnsanitizedTransactionView::try_new_unsanitized(wire).expect("transaction view");
    bank.verify_transaction(view,TransactionVerificationMode::FullVerification)
}

