//! Whole blocks: the state hash, the activation of the feature at the start of an epoch, deployment, and that nothing changes without the feature.

use {
    crate::{
        Chain, FEATURE, Loader, Program, Receipt, SLOTS_PER_EPOCH, Sbpf, World, account, address, hex, instruction,
        lab::must_be_same,
        model::{self, Chance},
        program, r,
        script::*,
        w, wallet, ws,
    },
    sha2::{Digest, Sha256},
    solana_account::{AccountSharedData, ReadableAccount},
    solana_instruction::Instruction,
    solana_pubkey::Pubkey,
    solana_sdk_ids::{bpf_loader_upgradeable, feature, sysvar},
};

/// The state hashes of some slots full of transactions, in which the outermost program makes its calls with `which`.
///
/// The transactions are those of the model. Their accounts are not put back here, so each one starts from what the ones before have left.
fn blocks(chain: Chain, which: Call) -> (Vec<String>, usize) {
    let mut world = World::new(chain, vec![]);
    let programs: Vec<(Program, Program)> = [Loader::V1, Loader::V2, Loader::V3]
        .into_iter()
        .flat_map(|loader| [Sbpf::V0, Sbpf::V3].map(|sbpf| (program(loader, sbpf, 0), program(Loader::V3, sbpf, 1))))
        .collect();
    let (mut hashes, mut ok, mut tag) = (vec![], 0, 0u64);
    for slot in 0..3 {
        for (k, (a, b)) in programs.iter().enumerate() {
            for (key, account) in model::accounts(a, b) {
                world.store(&key, &account);
            }
            for i in 0..25 {
                let (metas, mut data) = model::transaction(*a, *b, 1_000_000 + slot * 1000 + k as u64 * 100 + i, which);
                tag += 1;
                data[..8].copy_from_slice(&tag.to_le_bytes());
                ok += world.run(&[instruction(*a, metas, data)]).ok() as usize;
            }
        }
        hashes.push(world.close());
        world.next(1 + slot % 2);
    }
    (hashes, ok)
}

/// A block whose programs make the new call leaves the same state behind as one with the older call in its place.
pub fn same_state(chain: Chain) -> String {
    let (old, new) = (blocks(chain, Call::C), blocks(chain, Call::V2));
    assert_eq!(old, new, "another state after the same transactions");
    assert!(new.1 > 80, "only {} transactions were successful", new.1);
    format!("{} successful, {}", new.1, new.0.join(" "))
}

/// A program that can be changed: its own account, the one with its code, a buffer with the new code. All belong to the wallet `s1`.
struct Upgrade {
    id: Pubkey,
    accounts: Vec<(Pubkey, AccountSharedData)>,
    instruction: Instruction,
}
fn upgrade(name: &str, old: &Program, new: &Program) -> Upgrade {
    let (id, buffer, owner) = (address(name), address(&format!("{name} buffer")), address("s1"));
    let loader = bpf_loader_upgradeable::id();
    let code = Pubkey::find_program_address(&[id.as_ref()], &loader).0;
    // UpgradeableLoaderState: Buffer 1, Program 2, ProgramData 3
    let mut state = vec![2, 0, 0, 0];
    state.extend(code.to_bytes());
    let mut data = vec![3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1];
    data.extend(owner.to_bytes());
    data.extend(old.elf());
    data.extend([0; 2000]);
    let mut source = vec![1, 0, 0, 0, 1];
    source.extend(owner.to_bytes());
    source.extend(new.elf());
    let mut first = account(1_000_000_000, state, loader);
    solana_account::WritableAccount::set_executable(&mut first, true);
    Upgrade {
        id,
        accounts: vec![
            (id, first),
            (code, account(100_000_000_000, data, loader)),
            (buffer, account(100_000_000_000, source, loader)),
            (owner, wallet(5_000_000_000)),
        ],
        instruction: Instruction {
            program_id: loader,
            accounts: vec![w(code), w(id), w(buffer), w(owner), r(sysvar::rent::id()), r(sysvar::clock::id()), ws(owner)],
            data: vec![3, 0, 0, 0], // UpgradeableLoaderInstruction::Upgrade
        },
    }
}

/// One call of the program `id` into another one.
fn ask(world: &World, id: Pubkey, which: Call, tag: u64) -> Receipt {
    let b = program(Loader::V3, Sbpf::V0, 1);
    let mut inner = Script::new();
    inner.add(lamports(0), 0).log(data(0), 8);
    let mut s = Script::new().tag(tag);
    s.cpi(which, &Cpi::new(b.id().to_bytes(), vec![meta(0, true, false)], inner.ok())).check(RESULT, 0, 77);
    world.run(&[Instruction { program_id: id, accounts: vec![w(address("x")), r(b.id())], data: s.ok() }])
}

