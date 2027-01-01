//! Every rule of the text, one by one, with the result written out; and what a careless or hostile program could hand over.

use {
    crate::{
        Loader, Receipt, account, address,
        lab::{Lab, must_be_same},
        r, rs,
        script::*,
        w, wallet, ws,
    },
    solana_account::ReadableAccount,
    solana_instruction::AccountMeta,
    solana_pubkey::Pubkey,
    solana_sdk_ids::{ed25519_program, native_loader, system_program},
};

/// The accounts of the instruction in most tests, by index.
const X: u16 = 0; // 1000 bytes, belongs to the called program
const Y: u16 = 1; // 300 bytes, belongs to the calling program
const Z: u16 = 2; // no data, belongs to the called program
const READONLY: u16 = 3; // 50 bytes, belongs to the called program
const SIGNER: u16 = 4; // a wallet
const PDA: u16 = 5; // the calling program can sign for it
const PROGRAM: u16 = 6; // the called program
const X_AGAIN: u16 = 8;
const N: u16 = 9;
/// nothing is mapped there
const NOWHERE: u64 = 0x7_0000_0000;

/// what a call into another program costs, whatever it brings along
const INVOKE: u64 = 946;

fn pda(lab: &Lab) -> (Pubkey, u8) {
    Pubkey::find_program_address(&[b"seed"], &lab.a.id())
}

/// Sets the accounts of the bank up, and gives those of the instruction.
fn setting(lab: &mut Lab) -> Vec<AccountMeta> {
    let (a, b, p) = (lab.a.id(), lab.b.id(), pda(lab).0);
    let bytes = |n: usize| (0..n).map(|i| (i * 7) as u8).collect::<Vec<u8>>();
    let (x, y, z, ro, s) = (address("x"), address("y"), address("z"), address("ro"), address("s"));
    lab.accounts(vec![
        (x, account(1_000_000_000, bytes(1000), b)),
        (y, account(2_000_000_000, bytes(300), a)),
        (z, account(3_000_000_000, vec![], b)),
        (ro, account(4_000_000_000, bytes(50), b)),
        (s, wallet(5_000_000_000)),
        (p, wallet(6_000_000_000)),
    ]);
    vec![w(x), w(y), w(z), r(ro), ws(s), w(p), r(b), r(system_program::id()), w(x)]
}

/// One new call. `spoil` can change what was prepared, before it is handed over.
fn call(lab: &mut Lab, name: &str, metas: &[AccountMeta], cpi: &Cpi, spoil: impl FnOnce(&mut Script, &Prepared)) -> Receipt {
    call_with(lab, name, metas, cpi, |s, p| {
        spoil(s, p);
        [number(p.instruction), number(p.seeds), number(p.n_seeds), number(0), number(0)]
    })
}
fn call_with(lab: &mut Lab, name: &str, metas: &[AccountMeta], cpi: &Cpi, args: impl FnOnce(&mut Script, &Prepared) -> [At; 5]) -> Receipt {
    let mut s = Script::new();
    let p = s.prepare(cpi);
    let args = args(&mut s, &p);
    s.call(Call::V2, args).check(RESULT, 0, 77);
    let ix = lab.a(metas, s.ok());
    lab.run(name, &[ix])
}

/// The line "Program .. consumed U of T compute units" of this program: U and T
fn consumed(receipt: &Receipt, program: &Pubkey) -> (u64, u64) {
    let line = receipt.logs.iter().find(|l| l.starts_with(&format!("Program {program} consumed "))).expect("it has not run");
    let numbers: Vec<u64> = line.split(" ").filter_map(|w| w.parse().ok()).collect();
    (numbers[0], numbers[1])
}

pub fn all(lab: &mut Lab) {
    layout(lab);
    places(lab);
    costs(lab);
    wrong_accounts(lab);
    wrong_pointers(lab);
    too_much(lab);
    rights(lab);
    programs(lab);
    changes(lab);
    not_looked_at(lab);
    nested(lab);
    limits(lab);
}

