// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! The transactions, and what the four texts say about them.

use {
    crate::{
        ids::{ALL, DEPTH, LOCKS, REGS, TRACE},
        robot::{self as r, SIGN, WRITE},
        tx::{
            Format::{self, Legacy, V0, V1},
            Ix, Plan,
        },
        world::{Outcome, Rest, data, listed, nobody, old, payer, robot, table},
    },
    solana_instruction_error::InstructionError,
    solana_pubkey::Pubkey,
    solana_sdk_ids::system_program,
    solana_signer::Signer,
    solana_transaction_error::TransactionError,
};

/// the active ones of the four, and what else is active
#[derive(Clone, Copy)]
pub struct Set {
    pub four: u8,
    pub rest: Rest,
}
impl Set {
    fn on(&self, feature: u8) -> bool {
        self.four & feature != 0
    }
    /// calls that can be inside of each other
    fn depth(&self) -> usize {
        if self.on(DEPTH) { 8 } else { 4 }
    }
}

type Status = Result<(), TransactionError>;
type Check = Box<dyn Fn(&Set, &Outcome) -> Result<(), String>>;

pub struct Scene {
    pub name: String,
    /// The features that may change something here. With and without the others everything has to be the same.
    pub feels: u8,
    /// for the payer with this number
    pub plan: Box<dyn Fn(usize) -> Plan>,
    /// what the texts say. A scene without it is only compared: with the engine as it was, and between the ways to run it.
    pub check: Option<Check>,
}

fn failed(i: u8, e: InstructionError) -> Status {
    Err(TransactionError::InstructionError(i, e))
}
fn is<T: PartialEq + std::fmt::Debug>(what: &str, is: T, should: T) -> Result<(), String> {
    if is == should { Ok(()) } else { Err(format!("{what}: {is:?}, should be {should:?}")) }
}
fn status(f: impl Fn(&Set) -> Status + 'static) -> Option<Check> {
    Some(Box::new(move |set, o| is("status", o.status.clone(), f(set))))
}
fn check(f: impl Fn(&Set, &Outcome) -> Result<(), String> + 'static) -> Option<Check> {
    Some(Box::new(f))
}

/// `depth` calls inside of each other: each program calls itself. The innermost one does `last`.
fn nest(depth: usize, last: &[u8]) -> Vec<u8> {
    (0..depth).fold(last.to_vec(), |op, _| r::call(0, &[(0, 0)], &op))
}
/// 0 calls 1, 1 calls 2 ... All get the accounts 0 to `depth`.
fn chain(depth: usize, last: &[u8]) -> Vec<u8> {
    let all: Vec<_> = (0..=depth as u8).map(|i| (i, 0)).collect();
    (1..=depth as u8).rev().fold(last.to_vec(), |op, i| r::call(i, &all, &op))
}
fn robots(n: usize) -> Vec<(Pubkey, bool)> {
    (0..n as u8).map(|i| (robot(i), false)).collect()
}
fn transfer(lamports: u64) -> Vec<u8> {
    [&[2, 0, 0, 0], &lamports.to_le_bytes()[..]].concat()
}
/// an instruction for robot 0 that knows only itself
fn alone(op: Vec<u8>) -> Ix {
    Ix(robot(0), robots(1), op)
}
fn hex_log(text: &str) -> Option<[u64; 5]> {
    let list = text.strip_prefix("Program log: 0x")?;
    let list: Vec<u64> = list.split(", 0x").map(|x| u64::from_str_radix(x, 16).ok()).collect::<Option<_>>()?;
    list.try_into().ok()
}
/// what the programs have logged with sol_log_64_
fn numbers(o: &Outcome) -> Vec<[u64; 5]> {
    o.logs.iter().filter_map(|l| hex_log(l)).collect()
}

