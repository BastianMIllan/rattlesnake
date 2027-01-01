//! Tests of SIMD-0676, on-chain epoch stakes: whole chains over many epochs.
//!
//! - `text`: the proposal a second time, written from its tables and sentences
//! - `chain`: banks from the genesis on, snapshots of them, and steps by chance. The start of every epoch is compared with `text`.
//! - `votes`: footers with real certificates, so the vote accounts change in every block as on a real chain
//! - `before`: chains by chance that are written down slot by slot, for the comparison with the engine before the change
//!
//! The engine has several ways to run a transaction. STAKES_WAY=flat takes its own one (one table of accounts for the bank, compared with the
//! bank before every use), everything else is Agave's path. What the engine remembers of vote accounts is switched on by RSX_FOOTER=1 and
//! RSX_VOTES (see `bank/known_votes.rs`; 63 is everything that needs no other threads, with a comparison with the usual way).
//! `tests/ways.rs` runs its chains in all of these ways by itself. All other tests run in the way that the variables name:
//! `RSX_FOOTER=1 RSX_VOTES=63 cargo test --locked --test epochs -- --test-threads 1`. One thread, because a counter in `bank/account_sums.rs` can
//! be below zero for a moment when several chains have the same account, and this crate compiles the runtime with overflow checks.

pub mod before;
pub mod chain;
pub mod text;
pub mod votes;

use std::sync::Once;

pub fn way() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        rsflat::set(match std::env::var("STAKES_WAY").as_deref() {
            Err(_) | Ok("stock") => 0,
            Ok("flat") => rsflat::TABLE | rsflat::CONTEXT | rsflat::COMMIT | rsflat::INHERIT | rsflat::KEYS | rsflat::STATUS | rsflat::SHADOW,
            Ok(x) => panic!("STAKES_WAY={x}"),
        });
    });
}

/// Numbers by chance, the same ones every time
pub struct Chance(u64);
impl Chance {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0x1234_5678_9ABC_DEF1)
    }
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let x = (self.0 ^ self.0 >> 30).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        let x = (x ^ x >> 27).wrapping_mul(0x94D0_49BB_1331_11EB);
        x ^ x >> 31
    }
    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}
