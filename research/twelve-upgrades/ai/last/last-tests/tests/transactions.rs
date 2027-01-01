//! SIMD-0529 and SIMD-0565 as a program sees them: whole transactions, with exact compute units and errors.

use {
    last_tests::*,
    solana_account::{AccountSharedData, ReadableAccount},
    solana_instruction::AccountMeta,
    solana_instruction_error::InstructionError,
    solana_program_runtime::execution_budget::SVMTransactionExecutionCost,
    solana_pubkey::Pubkey,
    solana_signer::Signer,
    solana_syscalls::{
        big_mod_exp::big_mod_exp,
        secp256r1::{self, Endianness, Point, Scalar},
    },
    solana_transaction_error::TransactionError,
};

/// Around one call: 30 instructions and the second note, which takes 100 units. Up to a call that does not come back: 20.
const AROUND: u64 = 130;
const BEFORE: u64 = 20;
/// Between two calls of one loop
const AGAIN: u64 = 16;

const FAILED: InstructionError = InstructionError::ProgramFailedToComplete;
/// the instruction that matters is the fourth one, behind those for the budget
fn error(e: InstructionError) -> Result<(), TransactionError> {
    Err(TransactionError::InstructionError(3, e))
}
/// It came back with `value` and took so many units.
#[track_caller]
fn came_back(out: &Outcome, value: u64, units: u64) {
    assert_eq!(out.status, Ok(()), "{}", out.text());
    assert_eq!(out.returned(), Some(value), "{}", out.text());
    assert_eq!(out.between(), AROUND + units, "{}", out.text());
}
/// The program was ended there, after so many units, for that reason.
#[track_caller]
fn aborted(out: &Outcome, reason: &str, units: u64) {
    assert_eq!(out.status, error(FAILED), "{}", out.text());
    assert!(out.failure().contains(reason), "{reason}: {}", out.text());
    assert_eq!(out.between(), BEFORE + units, "{}", out.text());
    assert_eq!(out.return_data, None);
}
/// The units were not enough, so all of them are gone.
#[track_caller]
fn exhausted(out: &Outcome, limit: u64) {
    assert_eq!(out.status, error(InstructionError::ComputationalBudgetExceeded), "{}", out.text());
    assert_eq!(out.units, limit, "{}", out.text());
}
const VIOLATION: &str = "Access violation";
const LENGTH: &str = "InvalidLength";
const ATTRIBUTE: &str = "InvalidAttribute";

/// The numbers above, from syscalls whose prices everybody knows.
#[test]
fn units_around_a_call() {
    let w = &mut World::without(&[]);
    for elf in [programs::CALLER, programs::CALLER_OLD, programs::CALLER_V3] {
        let id = w.program(elf);
        let prices = SVMTransactionExecutionCost::default();
        // the neutral element of the twisted Edwards curve: y = 1
        let mut one = [0; 32];
        one[0] = 1;
        let mut call = Call::new(VALIDATE, [0; 5]);
        call.args[1] = call.push(&one);
        came_back(&w.call(&id, &call), 0, prices.curve25519_edwards_validate_point_cost);
        let mut call = Call::new(GROUP_OP, [0; 5]);
        call.args[2] = call.push(&one);
        call.args[3] = call.args[2];
        call.args[4] = HEAP + 1000;
        came_back(&w.call(&id, &call), 0, prices.curve25519_edwards_add_cost);
        let mut call = Call::new(MSM, [0, 0, 0, 1, HEAP + 1000]);
        call.args[1] = call.push(&one);
        call.args[2] = call.args[1];
        came_back(&w.call(&id, &call), 0, prices.curve25519_edwards_msm_base_cost);
        // the point at infinity of G1, compressed, big endian
        let mut call = Call::new(DECOMPRESS, [5 | 0x80, 0, HEAP + 1000, 0, 0]);
        let mut infinity = [0; 48];
        infinity[0] = 0xc0;
        call.args[1] = call.push(&infinity);
        came_back(&w.call(&id, &call), 0, prices.bls12_381_g1_decompress_cost);
        // a curve that does not exist costs nothing
        for which in [VALIDATE, GROUP_OP, MSM, DECOMPRESS, PAIRING] {
            aborted(&w.call(&id, &Call::new(which, [99, 0, 0, 0, 0])), ATTRIBUTE, 0);
        }
    }
}

/// All of this again, whoever runs the programs.
#[test]
fn every_way() {
    in_every_way();
}

mod modexp {
    use super::*;

    const RESULT: u64 = HEAP + 4096;

    /// params at the start of the heap, then the inputs
    fn call(base: &[u8], exponent: &[u8], modulus: &[u8]) -> Call {
        let mut call = Call::new(MODEXP, [0; 5]);
        call.args[0] = call.push(&[0; 48]);
        let (b, e, m) = (call.push(base), call.push(exponent), call.push(modulus));
        set(&mut call, 0, b);
        set(&mut call, 1, base.len() as u64);
        set(&mut call, 2, e);
        set(&mut call, 3, exponent.len() as u64);
        set(&mut call, 4, m);
        set(&mut call, 5, modulus.len() as u64);
        call.args[1] = RESULT;
        // one byte more than the result: it has to stay as it was
        call.heap.resize(4096 + modulus.len() + 1, 0xEE);
        call.back = (RESULT, modulus.len() as u64 + 1);
        call
    }
    /// one of the six numbers of the record
    fn set(call: &mut Call, i: usize, value: u64) {
        call.heap[8 * i..8 * i + 8].copy_from_slice(&value.to_le_bytes());
    }
    fn get(call: &Call, i: usize) -> u64 {
        u64::from_le_bytes(call.heap[8 * i..8 * i + 8].try_into().unwrap())
    }
    /// The whole price, written down once more from the text and not taken from the engine
    fn price(base: &[u8], exponent: &[u8], modulus: &[u8]) -> u64 {
        let words = base.len().max(modulus.len()).div_ceil(8) as u64;
        let complexity = words * words + 22;
        let bit = |bytes: &[u8]| (0..8 * bytes.len()).rev().find(|i| bytes[i / 8] >> (i % 8) & 1 == 1).unwrap_or(0) as u64;
        let adjusted = match exponent.len() {
            0..=32 => bit(exponent),
            len => 8 * (len as u64 - 32) + bit(&exponent[len - 32..]),
        };
        let is_one = exponent.iter().enumerate().all(|(i, b)| *b == u8::from(i == 0)) && !exponent.is_empty();
        50 + if is_one { complexity.div_ceil(15) } else { complexity * (3 + 20 * (adjusted / 64 + 1)) }
    }
    fn world() -> (World, Pubkey) {
        let mut w = World::without(&[]);
        let id = w.program(programs::CALLER);
        (w, id)
    }

