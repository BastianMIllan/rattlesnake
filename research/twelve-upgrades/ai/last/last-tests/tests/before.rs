//! While the four features are not active nothing is different. This file uses nothing that the four upgrades have brought, so it also compiles with the
//! engine as it was. That engine has written the folder tests/before (LAST_RECORD=1); here everything has to be the same, word for word: status, units,
//! logs, return data, inner calls, fees, accounts, and the hash of every state.

use {
    agave_feature_set as features,
    last_tests::*,
    solana_account::Account,
    solana_builtins::test_only::zk_elgamal_proof_program,
    solana_loader_v3_interface::state::UpgradeableLoaderState,
    solana_pubkey::Pubkey,
    solana_sdk_ids::bpf_loader,
};

/// Calls of the six syscalls by chance: known curves and operations and unknown ones, good points and garbage, good addresses and bad ones.
/// What they did, and whether they have asked for something that the upgrades bring.
fn calls(w: &mut World, seed: u64, rounds: usize) -> Vec<(bool, Outcome)> {
    let mut seen = vec![];
    let chance = &mut Chance::new(seed);
    let relay = w.program(programs::RELAY);
    let all = [programs::CALLER, programs::CALLER_OLD, programs::CALLER_V3].map(|elf| w.program(elf));
    // neutral elements and generators of the curves that were there before, and of P-256
    let mut points: Vec<Vec<u8>> = vec![vec![0; 200], chance.bytes(200), vec![0xff; 200]];
    let hex = |x: &str| (0..x.len() / 2).map(|i| u8::from_str_radix(&x[2 * i..2 * i + 2], 16).unwrap()).collect::<Vec<u8>>();
    for x in [
        "0100000000000000000000000000000000000000000000000000000000000000",
        "5866666666666666666666666666666666666666666666666666666666666666",
        "e2f2ae0a6abc4e71a884a961c500515f58e30b6aa582dd8db6a65945e08d2d76",
        "97f1d3a73197d7942695638c4fa9ac0fc3688c4f9774b905a14e3a3f171bac586c55e83ff97a1aeffb3af00adb22c6bb",
        "6b17d1f2e12c4247f8bce6e563a440f277037d812deb33a0f4a13945d898c2964fe342e2fe1a7f9b8ee7eb4a7c0f9e162bce33576b315ececbb6406837bf51f5",
        "96c298d84539a1f4a033eb2d817d0377f240a463e5e6bcf847422ce1f2d1176bf551bf376840b6cbce5e316b5733ce2b169e0f7c4aebe78e9b7f1afee242e34f",
        "026b17d1f2e12c4247f8bce6e563a440f277037d812deb33a0f4a13945d898c296",
    ] {
        let mut x = hex(x);
        x.resize(200, 0);
        points.push(x);
    }
    for _ in 0..rounds {
        let which = chance.below(6) as u8;
        let mut call = Call::new(which, [0; 5]);
        let places: Vec<u64> = (0..3).map(|_| call.push(&points[chance.below(points.len() as u64) as usize])).collect();
        let result = call.push(&[0xEE; 300]);
        let at = |chance: &mut Chance| match chance.below(12) {
            0 => 0x5_0000_0000 + chance.below(1000),
            1 => HEAP + 32 * 1024 - 20,
            2 => TEXT,
            _ => places[chance.below(3) as usize],
        };
        let curve = match chance.below(8) {
            0 => chance.next(),
            1 => chance.below(12),
            2 => 0x80 | chance.below(12),
            3 | 4 => 7 | 0x80 * chance.below(2),
            _ => [0, 1, 4, 5, 6, 0x84, 0x85, 0x86][chance.below(8) as usize],
        };
        let some = [chance.below(4), chance.below(4), chance.below(520), 1, 2][chance.below(5) as usize];
        call.args = match which {
            MODEXP => [at(chance) & !7, result, 0, 0, 0],
            VALIDATE => [curve, at(chance), result, 0, 0],
            GROUP_OP => [curve, chance.below(4), at(chance), at(chance), result],
            MSM => [curve, at(chance), at(chance), some, result],
            DECOMPRESS => [curve, at(chance), result, 0, 0],
            _ => [curve, some, at(chance), at(chance), result],
        };
        // every other call is one that works
        if chance.below(2) == 0 {
            let good: &[(u8, u64, u64, usize, usize)] = &[
                (VALIDATE, 0, 0, 3, 3),
                (VALIDATE, 0, 0, 4, 4),
                (VALIDATE, 1, 0, 5, 5),
                (GROUP_OP, 0, 0, 3, 4),
                (GROUP_OP, 0, 1, 4, 4),
                (GROUP_OP, 0, 2, 3, 4),
                (GROUP_OP, 1, 0, 0, 5),
                (GROUP_OP, 1, 1, 5, 5),
                (GROUP_OP, 1, 2, 3, 5),
                (MSM, 0, 0, 3, 4),
                (MSM, 1, 0, 3, 5),
                (DECOMPRESS, 0x85, 0, 6, 6),
            ];
            let (which, curve, op, a, b) = good[chance.below(good.len() as u64) as usize];
            call.which = which;
            let (a, b) = (call.push(&points[a]), call.push(&points[b]));
            call.args = match which {
                VALIDATE => [curve, a, 0, 0, 0],
                GROUP_OP => [curve, op, a, b, result],
                MSM => [curve, a, b, 1 + chance.below(3), result],
                _ => [curve, a, result, 0, 0],
            };
            if which == MSM {
                // the same scalar and the same point several times
                for at in [a, b] {
                    for i in 1..4 {
                        let from = (at - HEAP) as usize;
                        call.heap.copy_within(from..from + 32, from + 32 * i);
                    }
                }
            }
        }
        if chance.below(20) == 0 {
            call.args[(chance.below(5)) as usize] = chance.next();
        }
        call.back = (result, 300);
        let program = all[chance.below(3) as usize];
        w.limit = if chance.below(10) == 0 { 600 + chance.below(3_000) as u32 } else { 1_400_000 };
        let out = if chance.below(4) == 0 { w.run(&[call.relayed(&relay, &program)], &[]) } else { w.call(&program, &call) };
        seen.push((call.which == MODEXP || matches!(call.args[0], 7 | 0x87), out));
        if chance.below(40) == 0 {
            w.go_to(w.slot() + 1);
        }
    }
    seen
}
#[test]
fn calls_1() {
    calls(&mut World::without(&the_four()), 1, 700);
}
#[test]
fn calls_2() {
    calls(&mut World::without(&the_four()), 2, 700);
}
/// Before the address space of today
#[test]
fn calls_3() {
    calls(&mut World::without(&[&the_four()[..], &[features::virtual_address_space_adjustments::id()]].concat()), 3, 500);
}