/// `CpiInstruction` and `CpiAccount` are read as the text says; the accounts arrive in the order of the call, with the flags of the call.
fn layout(lab: &mut Lab) {
    let metas = setting(lab);
    let mut inner = Script::new();
    for i in 0..5 {
        inner.log(key(i), 32);
        inner.log(marker(i), 4);
    }
    let accounts = vec![meta(SIGNER, true, true), meta(READONLY, false, false), meta(X, true, false), meta(Y, false, false), meta(X_AGAIN, false, false)];
    let receipt = call(lab, "layout", &metas, &Cpi::new(lab.b.id().to_bytes(), accounts, inner.ok()), |_, _| {});
    let keys = |i: u16| metas[i as usize].pubkey.to_bytes().to_vec();
    // duplicate or 255, signer, writable, executable
    let expected = [
        (keys(SIGNER), [255, 1, 1, 0]),
        (keys(READONLY), [255, 0, 0, 0]),
        (keys(X), [255, 0, 1, 0]),
        (keys(Y), [255, 0, 0, 0]),
        (keys(X), [2, 0, 0, 0]),
    ];
    let expected: Vec<Vec<u8>> = expected.into_iter().flat_map(|(key, flags)| [key, flags.to_vec()]).collect();
    assert_eq!(receipt.must_be_ok().fields(), expected);

    // the same table, fixed when the program was compiled ("the account indices can be known at compile time")
    let names: Vec<Pubkey> = (0..16).map(|i| address(&format!("table {i}"))).collect();
    lab.accounts(names.iter().map(|k| (*k, wallet(1_000_000_000))).collect());
    let mut many: Vec<AccountMeta> = names.iter().enumerate().map(|(i, k)| [w, rs, ws, r][i % 4](*k)).collect();
    many.push(r(lab.b.id()));
    let mut inner = Script::new();
    (0..16).for_each(|i| {
        inner.log(key(i), 32).log(marker(i), 4);
    });
    let receipt = call(lab, "a table in the program", &many, &Cpi::new(lab.b.id().to_bytes(), vec![], inner.ok()), |s, p| {
        s.pointer(number(p.instruction + 8), STATIC).word(number(p.instruction + 16), 16);
    });
    let expected: Vec<Vec<u8>> = (0..16)
        .flat_map(|i| [names[i].to_bytes().to_vec(), [[255, 0, 1, 0], [255, 1, 0, 0], [255, 1, 1, 0], [255, 0, 0, 0]][i % 4].to_vec()])
        .collect();
    assert_eq!(receipt.must_be_ok().fields(), expected);

    // no accounts, no data; r4 and r5 mean nothing
    let metas = setting(lab);
    let mut transfer = vec![2, 0, 0, 0];
    transfer.extend(5u64.to_le_bytes());
    let cpi = Cpi::new(system_program::id().to_bytes(), vec![meta(SIGNER, true, true), meta(Z, true, false)], transfer);
    let [one, two] = [[0, 0], [u64::MAX, 0x3_0000_0001]].map(|[r4, r5]| {
        call_with(lab, "r4 and r5", &metas, &cpi, |_, p| [number(p.instruction), number(p.seeds), number(0), number(r4), number(r5)])
    });
    must_be_same("with other numbers in r4 and r5", &one, &two);
    assert_eq!(one.must_be_ok().account(&address("z")).lamports(), 3_000_000_005);
}

/// The two structures may lie anywhere in the memory of the program: on the stack, in the data of an account, in the instruction data.
fn places(lab: &mut Lab) {
    let metas = setting(lab);
    let accounts = vec![meta(X, true, false), meta(Y, true, false)];
    let mut inner = Script::new();
    inner.fill(data(0), 3, 9).log(data(0), 4).log(data(1), 40);
    let cpi = Cpi::new(lab.b.id().to_bytes(), accounts, inner.ok());
    // a stack frame far away from those in use, in both layouts of the stack
    let stack = number(0x2_0000_0000 + 10 * 0x2000 + 0x100);
    for (name, place) in [("stack", stack), ("the data of an account", data(Y as u64).plus(if lab.a.loader == Loader::V1 { 5 } else { 8 }))] {
        let receipt = call_with(lab, &format!("the structures on/in {name}"), &metas, &cpi, |s, p| {
            s.copy(place, number(p.instruction), 40).copy(place.plus(40), number(p.accounts), 8);
            s.pointer(place.plus(8), place.plus(40));
            [place, number(p.seeds), number(0), number(0), number(0)]
        });
        assert_eq!(receipt.must_be_ok().fields()[0][..3], [9, 9, 9]);
        assert_eq!(receipt.account(&address("x")).data()[..3], [9, 9, 9]);
    }
}