    #[test]
    fn vectors() {
        let (mut w, id) = world();
        let v3 = w.program(programs::CALLER_V3);
        let mut exponent = [0xff; 32];
        exponent[..5].copy_from_slice(&[0x2e, 0xfc, 0xff, 0xff, 0xfe]);
        let mut modulus = [0xff; 32];
        modulus[..5].copy_from_slice(&[0x2f, 0xfc, 0xff, 0xff, 0xfe]);
        let mut three = [0; 32];
        three[0] = 3;
        let mut one = vec![0; 32];
        one[0] = 1;
        let mut ten = [0; 40];
        ten[0] = 10;
        let list: [(&[u8], &[u8], &[u8], &[u8], u64); 8] = [
            // words 4, complexity 38, exponent words 4: 38 * (3 + 80)
            (&three, &exponent, &modulus, &one, 50 + 38 * 83),
            // words 1, complexity 23, exponent words 1
            (&[], &[], &[3], &[1], 50 + 23 * 23),
            (&[0x00, 0xe1, 0xf5, 0x05], &[1], &[0xb3, 0x15], &[0x5d, 0x11], 50 + 2),
            (&[0x00, 0xe1, 0xf5, 0x05], &[1, 0, 0, 0], &[0xb3, 0x15, 0, 0], &[0x5d, 0x11, 0, 0], 50 + 2),
            (&[2], &[10], &[0xff, 0xff], &[0, 4], 50 + 23 * 23),
            (&[0; 3], &[0; 33], &[0xff; 9], &[1, 0, 0, 0, 0, 0, 0, 0, 0], 50 + 26 * 23),
            // zeros at the end of the exponent cost something from the 33rd byte on: 8 * 8 bits, so two words
            (&[2], &ten[..32], &[0xff, 0xff], &[0, 4], 50 + 23 * 23),
            (&[2], &ten, &[0xff, 0xff], &[0, 4], 50 + 23 * 43),
        ];
        for (base, exponent, modulus, want, units) in list {
            for id in [&id, &v3] {
                let out = w.call(id, &call(base, exponent, modulus));
                came_back(&out, 0, units);
                assert_eq!(out.bytes(), [want, &[0xEE]].concat());
            }
        }
        // RSA with 2048 bits: the example of the text
        let chance = &mut Chance::new(20);
        let (base, mut modulus) = (chance.bytes(256), chance.bytes(256));
        modulus[0] |= 1;
        let out = w.call(&id, &call(&base, &[1, 0, 1], &modulus));
        came_back(&out, 0, 24_108);
    }

    #[test]
    fn many_sizes() {
        let (mut w, id) = world();
        let chance = &mut Chance::new(21);
        for round in 0..60 {
            let mut len = |most: u64| chance.below(most + 1) as usize;
            let (b, e, m) = (len(512), len(if round % 4 == 0 { 120 } else { 20 }), len(511) + 1);
            let (base, mut exponent, mut modulus) = (chance.bytes(b), chance.bytes(e), chance.bytes(m));
            modulus[0] |= 1;
            if round % 5 == 1 && e > 0 {
                // the exponent 1 in every width
                exponent.fill(0);
                exponent[0] = 1;
            }
            if round % 5 == 2 {
                let from = exponent.len() / 3;
                exponent[from..].fill(0);
            }
            let units = price(&base, &exponent, &modulus);
            if units > 1_300_000 || modulus == [1] {
                continue;
            }
            let mut want = vec![0; m];
            assert!(big_mod_exp(&base, &exponent, &modulus, &mut want));
            want.push(0xEE);
            let out = w.call(&id, &call(&base, &exponent, &modulus));
            came_back(&out, 0, units);
            assert_eq!(out.bytes(), want);
        }
    }

    #[test]
    fn lengths() {
        let (mut w, id) = world();
        let good = call(&[5; 512], &[1, 0, 1], &[7; 512]);
        came_back(&w.call(&id, &good), 0, price(&[5; 512], &[1, 0, 1], &[7; 512]));
        for field in [1, 3, 5] {
            for len in [513, 1 << 16, 1 << 32, 1 << 63, u64::MAX - 7, u64::MAX] {
                let mut bad = call(&[5; 32], &[1, 0, 1], &[7; 32]);
                set(&mut bad, field, len);
                // only what is paid before the record is looked at
                aborted(&w.call(&id, &bad), LENGTH, 50);
                // nobody looks at the addresses
                for pointer in [0, 2, 4] {
                    set(&mut bad, pointer, u64::MAX);
                }
                aborted(&w.call(&id, &bad), LENGTH, 50);
            }
        }
        // 512 bytes of exponent are allowed, but with a modulus of that size nobody can pay for them
        let out = w.call(&id, &call(&[5; 1], &[255; 512], &[7; 8]));
        came_back(&out, 0, price(&[5; 1], &[255; 512], &[7; 8]));
        exhausted(&w.call(&id, &call(&[5; 512], &[255; 512], &[7; 512])), 1_400_000);
    }