/// And with the features on, everything that was there before is as it was.
#[test]
fn with_the_features_on() {
    let (off, on) = (calls(&mut World::without(&the_four()), 4, 700), calls(&mut World::without(&[]), 4, 700));
    let (mut good, mut bad) = (0, 0);
    for ((new, a), (_, b)) in off.iter().zip(&on) {
        if !new {
            assert_eq!(a, b);
            *if a.status.is_ok() { &mut good } else { &mut bad } += 1;
        }
    }
    assert!(good > 250 && bad > 100, "{good} {bad}");
}

/// The loader at the end of an epoch that changes what it takes
fn deployments(missing: &[Pubkey], pending: &[Pubkey]) {
    let old_format = features::disable_sbpf_v0_v1_v2_deployment::id();
    let mut w = World::without(&[&the_four()[..], &[old_format], missing, pending].concat());
    let elfs = [programs::PLAIN1, programs::FEES, programs::CALLER, programs::CALLER_OLD, programs::PLAIN1_V3, programs::CALLER_V3, programs::FEES_V3];
    let short: Vec<Pubkey> = elfs.iter().map(|elf| w.program(elf)).collect();
    pending.iter().for_each(|f| w.order(f));
    let mut there = short.clone();
    for slot in [EPOCH - 2, EPOCH - 1, EPOCH, EPOCH + 1] {
        w.walk_to(slot);
        for id in &there {
            w.start(id);
        }
        for (i, elf) in elfs.iter().enumerate() {
            there.push(w.deploy(elf).0);
            w.upgrade(&short[(i + slot as usize) % elfs.len()], elf);
            w.extend(&short[i], 10_240);
        }
    }
    w.walk_to(2 * EPOCH + 1);
    for id in &there {
        w.start(id);
    }
}
#[test]
fn deployments_1() {
    deployments(&[], &[features::disable_fees_sysvar::id()]);
}
#[test]
fn deployments_2() {
    deployments(&[features::reenable_sbpf_v0_execution::id()], &[features::disable_sbpf_v0_execution::id()]);
}
#[test]
fn deployments_3() {
    deployments(&[], &[features::reenable_sbpf_v0_execution::id(), features::blake3_syscall_enabled::id()]);
}

/// Two migrations with programs that are not the expected ones
#[test]
fn migrations() {
    let ata = features::replace_ata_with_p_ata::SPL_ASSOCIATED_TOKEN_ACCOUNT_PROGRAM_ID;
    let program = Account { lamports: 1_000_000_000, data: programs::PLAIN1_V3.to_vec(), owner: bpf_loader::id(), executable: true, rent_epoch: u64::MAX };
    let config = zk_elgamal_proof_program::CONFIG;
    let buffer = loader_account(
        &UpgradeableLoaderState::Buffer { authority_address: config.upgrade_authority_address },
        &[programs::PLAIN2_V3, &[0; 200]].concat(),
    );
    let pending = [features::replace_ata_with_p_ata::id(), config.feature_id];
    let mut w = World::new(
        &[&the_four()[..], &pending].concat(),
        vec![
            (ata, program.into()),
            (features::replace_ata_with_p_ata::PROGRAM_BUFFER, buffer.clone()),
            (config.source_buffer_address, buffer),
        ],
    );
    pending.iter().for_each(|f| w.order(f));
    for slot in [EPOCH - 1, EPOCH, EPOCH + 1, 2 * EPOCH] {
        w.walk_to(slot);
        for id in [ata, solana_sdk_ids::zk_elgamal_proof_program::id()] {
            w.start(&id);
        }
    }
}

/// Against the notes of the engine before the four upgrades
#[test]
fn every_way() {
    in_every_way_as_in("tests/before");
}
