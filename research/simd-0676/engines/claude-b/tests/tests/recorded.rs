//! Without the feature nothing has changed, not one byte: chains that were recorded with the engine before the change (the files in `recorded/`)
//! have to come out the same. Each line is a block: slot, hash of the state, capitalization, and a hash over every account with all it has.
//!
//! The chains with the feature (`with_...`) were recorded with the engine after the change. They show that the ways of the engine agree:
//! STAKES_WAY=flat, RSX_VOTES=0, 123, 127.
//!
//! STAKES_RECORD=1 writes the files again. For those of the engine before the change: unpack commit 5f3f1b1, put this folder into it without
//! tests/format.rs, and run `STAKES_RECORD=1 cargo test --test recorded without`.

use {
    agave_feature_set::alpenglow,
    solana_account::ReadableAccount,
    solana_epoch_schedule::EpochSchedule,
    solana_instruction::{AccountMeta, Instruction},
    solana_sdk_ids::system_program,
    solana_sha256_hasher::Hasher,
    stakes_tests::{model::address, *},
    std::{fmt::Write, path::Path},
};

struct Recording {
    name: &'static str,
    text: String,
}
impl Recording {
    fn new(name: &'static str) -> Self {
        Self { name, text: String::new() }
    }
    /// The block is over after this.
    fn block(&mut self, chain: &Chain) {
        let hash = chain.close();
        let mut all = Hasher::default();
        for (key, a) in chain.accounts() {
            all.hashv(&[
                key.as_ref(),
                &a.lamports().to_le_bytes(),
                a.owner().as_ref(),
                &[a.executable().into()],
                &a.rent_epoch().to_le_bytes(),
                &(a.data().len() as u64).to_le_bytes(),
                a.data(),
            ]);
        }
        writeln!(self.text, "{} {hash} {} {}", chain.slot(), chain.bank.capitalization(), all.result()).unwrap();
    }
    fn end(self) {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("recorded/{}.txt", self.name));
        if std::env::var_os("STAKES_RECORD").is_some() {
            return std::fs::write(path, self.text).unwrap();
        }
        let old = std::fs::read_to_string(path).unwrap();
        for (old, new) in old.lines().zip(self.text.lines()) {
            assert_eq!(old, new, "{}", self.name);
        }
        assert_eq!(old, self.text);
    }
}

fn busy(chain: &mut Chain, start: &Start, round: u64) {
    for (i, v) in start.validators.iter().enumerate() {
        chain.earn(&v.vote, 1_000_000 * (i as u64 + 1));
    }
    let epoch = chain.epoch();
    for epoch in [epoch, epoch + 1, epoch + 3, epoch.saturating_sub(9)] {
        chain.send(epoch, SOL + round).unwrap();
    }
    let vote = &start.validators[round as usize % start.validators.len()].vote;
    let collector = if round % 2 == 0 { address(epoch + 1) } else { key("collector") };
    chain.vote(vote, |s| (s.inflation_rewards_collector, s.pending_delegator_rewards) = (collector, round));
    chain.store(&key(&format!("more {round}")), &stake_account_since(vote, 900 * SOL, epoch));
    let accounts = vec![
        AccountMeta::new(address(epoch), false),
        AccountMeta::new(key("mine"), false),
        AccountMeta::new_readonly(system_program::id(), false),
    ];
    let mut data = vec![3, 0, 0, 0, 0, 0, 0, 0];
    data.extend(round.to_le_bytes());
    chain.run(&[Instruction { program_id: key("meddler"), accounts, data }], &[]).unwrap();
    match chain.there.get_mut(&epoch).unwrap() {
        There::Published { lamports, .. } | There::Placeholder(lamports) | There::Stray { lamports, .. } => *lamports += round,
    }
}
/// Blocks with everything that the tests know, over `epochs` epochs
fn chain_of(name: &'static str, start: &Start, epochs: u64, prepare: impl Fn(&mut Chain)) {
    let mut recording = Recording::new(name);
    let mut chain = Chain::new(start);
    // commissions go to addresses of snapshots here, which the model doesn't follow
    chain.checked = false;
    chain.program(&key("meddler"), include_bytes!("../programs/meddler.so"));
    chain.store(&key("mine"), &solana_account::AccountSharedData::new(SOL, 0, &key("meddler")));
    chain.next();
    let mut round = 0;
    while chain.epoch() < epochs {
        prepare(&mut chain);
        chain.check_capitalization();
        round += 1;
        busy(&mut chain, start, round);
        recording.block(&chain);
        // the first blocks of each epoch, and a few others
        let slot = chain.slot();
        let next = chain.first_slot(chain.epoch() + 1);
        let in_epoch = slot - chain.first_slot(chain.epoch());
        chain.go_to(if in_epoch < 3 { slot + 1 } else { (slot + 9 + round % 4).min(next) });
    }
    recording.block(&chain);
    let (config, full) = chain.full();
    let mut loaded = chain.load(&config, &full, None).unwrap();
    for _ in 0..3 {
        recording.block(&loaded);
        let (this, next) = (loaded.first_slot(loaded.epoch()), loaded.first_slot(loaded.epoch() + 1));
        // with other offsets the stakes are captured in the middle of an epoch
        loaded.go_to((this + (next - this) * 3 / 4).max(loaded.slot() + 1));
        recording.block(&loaded);
        loaded.go_to(next);
    }
    recording.block(&loaded);
    recording.end();
}
fn kinds() -> Vec<Validator> {
    (0..12)
        .map(|i| {
            let v = Validator::new(i, 1_000 * SOL + i as u64 / 3);
            match i {
                3 | 4 => v.with(|s| s.node_pubkey = key("shared")),
                5 | 6 => v.with(|s| s.bls_pubkey_compressed = Some(bls_key("shared bls"))),
                7 => v.with(|s| s.bls_pubkey_compressed = None),
                8 => v.with(|s| s.bls_pubkey_compressed = Some([0; 48])),
                _ => v,
            }
        })
        .collect()
}