    #[test]
    fn modulus() {
        let (mut w, id) = world();
        let mut list: Vec<Vec<u8>> = vec![vec![], vec![0], vec![1], vec![2], vec![0xfe], vec![0; 512], vec![0, 1], vec![4; 100]];
        list.push([vec![1], vec![0; 511]].concat());
        list.push([vec![0; 511], vec![1]].concat());
        for m in list {
            for e in [&[][..], &[1], &[3]] {
                let out = w.call(&id, &call(&[9; 20], e, &m));
                aborted(&out, ATTRIBUTE, price(&[9; 20], e, &m));
            }
        }
        // the modulus is looked at before the place of the result
        let mut both = call(&[9; 20], &[3], &[4; 10]);
        both.args[1] = 0;
        aborted(&w.call(&id, &both), ATTRIBUTE, price(&[9; 20], &[3], &[4; 10]));
        let mut nothing = call(&[], &[], &[]);
        nothing.args[1] = u64::MAX;
        aborted(&w.call(&id, &nothing), ATTRIBUTE, price(&[], &[], &[]));
    }

    /// Addresses at which there is nothing, of which a part is missing, or which go around the end of the numbers
    fn nowhere(len: u64) -> [u64; 8] {
        [0, 1 << 20, HEAP - 1, HEAP + 32 * 1024 - len + 1, HEAP + 32 * 1024, 0x5_0000_0000, u64::MAX - len + 1, u64::MAX]
    }

    #[test]
    fn addresses() {
        let (mut w, id) = world();
        let (base, exponent, modulus) = (&[3; 40][..], &[1, 2, 3][..], &[9; 24][..]);
        let all = price(base, exponent, modulus);
        let good = call(base, exponent, modulus);
        came_back(&w.call(&id, &good), 0, all);
        // the record
        for at in [0, 1 << 20, HEAP - 8, HEAP + 32 * 1024 - 40, HEAP + 32 * 1024, 0x5_0000_0000, u64::MAX - 47, u64::MAX - 7] {
            let mut bad = good.clone();
            bad.args[0] = at;
            aborted(&w.call(&id, &bad), VIOLATION, 50);
        }
        for off in 1..8 {
            let mut bad = good.clone();
            bad.heap.splice(0..0, vec![0; off]);
            bad.args[0] += off as u64;
            aborted(&w.call(&id, &bad), "Unaligned pointer", 50);
        }
        // the inputs: the exponent decides the price, so what comes before it costs only the 50
        for (field, len, units) in [(0, 40, all), (2, 3, 50), (4, 24, all)] {
            for at in nowhere(len) {
                let mut bad = good.clone();
                set(&mut bad, field, at);
                aborted(&w.call(&id, &bad), VIOLATION, units);
            }
        }
        // the result
        for at in nowhere(24) {
            let mut bad = good.clone();
            bad.args[1] = at;
            aborted(&w.call(&id, &bad), VIOLATION, all);
        }
        // the program itself can be read, not written
        let mut bad = good.clone();
        bad.args[1] = TEXT;
        aborted(&w.call(&id, &bad), VIOLATION, all);
        let mut reads = good.clone();
        set(&mut reads, 0, TEXT);
        came_back(&w.call(&id, &reads), 0, all);
        // inputs need no alignment, and an empty one needs no address
        let mut odd = good.clone();
        for field in [0, 2, 4] {
            let at = get(&odd, field);
            set(&mut odd, field, at + 1);
        }
        came_back(&w.call(&id, &odd), 0, all);
        for empty in [1, 3] {
            let mut odd = good.clone();
            set(&mut odd, empty - 1, u64::MAX);
            set(&mut odd, empty, 0);
            let (b, e) = if empty == 1 { (&[][..], exponent) } else { (base, &[][..]) };
            came_back(&w.call(&id, &odd), 0, price(b, e, modulus));
        }
        // two things wrong: the first step that fails decides
        let mut bad = good.clone();
        set(&mut bad, 0, HEAP - 16);
        set(&mut bad, 4, HEAP - 32);
        let out = w.call(&id, &bad);
        aborted(&out, "0x2fffffff0", all);
        set(&mut bad, 2, HEAP - 64);
        aborted(&w.call(&id, &bad), "0x2ffffffc0", 50);
    }

    #[test]
    fn overlaps() {
        let (mut w, id) = world();
        let chance = &mut Chance::new(22);
        let (base, exponent, mut modulus) = (chance.bytes(64), chance.bytes(8), chance.bytes(64));
        modulus[0] |= 1;
        let mut want = vec![0; 64];
        assert!(big_mod_exp(&base, &exponent, &modulus, &mut want));
        let good = call(&base, &exponent, &modulus);
        let (b, e, m) = (get(&good, 0), get(&good, 2), get(&good, 4));
        // over the record, over each input, half over two of them
        for at in [HEAP, HEAP + 8, b, b + 32, e - 32, e, m - 32, m, m + 32] {
            let mut over = good.clone();
            over.args[1] = at;
            over.back = (at, 64);
            let out = w.call(&id, &over);
            came_back(&out, 0, price(&base, &exponent, &modulus));
            assert_eq!(hex(&out.bytes()), hex(&want), "{at:x}");
        }
        // all inputs are the same bytes
        let mut same = good.clone();
        for field in [0, 2, 4] {
            set(&mut same, field, m);
        }
        set(&mut same, 3, 64);
        assert!(big_mod_exp(&modulus, &modulus, &modulus, &mut want));
        let out = w.call(&id, &same);
        came_back(&out, 0, price(&modulus, &modulus, &modulus));
        assert_eq!(out.bytes()[..64], want);
    }

