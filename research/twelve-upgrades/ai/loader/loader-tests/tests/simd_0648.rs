// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! SIMD-0648, "Unbound LoaderV3 Instruction Data": "When deserializing LoaderV3 instructions, instead of aborting on instruction data larger than
//! 1232 bytes, deserialize all the data."

use {
    loader_tests::{
        ALL, WRITE,
        chain::{Record, Scenario, Tx, key, stock},
        elf,
        scenarios::{BUFFER_HEAD, WRITE_HEAD, Write, most, most_in_v1, payload, writes},
    },
    solana_instruction_error::InstructionError::{self, *},
    solana_transaction_error::TransactionError,
};

/// what the loader takes for every instruction
const UNITS: u64 = 2370;

fn failed(e: InstructionError) -> Result<(), TransactionError> {
    Err(TransactionError::InstructionError(0, e))
}
fn named(name: &str) -> Scenario {
    writes().into_iter().find(|s| s.name == format!("write/{name}")).unwrap_or_else(|| panic!("{name}"))
}
fn bytes(r: &Record) -> Vec<u8> {
    r.account(&key("buffer")).unwrap().data[BUFFER_HEAD..].to_vec()
}
/// the whole result of a refusal: nothing but the fee has changed, and the loader says nothing about the reason
fn refused_silently(r: &Record, s: &Scenario) {
    let tx = r.tx(0, 0);
    assert_eq!(tx.status, failed(InvalidInstructionData), "{}", s.name);
    let id = loader_tests::scenarios::loader_id();
    assert_eq!(
        tx.logs,
        [format!("Program {id} invoke [1]"), format!("Program {id} failed: invalid instruction data")],
        "{}",
        s.name
    );
    assert_eq!(tx.units, UNITS);
    let before = &s.accounts.iter().find(|a| a.0 == key("buffer")).unwrap().1;
    assert_eq!(r.account(&key("buffer")), Some(&before.clone().into()), "{}", s.name);
}

