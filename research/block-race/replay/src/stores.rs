//! Observer for the supported Agave 4.5.1 account update hook.
//! One serial native replay per process. Never retain a shared account or a transaction.
use super::{digest_account, output, sha};
use solana_account::{AccountSharedData, ReadableAccount};
use solana_accounts_db::{
    accounts_update_notifier_interface::{AccountForGeyser, AccountsUpdateNotifierInterface},
    bank_id::BankId,
};
use solana_pubkey::Pubkey;
use solana_transaction::sanitized::SanitizedTransaction;
use std::{fs::File, io::{BufWriter,Write}, path::Path, sync::{Arc,Mutex}};

#[derive(Debug)]
struct Stream {
    saves: BufWriter<File>,
    stages: BufWriter<File>,
    next: u64,
    finished: bool,
}

#[derive(Debug)]
pub struct Capture(Mutex<Stream>);

impl Capture {
    pub fn new(dir: &Path) -> Arc<Self> {
        let mut saves = output(dir, "stores.tsv");
        let mut stages = output(dir, "boundaries.tsv");
        writeln!(saves, "write_version\tslot\tbank_id\tsignature\tkey_index\tpubkey\tlamports\tdata_len\trent_epoch\texecutable\towner\tdata_sha256\taccount_digest").unwrap();
        writeln!(stages, "slot\tstage\tnext_version").unwrap();
        Arc::new(Self(Mutex::new(Stream {saves, stages, next:0, finished:false})))
    }

    pub fn mark(&self, slot:u64, stage:&str) {
        let mut out = self.0.lock().unwrap();
        assert!(!out.finished);
        let next = out.next;
        out.saves.flush().unwrap();
        writeln!(out.stages, "{slot}\t{stage}\t{next}").unwrap();
        out.stages.flush().unwrap();
    }

    pub fn finish(&self) {
        let mut out = self.0.lock().unwrap();
        assert!(!out.finished);
        out.saves.flush().unwrap();
        out.stages.flush().unwrap();
        out.finished = true;
    }
}

impl AccountsUpdateNotifierInterface for Capture {
    fn snapshot_notifications_enabled(&self) -> bool { false }
    fn notify_account_update(&self, slot:u64, bank_id:BankId, account:&AccountSharedData,
        txn:&Option<&SanitizedTransaction>, pubkey:&Pubkey, write_version:u64) {
        let mut out = self.0.lock().unwrap();
        assert!(!out.finished);
        assert_eq!(write_version, out.next, "missing or reordered native callback");
        let (signature, index) = if let Some(t) = txn {
            let msg = t.message();
            let idx = msg.account_keys().iter().position(|k| k == pubkey).expect("unresolved saved key");
            assert!(msg.is_writable(idx), "read-only key saved");
            (t.signature().to_string(), idx.to_string())
        } else {
            ("-".to_owned(), "-".to_owned())
        };
        // Keep the raw account fields even when zero lamports imply a tombstone on disk.
        writeln!(out.saves, "{write_version}\t{slot}\t{}\t{signature}\t{index}\t{pubkey}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            u64::from(bank_id), account.lamports(), account.data().len(), account.rent_epoch(),
            u8::from(account.executable()), account.owner(), sha(account.data()), digest_account(account)).unwrap();
        out.next = out.next.checked_add(1).unwrap();
    }
    fn notify_account_restore_from_snapshot(&self,_:u64,_:u64,_:&AccountForGeyser<'_>) {
        panic!("unexpected snapshot restore");
    }
    fn notify_end_of_restore_from_snapshot(&self) {
        panic!("unexpected snapshot completion");
    }
}