    #[test]
    fn not_enough_units() {
        let (mut w, id) = world();
        let good = call(&[3; 40], &[1, 2, 3], &[9; 24]);
        let out = w.call(&id, &good);
        let all = price(&[3; 40], &[1, 2, 3], &[9; 24]);
        // what the transaction needs up to the syscall, with the instruction that calls it
        let first: u64 = out.logs.iter().find_map(|l| l.strip_prefix("Program consumption: ")?.split(' ').next()?.parse().ok()).unwrap();
        let before = 1_400_000 - first + BEFORE;
        for (missing, units) in [(1, all), (all - 50, all), (1, 50), (50, 50)] {
            let mut call = good.clone();
            if units == 50 {
                // would fail for another reason right after
                call.args[0] = 0;
            }
            w.limit = (before + units - missing) as u32;
            let limit = w.limit.into();
            exhausted(&w.call(&id, &call), limit);
        }
        // exactly enough: the syscall is done, the program gets no further
        w.limit = (before + all) as u32;
        let limit = w.limit.into();
        let out = w.call(&id, &good);
        assert_eq!((out.status.clone(), out.units), (error(InstructionError::ProgramFailedToComplete), limit), "{}", out.text());
        w.limit = (before + 50) as u32;
        let mut bad = good.clone();
        bad.args[0] = 0;
        aborted(&w.call(&id, &bad), VIOLATION, 50);
    }

    #[test]
    fn accounts_as_memory() {
        let (mut w, id) = world();
        let (mine, other) = (w.key().pubkey(), w.key().pubkey());
        for (key, owner) in [(mine, id), (other, w.payer.pubkey())] {
            w.store(&key, &AccountSharedData::new_with_data(10_000_000, vec![7; 64], &owner));
        }
        w.go_to(2);
        let mut want = vec![0; 24];
        assert!(big_mod_exp(&[3; 40], &[1, 2, 3], &[9; 24], &mut want));
        let units = price(&[3; 40], &[1, 2, 3], &[9; 24]);
        // the data of the first account: 8 bytes for their number, 88 in front of the data
        let data = INPUT + 96;
        let mut good = call(&[3; 40], &[1, 2, 3], &[9; 24]);
        good.args[1] = data + 8;
        good.back = (data + 8, 24);
        good.accounts = vec![AccountMeta::new(mine, false)];
        let before = w.account(&mine);
        let out = w.call(&id, &good);
        came_back(&out, 0, units);
        assert_eq!(out.bytes(), want);
        let after = w.account(&mine);
        assert_eq!(after.data()[8..32], want);
        assert_eq!((&after.data()[..8], &after.data()[32..]), (&before.data()[..8], &before.data()[32..]));
        // an account that it may not write, for one of two reasons
        for meta in [AccountMeta::new_readonly(mine, false), AccountMeta::new(other, false)] {
            let key = meta.pubkey;
            let before = w.account(&key);
            good.accounts = vec![meta];
            let out = w.call(&id, &good);
            assert!(matches!(out.status, Err(TransactionError::InstructionError(3, _))), "{}", out.text());
            assert_eq!(w.account(&key), before);
        }
    }

    #[test]
    fn between_programs_and_again() {
        let (mut w, id) = world();
        let relay = w.program(programs::RELAY);
        let good = call(&[3; 40], &[1, 2, 3], &[9; 24]);
        let units = price(&[3; 40], &[1, 2, 3], &[9; 24]);
        let direct = w.call(&id, &good);
        let out = w.run(&[good.relayed(&relay, &id)], &[]);
        came_back(&out, 0, units);
        assert_eq!(out.bytes(), direct.bytes());
        let mut bad = good.clone();
        set(&mut bad, 0, 0);
        let out = w.run(&[bad.relayed(&relay, &id)], &[]);
        assert_eq!(out.status, error(FAILED));
        assert_eq!(out.between(), BEFORE + units);
        // one transaction, several calls
        let mut often = good.clone();
        often.times = 30;
        let out = w.call(&id, &often);
        assert_eq!(out.between(), 29 * (units + AGAIN) + units + AROUND, "{}", out.text());
        let out = w.run(&[good.instruction(&id), good.relayed(&relay, &id), good.instruction(&id)], &[]);
        assert_eq!(out.status, Ok(()));
        assert_eq!(out.logs.iter().filter(|l| l.starts_with("Program log: 0x0")).count(), 3);
    }

    /// Before the activation nobody knows the syscall.
    #[test]
    fn inactive() {
        let mut w = World::without(&[simd_0529()]);
        for elf in [programs::CALLER, programs::CALLER_V3] {
            let id = w.program(elf);
            let out = w.call(&id, &call(&[3; 40], &[1, 2, 3], &[9; 24]));
            // as for every program of that kind which calls something that does not exist
            assert_eq!(out.status, error(FAILED), "{}", out.text());
            assert_eq!((out.failure(), out.between(), out.units), ("unsupported BPF instruction", BEFORE, 1_400_000));
        }
    }
}

mod p256 {
    use super::*;

    const LE: u64 = 7;
    const BE: u64 = 7 | 0x80;
    const ADD: u64 = 0;
    const SUB: u64 = 1;
    const MUL: u64 = 2;
    const RESULT: u64 = HEAP + 8192;
    const FILL: u8 = 0xEE;