#[test]
fn every_length_up_to_the_largest_transaction() {
    // the text: "a legacy transaction delivers at best 1012 payload bytes, assuming the fee-payer is the buffer authority", "a V1 transaction can
    // deliver 3864 payload bytes per transaction"
    assert_eq!((most(1232, |tx| tx), most_in_v1()), (1012, 3864));
    let most = most_in_v1();
    for n in [0, 1, 1000, 1215, 1216, 1217, 1218, 1232, 2048, 3000, most] {
        let s = named(&format!("v1-{n}"));
        let (off, on) = (stock(&s, 0), stock(&s, WRITE));
        if WRITE_HEAD + n > 1232 {
            refused_silently(&off, &s);
        } else {
            // the text: "A V1 transaction can deliver 1216 payload bytes"
            assert!(off == on, "{n}");
        }
        assert_eq!(on.tx(0, 0).status, Ok(()), "{n}");
        assert_eq!(on.tx(0, 0).units, UNITS, "a long write costs what a short one costs");
        assert_eq!(bytes(&on), payload(n));
        assert!(on == stock(&s, ALL), "{n}");
    }
}
/// "including but not limited to longer than 1232 bytes", "better to explicitly unbound it in case new transaction formats or other changes allow
/// larger instruction data"
#[test]
fn no_other_bound_takes_the_place_of_the_old_one() {
    for n in [4000, 10_224, 10_225, 20_000, u16::MAX as usize - WRITE_HEAD] {
        let s = named(&format!("raw-{n}"));
        refused_silently(&stock(&s, 0), &s);
        let on = stock(&s, WRITE);
        assert_eq!(on.tx(0, 0).status, Ok(()), "{n}");
        assert_eq!(on.tx(0, 0).units, UNITS);
        assert!(bytes(&on) == payload(n), "{n}");
    }
}
/// "Care should be taken that an incorrect length on the write `Vec` does not over-allocate before failing validation."
#[test]
fn a_wrong_length_is_refused() {
    let mut tried = 0;
    for s in writes() {
        let Some((n, says)) = s.name.strip_prefix("write/v1-").and_then(|x| x.split_once("-says-")) else { continue };
        let (n, says): (usize, u64) = (n.parse().unwrap(), says.parse().unwrap());
        let on = stock(&s, WRITE);
        if says > n as u64 {
            refused_silently(&on, &s);
            assert!(on == stock(&s, 0), "{}", s.name);
        } else {
            // bytes that the length does not cover are ignored, as for every instruction of the loader
            let mut want = payload(says as usize);
            want.resize(3000, 0);
            assert_eq!(on.tx(0, 0).status, Ok(()), "{}", s.name);
            assert!(bytes(&on) == want, "{}", s.name);
        }
        tried += 1;
    }
    assert!(tried > 40, "{tried}");
    for n in [100, 3000] {
        for cut in [0, 3, 4, 5, 8, 12, 15] {
            let s = named(&format!("v1-{n}-cut-to-{cut}"));
            let on = stock(&s, WRITE);
            refused_silently(&on, &s);
            assert!(on == stock(&s, 0));
        }
    }
}
/// Neither a wrong length nor a long payload that is there makes the loader allocate more: the payload stays where it is. Counted are all large
/// allocations of a whole run, the start of the chain included.
#[test]
fn a_length_allocates_nothing() {
    let large = |w: Write| {
        let s = w.scenario("count", WRITE, Tx::v1);
        LARGE.with(|c| c.set((0, 0)));
        let r = stock(&s, WRITE);
        (LARGE.with(|c| c.get()), r.tx(0, 0).status.clone())
    };
    // what is made once for the whole process is there after this one
    large(Write::of(100));
    let (usual, status) = large(Write { says: 101, ..Write::of(100) });
    assert_eq!(status, failed(InvalidInstructionData));
    for says in [3001, 1 << 16, 1 << 20, 4 << 20, (4 << 20) + 1, 10 << 20, 1 << 30, 1 << 40, u64::MAX] {
        assert_eq!(large(Write { says, ..Write::of(100) }), (usual, failed(InvalidInstructionData)), "{says}");
        assert_eq!(large(Write { says, ..Write::of(3000) }), (usual, failed(InvalidInstructionData)), "{says}");
    }
    assert_eq!(large(Write::of(3000)), (usual, Ok(())));
    println!("allocations of 64 KiB and more in a whole run: {} with {} bytes, whatever the length says", usual.0, usual.1);
}
thread_local! { static LARGE: std::cell::Cell<(usize, usize)> = const { std::cell::Cell::new((0, 0)) }; }
struct Counting;
/// Counts the large allocations of each thread, how many and how many bytes.
unsafe impl std::alloc::GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: std::alloc::Layout) -> *mut u8 {
        if l.size() >= 64 << 10 {
            let _ = LARGE.try_with(|c| c.set((c.get().0 + 1, c.get().1 + l.size())));
        }
        unsafe { std::alloc::System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: std::alloc::Layout) {
        unsafe { std::alloc::System.dealloc(p, l) }
    }
}
#[global_allocator]
static MEMORY: Counting = Counting;