/// "The CU charge remains based on 34 bytes per account"; "all other costs of a CPI remain the same".
fn costs(lab: &mut Lab) {
    let metas = setting(lab);
    let b = lab.b.id();
    let program_len = lab.world.bank.get_account(&b).unwrap().data().len() as u64;
    // what each account costs when it is named for the first time
    let per_account = [1000 / 250, 300 / 250, 0, 50 / 250, 0, 0, program_len / 250, 0];
    let mut last = 0;
    for (n, bytes) in [(0u64, 24u64), (0, 249), (0, 250), (1, 24), (7, 24), (8, 24), (9, 24), (16, 24), (32, 499), (64, 500), (128, 24), (255, 24), (255, 10_240)] {
        let accounts = (0..n).map(|i| meta((i % 8) as u16, false, false)).collect();
        let mut data = Script::new().ok();
        data.resize(bytes as usize, 0);
        let mut s = Script::new();
        let p = s.prepare(&Cpi::new(b.to_bytes(), accounts, data));
        let saved = s.room(16);
        for i in 0..2 {
            s.call(Call::Remaining, [number(0); 5]).copy(number(saved + 8 * i), RESULT, 8);
        }
        s.invoke(Call::V2, &p).check(RESULT, 0, 77).log_word(number(saved)).log_word(number(saved + 8));
        let ix = lab.a(&metas, s.ok());
        let receipt = lab.run(&format!("costs of {n} accounts and {bytes} bytes"), &[ix]);
        let left: Vec<u64> = receipt.must_be_ok().fields().iter().map(|f| u64::from_le_bytes(f[..].try_into().unwrap())).collect();
        // From one system call to the next the program does the same number of steps, but `call` in driver.c finds number 2 five comparisons earlier
        // than number 7.
        let steps = left[0] - left[1] - 100 - 5;
        let cost = left[1] - steps - consumed(&receipt, &b).1;
        let expected = INVOKE + bytes / 250 + 34 * n / 250 + 80 * n / 250 + per_account[..n.min(8) as usize].iter().sum::<u64>();
        assert_eq!(cost, expected, "{n} accounts, {bytes} bytes");
        last = cost;
    }
    // written out once: 946 + 40 + 34 + 81 + 4 + 1 and the called program
    assert_eq!(last, 1106 + program_len / 250);
}

/// "If account_index is out of range: MissingAccount"; flags other than 0 and 1: InvalidArgument. Both without a line in the log of their own.
fn wrong_accounts(lab: &mut Lab) {
    let metas = setting(lab);
    let b = lab.b.id();
    let raw = |index, writable, signer| Meta { index, writable, signer };
    let data = Script::new().ok();
    let good = Cpi::new(b.to_bytes(), vec![raw(X, 0, 0); 30], data);
    let overwrite = |s: &mut Script, p: &Prepared, accounts: &[Meta]| {
        s.bytes(number(p.accounts), &accounts.iter().flat_map(Meta::bytes).collect::<Vec<_>>());
    };
    let twin = call(lab, "thirty good accounts", &metas, &good, |s, p| overwrite(s, p, &good.accounts));
    // what is left when the called program starts, plus what this call has cost
    let before = consumed(twin.must_be_ok(), &b).1 + INVOKE + 34 * 30 / 250 + 80 * 30 / 250 + 4;
    let (missing, argument) = ("MissingAccount", "InvalidArgument");
    for (name, bad, error) in [
        ("the index behind the last one", vec![(0, raw(N, 0, 0))], missing),
        ("... as the last account", vec![(29, raw(N, 0, 0))], missing),
        ("index 255", vec![(3, raw(255, 1, 0))], missing),
        ("index 256 is not 0", vec![(3, raw(256, 0, 0))], missing),
        ("index 65535", vec![(3, raw(65535, 1, 1))], missing),
        ("writable 2", vec![(7, raw(X, 2, 0))], argument),
        ("writable 255", vec![(7, raw(X, 255, 0))], argument),
        ("signer 2", vec![(29, raw(X, 0, 2))], argument),
        ("signer 128", vec![(0, raw(SIGNER, 1, 128))], argument),
        ("a wrong flag of an account that is not there", vec![(4, raw(N, 2, 0))], argument),
        ("first a wrong index, then a wrong flag", vec![(4, raw(N, 0, 0)), (5, raw(X, 2, 0))], missing),
        ("first a wrong flag, then a wrong index", vec![(4, raw(X, 0, 2)), (5, raw(N, 0, 0))], argument),
        ("a wrong index comes before rights that the program does not have", vec![(4, raw(X, 1, 1)), (5, raw(N, 0, 0))], missing),
    ] {
        // the same steps as in the twin, only with other bytes
        let mut accounts = good.accounts.clone();
        bad.iter().for_each(|(i, m)| accounts[*i] = *m);
        let receipt = call(lab, name, &metas, &good, |s, p| overwrite(s, p, &accounts));
        receipt.must_fail(&format!("InstructionError(2, {error})"));
        // ComputeBudget twice, then: invoke, consumed, failed. No line of the call
        assert_eq!(receipt.logs.len(), 7, "{name}: {:?}", receipt.logs);
        let (used, of) = consumed(&receipt, &lab.a.id());
        // `of` was read before the 256 KB of heap were paid, and `used` leaves them out
        let left = of - used - (256 / 32 - 1) * 8;
        assert_eq!(before - left, INVOKE + 34 * 30 / 250, "{name}: the call has cost something else");
    }
}

