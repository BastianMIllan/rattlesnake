// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! Whole transactions on a bank for SIMD-0268, SIMD-0582, SIMD-0596 and SIMD-0683.
//!
//! `scenes` runs 275 kinds of transactions (scenes.rs), each twice, with each of the 16 sets of these features, on four kinds of chain (`Rest` in world.rs), and
//! compares the results
//! - with what the four texts say,
//! - between the sets: a feature may only change those transactions that are about it.
//!
//! Then it turns the features on at the borders of epochs, one after the other and all at once, and tries a node with limits of its own.
//!
//! It prints what everybody has to get as well: status, compute units, fee, return data, calls, logs, and the hash of the bank after each block. With
//! the features off this has to be what the engine did before it knew them (../tests/before.txt, written by this program on the engine of the commit
//! before), and it has to be the same in every mode of the engine. The modes are environment variables that a process reads once, so ../tests/modes.rs
//! starts this program once for each.
//!
//! SCENES_SETS=0,15    only these sets, without epochs and limits; 1, 2, 4 and 8 are the features in the order above
//! SCENES_THREADS=n    the blocks run on n threads (needs RSX_FLAT with 1, 2 and 4)
//! SCENES_SIMULATE=1   every transaction is simulated before it runs
//! SCENES_MAPPED=1     only chains with the new memory mapping
//! SCENES_STACK=n      on a thread with n KB of stack
//! SCENES_SHOW=text    prints everything about the scenes with this text in the name

mod ids;
mod robot;
mod scenes;
mod tx;
mod world;
#[allow(dead_code, unused_imports, clippy::all)]
#[path = "../../replay/src/large.rs"]
mod large;
#[allow(dead_code, unused_imports, clippy::all)]
#[path = "../../replay/src/stream.rs"]
mod stream;

use {
    ids::{ALL, DEPTH, FOUR, LOCKS, TRACE, name},
    scenes::{Scene, Set},
    solana_account::AccountSharedData,
    solana_compute_budget::compute_budget::ComputeBudget,
    solana_program_runtime::{
        helpers::Helpers,
        solana_sbpf::{cross, prof, program::BuiltinProgram, setup, sysc},
    },
    solana_runtime::runtime_config::RuntimeConfig,
    solana_transaction_error::TransactionError,
    std::collections::HashMap,
    world::{Outcome, PAYERS, Rest, World, blockhash, data, genesis, payer},
};

/// as in ../../replay/src/fang.rs
fn begin() -> Option<Helpers> {
    sysc::opts();
    let loader = solana_builtins::BUILTINS.iter().find(|b| b.program_id == solana_sdk_ids::bpf_loader_upgradeable::id()).unwrap();
    let mut functions = BuiltinProgram::new_builtin();
    (loader.register_fn)(&mut functions, "entrypoint").unwrap();
    let entry = functions.get_function_registry().lookup_by_key(0x71E3CF81).map(|(_, (f, _))| f as *const () as usize).unwrap();
    cross::init(entry);
    setup::init();
    if setup::on(setup::TICKS) {
        solana_svm_measure::measure::calibrate();
    }
    prof::init();
    let helpers = Helpers::start();
    solana_program_runtime::cross::ready();
    solana_program_runtime::rsfast::ready();
    solana_syscalls::sysc_pda::ready();
    solana_svm::flat::ready_with(1 << 12, 1 << 14);
    helpers
}

fn switch(name: &str) -> bool {
    std::env::var(name).is_ok_and(|v| v != "0")
}

struct Test {
    scenes: Vec<Scene>,
    threads: usize,
    simulate: bool,
    show: Option<String>,
    /// (kind of chain, scene, active ones of those features that may change it)
    known: HashMap<(usize, usize, u8), Outcome>,
    failures: usize,
    ran: usize,
}
impl Test {
    fn fail(&mut self, what: String) {
        self.failures += 1;
        eprintln!("WRONG  {what}");
    }
    fn world(&self, rest: Rest, four: u8, config: RuntimeConfig) -> World {
        World::new(&genesis(rest, four), config, self.threads, self.simulate)
    }
    /// One block with these scenes. `turn`: other payers than before
    fn block(&mut self, world: &mut World, set: Set, scenes: &[usize], turn: usize) {
        world.open(world.bank.slot() + 1);
        self.rest_of_block(world, set, scenes, turn);
    }
    fn rest_of_block(&mut self, world: &mut World, set: Set, scenes: &[usize], turn: usize) {
        let last = blockhash(world.bank.parent_slot());
        let txs = scenes.iter().map(|&i| (self.scenes[i].plan)((i + turn) % PAYERS).bytes(&payer((i + turn) % PAYERS), last)).collect();
        let outcomes = world.run(txs);
        let hash = world.close();
        for (&i, outcome) in scenes.iter().zip(outcomes) {
            self.judge(set, i, outcome);
        }
        println!("{:?} | {} | block {} | {hash}", set.rest, name(set.four), world.bank.slot());
    }
    fn judge(&mut self, set: Set, i: usize, outcome: Outcome) {
        self.ran += 1;
        let scene = &self.scenes[i];
        let title = format!("{:?} | {} | {}", set.rest, name(set.four), scene.name);
        if self.show.as_ref().is_some_and(|s| scene.name.contains(s)) {
            eprintln!("{title}: {}\n{:?}\n{}", outcome.line(), outcome.inner, outcome.logs.join("\n"));
        }
        let wrong = scene.check.as_ref().and_then(|check| check(&set, &outcome).err());
        let felt = set.four & scene.feels;
        let key = (set.rest as usize, i, felt);
        let mut different = None;
        match self.known.get(&key) {
            Some(known) if *known != outcome => different = Some(format!("{}\n    before: {}", outcome.line(), known.line())),
            Some(_) => {}
            None => {
                println!("{:?} | {} | {} | {}", set.rest, scene.name, name(felt), outcome.line());
                self.known.insert(key, outcome);
            }
        }
        if let Some(wrong) = wrong {
            self.fail(format!("{title}: {wrong}"));
        }
        if let Some(different) = different {
            self.fail(format!("{title}: something else than before\n    now:    {different}"));
        }
    }

