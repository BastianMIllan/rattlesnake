//! SIMD-0688: a deployment is verified with the syscalls and program formats of its own slot, also in the last slot of an epoch.

use {
    agave_feature_set as features, last_tests::*, solana_instruction_error::InstructionError, solana_pubkey::Pubkey,
    solana_runtime::bank::flat::wave::Tail, solana_transaction_error::TransactionError,
};

/// the last slot of the first epoch
const LAST: u64 = EPOCH - 1;

/// What changes with the next epoch, and a program that can tell the difference
struct Change {
    feature: Pubkey,
    /// features that have to be missing, too, so that it is a change
    missing: Vec<Pubkey>,
    elf: &'static [u8],
    /// true: the program is good from the change on; false: it was good until then
    new: bool,
    /// what the loader says if it does not take it
    refusal: &'static str,
    /// what happens to somebody who runs it when it is not good
    end: (InstructionError, &'static str),
}
/// Everything that can change which programs the loader takes.
fn changes() -> Vec<Change> {
    // a program of the old format is loaded even if it calls something that is not there; it ends when it does so
    let at_the_call = (InstructionError::ProgramFailedToComplete, "unsupported BPF instruction");
    let at_the_start = (InstructionError::UnsupportedProgramId, "Unsupported program id");
    vec![
        Change {
            feature: simd_0529(),
            missing: vec![],
            elf: programs::CALLER,
            new: true,
            refusal: "Unresolved symbol (sol_big_mod_exp)",
            end: at_the_call.clone(),
        },
        Change {
            feature: features::disable_fees_sysvar::id(),
            missing: vec![],
            elf: programs::FEES,
            new: false,
            refusal: "Unresolved symbol (sol_get_fees_sysvar)",
            end: at_the_call,
        },
        Change {
            feature: features::disable_sbpf_v0_execution::id(),
            missing: vec![features::reenable_sbpf_v0_execution::id()],
            elf: programs::PLAIN1,
            new: false,
            refusal: "Detected sbpf_version required by the executable which are not enabled",
            end: at_the_start.clone(),
        },
        Change {
            feature: features::reenable_sbpf_v0_execution::id(),
            missing: vec![],
            elf: programs::PLAIN1,
            new: true,
            refusal: "Detected sbpf_version required by the executable which are not enabled",
            end: at_the_start,
        },
    ]
}
impl Change {
    /// A bank before the change. All other features are active, but for the one that forbids new programs of the old format.
    fn world(&self, missing: &[Pubkey]) -> World {
        let old_format = features::disable_sbpf_v0_v1_v2_deployment::id();
        World::without(&[&[self.feature, old_format], &self.missing[..], missing].concat())
    }
    /// The three instructions in this slot: the loader has to take the program, or it has to refuse it. The program accounts.
    #[track_caller]
    fn three(&self, w: &mut World, good: bool) -> [Pubkey; 3] {
        // `Upgrade` needs a program with room, `ExtendProgram` one that is already there: it verifies what it finds
        let (old, short) = (w.program(&[programs::PLAIN2_V3, &[0; 4096]].concat()), w.program(self.elf));
        let (new, deployed) = w.deploy(self.elf);
        for out in [deployed, w.upgrade(&old, self.elf), w.extend(&short, 10_240)] {
            if good {
                assert_eq!(out.status, Ok(()), "{}", out.text());
            } else {
                let refused = matches!(out.status, Err(TransactionError::InstructionError(_, InstructionError::InvalidAccountData)));
                assert!(refused && out.logs.iter().any(|l| l.contains(self.refusal)), "{}", out.text());
            }
        }
        [new, old, short]
    }
    /// Somebody runs this program: can it do its work?
    #[track_caller]
    fn run(&self, w: &mut World, program: &Pubkey, good: bool) {
        let out = w.call(program, &nowhere());
        if good {
            works(&out);
        } else {
            let (error, said) = &self.end;
            let status = Err(TransactionError::InstructionError(3, error.clone()));
            assert_eq!((&out.status, out.failure()), (&status, *said), "{}", out.text());
        }
    }
}
/// Hands `sol_big_mod_exp` an address where there is nothing. The plain programs look at no data.
fn nowhere() -> Call {
    Call::new(MODEXP, [0x5_0000_0000, 0, 0, 0, 0])
}
/// It has run to its end, or its syscall has complained: about that address, or about the sysvar, which these banks do not have.
#[track_caller]
fn works(out: &Outcome) {
    let failure = out.failure();
    assert!(out.status.is_ok() || failure.contains("Access violation") || failure == "Unsupported sysvar", "{}", out.text());
}

#[test]
fn last_slot_of_an_epoch() {
    for change in changes() {
        for single in [false, true] {
            let mut w = change.world(&if single { vec![] } else { vec![simd_0688()] });
            w.order(&change.feature);
            // one slot earlier nothing is different: the next slot belongs to the same epoch
            w.walk_to(LAST - 1);
            let early = change.three(&mut w, !change.new);
            w.walk_to(LAST);
            if !change.new {
                early.iter().for_each(|id| change.run(&mut w, id, true));
            }
            // here it is: the environment of this slot, or the one of the next slot
            let taken = change.new != single;
            let late = change.three(&mut w, taken);
            // nothing that was deployed in this slot can run in it
            if taken {
                late.iter().for_each(|id| assert!(w.start(id).status.is_err()));
            }

            w.walk_to(LAST + 1);
            assert!(w.is_active(&change.feature));
            // what was deployed is there. Whether it can be loaded and run is decided by the environment of now, whoever had verified it
            if taken {
                late.iter().for_each(|id| change.run(&mut w, id, change.new));
            }
            if !change.new {
                early.iter().for_each(|id| change.run(&mut w, id, false));
            }
            // and from here on there is no difference any more, also at the end of this epoch
            change.three(&mut w, change.new);
            w.walk_to(2 * EPOCH - 1);
            change.three(&mut w, change.new);
        }
    }
}

/// If nobody makes a block in the last slot, the one before has the environment of its own epoch, as ever.
#[test]
fn skipped_slots() {
    for change in changes() {
        for single in [false, true] {
            let mut w = change.world(&if single { vec![] } else { vec![simd_0688()] });
            w.order(&change.feature);
            w.walk_to(LAST - 2);
            w.go_to(LAST - 1);
            let some = change.three(&mut w, !change.new);
            w.go_to(LAST + 3);
            if !change.new {
                some.iter().for_each(|id| change.run(&mut w, id, false));
            }
            let some = change.three(&mut w, change.new);
            w.go_to(LAST + 4);
            if change.new {
                some.iter().for_each(|id| change.run(&mut w, id, true));
            }
        }
    }
}

/// SIMD-0688 begins with its own epoch: in the last slot before it the old rule holds.
#[test]
fn its_own_activation() {
    let (first, second) = (&changes()[0], &changes()[1]);
    let mut w = first.world(&[second.feature, simd_0688()]);
    w.order(&simd_0688());
    w.order(&first.feature);
    w.walk_to(LAST);
    assert!(!w.is_active(&simd_0688()));
    let new = first.three(&mut w, true);
    w.walk_to(LAST + 1);
    assert!(w.is_active(&simd_0688()) && w.is_active(&first.feature));
    new.iter().for_each(|id| first.run(&mut w, id, true));
    w.order(&second.feature);
    w.walk_to(2 * EPOCH - 1);
    let old = second.three(&mut w, true);
    w.walk_to(2 * EPOCH);
    assert!(w.is_active(&second.feature));
    old.iter().for_each(|id| second.run(&mut w, id, false));
    new.iter().for_each(|id| first.run(&mut w, id, true));
}

/// A program that both environments accept: deployed in the last slot, it runs from the next one on, and nothing is different with the feature.
/// Programs of the new format are also accepted if they call something that is not there; that is so with and without the feature.
#[test]
fn ordinary_programs() {
    let mut seen = vec![];
    for missing in [&[][..], &[simd_0688()]] {
        for pending in [simd_0529(), features::alt_bn128_little_endian::id()] {
            let mut w = World::without(&[&[pending, features::disable_fees_sysvar::id()], missing].concat());
            w.order(&pending);
            w.order(&features::disable_fees_sysvar::id());
            let room = |elf: &[u8]| [elf, &[0; 4096]].concat();
            let (old, grown) = (w.program(&room(programs::PLAIN1_V3)), w.program(programs::PLAIN1_V3));
            let mut all = vec![];
            for last in [LAST, 2 * EPOCH - 1] {
                w.walk_to(last);
                let mut three = [programs::PLAIN1_V3, programs::CALLER_V3, programs::FEES_V3].map(|elf| {
                    let (id, out) = w.deploy(elf);
                    all.push(out);
                    id
                });
                three.reverse();
                all.push(w.upgrade(&old, programs::PLAIN2_V3));
                all.push(w.extend(&grown, 10_240));
                all.iter().for_each(|out| assert_eq!(out.status, Ok(()), "{}", out.text()));
                w.walk_to(last + 1);
                for (id, version) in [(three[2], 1), (old, 2), (grown, 1)] {
                    let out = w.start(&id);
                    assert_eq!((&out.status, out.returned()), (&Ok(()), Some(version)), "{}", out.text());
                    all.push(out);
                }
                let mut others = [w.start(&three[0]), w.call(&three[1], &nowhere())];
                assert_eq!(others[0].failure(), "unsupported BPF instruction");
                works(&if pending == simd_0529() { others[1].clone() } else { w.call(&three[1], &nowhere()) });
                others.iter_mut().for_each(|out| out.status = Ok(()));
                all.extend(others);
            }
            seen.push(all);
        }
    }
    let (with, without) = seen.split_at(2);
    assert_eq!(with, without);
}

/// The chain turns the four on one by one, in any order.
#[test]
fn one_by_one() {
    let (modexp, curve, single, hash) = (simd_0529(), simd_0565(), simd_0688(), simd_0690());
    let change = &changes()[0];
    for order in [[modexp, curve, single, hash], [hash, single, curve, modexp], [single, modexp, hash, curve], [curve, hash, modexp, single]] {
        let mut w = change.world(&the_four());
        for (i, next) in order.iter().enumerate() {
            let last = (i as u64 + 1) * EPOCH - 1;
            w.order(next);
            w.walk_to(last);
            // the program that calls `sol_big_mod_exp` can be deployed if that is there, or if it comes next and SIMD-0688 is not there
            let taken = w.is_active(&modexp) || *next == modexp && !w.is_active(&single);
            let three = change.three(&mut w, taken);
            w.walk_to(last + 1);
            for (k, feature) in order.iter().enumerate() {
                assert_eq!(w.is_active(feature), k <= i);
            }
            if taken {
                for id in three {
                    change.run(&mut w, &id, true);
                    let out = w.call(&id, &Call::new(VALIDATE, [7, 0x5_0000_0000, 0, 0, 0]));
                    let why = if w.is_active(&curve) { "Access violation" } else { "InvalidAttribute" };
                    assert!(out.failure().contains(why), "{}", out.text());
                }
            }
        }
    }
}

/// All four with the same epoch
#[test]
fn all_at_once() {
    let change = &changes()[0];
    let mut w = change.world(&the_four());
    the_four().iter().for_each(|f| w.order(f));
    w.walk_to(LAST);
    let three = change.three(&mut w, true);
    w.walk_to(LAST + 1);
    assert!(the_four().iter().all(|f| w.is_active(f)));
    three.iter().for_each(|id| change.run(&mut w, id, true));
}

/// The engine can begin with a block before its parent is done, on a guess of what its transactions will see. In the last slot of an epoch that changes
/// the environment the guess was always wrong, because nobody had told it about the second environment. Now there is none.
#[test]
fn guess_of_the_next_block() {
    for change in changes() {
        for single in [false, true] {
            let mut w = change.world(&if single { vec![] } else { vec![simd_0688()] });
            w.order(&change.feature);
            for slot in [5, LAST] {
                w.walk_to(slot - 1);
                let parent = w.bank.clone();
                let look = parent.stream_look();
                w.go_to(slot);
                let nanos = w.bank.clock().unix_timestamp * 1_000_000_000;
                let tail = Tail { slot: slot - 1, bank_hash: parent.hash(), nanos, blockhash: parent.last_blockhash(), footer: None };
                let guess = parent.stream_guess(&look, &tail, slot).unwrap();
                assert_eq!(w.bank.stream_same(&guess), single || slot != LAST);
            }
            let parent = w.bank.clone();
            let (look, blockhash) = (parent.stream_look(), parent.last_blockhash());
            let tail = Tail { slot: LAST, bank_hash: parent.hash(), nanos: 0, blockhash, footer: None };
            assert!(parent.stream_guess(&look, &tail, LAST + 1).is_none());
        }
    }
}

/// All of this again, whoever runs the programs.
#[test]
fn every_way() {
    in_every_way();
}