    fn endianness(curve: u64) -> Endianness {
        if curve == BE { Endianness::Big } else { Endianness::Little }
    }
    /// the generator, most significant byte first
    fn generator() -> Point {
        let words: [u64; 8] = [
            0x6b17d1f2e12c4247,
            0xf8bce6e563a440f2,
            0x77037d812deb33a0,
            0xf4a13945d898c296,
            0x4fe342e2fe1a7f9b,
            0x8ee7eb4a7c0f9e16,
            0x2bce33576b315ece,
            0xcbb6406837bf51f5,
        ];
        words.iter().flat_map(|w| w.to_be_bytes()).collect::<Vec<u8>>().try_into().unwrap()
    }
    fn flip<const N: usize>(mut x: [u8; N]) -> [u8; N] {
        x[N % 32..].chunks_mut(32).for_each(|c| c.reverse());
        x
    }
    /// s G in the order of bytes of the curve
    fn multiple(s: u64, curve: u64) -> Point {
        let mut scalar = [0; 32];
        scalar[24..].copy_from_slice(&s.to_be_bytes());
        let point = secp256r1::multiply(&scalar, &generator(), Endianness::Big).unwrap();
        if curve == BE { point } else { flip(point) }
    }
    fn scalar(x: u64, curve: u64) -> Scalar {
        let mut scalar = [0; 32];
        scalar[24..].copy_from_slice(&x.to_be_bytes());
        if curve == BE { scalar } else { flip(scalar) }
    }
    /// the number of points, and the prime
    fn order(curve: u64) -> [u8; 32] {
        constant([0xffffffff00000000, 0xffffffffffffffff, 0xbce6faada7179e84, 0xf3b9cac2fc632551], curve)
    }
    fn prime(curve: u64) -> [u8; 32] {
        constant([0xffffffff00000001, 0x0000000000000000, 0x00000000ffffffff, 0xffffffffffffffff], curve)
    }
    fn constant(words: [u64; 4], curve: u64) -> [u8; 32] {
        let bytes: [u8; 32] = words.iter().flat_map(|w| w.to_be_bytes()).collect::<Vec<u8>>().try_into().unwrap();
        if curve == BE { bytes } else { flip(bytes) }
    }
    /// what comes back when nothing was written
    fn untouched() -> Vec<u8> {
        vec![FILL; 65]
    }
    fn with_end(point: &Point) -> Vec<u8> {
        [&point[..], &[FILL]].concat()
    }
    fn finish(mut call: Call) -> Call {
        call.heap.resize(8192 + 65, FILL);
        call.back = (RESULT, 65);
        call
    }
    fn group_op(curve: u64, op: u64, left: &[u8], right: &[u8]) -> Call {
        let mut call = Call::new(GROUP_OP, [curve, op, 0, 0, RESULT]);
        call.args[2] = call.push(left);
        call.args[3] = call.push(right);
        finish(call)
    }
    fn validate(curve: u64, point: &[u8]) -> Call {
        let mut call = Call::new(VALIDATE, [curve, 0, 0, 0, 0]);
        call.args[1] = call.push(point);
        call
    }
    fn decompress(curve: u64, point: &[u8]) -> Call {
        let mut call = Call::new(DECOMPRESS, [curve, 0, RESULT, 0, 0]);
        call.args[1] = call.push(point);
        finish(call)
    }
    fn msm(curve: u64, scalars: &[Scalar], points: &[Point]) -> Call {
        let mut call = Call::new(MSM, [curve, 0, 0, points.len() as u64, RESULT]);
        call.args[1] = call.push(&scalars.concat());
        call.args[2] = call.push(&points.concat());
        // behind the points, which can need more room
        let at = call.heap.len().next_multiple_of(8);
        call.heap.resize(at + 65, FILL);
        call.args[4] = HEAP + at as u64;
        call.back = (call.args[4], 65);
        call
    }
    fn msm_price(n: u64) -> u64 {
        9_000 + 3_800 * n.saturating_sub(1)
    }
    fn world() -> (World, Pubkey) {
        let mut w = World::without(&[]);
        let id = w.program(programs::CALLER_OLD);
        (w, id)
    }

    #[test]
    fn group_operations() {
        let (mut w, id) = world();
        let v3 = w.program(programs::CALLER_V3);
        let zero = [0; 64];
        for curve in [LE, BE] {
            let m = |s| multiple(s, curve);
            let minus = |s| secp256r1::subtract(&zero, &m(s), endianness(curve)).unwrap();
            let ops: Vec<(u64, Vec<u8>, Point, Point)> = vec![
                (ADD, m(2).to_vec(), m(3), m(5)),
                (ADD, m(2).to_vec(), m(2), m(4)),
                (ADD, m(2).to_vec(), zero, m(2)),
                (ADD, zero.to_vec(), m(2), m(2)),
                (ADD, zero.to_vec(), zero, zero),
                (ADD, m(9).to_vec(), minus(9), zero),
                (ADD, m(9).to_vec(), minus(7), m(2)),
                (SUB, m(9).to_vec(), m(7), m(2)),
                (SUB, m(7).to_vec(), m(9), minus(2)),
                (SUB, m(9).to_vec(), m(9), zero),
                (SUB, m(9).to_vec(), minus(9), m(18)),
                (SUB, m(9).to_vec(), zero, m(9)),
                (SUB, zero.to_vec(), m(9), minus(9)),
                (SUB, zero.to_vec(), zero, zero),
                // the scalar stands on the left, as with the other curves
                (MUL, scalar(6, curve).to_vec(), m(7), m(42)),
                (MUL, scalar(1, curve).to_vec(), m(7), m(7)),
                (MUL, scalar(0, curve).to_vec(), m(7), zero),
                (MUL, scalar(6, curve).to_vec(), zero, zero),
            ];
            for (op, left, right, want) in ops {
                let units = if op == MUL { 9_000 } else { 520 };
                for id in [&id, &v3] {
                    let out = w.call(id, &group_op(curve, op, &left, &right));
                    came_back(&out, 0, units);
                    assert_eq!(hex(&out.bytes()), hex(&with_end(&want)), "{op} {} {}", hex(&left), hex(&right));
                }
            }
        }
    }