/// Addresses and lengths that lead to nothing.
fn wrong_pointers(lab: &mut Lab) {
    let metas = setting(lab);
    let good = Cpi::new(lab.b.id().to_bytes(), vec![meta(X, true, false), meta(Y, false, false)], Script::new().ok());
    let v1 = lab.a.loader == Loader::V1;
    let failed = "ProgramFailedToComplete";
    // the instruction itself
    for (name, by) in [("1", 1), ("2", 2), ("4", 4)] {
        let receipt = call_with(lab, &format!("CpiInstruction moved by {name}"), &metas, &good, |s, p| {
            let to = s.room(48) + by;
            s.copy(number(to), number(p.instruction), 40);
            [number(to), number(0), number(0), number(0), number(0)]
        });
        // programs of the first loader never had to align anything
        if v1 { receipt.must_be_ok() } else { receipt.must_fail(failed).must_log("Unaligned pointer") };
    }
    for (name, at) in [("nowhere", NOWHERE), ("at the end of the addresses", u64::MAX - 7), ("half behind the heap", HEAP + (256 << 10) - 32)] {
        call_with(lab, &format!("CpiInstruction {name}"), &metas, &good, |_, _| [number(at), number(0), number(0), number(0), number(0)])
            .must_fail(failed)
            .must_log("Access violation");
    }
    // the parts of it: program_id, accounts, accounts_len, data, data_len
    let mut field = |name: &str, i: u64, value: u64| {
        call(lab, &format!("{name}: {value:#x}"), &metas, &good, |s, p| {
            s.word(number(p.instruction + 8 * i), value);
        })
    };
    for (name, i) in [("program_id", 0), ("accounts", 1), ("data", 3)] {
        for at in [NOWHERE, u64::MAX, HEAP + (256 << 10) - 1] {
            field(name, i, at).must_fail(failed).must_log("Access violation");
        }
    }
    for len in [1 << 62, u64::MAX / 4, u64::MAX] {
        field("accounts_len", 2, len).must_fail(failed);
    }
    for len in [1 << 40, u64::MAX] {
        field("data_len", 4, len).must_fail(failed);
    }
    // the accounts: two bytes are enough for their alignment
    for by in [1, 2] {
        let receipt = call(lab, &format!("CpiAccounts moved by {by}"), &metas, &good, |s, p| {
            let to = s.room(16) + by;
            s.copy(number(to), number(p.accounts), 8).word(number(p.instruction + 8), to);
        });
        if v1 || by == 2 { receipt.must_be_ok() } else { receipt.must_fail(failed).must_log("Unaligned pointer") };
    }
    // bytes need no alignment
    call(lab, "program_id and data at odd addresses", &metas, &good, |s, p| {
        let to = s.room(72) + 1;
        s.copy(number(to), number(p.program), 32).word(number(p.instruction), to);
        s.copy(number(to + 32), number(p.data), 24).word(number(p.instruction + 24), to + 32);
    })
    .must_be_ok();
    // where nothing is read, no address is wrong; this program needs its data, the system program says what it thinks of none
    let no_accounts = Cpi::new(lab.b.id().to_bytes(), vec![], Script::new().ok());
    call(lab, "no accounts, address nowhere", &metas, &no_accounts, |s, p| {
        s.word(number(p.instruction + 8), NOWHERE);
    })
    .must_be_ok();
    let system = Cpi::new(system_program::id().to_bytes(), vec![], vec![0; 8]);
    call(lab, "no data, address nowhere", &metas, &system, |s, p| {
        s.word(number(p.instruction + 24), NOWHERE + 1).word(number(p.instruction + 32), 0);
    })
    .must_fail("InvalidInstructionData")
    .must_log("Program 11111111111111111111111111111111 invoke [2]");
    // the seeds
    for (name, n, seeds) in [("nowhere", 1, NOWHERE), ("too many", 17, HEAP), ("very many", u64::MAX, HEAP)] {
        call_with(lab, &format!("seeds: {name}"), &metas, &good, |_, p| [number(p.instruction), number(seeds), number(n), number(0), number(0)]).must_fail(failed);
    }
}