#[test]
fn without_alpenglow_chain() {
    chain_of("without_alpenglow_chain", &Start { validators: kinds(), ..Start::never() }, 13, |_| ());
}
#[test]
fn without_tower_chain() {
    chain_of("without_tower_chain", &Start { alpenglow: false, ..Start::never() }, 11, |_| ());
}
#[test]
fn without_migration() {
    chain_of("without_migration", &Start { alpenglow: false, ..Start::never() }, 8, |chain| {
        if chain.epoch() == 2 && chain.account(&alpenglow::id()).lamports() == 0 {
            chain.order(&alpenglow::id());
        }
    });
}
#[test]
fn without_schedules() {
    for (name, schedule) in [
        // (with less than an epoch no transaction can run in the first slots of an epoch)
        ("without_offset_48", EpochSchedule::custom(32, 48, false)),
        ("without_offset_64", EpochSchedule::custom(32, 64, false)),
        ("without_warmup", EpochSchedule::custom(128, 128, true)),
    ] {
        chain_of(name, &Start { schedule, ..Start::never() }, 10, |_| ());
    }
}
#[test]
fn without_jumps() {
    let mut recording = Recording::new("without_jumps");
    for jump in [2, 8, 20] {
        let start = Start::never();
        let mut chain = Chain::new(&start);
        for epoch in [1, 1 + jump, 2 + jump, 2 + 2 * jump] {
            chain.next();
            for v in &start.validators {
                chain.earn(&v.vote, 5_000_000);
            }
            // In the first epoch after a gap the engine doesn't know the vote account of any leader, so there can't be a block with fees
            if chain.bank.epoch_stakes(chain.epoch()).is_some() {
                chain.send(epoch, SOL).unwrap();
            }
            recording.block(&chain);
            chain.go_to(chain.first_slot(epoch));
        }
        recording.block(&chain);
    }
    recording.end();
}
#[test]
fn without_many_validators() {
    let mut recording = Recording::new("without_many_validators");
    let validators = (0..2_040).map(|i| Validator::new(i, 1_000 * SOL + i as u64 / 7)).collect();
    let mut chain = Chain::new(&Start { validators, ..Start::never() });
    for epoch in 1..4 {
        recording.block(&chain);
        chain.go_to(chain.first_slot(epoch));
    }
    recording.block(&chain);
    recording.end();
}
/// The feature is ordered, and until the last block of this epoch everything is as if nobody knew it.
#[test]
fn without_until_the_boundary() {
    let mut recording = Recording::new("without_until_the_boundary");
    let start = Start::never();
    let mut chain = Chain::new(&start);
    chain.stride_to(2);
    chain.order(&simd_0676());
    while chain.epoch() == 2 {
        chain.earn(&start.validators[1].vote, 77);
        chain.send(3, SOL).unwrap();
        recording.block(&chain);
        chain.next();
    }
    recording.end();
}

#[test]
fn with_from_genesis() {
    chain_of("with_from_genesis", &Start { validators: kinds(), ..Start::default() }, 13, |_| ());
}
#[test]
fn with_later() {
    chain_of("with_later", &Start { alpenglow: false, ..Start::never() }, 13, |chain| {
        for (epoch, id) in [(2, alpenglow::id()), (3, simd_0676())] {
            if chain.epoch() == epoch && chain.account(&id).lamports() == 0 {
                chain.order(&id);
            }
        }
    });
}