    /// everything, with each set of features from the start of the chain
    fn sets(&mut self, sets: &[u8]) {
        for rest in Rest::EACH {
            if rest.copied() && switch("SCENES_MAPPED") {
                continue;
            }
            for &four in sets {
                let set = Set { four, rest };
                let mut world = self.world(rest, four, RuntimeConfig::default());
                for (id, on) in FOUR.map(|f| (f.1, four & f.0 != 0)) {
                    assert_eq!(world.features().is_active(&id), on);
                }
                let all: Vec<usize> = (0..self.scenes.len()).collect();
                // the second time every program and most accounts are in some table
                for turn in 0..2 {
                    for part in all.chunks(60) {
                        self.block(&mut world, set, part, turn);
                    }
                }
                // what the innermost of nine levels has written, and all others before and after it
                let written = world.read(&data(0));
                let levels = if four & DEPTH != 0 { 8 } else { 4 };
                let mut should: Vec<u8> = (1..=levels).chain([77]).collect();
                should.resize(9, 0);
                let mut after: Vec<u8> = (1..=levels).collect();
                after.resize(8, 0);
                if written[..9] != should || written[100..108] != after {
                    self.fail(format!("{rest:?} | {}: written on the levels: {written:?}", name(four)));
                }
            }
        }
    }

    /// SIMD-0582 must not change what a call costs that is refused: the same as where it has always been refused, and nothing for running it.
    fn units(&mut self) {
        for rest in Rest::EACH {
            let known = |name: &str, set: u8| {
                let scene = self.scenes.iter().position(|s| s.name == name).unwrap();
                self.known.get(&(rest as usize, scene, set)).map(|o| o.units)
            };
            let Some(empty) = known("trace 64 and 0 calls in number 63 V1", 0) else { continue };
            // one instruction that does nothing
            let nothing = empty / 64;
            let always = known("trace 64 and 1 calls in number 63 V1", 0).unwrap() - 63 * nothing;
            let now = known("trace 64 and 1 calls in number 0 V1", TRACE).unwrap();
            let last = known("trace 64 and 1 calls in number 63 V1", TRACE).unwrap() - 63 * nothing;
            if empty % 64 != 0 || now != always || last != always {
                self.fail(format!("{rest:?}: a refused call costs {always}, with 0582 {now} and {last}"));
            }
        }
    }

    /// The features begin at the border of an epoch, when somebody has paid for their account before. `steps`: what begins with each new epoch
    fn epochs(&mut self, rest: Rest, steps: &[u8]) {
        let mut set = Set { four: 0, rest };
        let mut world = self.world(rest, 0, RuntimeConfig::default());
        // some of each kind
        let some: Vec<usize> = (0..self.scenes.len()).step_by(7).collect();
        self.block(&mut world, set, &some, 0);
        for (epoch, &step) in steps.iter().enumerate() {
            let border = 32 * (epoch as u64 + 1);
            // the last block before the border
            world.open(border - 1);
            for (_, id) in FOUR.iter().filter(|f| step & f.0 != 0) {
                let pending = solana_feature_gate_interface::create_account(&Default::default(), 1_000_000_000);
                world.bank.store_account(id, &AccountSharedData::from(pending));
            }
            self.rest_of_block(&mut world, set, &some, epoch + 1);
            set.four |= step;
            world.open(border);
            for (feature, id) in FOUR {
                assert_eq!(world.features().is_active(&id), set.four & feature != 0, "epoch {}", epoch + 1);
                assert_eq!(world.features().activated_slot(&id).is_some(), set.four & feature != 0);
            }
            self.rest_of_block(&mut world, set, &some, epoch + 1);
            self.block(&mut world, set, &some, epoch + 2);
        }
    }