/// A long write is checked like a short one, in the same order, and says the same.
#[test]
fn a_long_write_fails_like_a_short_one() {
    let cases = [
        ("bytes-behind", None),
        ("middle", None),
        ("exactly-to-the-end", None),
        ("one-too-far", Some((AccountDataTooSmall, "Write overflow: "))),
        ("offset-max", Some((AccountDataTooSmall, "Write overflow: "))),
        ("no-accounts", Some((MissingAccount, ""))),
        ("one-account", Some((MissingAccount, ""))),
        ("other-authority", Some((IncorrectAuthority, "Incorrect buffer authority provided"))),
        ("unsigned", Some((MissingRequiredSignature, "Buffer authority did not sign"))),
        ("readonly-buffer", Some((ReadonlyDataModified, ""))),
        ("same-account-twice", Some((IncorrectAuthority, "Incorrect buffer authority provided"))),
        ("final-buffer", Some((Immutable, "Buffer is immutable"))),
        ("empty-account", Some((InvalidAccountData, ""))),
        ("fresh-account", Some((InvalidAccountData, "Invalid Buffer account"))),
        ("foreign-buffer", Some((ExternalAccountDataModified, ""))),
        ("programdata", Some((InvalidAccountData, "Invalid Buffer account"))),
        ("units-2369", Some((ComputationalBudgetExceeded, ""))),
        ("units-2370", None),
    ];
    for (name, want) in cases {
        let (short, long) = (named(&format!("v1-100-{name}")), named(&format!("v1-3000-{name}")));
        assert!(stock(&short, 0) == stock(&short, WRITE), "{name}");
        let off = stock(&long, 0);
        if name == "units-2369" {
            assert_eq!(off.tx(0, 0).status, failed(ComputationalBudgetExceeded));
        } else {
            refused_silently(&off, &long);
        }
        let (short, long) = (stock(&short, WRITE), stock(&long, WRITE));
        assert_eq!(short.tx(0, 0).status, long.tx(0, 0).status, "{name}");
        assert_eq!(short.tx(0, 0).units, long.tx(0, 0).units, "{name}");
        assert_eq!(short.tx(0, 0).logs.len(), long.tx(0, 0).logs.len(), "{name}");
        match want {
            None => assert_eq!(long.tx(0, 0).status, Ok(()), "{name}"),
            Some((e, log)) => {
                assert_eq!(long.tx(0, 0).status, failed(e), "{name}");
                assert!(long.tx(0, 0).has_log(log), "{name}: {:?}", long.tx(0, 0).logs);
            }
        }
    }
    let middle = stock(&named("v1-3000-middle"), WRITE);
    let want = [vec![0; 77], payload(3000), vec![0; 23]].concat();
    assert!(bytes(&middle) == want);
}
#[test]
fn all_or_nothing() {
    let s = named("v1-second-fails");
    let on = stock(&s, WRITE);
    assert_eq!(on.tx(0, 0).status, Err(TransactionError::InstructionError(1, AccountDataTooSmall)));
    assert_eq!(bytes(&on), vec![0; 3000]);
}
/// The text expects longer writes "via CPI". The system call for calls refuses every `Write` before the loader sees it, and the text changes only the
/// loader: so nothing changes here.
#[test]
fn no_write_by_a_call() {
    for (n, says) in [(100, 100), (1217, 1217), (5000, 5000), (10_224, 10_224), (5000, 5001)] {
        let s = named(&format!("by-call-{n}-says-{says}"));
        let (off, on) = (stock(&s, 0), stock(&s, ALL));
        assert!(off == on, "{n}");
        assert_eq!(on.tx(0, 0).status, failed(ProgramFailedToComplete));
        assert!(on.tx(0, 0).logs.iter().any(|l| l.contains("not supported by inner instructions")), "{:?}", on.tx(0, 0).logs);
    }
    // more than 10 KiB: no call at all
    let s = named("by-call-10225-says-10225");
    assert!(stock(&s, 0) == stock(&s, ALL));
    assert_ne!(stock(&s, ALL).tx(0, 0).status, Ok(()));
}
#[test]
fn a_whole_program() {
    let s = named("whole-program");
    let on = stock(&s, WRITE);
    for (b, block) in on.0.iter().enumerate() {
        for r in &block.receipts {
            assert_eq!(r.status, Ok(()), "block {b}");
        }
    }
    println!("{} bytes in {} transactions", elf("large").len(), on.0[0].receipts.len() - 1);
    let off = stock(&s, 0);
    assert_ne!(off.tx(1, 0).status, Ok(()), "without the long writes there is no program in the buffer");
}