    /// Everything that is not a point, in the order of bytes of the curve
    fn no_points(curve: u64) -> Vec<Point> {
        let good = multiple(5, curve);
        let mut list = vec![[0xff; 64]];
        let mut one = [0; 64];
        one[63] = 1;
        list.push(one);
        one[0] = 1;
        list.push(one);
        // x or y too large by the prime or equal to it, one bit wrong, x and y exchanged, the other order of bytes
        for half in [0, 32] {
            let mut bad = good;
            bad[half..half + 32].copy_from_slice(&prime(curve));
            list.push(bad);
            let mut bad = [0; 64];
            bad[half..half + 32].copy_from_slice(&prime(curve));
            list.push(bad);
            let mut bad = good;
            bad[half + 31] ^= 1;
            list.push(bad);
            let mut bad = good;
            bad[half..half + 32].fill(0);
            list.push(bad);
        }
        // points of the curve with an x or a y so small that the prime can be added to it: nothing is wrong with them but that
        let small_x = (1..).find_map(|x| {
            let mut point: [u8; 33] = [0; 33];
            (point[0], point[32]) = (2, x);
            secp256r1::decompress(&point, Endianness::Big)
        });
        let small_y = [
            [0xd7325d7646cd60d8, 0x0a92738ceb345f84, 0x4cffaf35841022ca, 0xb176f692de8de1d7].map(u64::to_be_bytes).concat(),
            [0, 0, 0, 5u64].map(u64::to_be_bytes).concat(),
        ];
        for (half, point) in [(0, small_x.unwrap()), (32, small_y.concat().try_into().unwrap())] {
            assert!(secp256r1::validate(&point, Endianness::Big));
            let mut bad = point;
            let small = bad[half + 31];
            bad[half..half + 32].copy_from_slice(&prime(BE));
            // the prime ends with 32 * 3 ones, so the addition is a carry and a small number
            for byte in &mut bad[half + 20..half + 32] {
                *byte = 0;
            }
            bad[half + 19] += 1;
            bad[half + 31] = small - 1;
            list.push(if curve == BE { bad } else { flip(bad) });
        }
        let mut bad = good;
        bad.rotate_left(32);
        list.push(bad);
        list.push(flip(good));
        list
    }

    #[test]
    fn invalid_points_and_scalars() {
        let (mut w, id) = world();
        for curve in [LE, BE] {
            let good = multiple(3, curve);
            for bad in no_points(curve) {
                let out = w.call(&id, &validate(curve, &bad));
                came_back(&out, 1, 20);
                let calls = [
                    (group_op(curve, ADD, &bad, &good), 520),
                    (group_op(curve, ADD, &good, &bad), 520),
                    (group_op(curve, SUB, &bad, &good), 520),
                    (group_op(curve, SUB, &good, &bad), 520),
                    (group_op(curve, ADD, &bad, &[0; 64]), 520),
                    (group_op(curve, MUL, &scalar(3, curve), &bad), 9_000),
                    (group_op(curve, MUL, &scalar(0, curve), &bad), 9_000),
                    (msm(curve, &[scalar(3, curve); 2], &[good, bad]), 12_800),
                    (msm(curve, &[scalar(0, curve); 2], &[bad, good]), 12_800),
                ];
                for (mut call, units) in calls {
                    let out = w.call(&id, &call);
                    came_back(&out, 1, units);
                    assert_eq!(out.bytes(), untouched());
                    // nobody looks at the place of a result that does not exist
                    call.args[4] = 0;
                    came_back(&w.call(&id, &call), 1, units);
                }
            }
            // scalars from the order of the group on
            let mut more = order(curve);
            more[if curve == BE { 31 } else { 0 }] += 1;
            for bad in [order(curve), more, prime(curve), [0xff; 32]] {
                for point in [good, [0; 64]] {
                    let out = w.call(&id, &group_op(curve, MUL, &bad, &point));
                    came_back(&out, 1, 9_000);
                    assert_eq!(out.bytes(), untouched());
                    let out = w.call(&id, &msm(curve, &[bad, scalar(1, curve)], &[point, good]));
                    came_back(&out, 1, 12_800);
                    assert_eq!(out.bytes(), untouched());
                }
            }
            let mut last = order(curve);
            last[if curve == BE { 31 } else { 0 }] -= 1;
            let out = w.call(&id, &group_op(curve, MUL, &last, &good));
            came_back(&out, 0, 9_000);
            assert_eq!(out.bytes(), with_end(&secp256r1::subtract(&[0; 64], &good, endianness(curve)).unwrap()));
        }
    }

    #[test]
    fn validation_and_decompression() {
        let (mut w, id) = world();
        let v3 = w.program(programs::CALLER_V3);
        for curve in [LE, BE] {
            came_back(&w.call(&id, &validate(curve, &[0; 64])), 0, 20);
            for s in 1..8 {
                let point = multiple(s, curve);
                for id in [&id, &v3] {
                    came_back(&w.call(id, &validate(curve, &point)), 0, 20);
                }
                let y_is_odd = point[if curve == BE { 63 } else { 32 }] & 1;
                for prefix in 2..4 {
                    let compressed = [&[prefix], &point[..32]].concat();
                    let want = if prefix & 1 == y_is_odd { point } else { secp256r1::subtract(&[0; 64], &point, endianness(curve)).unwrap() };
                    for id in [&id, &v3] {
                        let out = w.call(id, &decompress(curve, &compressed));
                        came_back(&out, 0, 610);
                        assert_eq!(hex(&out.bytes()), hex(&with_end(&want)));
                    }
                }
                for prefix in [0, 1, 4, 5, 6, 7, 0x82, 255] {
                    let mut call = decompress(curve, &[&[prefix], &point[..32]].concat());
                    let out = w.call(&id, &call);
                    came_back(&out, 1, 610);
                    assert_eq!(out.bytes(), untouched());
                    call.args[2] = 0;
                    came_back(&w.call(&id, &call), 1, 610);
                }
            }
            // x = p, all ones, and an x without a point
            let none = (0..).map(|x| scalar(x, curve)).find(|x| secp256r1::decompress(&[&[2], &x[..]].concat().try_into().unwrap(), endianness(curve)).is_none());
            for x in [prime(curve), [0xff; 32], none.unwrap()] {
                for prefix in 2..4 {
                    let out = w.call(&id, &decompress(curve, &[&[prefix], &x[..]].concat()));
                    came_back(&out, 1, 610);
                    assert_eq!(out.bytes(), untouched());
                }
            }
            // the identity has no compressed form
            came_back(&w.call(&id, &decompress(curve, &[0; 33])), 1, 610);
        }
    }