    /// A node with limits of its own keeps them; this is for tests and private chains.
    fn limits(&mut self) {
        let status = |o: &Outcome| o.status.clone();
        for limit in [32, 64, 80, 128] {
            for four in [0, LOCKS, ALL] {
                let config = RuntimeConfig { transaction_account_lock_limit: Some(limit), ..Default::default() };
                let mut world = self.world(Rest::All, four, config);
                world.open(1);
                for n in [32, 64, 65, 80, 95, 96] {
                    let i = self.scenes.iter().position(|s| s.name == format!("locks {n} V1")).unwrap_or(usize::MAX);
                    if i == usize::MAX {
                        continue;
                    }
                    let tx = (self.scenes[i].plan)(0).bytes(&payer(0), blockhash(0));
                    let got = status(&world.run(vec![tx])[0]);
                    let should = if n <= limit { Ok(()) } else { Err(TransactionError::TooManyAccountLocks) };
                    if got != should {
                        self.fail(format!("own limit {limit}, {}: {n} accounts: {got:?}", name(four)));
                    }
                }
                world.close();
            }
        }
        // a budget that is given with the usual depth is raised, any other is kept
        for (given, four, levels) in [(5, 0, 4), (5, DEPTH, 8), (3, 0, 2), (3, DEPTH, 2), (9, 0, 8), (9, DEPTH, 8)] {
            let mut budget = ComputeBudget::new_with_defaults();
            budget.max_instruction_stack_depth = given;
            let mut world = self.world(Rest::All, four, RuntimeConfig { compute_budget: Some(budget), ..Default::default() });
            world.open(1);
            for depth in 1..=9 {
                let i = self.scenes.iter().position(|s| s.name == format!("depth {depth} V1")).unwrap();
                let tx = (self.scenes[i].plan)(0).bytes(&payer(0), blockhash(0));
                let got = status(&world.run(vec![tx])[0]);
                if got.is_ok() != (depth <= levels) {
                    self.fail(format!("own depth {given}, {}: {depth} calls inside of each other: {got:?}", name(four)));
                }
            }
            world.close();
        }
    }
}

fn main() {
    // a crash has to be seen, but it need not leave gigabytes behind; 1 and not 0, because Linux hands dumps of size 0 to a program that wants them
    let least = libc::rlimit { rlim_cur: 1, rlim_max: 1 };
    // SAFETY: a plain system call
    unsafe { libc::setrlimit(libc::RLIMIT_CORE, &least) };
    let work = || {
        if std::panic::catch_unwind(run).is_err() {
            std::process::exit(101);
        }
    };
    // nine levels need more of the stack of a thread than five; two megabytes is what a thread of Rust gets when nobody says anything
    match std::env::var("SCENES_STACK") {
        Ok(kb) => std::thread::Builder::new().stack_size(kb.parse::<usize>().expect("SCENES_STACK") << 10).spawn(work).unwrap().join().unwrap(),
        Err(_) => work(),
    }
}

fn run() {
    let helpers = begin();
    let scenes = scenes::all();
    let mut names: Vec<&String> = scenes.iter().map(|s| &s.name).collect();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), scenes.len(), "two scenes with the same name");
    let mut test = Test {
        threads: std::env::var("SCENES_THREADS").map_or(0, |n| n.parse().expect("SCENES_THREADS")),
        simulate: switch("SCENES_SIMULATE"),
        show: std::env::var("SCENES_SHOW").ok(),
        known: HashMap::new(),
        failures: 0,
        ran: 0,
        scenes,
    };
    if let Ok(sets) = std::env::var("SCENES_SETS") {
        test.sets(&sets.split(",").map(|s| s.parse().expect("SCENES_SETS")).collect::<Vec<u8>>());
    } else {
        test.sets(&(0..=ALL).collect::<Vec<_>>());
        test.units();
        test.epochs(Rest::All, &[ALL]);
        test.epochs(Rest::All, &[1, 2, 4, 8]);
        test.epochs(Rest::NoPointers, &[8, 4, 2, 1]);
        if !switch("SCENES_MAPPED") {
            test.epochs(Rest::Copied, &[2, 9, 4]);
        }
        test.limits();
    }
    eprintln!("{} transactions of {} kinds, {} wrong", test.ran, test.scenes.len(), test.failures);
    // Has the mode done what it is for? The counters of the short way between programs need the bit 1 << 21 of RSX_CROSS.
    // SAFETY: only for these numbers; threads that still count can make them a little wrong
    let count = |i: usize| unsafe { (&raw const cross::C).cast::<u64>().add(i).read() };
    let stream = *world::STREAM.lock().unwrap();
    let flat: serde_json::Value = serde_json::from_str(&rsflat::report()).unwrap();
    eprintln!(
        "ways: entered={} entered_stock={} called={} called_stock={} compared={} flat={} not_flat={} code={} stream={} stream_stock={}",
        count(6),
        count(5),
        count(11),
        count(10),
        count(40) + count(50) + count(51),
        flat["cnt"][40],
        flat["cnt"][41],
        prof::arena2_used(),
        stream[0],
        stream[1],
    );
    drop(helpers);
    // the threads of banks need not end in order
    std::process::exit(i32::from(test.failures > 0));
}
