// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! Only with the crates of an engine that prepares programs on threads of its own (feature "later", switch RS_LATER), see `helpers` in
//! solana-program-runtime.

use {
    crate::{engine::Look, reader::Block},
    serde_json::Value,
    solana_entry::block_component::ParsedBlockComponent,
    solana_program_runtime::{
        helpers::{self, Helpers},
        store,
    },
    solana_runtime::bank::Bank,
    std::cell::RefCell,
};

/// For the engine on one core; the one for several cores has its own.
pub struct Programs(Option<Helpers>);

impl Programs {
    pub fn start() -> Self {
        Self(Helpers::start())
    }
    /// They look at the accounts as this bank sees them.
    pub fn follow(&self, bank: &Bank) {
        bank.show_to_helpers();
    }
    pub fn report(&mut self) -> Value {
        if let Some(helpers) = &mut self.0 {
            helpers.stop();
        }
        serde_json::from_str(&helpers::report()).unwrap()
    }
}

/// --warm: our own code for every program that is known by now, before the clock starts.
pub fn warm() {
    if store::on() {
        let (made, refused) = store::warm(8);
        eprintln!("code of our own for {made} programs, {refused} refused");
    }
}

/// For the thread that reads the blocks: it tells the helpers which addresses the transactions name.
pub fn look() -> Option<Look> {
    let look = RefCell::new(helpers::Look::new()?);
    Some(Box::new(move |block: &Block| {
        let mut look = look.borrow_mut();
        for part in &block.parts {
            let ParsedBlockComponent::EntryBatch(entries) = &part.content else { continue };
            for tx in entries.iter().flat_map(|e| &e.transactions) {
                // nobody has checked these numbers yet
                let keys = tx.static_account_keys();
                let first = keys.len().saturating_sub(tx.num_readonly_unsigned_static_accounts().into());
                keys[first..].iter().for_each(|key| look.address(key));
                tx.address_table_lookup_iter().for_each(|t| look.table(t.account_key, t.readonly_indexes));
            }
        }
        look.flush();
        None
    }))
}
