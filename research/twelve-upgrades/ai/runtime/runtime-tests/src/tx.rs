// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! Transactions of all three formats, with exactly the list of accounts that a scene wants.

use {
    solana_hash::Hash,
    solana_keypair::Keypair,
    solana_message::{
        MessageHeader, VersionedMessage, compiled_instruction::CompiledInstruction, legacy,
        v0::{self, MessageAddressTableLookup},
        v1::{self, TransactionConfig},
    },
    solana_pubkey::Pubkey,
    solana_signer::Signer,
    solana_transaction::versioned::VersionedTransaction,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Legacy,
    V0,
    V1,
}

/// an instruction: program, accounts (true: writable), data
#[derive(Clone)]
pub struct Ix(pub Pubkey, pub Vec<(Pubkey, bool)>, pub Vec<u8>);

#[derive(Clone)]
pub struct Plan {
    pub format: Format,
    pub ixs: Vec<Ix>,
    /// accounts that no instruction names, read-only
    pub extra: Vec<Pubkey>,
    /// the first so many addresses of this table, read-only (only V0)
    pub table: Option<(Pubkey, u8)>,
}

impl Plan {
    pub fn new(format: Format, ixs: Vec<Ix>) -> Self {
        Self { format, ixs, extra: vec![], table: None }
    }
    pub fn bytes(&self, payer: &Keypair, blockhash: Hash) -> Vec<u8> {
        // payer, writable, read-only, unused ones
        let mut keys = vec![payer.pubkey()];
        let mut add = |k: Pubkey| {
            if !keys.contains(&k) {
                keys.push(k);
            }
        };
        let writable = |k: &Pubkey| self.ixs.iter().any(|ix| ix.1.iter().any(|a| a.0 == *k && a.1));
        self.ixs.iter().for_each(|ix| ix.1.iter().filter(|a| a.1).for_each(|a| add(a.0)));
        self.ixs.iter().for_each(|ix| ix.1.iter().map(|a| a.0).chain([ix.0]).filter(|k| !writable(k)).for_each(&mut add));
        let written = keys.iter().skip(1).filter(|k| writable(k)).count();
        keys.extend(&self.extra);
        let header = MessageHeader {
            num_required_signatures: 1,
            num_readonly_signed_accounts: 0,
            num_readonly_unsigned_accounts: (keys.len() - 1 - written) as u8,
        };
        let at = |k: &Pubkey| keys.iter().position(|x| x == k).unwrap() as u8;
        let instructions = self
            .ixs
            .iter()
            .map(|ix| CompiledInstruction { program_id_index: at(&ix.0), accounts: ix.1.iter().map(|a| at(&a.0)).collect(), data: ix.2.clone() })
            .collect::<Vec<_>>();
        let message = match self.format {
            Format::Legacy => {
                VersionedMessage::Legacy(legacy::Message { header, account_keys: keys, recent_blockhash: blockhash, instructions })
            }
            Format::V0 => VersionedMessage::V0(v0::Message {
                header,
                account_keys: keys,
                recent_blockhash: blockhash,
                instructions,
                address_table_lookups: self
                    .table
                    .iter()
                    .map(|(key, n)| MessageAddressTableLookup { account_key: *key, writable_indexes: vec![], readonly_indexes: (0..*n).collect() })
                    .collect(),
            }),
            Format::V1 => VersionedMessage::V1(v1::Message {
                header,
                config: TransactionConfig::empty().with_compute_unit_limit(1_400_000).with_loaded_accounts_data_size_limit(64 << 20),
                lifetime_specifier: blockhash,
                account_keys: keys,
                instructions,
            }),
        };
        // signed by hand: the library refuses to sign some of what a hostile sender could send
        let signatures = vec![payer.sign_message(&message.serialize())];
        wincode::serialize(&VersionedTransaction { signatures, message }).unwrap()
    }
}