    #[test]
    fn multiscalar() {
        let (mut w, id) = world();
        for curve in [LE, BE] {
            // the sum of nothing, from nowhere
            for at in [0, 1, u64::MAX] {
                let mut call = msm(curve, &[], &[]);
                (call.args[1], call.args[2]) = (at, at);
                let out = w.call(&id, &call);
                came_back(&out, 0, 9_000);
                assert_eq!(out.bytes(), with_end(&[0; 64]));
            }
            let out = w.call(&id, &msm(curve, &[scalar(6, curve)], &[multiple(7, curve)]));
            came_back(&out, 0, 9_000);
            assert_eq!(out.bytes(), with_end(&multiple(42, curve)));
            // P - P
            let point = multiple(7, curve);
            let minus = secp256r1::subtract(&[0; 64], &point, endianness(curve)).unwrap();
            let out = w.call(&id, &msm(curve, &[scalar(5, curve); 2], &[point, minus]));
            came_back(&out, 0, 12_800);
            assert_eq!(out.bytes(), with_end(&[0; 64]));
        }
        // 1 G + 2 2G + 3 3G ... is a sum of squares
        w.heap = 256 * 1024;
        for n in [2u64, 5, 40, 365] {
            let scalars: Vec<Scalar> = (1..=n).map(|i| scalar(i, BE)).collect();
            let points: Vec<Point> = (1..=n).map(|i| multiple(i, BE)).collect();
            let call = msm(BE, &scalars, &points);
            let out = w.call(&id, &call);
            came_back(&out, 0, msm_price(n));
            assert_eq!(out.bytes(), with_end(&multiple(n * (n + 1) * (2 * n + 1) / 6, BE)));
        }
        w.heap = 32 * 1024;
        // nobody can pay for 368
        let call = Call::new(MSM, [BE, 0, 0, 368, 0]);
        exhausted(&w.call(&id, &call), 1_400_000);
        let call = Call::new(MSM, [BE, 0, 0, 512, 0]);
        exhausted(&w.call(&id, &call), 1_400_000);
        // more than 512 is too many for every curve, and was before
        for n in [513, 1 << 32, u64::MAX / 64 + 1, u64::MAX] {
            for curve in [0, 1, LE, BE, 99] {
                aborted(&w.call(&id, &Call::new(MSM, [curve, 0, 0, n, 0])), LENGTH, 0);
            }
        }
    }

    #[test]
    fn addresses() {
        let (mut w, id) = world();
        let end = HEAP + 32 * 1024;
        for curve in [LE, BE] {
            let (p, q, s) = (multiple(3, curve), multiple(4, curve), scalar(5, curve));
            for at in [0, HEAP - 1, end - 32, end, 0x5_0000_0000, u64::MAX] {
                let mut call = validate(curve, &p);
                call.args[1] = at;
                aborted(&w.call(&id, &call), VIOLATION, 20);
                for op in [ADD, SUB, MUL] {
                    let left = if op == MUL { &s[..] } else { &p[..] };
                    let units = if op == MUL { 9_000 } else { 520 };
                    for arg in [2, 3, 4] {
                        let mut call = group_op(curve, op, left, &q);
                        // the scalar is only half as long
                        call.args[arg] = if (op, arg, at) == (MUL, 2, end - 32) { at + 1 } else { at };
                        aborted(&w.call(&id, &call), VIOLATION, units);
                    }
                }
                let compressed = [&[2], &p[..32]].concat();
                for arg in [1, 2] {
                    let mut call = decompress(curve, &compressed);
                    call.args[arg] = at;
                    aborted(&w.call(&id, &call), VIOLATION, 610);
                }
                for arg in [1, 2, 4] {
                    let mut call = msm(curve, &[s; 2], &[p, q]);
                    call.args[arg] = at;
                    aborted(&w.call(&id, &call), VIOLATION, 12_800);
                }
            }
            // results cannot go into the program
            let mut call = group_op(curve, ADD, &p, &q);
            call.args[4] = TEXT;
            aborted(&w.call(&id, &call), VIOLATION, 520);
            // `result` of the validation is not used
            let mut call = validate(curve, &p);
            call.args[2] = u64::MAX;
            came_back(&w.call(&id, &call), 0, 20);
            // an unreadable input ends the program even if the other one is no point
            let mut call = group_op(curve, ADD, &[0xff; 64], &q);
            call.args[3] = 0;
            aborted(&w.call(&id, &call), VIOLATION, 520);
            // no alignment, and the result over the inputs
            let mut call = Call::new(GROUP_OP, [curve, ADD, HEAP + 1, HEAP + 65, HEAP + 33]);
            call.heap = [&[0], &p[..], &q[..]].concat();
            call.back = (HEAP + 33, 64);
            let out = w.call(&id, &call);
            came_back(&out, 0, 520);
            assert_eq!(out.bytes(), multiple(7, curve));
            let mut call = Call::new(DECOMPRESS, [curve, HEAP + 3, HEAP + 3, 0, 0]);
            call.heap = [&[0, 0, 0][..], &compressed(&p, curve), &[0; 31]].concat();
            call.back = (HEAP + 3, 64);
            let out = w.call(&id, &call);
            came_back(&out, 0, 610);
            assert_eq!(out.bytes(), p);
            let mut call = Call::new(MSM, [curve, HEAP + 5, HEAP + 69, 2, HEAP + 1]);
            call.heap = [&[0; 5][..], &s, &s, &p, &q].concat();
            call.back = (HEAP + 1, 64);
            let out = w.call(&id, &call);
            came_back(&out, 0, 12_800);
            assert_eq!(out.bytes(), multiple(35, curve));
        }
    }
    fn compressed(point: &Point, curve: u64) -> Vec<u8> {
        let y_is_odd = point[if curve == BE { 63 } else { 32 }] & 1;
        [&[2 + y_is_odd], &point[..32]].concat()
    }

