//! `record before`: chains without the feature. `tests/before.txt` was written by this program with the engine as it was before the change (commit
//! 64d32cc), and that engine is all it needs. `record after`: chains with the feature, for `tests/ways.rs`.

use stakes_tests::before::record;

fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("before") => print!("{}", record(false, 0..24)),
        Some("after") => print!("{}", record(true, 0..24)),
        _ => panic!("before or after?"),
    }
    // whether RSX_VOTES did anything
    eprintln!("{:?}", solana_runtime::bank::known_votes::counts());
}