/// The feature arrives while the chain runs: before its epoch nothing is different, from its first slot on everything is there. Programs that were
/// deployed and used before work at once, and others can be deployed.
pub fn activation(chain: Chain) -> String {
    let (text, tag) = (std::cell::RefCell::new(String::new()), std::cell::Cell::new(0));
    // how much was run by whom until now, for the ways in which that changes
    let ran = |when| println!("# {when} {:?}", crate::ways::ran(&World::new(chain.before(), vec![]).bank));
    let next = || {
        tag.set(tag.get() + 1);
        tag.get()
    };
    let x = (address("x"), account(1_000_000_000, vec![7; 100], address("nobody")));
    let mut world = World::new(chain.before(), vec![x]);
    let callers = [Loader::V1, Loader::V2, Loader::V3].into_iter().flat_map(|l| [Sbpf::V0, Sbpf::V3].map(|s| program(l, s, 0)));
    let callers: Vec<Program> = callers.collect();
    let look = |world: &World, on: bool, when: &str| {
        for a in &callers {
            let (new, old) = (ask(world, a.id(), Call::V2, next()), ask(world, a.id(), Call::C, next()));
            old.must_be_ok();
            if on {
                // apart from the fee that the payer has just paid
                let (mut new, mut old) = (new, old);
                for receipt in [&mut new, &mut old] {
                    receipt.accounts.retain(|(key, _)| *key != world.payer);
                    receipt.rest.clear();
                }
                must_be_same(when, &new, &old);
            } else {
                new.must_fail("ProgramFailedToComplete");
                assert_eq!(new.logs.iter().filter(|l| l.contains("invoke [2]")).count(), 0);
                text.borrow_mut().push_str(&new.text());
            }
        }
    };
    let deploy = |world: &World, name: &str, sbpf: Sbpf| {
        let new = program(Loader::V3, sbpf, 0);
        let upgrade = upgrade(name, &new.without(), &new);
        upgrade.accounts.iter().for_each(|(key, account)| world.store(key, account));
        (upgrade.id, world.run(&[upgrade.instruction]))
    };

    look(&world, false, "before");
    // the feature is announced, as on the chain: an account of the feature program that has not been activated yet
    world.store(&FEATURE, &account(1_000_000_000, vec![0; 9], feature::id()));
    // SBPF v0: a program with an unknown system call can not be deployed
    let (_, refused) = deploy(&world, "too early v0", Sbpf::V0);
    refused.must_fail("InvalidAccountData").must_log("Unresolved symbol (sol_invoke_signed_v2)");
    // SBPF v3: it can, today as well, and fails when it comes to the call
    let (v3, accepted) = deploy(&world, "early v3", Sbpf::V3);
    accepted.must_be_ok();
    text.borrow_mut().push_str(&format!("{}{}", refused.text(), accepted.text()));
    look(&world, false, "announced");
    world.next(1);
    ask(&world, v3, Call::V2, next()).must_fail("ProgramFailedToComplete");
    ask(&world, v3, Call::C, next()).must_be_ok();
    world.next(SLOTS_PER_EPOCH - 1 - world.bank.slot());
    assert_eq!((world.bank.epoch(), world.bank.slot()), (0, SLOTS_PER_EPOCH - 1));
    look(&world, false, "the last slot before");
    ran("before the activation");
    world.next(1);
    assert_eq!(world.bank.epoch(), 1);
    assert_eq!(world.bank.get_account(&FEATURE).unwrap().data(), [&[1][..], &SLOTS_PER_EPOCH.to_le_bytes()].concat());
    look(&world, true, "the first slot after");
    ask(&world, v3, Call::V2, next()).must_be_ok();
    let late: Vec<Pubkey> = [Sbpf::V0, Sbpf::V3]
        .map(|sbpf| {
            let (id, receipt) = deploy(&world, &format!("in time {sbpf:?}"), sbpf);
            receipt.must_be_ok();
            id
        })
        .to_vec();
    world.next(1);
    for id in late {
        for which in [Call::V2, Call::C] {
            ask(&world, id, which, next()).must_be_ok();
        }
    }
    look(&world, true, "one slot later");
    // and it stays, over the next epoch
    world.next(SLOTS_PER_EPOCH);
    look(&world, true, "the epoch after");
    ran("after the activation");
    format!("what was there before: {}", hex(&Sha256::digest(text.into_inner())))
}

/// Without the feature: what the transactions of the model leave behind, with the older calls and with programs that try the new one; and the state hash
/// after them. The same lines were written by the engine as it was before the upgrade (tests/before.txt).
pub fn without(chain: Chain, a: Program, b: Program, n: u64) -> Vec<String> {
    let mut lines = vec![];
    let mut world = World::new(chain.before(), vec![]);
    let accounts = model::accounts(&a, &b);
    let mut chance = Chance::new(a.id().to_bytes()[0] as u64 + b.id().to_bytes()[0] as u64);
    for which in [Call::C, Call::Rust, Call::V2] {
        for (a, b) in [(a, b), (a.without(), b.without())] {
            let (mut all, mut ok) = (Sha256::new(), 0);
            for i in 0..n {
                accounts.iter().for_each(|(key, account)| world.store(key, account));
                world.store(&world.payer, &wallet(1_000_000_000_000));
                let (metas, mut data) = model::transaction(a, b, chance.next(), which);
                data[..8].copy_from_slice(&i.to_le_bytes());
                let receipt = world.run(&[instruction(a, metas, data)]);
                ok += receipt.ok() as u64;
                all.update(receipt.text());
            }
            world.next(1);
            let hash = world.bank.parent_hash();
            lines.push(format!("{which:?} with {}: {n} transactions, {ok} successful, {}, state {hash}", a.with, &hex(&all.finalize())[..32]));
        }
    }
    lines
}