/// The limits of a call: 255 accounts, 10 KiB of data.
fn too_much(lab: &mut Lab) {
    let metas = setting(lab);
    let b = lab.b.id();
    let mut data = Script::new().ok();
    let accounts = Cpi::new(b.to_bytes(), vec![meta(X, false, false); 255], data.clone());
    call(lab, "255 accounts", &metas, &accounts, |_, _| {}).must_be_ok();
    data.resize(10_240, 0);
    let bytes = Cpi::new(b.to_bytes(), vec![], data);
    call(lab, "10240 bytes", &metas, &bytes, |_, _| {}).must_be_ok();
    for (name, cpi, place, n, line) in [
        ("256 accounts", &accounts, 16, 256, "Invoked an instruction with too many accounts (256 > 255)"),
        ("10241 bytes", &bytes, 32, 10_241, "Invoked an instruction with data that is too large (10241 > 10240)"),
    ] {
        call(lab, name, &metas, cpi, |s, p| {
            s.word(number(p.instruction + place), n);
        })
        .must_fail("ProgramFailedToComplete")
        .must_log(line);
        // It is refused before its accounts and data are paid for. That shows when there are units for the call only; the C call has the two numbers
        // at the same places.
        let steps = |which, invoke| {
            let mut s = Script::new();
            let p = s.prepare(cpi);
            s.word(number(if which == Call::C { p.c } else { p.instruction } + place), n);
            if invoke {
                s.invoke(which, &p);
            }
            s.ok()
        };
        let mut refused = 0;
        // 946 for the call, the rest for the steps of the program until then
        for more in (1040..1240).step_by(8) {
            let [old, new] = [Call::C, Call::V2].map(|which| {
                lab.units = 1_400_000;
                let ix = lab.a(&metas, steps(which, false));
                let before = lab.run(&format!("{name} {which:?}, without the call"), &[ix]).must_be_ok().units;
                lab.units = before as u32 + more;
                let ix = lab.a(&metas, steps(which, true));
                lab.run(&format!("{name} {which:?}, {more} units more"), &[ix])
            });
            lab.units = 1_400_000;
            assert_eq!(new.status, old.status, "{name}, {more} units more");
            refused += new.logs.iter().any(|l| l.contains(line)) as u32;
        }
        assert!((5..20).contains(&refused), "refused {refused} of 25 times");
    }
}

