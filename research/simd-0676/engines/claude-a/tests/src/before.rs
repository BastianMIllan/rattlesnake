//! Chains by chance with everything in them: real votes, transactions, epochs without blocks, a snapshot. Written down as the state of every slot.
//! Without the feature this is `tests/before.txt`, see `bin/record.rs`.

use {
    crate::{
        chain::{Chain, Robot, SOL, Setup, key, reload},
        text,
    },
    solana_epoch_schedule::EpochSchedule,
    std::{fmt::Write as _, ops::Range},
};

pub fn record(active: bool, seeds: Range<u64>) -> String {
    let mut out = String::new();
    for seed in seeds {
        let mut robot = Robot::new(seed);
        // see `by_chance` in tests/snapshots.rs
        robot.stake_ends = seed % 2 == 0;
        let mut setup = Setup::new(active && seed % 3 != 0, robot.validators.clone());
        match seed % 4 {
            // short epochs first
            3 => setup.schedule = EpochSchedule::custom(128, 128, true),
            // Without the feature any offset is allowed.
            2 if !active => setup.schedule = EpochSchedule::custom(32, 96, false),
            _ => {}
        }
        let mut chain = Chain::new(&setup);
        writeln!(out, "chain {seed}: {} validators, {} lamports", robot.validators.len(), chain.bank.capitalization()).unwrap();
        chain.transfer(&text::owner(), SOL).unwrap();
        let mut voters = 0;
        for round in 0..12 {
            if active && round == seed % 5 && chain.first.is_none() {
                chain.order(&text::feature());
            }
            for _ in 0..1 + robot.chance.below(5) {
                robot.step(&chain);
                if chain.has_leader() {
                    let _ = chain.transfer(&text::address(chain.epoch().saturating_sub(round % 9)), 1 + round);
                }
                voters += chain.vote(&mut robot);
                chain.go_to(chain.slot() + 1 + robot.chance.below(3));
            }
            // the last block of the epoch and the first of the next one, which still has votes for the last slots of the old one
            let last = chain.bank.epoch_schedule().get_last_slot_in_epoch(chain.epoch());
            if chain.slot() < last && robot.chance.below(2) == 0 {
                chain.go_to(last);
                robot.step(&chain);
                voters += chain.vote(&mut robot);
            }
            let epochs = if robot.stake_ends || robot.chance.below(6) > 0 { 1 } else { 2 + robot.chance.below(8) };
            chain.start(chain.epoch() + epochs, robot.chance.below(5));
            voters += chain.vote(&mut robot);
            if round == 8 {
                chain.walk_to(chain.epoch() + 1);
                let loaded = reload(&mut chain).unwrap();
                chain = chain.resume(loaded);
                chain.go_to(chain.slot() + 1);
            }
        }
        chain.end();
        for (slot, hash) in &chain.hashes {
            writeln!(out, "{slot} {hash}").unwrap();
        }
        writeln!(out, "end: {} lamports, {voters} votes, {} for the first validator", chain.bank.capitalization(), chain.balance(&key("vote", 0))).unwrap();
    }
    out
}
impl Chain {
    fn vote(&mut self, robot: &mut Robot) -> usize {
        let percent = [0, 50, 100, 100][robot.chance.below(4) as usize];
        if self.slot() == 0 { 0 } else { self.footer(&mut robot.chance, percent) }
    }
}
