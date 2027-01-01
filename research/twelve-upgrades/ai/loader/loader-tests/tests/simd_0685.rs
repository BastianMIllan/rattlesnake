// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! SIMD-0685, "Loader V3: Remove ExtendProgram": "The `ExtendProgram` instruction, discriminator `6`, MUST fail with `InvalidInstructionData`."
//! "No other Loader V3 instruction changes. No account layout changes."

use {
    loader_tests::{
        ALL, EXTEND,
        chain::{Record, Scenario, key, stock},
        elf,
        scenarios::{DATA_HEAD, extends, loader_id, others, programdata, rent},
    },
    solana_instruction_error::InstructionError::{self, *},
    solana_transaction_error::TransactionError,
};

const UNITS: u64 = 2370;

fn failed(e: InstructionError) -> Result<(), TransactionError> {
    Err(TransactionError::InstructionError(0, e))
}
fn named(name: &str) -> Scenario {
    extends().into_iter().find(|s| s.name == format!("extend/{name}")).unwrap_or_else(|| panic!("{name}"))
}
fn data_len(r: &Record) -> usize {
    r.account(&programdata(&key("program"))).unwrap().data.len()
}

/// Whatever stands behind the number 6 and whatever the accounts are: the same error, the same units, no other word in the log, nothing has changed.
#[test]
fn it_fails_in_every_form() {
    let id = loader_id();
    let mut before = std::collections::BTreeMap::new();
    let mut tried = 0;
    for s in extends() {
        let first = &s.blocks[0][0].instructions[0];
        if first.program_id != id || first.data.len() < 8 || first.data[..4] != [6, 0, 0, 0] || s.name.contains("units-2369") {
            continue;
        }
        let (off, on) = (stock(&s, 0), stock(&s, EXTEND));
        let tx = on.tx(0, 0);
        assert_eq!(tx.status, failed(InvalidInstructionData), "{}", s.name);
        assert_eq!(tx.logs, [format!("Program {id} invoke [1]"), format!("Program {id} failed: invalid instruction data")], "{}", s.name);
        assert_eq!(tx.units, UNITS, "{}", s.name);
        assert!(tx.calls.iter().all(|c| c.is_empty()));
        for (k, a) in &s.accounts {
            // the other blocks may do something with them
            if s.blocks.iter().flatten().all(|tx| tx.instructions.len() == 1 && tx.instructions[0].data.first() != Some(&3)) {
                assert_eq!(on.account(k), Some(&a.clone().into()), "{}: {k}", s.name);
            }
        }
        *before.entry(format!("{:?}", off.tx(0, 0).status)).or_insert(0) += 1;
        tried += 1;
    }
    println!("{tried} forms; without the feature they end like this: {before:?}");
    // the forms are worth something only if they end in different ways without the feature
    assert!(before.len() >= 6 && before[&format!("{:?}", Ok::<(), ()>(()))] >= 4, "{before:?}");
}
/// The program was not touched, so it runs in the same block. After a real extension it does not before the next block.
#[test]
fn a_program_goes_on_as_if_nothing_had_happened() {
    let s = named("by-10240");
    let (off, on) = (stock(&s, 0), stock(&s, EXTEND));
    let len = DATA_HEAD + elf("small").len();
    assert_eq!((off.tx(0, 0).status.clone(), off.tx(0, 1).status.clone()), (Ok(()), failed(UnsupportedProgramId)));
    assert_eq!((data_len(&off), off.tx(1, 0).status.clone()), (len + 10_240, Ok(())));
    assert_eq!((data_len(&on), on.tx(0, 1).status.clone(), on.tx(1, 0).status.clone()), (len, Ok(()), Ok(())));
    assert_eq!(on.lamports(&programdata(&key("program"))), rent(len));
}
/// "Any transaction containing `ExtendProgram` fails after activation."
#[test]
fn the_whole_transaction_fails() {
    let s = named("takes-the-rest-with-it");
    let (off, on) = (stock(&s, 0), stock(&s, EXTEND));
    assert_eq!(off.tx(0, 0).status, Ok(()));
    assert_eq!(off.lamports(&key("spill")), 1_000_000_000);
    assert_eq!(on.tx(0, 0).status, Err(TransactionError::InstructionError(1, InvalidInstructionData)));
    assert_eq!(on.lamports(&key("spill")), 0);
}
/// By a call it never came as far as the loader, and still does not.
#[test]
fn by_a_call_nothing_changes() {
    let s = named("by-call");
    let (off, on) = (stock(&s, 0), stock(&s, ALL));
    assert!(off == on);
    assert_eq!(on.tx(0, 0).status, failed(ProgramFailedToComplete));
    assert!(on.tx(0, 0).logs.iter().any(|l| l.contains("not supported by inner instructions")), "{:?}", on.tx(0, 0).logs);
}
/// "Its discriminator is retired and MUST NOT be reused"; the numbers around it mean what they meant.
#[test]
fn the_other_numbers() {
    let mut tried = 0;
    for s in extends().iter().filter(|s| s.name.contains("/tag-") || s.name.contains("/cut-")).chain(&others()) {
        assert!(stock(s, 0) == stock(s, EXTEND), "{}", s.name);
        tried += 1;
    }
    assert!(tried > 50, "{tried}");
    let checked = stock(&named("tag-7"), EXTEND);
    assert_eq!(checked.tx(0, 0).status, Ok(()));
    assert!(checked.tx(0, 0).has_log("New authority "));
}
/// "`Upgrade` must be able to grow the programdata account before `ExtendProgram` can be removed."
#[test]
fn an_upgrade_does_not_need_it() {
    let grown = DATA_HEAD + elf("large").len();
    for name in ["not-needed", "then-upgrade"] {
        let on = stock(&named(name), ALL);
        assert_eq!(data_len(&on), grown, "{name}");
        assert_eq!(on.0.last().unwrap().receipts[0].status, Ok(()), "{name}");
    }
    let s = named("authority-of-a-program");
    for mask in 0..=ALL {
        let r = stock(&s, mask);
        assert_eq!(r.tx(0, 0).status, failed(IncorrectAuthority), "the hot key alone may not");
        assert_eq!(r.tx(0, 1).status, Ok(()), "{:?}", r.tx(0, 1).logs);
        assert_eq!(r.tx(1, 0).status, Ok(()));
        assert_eq!(data_len(&r), grown);
        let owner = solana_pubkey::Pubkey::find_program_address(&[b"auth"], &key("caller")).0;
        assert_eq!(r.account(&programdata(&key("program"))).unwrap().data[13..45], owner.to_bytes(), "handed back");
    }
}
/// MUST: also on a chain where the proposal is not active on which it depends. There a longer file has no way any more.
#[test]
fn also_without_simd_0433() {
    let s = named("without-0433");
    let (off, on) = (stock(&s, 0), stock(&s, EXTEND));
    assert_eq!((off.tx(0, 0).status.clone(), off.tx(1, 0).status.clone()), (Ok(()), Ok(())));
    assert_eq!((on.tx(0, 0).status.clone(), on.tx(1, 0).status.clone()), (failed(InvalidInstructionData), failed(AccountDataTooSmall)));
    // the program that is there goes on
    assert_eq!(on.tx(2, 0).status, Ok(()));
}
#[test]
fn too_few_units() {
    let s = named("units-2369");
    let on = stock(&s, EXTEND);
    assert_eq!(on.tx(0, 0).status, failed(ComputationalBudgetExceeded));
    assert!(on == stock(&s, 0));
}