/// A program can not give rights that it does not have, and can sign for its own addresses.
fn rights(lab: &mut Lab) {
    let metas = setting(lab);
    let b = lab.b.id().to_bytes();
    let bump = pda(lab).1;
    let other = Pubkey::find_program_address(&[b"other"], &lab.a.id()).1;
    let mut inner = Script::new();
    inner.log(marker(0), 4);
    let to = |index, writable, signer| Cpi::new(b, vec![meta(index, writable, signer)], inner.ok());
    let escalated = "PrivilegeEscalation";
    for (name, cpi, line) in [
        ("a readonly account as writable", to(READONLY, true, false), format!("{}'s writable privilege escalated", address("ro"))),
        ("a signer that has not signed", to(X, true, true), format!("{}'s signer privilege escalated", address("x"))),
        ("the address of the program without its seeds", to(PDA, true, true), format!("{}'s signer privilege escalated", pda(lab).0)),
        ("with seeds of another address", to(PDA, true, true).signed(&[&[b"other", &[other]]]), "signer privilege escalated".into()),
        ("seeds do not make it writable", to(READONLY, true, false).signed(&[&[b"seed", &[bump]]]), "writable privilege escalated".into()),
    ] {
        lab.same(name, &metas, |which| {
            let mut s = Script::new();
            s.cpi(which, &cpi).check(RESULT, 0, 77).ok()
        })
        .must_fail(escalated)
        .must_log(&line);
    }
    let mut run = |name: &str, cpi: Cpi| {
        lab.same(name, &metas, |which| {
            let mut s = Script::new();
            s.cpi(which, &cpi).check(RESULT, 0, 77).ok()
        })
    };
    let signed = run("with the right seeds", to(PDA, true, true).signed(&[&[b"other", &[other]], &[b"seed", &[bump]]]));
    assert_eq!(signed.must_be_ok().fields(), [[255, 1, 1, 0]]);
    // the flags of all mentions of an account count together, whichever index is used
    let cpi = Cpi::new(b, vec![meta(X, false, false), meta(X_AGAIN, true, false)], inner.ok());
    assert_eq!(run("writable at the second mention", cpi).must_be_ok().fields(), [[255, 0, 1, 0]]);
    let long = [7u8; 33];
    run("a seed that is too long", to(PDA, true, true).signed(&[&[&long]])).must_fail("");
    let one: &[u8] = &[1];
    run("too many seeds", to(PDA, true, true).signed(&[&[one; 17]])).must_fail("");
    let signer: &[&[u8]] = &[one];
    run("too many signers", to(PDA, true, true).signed(&[signer; 17])).must_fail("ProgramFailedToComplete");
}

/// Which programs can be called stays as it is.
fn programs(lab: &mut Lab) {
    let mut metas = setting(lab);
    metas.push(r(ed25519_program::id()));
    metas.push(r(lab.a.id()));
    for (name, program, error) in [
        ("a program that the instruction does not name", address("nobody"), "MissingAccount"),
        ("the native loader", native_loader::id(), "ProgramFailedToComplete"),
        ("the loader of the program", solana_sdk_ids::bpf_loader_upgradeable::id(), ""),
        ("a precompile", ed25519_program::id(), "ProgramFailedToComplete"),
        ("a wallet", address("s"), ""),
        ("a program that calls itself", lab.a.id(), "Ok"),
    ] {
        let receipt = lab.same(name, &metas, |which| {
            let mut s = Script::new();
            s.cpi(which, &Cpi::new(program.to_bytes(), vec![meta(X, true, false)], Script::new().ok())).check(RESULT, 0, 77).ok()
        });
        if error == "Ok" { receipt.must_be_ok() } else { receipt.must_fail(error) };
    }
}