pub fn all() -> Vec<Scene> {
    let mut scenes = vec![];
    let mut add = |name: String, feels: u8, plan: Box<dyn Fn(usize) -> Plan>, check: Option<Check>| scenes.push(Scene { name, feels, plan, check });
    let one = |format: Format, ix: Ix| -> Box<dyn Fn(usize) -> Plan> { Box::new(move |_| Plan::new(format, vec![ix.clone()])) };
    let many = |format: Format, ixs: Vec<Ix>| -> Box<dyn Fn(usize) -> Plan> { Box::new(move |_| Plan::new(format, ixs.clone())) };

    // ---------------------------------------------------------------- SIMD-0268: eight calls inside of each other
    let deep = |set: &Set, depth: usize| if depth <= set.depth() { Ok(()) } else { failed(0, InstructionError::CallDepth) };
    for depth in 1..=9 {
        for format in [Legacy, V1] {
            let checked = check(move |set, o| {
                is("status", o.status.clone(), deep(set, depth))?;
                if o.status.is_ok() {
                    let heights: Vec<u8> = o.inner[0].iter().map(|i| i.0).collect();
                    is("heights", heights, (2..depth as u8 + 2).collect())?;
                    is("height that the program sees", numbers(o), vec![[depth as u64 + 1, 0, 0, 0, 0]])?;
                }
                Ok(())
            });
            add(format!("depth {depth} {format:?}"), DEPTH, one(format, alone(nest(depth, &r::height()))), checked);
        }
        let ix = Ix(robot(0), robots(depth + 1), chain(depth, &r::height()));
        add(format!("depth {depth} of different programs"), DEPTH, one(V1, ix), status(move |set| deep(set, depth)));
        // the last one is not a program with machine code
        let transfer_deep = move |payer_: usize| {
            let me = payer(payer_).pubkey();
            let op = (1..depth).fold(r::call(2, &[(1, WRITE | SIGN), (3, WRITE)], &transfer(1)), |op, _| {
                r::call(0, &[(0, 0), (1, WRITE | SIGN), (2, 0), (3, WRITE)], &op)
            });
            Plan::new(V1, vec![Ix(robot(0), vec![(robot(0), false), (me, true), (system_program::id(), false), (data(9), true)], op)])
        };
        add(format!("depth {depth}, then a transfer"), DEPTH, Box::new(transfer_deep), status(move |set| deep(set, depth)));
    }
    // every level writes before and after its call, and the changes have to reach the outermost one
    for depth in [4, 8] {
        let level = |i: usize, inner: &[u8]| r::then(&r::write(1, i as u8, i as u8 + 1), &r::then(&r::call(0, &[(0, 0), (1, WRITE)], inner), &r::write(1, 100 + i as u8, i as u8 + 1)));
        let op = (0..depth).rev().fold(r::then(&r::write(1, depth as u8, 77), &r::give_back(b"deep")), |op, i| level(i, &op));
        let checked = check(move |set, o| {
            is("status", o.status.clone(), deep(set, depth))?;
            if o.status.is_ok() {
                is("return data", o.returned.clone(), Some((robot(0), b"deep".to_vec())))?;
            }
            Ok(())
        });
        add(format!("depth {depth}, all write"), DEPTH, one(V1, Ix(robot(0), vec![(robot(0), false), (data(0), true)], op)), checked);
    }
    // stack and heap are empty on every level, also when somebody has been there before; the frames of all levels are filled
    for depth in [4, 8] {
        let calls = (1..depth).fold(r::zero(), |op, _| r::then(&r::zero(), &r::call(0, &[(0, 0)], &op)));
        let calls = r::call(0, &[(0, 0)], &calls);
        let op = r::then(&r::zero(), &calls);
        let ixs = vec![alone(op.clone()), alone(r::then(&r::zero(), &r::repeat(3, &calls))), alone(op)];
        add(format!("depth {depth}, empty memory"), DEPTH, many(V1, ixs), status(move |set| deep(set, depth)));
    }
    // the error of the innermost call comes out at the top, whatever its depth
    for depth in [1, 4, 5, 8] {
        let checked = status(move |set| if depth <= set.depth() { failed(0, InstructionError::Custom(66)) } else { failed(0, InstructionError::CallDepth) });
        add(format!("depth {depth}, then an error"), DEPTH, one(V1, alone(nest(depth, &r::end(66)))), checked);
    }
    // back to a program that is still at work: this is refused before the depth is looked at
    for depth in [2, 4, 5, 7, 8, 9] {
        // 0 calls 1 calls 2 ... calls 0
        let all: Vec<_> = (0..9).map(|i| (i, 0)).collect();
        let op = (1..depth as u8).rev().fold(r::call(0, &all, &r::end(0)), |op, i| r::call(i, &all, &op));
        let checked = status(move |set| {
            // the calls before the last one have to be possible
            failed(0, if depth - 1 <= set.depth() { InstructionError::ReentrancyNotAllowed } else { InstructionError::CallDepth })
        });
        add(format!("depth {depth}, back to the first"), DEPTH, one(V1, Ix(robot(0), robots(9), op)), checked);
    }
    // several times up and down in one instruction
    let up_and_down = [3, 4, 1, 4, 2].iter().fold(r::height(), |op, d| r::then(&op, &nest(*d, &r::height())));
    add("depth up and down".into(), 0, one(V1, alone(up_and_down)), status(|_| Ok(())));
    let up_and_down = [8, 1, 8, 5].iter().fold(r::height(), |op, d| r::then(&op, &nest(*d, &r::height())));
    add("depth up and down to 8".into(), DEPTH, one(V1, alone(up_and_down)), status(move |set| deep(set, 8)));
    // the innermost one uses up all the units of the transaction
    for depth in [4, 8] {
        let op = nest(depth, &r::repeat(250, &r::repeat(50, &r::burn(250))));
        add(format!("depth {depth}, no units left"), DEPTH, one(V1, alone(op)), {
            check(move |set, o| {
                if depth <= set.depth() {
                    is("status", o.status.clone(), failed(0, InstructionError::ProgramFailedToComplete))?;
                    is("units", o.units, 1_400_000)
                } else {
                    is("status", o.status.clone(), failed(0, InstructionError::CallDepth))
                }
            })
        });
    }
    // too deep in the second instruction
    add("depth 9 in the second".into(), DEPTH, many(V1, vec![alone(nest(4, &r::end(0))), alone(nest(9, &r::end(0)))]), {
        status(|_| failed(1, InstructionError::CallDepth))
    });

    // ---------------------------------------------------------------- SIMD-0582: not more than 64 instructions, noticed at once
    // `top` instructions, and the one with the number `at` makes `calls` calls one after the other
    for (top, calls, at) in [
        (64, 0, 63),
        (64, 1, 63),
        (64, 1, 0),
        (63, 1, 62),
        (63, 1, 0),
        (63, 2, 62),
        (63, 2, 0),
        (40, 24, 0),
        (40, 25, 0),
        (40, 25, 20),
        (40, 40, 0),
        (32, 32, 31),
        (32, 33, 31),
        (2, 62, 0),
        (2, 63, 0),
        (2, 63, 1),
        (1, 63, 0),
        (1, 64, 0),
        (1, 100, 0),
    ] {
        for format in [Legacy, V1] {
            // the units before the call that is refused are in the log
            let op = r::then(&r::units(), &r::repeat(calls as u8, &r::call(0, &[(0, 0)], &r::end(0))));
            let ixs = (0..top).map(|i| alone(if i == at && calls > 0 { op.clone() } else { r::end(0) })).collect();
            let checked = check(move |set, o| {
                if top + calls <= 64 {
                    is("status", o.status.clone(), Ok(()))?;
                    is("calls", o.calls(), calls)?;
                } else if set.on(TRACE) {
                    is("status", o.status.clone(), failed(at as u8, InstructionError::MaxInstructionTraceLengthExceeded))?;
                    // all that fit have run, and the refused one has not
                    is("calls", o.calls(), 64 - top)?;
                } else {
                    // later or at the same place
                    let Err(TransactionError::InstructionError(i, InstructionError::MaxInstructionTraceLengthExceeded)) = o.status else {
                        return Err(format!("{:?}", o.status));
                    };
                    is("not earlier", usize::from(i) >= at, true)?;
                }
                Ok(())
            });
            add(format!("trace {top} and {calls} calls in number {at} {format:?}"), TRACE, many(format, ixs), checked);
        }
    }
    // calls in several instructions, and inside of each other
    let ixs: Vec<Ix> = (0..13).map(|_| alone(nest(4, &r::end(0)))).collect();
    add("trace 13 with 4 inside of each other".into(), TRACE, many(V1, ixs), {
        // 13 + 12 * 4 = 61, so that in the last one the fourth is one too many
        check(|_, o| {
            is("status", o.status.clone(), failed(12, InstructionError::MaxInstructionTraceLengthExceeded))?;
            is("calls", o.calls(), 51)
        })
    });
    let ixs: Vec<Ix> = [vec![alone(r::repeat(12, &nest(4, &r::end(0))))], (0..20).map(|_| alone(r::end(0))).collect()].concat();
    add("trace 21 and 48 calls in the first".into(), TRACE, many(V1, ixs), {
        check(|set, o| {
            if set.on(TRACE) {
                is("status", o.status.clone(), failed(0, InstructionError::MaxInstructionTraceLengthExceeded))?;
                is("calls", o.calls(), 43)?;
            }
            Ok(())
        })
    });
    // Both at once: the 65th instruction would also be too deep. The text puts the number before the depth.
    for (top, depth) in [(60, 5), (56, 9)] {
        let ixs = (0..top).map(|i| alone(if i == 0 { nest(depth, &r::end(0)) } else { r::end(0) })).collect();
        let checked = status(move |set| match (set.on(TRACE), set.on(DEPTH)) {
            // Without 0582 the depth is all that counts at first. With 0268 five calls inside of each other are possible, nine are not.
            (false, true) if depth == 5 => failed(59, InstructionError::MaxInstructionTraceLengthExceeded),
            (false, _) => failed(0, InstructionError::CallDepth),
            // 56 and 5 are not too many, so there the fifth call is only too deep
            (true, false) if depth == 9 => failed(0, InstructionError::CallDepth),
            (true, _) => failed(0, InstructionError::MaxInstructionTraceLengthExceeded),
        });
        add(format!("trace {top} and depth {depth}"), DEPTH | TRACE, many(V1, ixs), checked);
    }
    // both at once: the 65th instruction would go back to a program at work. This comes first.
    let mut ixs: Vec<Ix> = (0..63).map(|_| alone(r::end(0))).collect();
    let all = [(0, 0), (1, 0)];
    ixs[0] = Ix(robot(0), robots(2), r::call(1, &all, &r::call(0, &all, &r::end(0))));
    add("trace 65th goes back to the first".into(), 0, many(V1, ixs), status(|_| failed(0, InstructionError::ReentrancyNotAllowed)));
    // with rights that it has not: noticed before anything is counted
    for at in [0, 63] {
        let mut ixs: Vec<Ix> = (0..64).map(|_| alone(r::end(0))).collect();
        ixs[at] = alone(r::call(0, &[(0, WRITE)], &r::end(0)));
        add(format!("trace 65th with rights that it has not, in number {at}"), 0, many(V1, ixs), {
            status(move |_| failed(at as u8, InstructionError::PrivilegeEscalation))
        });
        // Something that is not a program. This is noticed when the program would start, and before that the call has to be counted: also without 0582.
        let mut ixs: Vec<Ix> = (0..64).map(|_| alone(r::end(0))).collect();
        ixs[at] = Ix(robot(0), vec![(robot(0), false), (data(1), false)], r::call(1, &[], &r::end(0)));
        add(format!("trace 65th is not a program, in number {at}"), TRACE, many(V1, ixs), {
            status(move |set| {
                let counted = set.on(TRACE) || at == 63;
                failed(at as u8, if counted { InstructionError::MaxInstructionTraceLengthExceeded } else { InstructionError::UnsupportedProgramId })
            })
        });
    }
    // the 65th is a program that is part of the engine; and a signature program is an instruction as well
    for top in [63, 64] {
        let plan = move |payer_: usize| {
            let me = payer(payer_).pubkey();
            let accounts = vec![(robot(0), false), (me, true), (system_program::id(), false), (data(8), true)];
            let mut ixs = vec![Ix(robot(0), accounts, r::call(2, &[(1, WRITE | SIGN), (3, WRITE)], &transfer(1)))];
            // no signatures to check, which is allowed
            ixs.push(Ix(solana_sdk_ids::ed25519_program::id(), vec![], vec![0, 0]));
            ixs.extend((2..top).map(|_| alone(r::end(0))));
            Plan::new(V1, ixs)
        };
        add(format!("trace {top} and a transfer in the first"), TRACE, Box::new(plan), {
            check(move |set, o| if top == 63 { is("status", o.status.clone(), Ok(())) } else if set.on(TRACE) {
                is("status", o.status.clone(), failed(0, InstructionError::MaxInstructionTraceLengthExceeded))
            } else {
                Ok(())
            })
        });
    }
    // A call is paid for before it is counted: who cannot pay gets that error and not the one of the 65th. The instruction that sets the limit is one of the 64.
    // 1239 are needed up to the call and for it.
    for limit in [700, 1_200, 1_238, 1_239, 1_240, 1_300, 2_000, 5_000] {
        let mut ixs: Vec<Ix> = (0..63).map(|_| alone(r::end(0))).collect();
        ixs[0] = alone(r::call(0, &[(0, 0)], &r::end(0)));
        ixs.insert(0, Ix(solana_sdk_ids::compute_budget::id(), vec![], [&[2], &u32::to_le_bytes(limit)[..]].concat()));
        add(format!("trace 64 and a call with {limit} units"), TRACE, many(Legacy, ixs), {
            check(move |set, o| {
                let poor = o.status == failed(1, InstructionError::ComputationalBudgetExceeded);
                let counted = o.status == failed(1, InstructionError::MaxInstructionTraceLengthExceeded);
                match limit {
                    ..=1_238 => is("cannot pay the call", poor, true),
                    _ if set.on(TRACE) => is("the 65th, and its price", (counted, o.units), (true, 1_239)),
                    _ => is("fails", o.status.is_err() && !counted, true),
                }
            })
        });
    }
    add("trace 65 instructions".into(), 0, many(V1, (0..65).map(|_| alone(r::end(0))).collect()), {
        check(|_, o| is("charged", o.charged, false))
    });
    // an instruction that fails before the calls that would be too many
    let mut ixs: Vec<Ix> = (0..64).map(|_| alone(r::end(0))).collect();
    ixs[5] = alone(r::end(55));
    ixs[6] = alone(nest(1, &r::end(0)));
    add("trace an error before".into(), 0, many(V1, ixs), status(|_| failed(5, InstructionError::Custom(55))));

    // ---------------------------------------------------------------- SIMD-0596: 96 accounts for v1
    let extra = |n: usize| (0..n).map(|i| nobody(i as u8)).collect::<Vec<_>>();
    for n in [2, 63, 64, 65, 66, 95, 96, 97, 128, 200] {
        // the payer, the program, and accounts that no instruction names
        let plan = Plan { extra: extra(n - 2), ..Plan::new(V1, vec![alone(r::height())]) };
        let checked = check(move |set, o| match n {
            0..=64 => is("status", o.status.clone(), Ok(())),
            65..=96 if set.on(LOCKS) => is("status", o.status.clone(), Ok(())),
            65..=96 => is("status", (o.charged, o.status.clone()), (false, Err(TransactionError::TooManyAccountLocks))),
            _ => is("status", (o.charged, o.status.clone()), (false, Err(TransactionError::SanitizeFailure))),
        });
        add(format!("locks {n} V1"), LOCKS, Box::new(move |_| plan.clone()), checked);
        // the old formats cannot hold so many addresses, V0 only with a table; the payer, the program
        if (3..=128).contains(&n) {
            let plan = Plan { table: Some((table(), n as u8 - 2)), ..Plan::new(V0, vec![alone(r::height())]) };
            let checked = check(move |_, o| {
                is("status", (o.charged, o.status.clone()), if n <= 64 { (true, Ok(())) } else { (false, Err(TransactionError::TooManyAccountLocks)) })
            });
            add(format!("locks {n} V0"), 0, Box::new(move |_| plan.clone()), checked);
        }
    }
    // The same address twice is refused, with the feature and without it: the format v1 forbids it, so this is found before the locks are counted.
    for n in [64, 65, 96] {
        let mut extra = extra(n - 2);
        extra[n - 3] = extra[0];
        let plan = Plan { extra, ..Plan::new(V1, vec![alone(r::height())]) };
        let checked = check(|_, o| is("status", (o.charged, o.status.clone()), (false, Err(TransactionError::AccountLoadedTwice))));
        add(format!("locks {n} V1, one address twice"), 0, Box::new(move |_| plan.clone()), checked);
    }
    // all 96 go to the program: signer, program, writable and read-only ones
    for n in [64, 65, 96] {
        let plan = move |payer_: usize| {
            let me = payer(payer_).pubkey();
            let mut accounts = vec![(robot(0), false), (me, true), (data(0), true), (system_program::id(), false)];
            accounts.extend((0..n - 4).map(|i| (nobody(i as u8), i % 3 == 0)));
            let all: Vec<(u8, u8)> = (0..n as u8).map(|i| (i, 0)).collect();
            let op = r::then(&r::write(2, 9, n as u8), &r::call(0, &all, &r::height()));
            Plan::new(V1, vec![Ix(robot(0), accounts, op)])
        };
        let checked = check(move |set, o| {
            if n == 64 || set.on(LOCKS) {
                is("status", o.status.clone(), Ok(()))?;
                is("accounts of the call", o.inner[0][0].2.len(), n)
            } else {
                is("status", (o.charged, o.status.clone()), (false, Err(TransactionError::TooManyAccountLocks)))
            }
        });
        add(format!("locks {n} V1, all used"), LOCKS, Box::new(plan), checked);
    }

    // ---------------------------------------------------------------- SIMD-0683: r3, r4, r5
    const INPUT: u64 = 0x4_0000_0000;
    // what the text says about one entry into a program: (r1, r2, r3, r4, r5)
    let entered = |set: &Set, got: [u64; 5], length: usize, accounts: usize| -> Result<(), String> {
        is("r1", got[0], INPUT)?;
        if !set.on(REGS) {
            return is("r3 to r5", &got[2..], &[0, 0, 0]);
        }
        is("r3", got[2], length as u64)?;
        is("r5", got[4], accounts as u64)?;
        if set.rest.pointers() {
            // behind the instruction data and the address of the program, aligned
            is("r4", got[3], (got[1] + length as u64 + 32).next_multiple_of(8))
        } else {
            is("r4", got[3], 0)
        }
    };
    // no account, one, many, and the same one several times
    let lists: [(&str, Vec<(Pubkey, bool)>); 5] = [
        ("no account", vec![]),
        ("1 account", vec![(data(0), false)]),
        ("40 accounts", (0..40).map(|i| (nobody(i), i % 2 == 0)).collect()),
        ("4 times the same", vec![(data(1), true); 4]),
        ("60 with copies", (0..60).map(|i| (nobody(i % 7), false)).collect()),
    ];
    for (what, accounts) in &lists {
        for length in [0, 1, 7, 8, 333] {
            for program in [robot(0), robot(1), robot(2), old()] {
                let which = ["loader v2", "loader v3, SBPFv3", "loader v3"].get(usize::from(program.to_bytes()[1])).copied();
                let which = if program == old() { "loader v1" } else { which.unwrap() };
                let n = accounts.len();
                let checked = check(move |set, o| {
                    is("status", o.status.clone(), Ok(()))?;
                    let [got] = numbers(o)[..] else { return Err("no registers in the log".into()) };
                    is("returned", o.returned.clone(), Some((program, got.iter().flat_map(|r| r.to_le_bytes()).collect())))?;
                    if program == old() { is("r3 to r5 of the loader v1", &got[2..], &[0, 0, 0]) } else { entered(set, got, length, n) }
                });
                let feels = if program == old() { 0 } else { REGS };
                add(format!("registers of {which}: {what}, {length} bytes"), feels, one(V1, Ix(program, accounts.clone(), vec![0; length])), checked);
            }
        }
        // the slice behind r4 has the address of every account, and copies have the address of the first one
        for program in 0..3 {
            let checked = check(move |set, o| {
                let code = if !set.on(REGS) { 101 } else { 103 };
                is("status", o.status.clone(), if set.on(REGS) && set.rest.pointers() { Ok(()) } else { failed(0, InstructionError::Custom(code)) })
            });
            // without the feature r3 is 0, and the length is 1
            add(format!("slice of {what}, program {program}"), REGS, one(V1, Ix(robot(program), accounts.clone(), r::slice())), checked);
        }
    }
    // the same for a call: what the called program gets, not what its caller has got
    for callee in [0, 1, 2, 3] {
        // 0 is the caller itself, 3 the loader v1
        let mut accounts: Vec<(Pubkey, bool)> = robots(3);
        accounts.push((old(), false));
        accounts.extend((0..5).map(|i| (nobody(i), true)));
        let inner = [(4, WRITE), (5, 0), (4, 0), (8, WRITE), (4, WRITE), (8, 0)];
        let op = r::then(&r::call(callee, &inner, &[0; 21]), &r::call(callee, &[], &[]));
        let checked = check(move |set, o| {
            is("status", o.status.clone(), Ok(()))?;
            let [first, second] = numbers(o)[..] else { return Err("no registers in the log".into()) };
            if callee == 3 {
                is("r3 to r5 of the loader v1", [&first[2..], &second[2..]], [&[0, 0, 0], &[0, 0, 0]])
            } else {
                entered(set, first, 21, 6)?;
                entered(set, second, 0, 0)
            }
        });
        let feels = if callee == 3 { 0 } else { REGS };
        add(format!("registers of a call to {callee}"), feels, one(V1, Ix(robot(0), accounts.clone(), op)), checked);
        if callee != 3 {
            let op = r::call(callee, &[(4, WRITE), (5, 0), (4, 0), (8, WRITE), (4, WRITE), (8, 0)], &r::slice());
            let checked = status(move |set| match (set.on(REGS), set.rest.pointers()) {
                (true, true) => Ok(()),
                (true, false) => failed(0, InstructionError::Custom(103)),
                _ => failed(0, InstructionError::Custom(101)),
            });
            add(format!("slice of a call to {callee}"), REGS, one(V1, Ix(robot(0), accounts, op)), checked);
        }
    }
    // on every level of a deep stack
    let op = (0..4).fold(vec![], |op, _| r::then(&r::slice(), &r::call(0, &[(0, 0), (0, 0)], &op)));
    add("slice on five levels".into(), REGS, one(V1, alone(op)), {
        status(|set| match (set.on(REGS), set.rest.pointers()) {
            (true, true) => Ok(()),
            (true, false) => failed(0, InstructionError::Custom(103)),
            _ => failed(0, InstructionError::Custom(101)),
        })
    });
    // Programs that do with the slice what they should not. Without a slice or without its address they write to address 0.
    for (what, op) in [("poke", r::poke(0)), ("poke behind", r::poke(200)), ("read behind", r::beyond(0)), ("read far behind", r::beyond(255))] {
        for program in 0..3 {
            let ix = Ix(robot(program), vec![(data(program), true), (nobody(1), false)], op.clone());
            add(format!("slice, {what}, program {program}"), REGS, one(V1, ix), None);
        }
    }

    // ---------------------------------------------------------------- all together
    // 96 accounts, 64 instructions, eight levels, and the registers are right at the bottom
    let everything = |payer_: usize| {
        let me = payer(payer_).pubkey();
        let mut accounts = vec![(robot(0), false), (me, true)];
        accounts.extend((0..94).map(|i| (nobody(i as u8), i % 2 == 0)));
        let mut ixs = vec![Ix(robot(0), accounts, nest(8, &r::slice()))];
        ixs.extend((0..55).map(|_| alone(r::end(0))));
        Plan::new(V1, ixs)
    };
    add("everything at its limit".into(), ALL, Box::new(everything), {
        check(|set, o| {
            if !set.on(LOCKS) {
                return is("status", (o.charged, o.status.clone()), (false, Err(TransactionError::TooManyAccountLocks)));
            }
            // 56 and 8 are 64
            let slice = match (set.on(REGS), set.rest.pointers()) {
                (true, true) => Ok(()),
                (true, false) => failed(0, InstructionError::Custom(103)),
                _ => failed(0, InstructionError::Custom(101)),
            };
            is("status", o.status.clone(), if set.on(DEPTH) { slice } else { failed(0, InstructionError::CallDepth) })
        })
    });
    let one_more = move |payer_: usize| {
        let mut plan = everything(payer_);
        plan.ixs.push(alone(r::end(0)));
        plan
    };
    add("one more than everything".into(), ALL, Box::new(one_more), {
        check(|set, o| {
            if !set.on(LOCKS) {
                return is("status", (o.charged, o.status.clone()), (false, Err(TransactionError::TooManyAccountLocks)));
            }
            match (set.on(DEPTH), set.on(TRACE)) {
                (false, _) => is("status", o.status.clone(), failed(0, InstructionError::CallDepth)),
                (true, true) => is("status", o.status.clone(), failed(0, InstructionError::MaxInstructionTraceLengthExceeded)),
                _ => Ok(()),
            }
        })
    });
    let _ = listed;
    scenes
}