    #[test]
    fn not_enough_units() {
        let (mut w, id) = world();
        let (p, q, s) = (multiple(3, BE), multiple(4, BE), scalar(5, BE));
        let calls = [
            (validate(BE, &p), 20),
            (group_op(BE, ADD, &p, &q), 520),
            (group_op(BE, SUB, &p, &q), 520),
            (group_op(BE, MUL, &s, &q), 9_000),
            (decompress(BE, &compressed(&p, BE)), 610),
            (msm(BE, &[], &[]), 9_000),
            (msm(BE, &[s], &[p]), 9_000),
            (msm(BE, &[s, s], &[p, q]), 12_800),
        ];
        for (mut call, units) in calls {
            w.limit = 1_400_000;
            let out = w.call(&id, &call);
            came_back(&out, 0, units);
            let first: u64 = out.logs.iter().find_map(|l| l.strip_prefix("Program consumption: ")?.split(' ').next()?.parse().ok()).unwrap();
            let before = 1_400_000 - first + BEFORE;
            // the price comes before the inputs are looked at
            (call.args[1], call.args[2]) = if call.which == GROUP_OP { (call.args[1], 0) } else { (0, 0) };
            w.limit = (before + units - 1) as u32;
            let limit = w.limit.into();
            exhausted(&w.call(&id, &call), limit);
            w.limit = (before + units) as u32;
            if call.args[3] != 0 || call.which != MSM {
                aborted(&w.call(&id, &call), VIOLATION, units);
            }
        }
    }

    #[test]
    fn unknown_operations_and_curves() {
        let (mut w, id) = world();
        let (p, q) = (multiple(3, BE), multiple(4, BE));
        for op in [3, 4, 1 << 32, 1 << 32 | 1, u64::MAX] {
            for curve in [LE, BE] {
                aborted(&w.call(&id, &group_op(curve, op, &p, &q)), ATTRIBUTE, 0);
            }
        }
        for curve in [2, 3, 8, 9, 0x7f, 0x80, 0x81, 0x88, 0x107, 1 << 32 | 7, 1 << 63 | 7, u64::MAX] {
            aborted(&w.call(&id, &group_op(curve, ADD, &p, &q)), ATTRIBUTE, 0);
            aborted(&w.call(&id, &validate(curve, &p)), ATTRIBUTE, 0);
            aborted(&w.call(&id, &decompress(curve, &compressed(&p, BE))), ATTRIBUTE, 0);
            aborted(&w.call(&id, &msm(curve, &[scalar(1, BE)], &[p])), ATTRIBUTE, 0);
        }
        // there are no pairings on this curve
        for curve in [LE, BE] {
            aborted(&w.call(&id, &Call::new(PAIRING, [curve, 1, HEAP, HEAP, HEAP])), ATTRIBUTE, 0);
        }
    }

    #[test]
    fn between_programs_and_into_accounts() {
        let (mut w, id) = world();
        let relay = w.program(programs::RELAY);
        let (p, q, s) = (multiple(3, BE), multiple(4, BE), scalar(5, BE));
        for (call, units) in [
            (group_op(BE, ADD, &p, &q), 520),
            (group_op(BE, MUL, &s, &q), 9_000),
            (decompress(BE, &compressed(&p, BE)), 610),
            (msm(BE, &[s, s], &[p, q]), 12_800),
            (validate(BE, &p), 20),
        ] {
            let direct = w.call(&id, &call);
            let out = w.run(&[call.relayed(&relay, &id)], &[]);
            came_back(&out, 0, units);
            assert_eq!(out.return_data, direct.return_data);
        }
        let mine = w.key().pubkey();
        w.store(&mine, &AccountSharedData::new(10_000_000, 64, &id));
        w.go_to(2);
        let mut call = group_op(BE, ADD, &p, &q);
        call.args[4] = INPUT + 96;
        call.accounts = vec![AccountMeta::new(mine, false)];
        came_back(&w.call(&id, &call), 0, 520);
        assert_eq!(w.account(&mine).data(), multiple(7, BE));
        call.accounts = vec![AccountMeta::new_readonly(mine, false)];
        let out = w.call(&id, &call);
        assert!(matches!(out.status, Err(TransactionError::InstructionError(3, _))), "{}", out.text());
        assert_eq!(w.account(&mine).data(), multiple(7, BE));
    }

    /// Before the activation the two ids are as unknown as any other number.
    #[test]
    fn inactive() {
        let mut w = World::without(&[simd_0565()]);
        for elf in [programs::CALLER, programs::CALLER_V3] {
            let id = w.program(elf);
            let (p, q, s) = (multiple(3, BE), multiple(4, BE), scalar(5, BE));
            for curve in [LE, BE] {
                for make in [
                    &|curve| group_op(curve, ADD, &p, &q) as Call,
                    &|curve| group_op(curve, SUB, &p, &q),
                    &|curve| group_op(curve, MUL, &s, &q),
                    &|curve| group_op(curve, 77, &s, &q),
                    &|curve| validate(curve, &p),
                    &|curve| decompress(curve, &compressed(&p, BE)),
                    &|curve| msm(curve, &[s], &[p]),
                    &|curve| Call::new(PAIRING, [curve, 1, HEAP, HEAP, HEAP]),
                ] as [&dyn Fn(u64) -> Call; 8]
                {
                    let out = w.call(&id, &make(curve));
                    aborted(&out, ATTRIBUTE, 0);
                    let unknown = w.call(&id, &make(99));
                    assert_eq!((&out.logs, out.units, &out.status), (&unknown.logs, unknown.units, &unknown.status));
                }
                aborted(&w.call(&id, &Call::new(MSM, [curve, 0, 0, 513, 0])), LENGTH, 0);
            }
        }
    }
}