/// What the program has changed in its accounts before the call arrives in the called program, and the other way round.
fn changes(lab: &mut Lab) {
    let mut metas = setting(lab);
    metas.push(r(lab.a.id()));
    let grows = lab.a.loader != Loader::V1;
    let b = lab.b.id();
    let all = vec![meta(X, true, false), meta(Y, true, false), meta(Z, true, false), meta(READONLY, false, false), meta(PROGRAM, false, false), meta(N, false, false)];
    let look = |s: &mut Script, of: [u64; 3]| {
        for i in of {
            // the last account has no data at first
            s.log_word(lamports(i)).log(owner(i), 32).log_word(len(i)).log(data(i), if i < 2 { 8 } else { 0 });
        }
    };
    let mut inner = Script::new();
    look(&mut inner, [0, 1, 2]);
    inner.fill(data(0).plus(5), 10, 0xBB).add(lamports(0), -1000).add(lamports(2), 1000);
    // the called program makes one account shorter and another one longer; a program of the first loader could not go on with either
    if grows {
        inner.word(len(0), 900).word(len(2), 5000).fill(data(2).plus(4990), 10, 0xCC);
    }
    let receipt = lab.same("changes in both directions", &metas, |which| {
        let mut s = Script::new();
        s.fill(data(1), 20, 0xAA).add(lamports(1), -500).add(lamports(0), 500);
        s.word(len(1), if grows { 301 } else { 299 });
        let p = s.prepare(&Cpi::new(b.to_bytes(), all.clone(), inner.ok()));
        s.invoke(which, &p).check(RESULT, 0, 77);
        look(&mut s, [0, 1, 2]);
        // once more with what the first call has left behind
        s.add(lamports(1), -7).add(lamports(2), 7);
        s.invoke(which, &p).check(RESULT, 0, 77);
        look(&mut s, [0, 1, 2]);
        s.ok()
    });
    let fields = receipt.must_be_ok().fields();
    let word = |i: usize| u64::from_le_bytes(fields[i][..].try_into().unwrap());
    // seen by the called program: the lamports and the length that the caller had just written
    assert_eq!([word(0), word(4), word(6)], [1_000_000_500, 1_999_999_500, if grows { 301 } else { 299 }]);
    assert_eq!(fields[7], [0xAA; 8]);
    // seen by the caller afterwards
    assert_eq!([word(12), word(14), word(20), word(22)], [999_999_500, if grows { 900 } else { 1000 }, 3_000_001_000, if grows { 5000 } else { 0 }]);
    let z = receipt.account(&address("z"));
    assert_eq!((z.lamports(), z.data().len()), (3_000_002_007, if grows { 5000 } else { 0 }));

    // an account that the caller gives away
    let mut inner = Script::new();
    inner.log(owner(1), 32).fill(data(1), 3, 5);
    let receipt = lab.same("a new owner", &metas, |which| {
        let mut s = Script::new();
        s.fill(data(1), 300, 0).bytes(owner(1), b.as_ref());
        s.cpi(which, &Cpi::new(b.to_bytes(), all.clone(), inner.ok())).check(RESULT, 0, 77).log(data(1), 4);
        s.ok()
    });
    assert_eq!(receipt.must_be_ok().fields(), [b.to_bytes().to_vec(), vec![5, 5, 5, 0]]);
    assert_eq!(receipt.account(&address("y")).owner(), &b);

    // what the caller must not change is noticed at the call
    for (name, what, error) in [
        ("lamports of another program", Script::new().add(lamports(0), -1).clone(), "ExternalAccountLamportSpend"),
        ("lamports of a readonly account", Script::new().add(lamports(3), 1).clone(), "ReadonlyLamportChange"),
        ("the owner of an account of another program", Script::new().fill(owner(0), 32, 1).clone(), "ModifiedProgramId"),
        ("a length that no account can have", Script::new().word(len(1), u64::MAX).clone(), "InvalidRealloc"),
        ("one byte more than an account can grow", Script::new().word(len(1), if grows { 300 + 10_241 } else { 301 }).clone(), "InvalidRealloc"),
    ] {
        lab.same(name, &metas, |which| {
            let mut s = what.clone();
            s.cpi(which, &Cpi::new(b.to_bytes(), all.clone(), Script::new().ok())).check(RESULT, 0, 77).ok()
        })
        .must_fail(error);
    }
    if grows {
        let receipt = lab.same("as much as an account can grow", &metas, |which| {
            let mut s = Script::new();
            s.word(len(1), 300 + 10_240);
            s.cpi(which, &Cpi::new(b.to_bytes(), all.clone(), Script::new().ok())).check(RESULT, 0, 77).ok()
        });
        assert_eq!(receipt.must_be_ok().account(&address("y")).data().len(), 10_540);
    }
}

/// Here the new call differs from the older ones, because it needs no account infos: the index alone says which account is meant, and its state is the one
/// in the serialized parameters.
fn not_looked_at(lab: &mut Lab) {
    let metas = setting(lab);
    let b = lab.b.id();
    let mut inner = Script::new();
    inner.log(key(0), 32).log_word(len(1));
    let cpi = Cpi::new(b.to_bytes(), vec![meta(X, true, false), meta(Y, true, false)], inner.ok());
    // The program has overwritten the keys in its own input. The older calls look for the account by its key and do not find it any more
    let [old, new] = [Call::C, Call::V2].map(|which| {
        let mut s = Script::new();
        s.fill(key(X as u64), 32, 0xAA);
        s.cpi(which, &cpi).check(RESULT, 0, 77);
        let ix = lab.a(&metas, s.ok());
        lab.run(&format!("an overwritten key {which:?}"), &[ix])
    });
    old.must_fail("MissingAccount").must_log("unknown account");
    assert_eq!(new.must_be_ok().fields()[0], address("x").to_bytes());
    // A length that was written after the account infos were made: these keep a length of their own
    let [old, new] = [Call::C, Call::V2].map(|which| {
        let mut s = Script::new();
        let p = s.prepare(&cpi);
        s.word(len(Y as u64), 200).invoke(which, &p).check(RESULT, 0, 77);
        let ix = lab.a(&metas, s.ok());
        lab.run(&format!("a length written late {which:?}"), &[ix])
    });
    assert_eq!(old.must_be_ok().fields()[1], 300u64.to_le_bytes());
    assert_eq!(new.must_be_ok().fields()[1], 200u64.to_le_bytes());
    // at the end of a program of the first loader each account gets its old length back
    assert_eq!(new.account(&address("y")).data().len(), if lab.a.loader == Loader::V1 { 300 } else { 200 });
}

/// Calls inside of calls, as deep as it goes, and one too many.
fn nested(lab: &mut Lab) {
    let mut metas = setting(lab);
    metas.push(r(lab.a.id()));
    let me = lab.a.id().to_bytes();
    for depth in [1, 4, 8, 9] {
        let steps = |which| {
            let mut data = Script::new().ok();
            for _ in 0..depth {
                let mut s = Script::new();
                s.add(lamports(Y as u64), -1).add(lamports(Z as u64), 1).call(Call::StackHeight, [number(0); 5]).log_word(RESULT);
                let accounts = (0..=N).map(|i| meta(i, [Y, Z].contains(&i), false)).collect();
                s.cpi(which, &Cpi::new(me, accounts, data)).check(RESULT, 0, 77);
                data = s.ok();
            }
            data
        };
        // the recorded data of the inner calls names the call that is made next
        let receipt = lab.same_but(&format!("{depth} calls inside of each other"), &metas, steps, |receipt| receipt.inner.clear());
        if depth < 9 {
            assert_eq!(receipt.must_be_ok().account(&address("z")).lamports(), 3_000_000_000 + depth);
        } else {
            receipt.must_fail("CallDepth");
        }
    }
}

/// With too few units the transaction ends at the same place as with the older calls, wherever that is.
fn limits(lab: &mut Lab) {
    let metas = setting(lab);
    let accounts = (0..40).map(|i| meta(i % N, false, false)).collect();
    let mut inner = Script::new();
    inner.log(data(0), 100);
    let cpi = Cpi::new(lab.b.id().to_bytes(), accounts, inner.ok());
    let steps = |which| {
        let mut s = Script::new();
        s.cpi(which, &cpi).check(RESULT, 0, 77).ok()
    };
    let all = lab.same("all units", &metas, steps);
    let needed = all.must_be_ok().units as u32;
    let (called, left) = consumed(&all, &lab.b.id());
    let before = needed - (1_400_000 - left as u32); // the units that are left for the called program
    assert!(before as u64 >= called);
    lab.units = needed;
    lab.same("just enough units", &metas, steps).must_be_ok();
    let start = needed - before - 1200;
    for units in (start..needed).step_by(29).chain([needed - 1]) {
        lab.units = units;
        let receipt = lab.same(&format!("{units} units"), &metas, steps);
        // inside of a system call, between two of them, or when the called program has to pay for its heap
        let ends = ["ComputationalBudgetExceeded", "ProgramFailedToComplete", "ProgramEnvironmentSetupFailure"];
        assert!(ends.iter().any(|e| receipt.status.contains(e)), "{}", receipt.status);
    }
    lab.units = 1_400_000;
}
