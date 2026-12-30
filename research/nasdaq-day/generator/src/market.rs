// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! The market: the coins with their pools, the traders, who trades what, and the formula of the swap (research/swap). This is all that is needed to
//! say what every account holds in the end.

use {
    crate::window::{Key, sha},
    ed25519_dalek::{SigningKey, VerifyingKey, hazmat::ExpandedSecretKey},
    rayon::prelude::*,
};

/// What every signature costs.
pub const FEE: u64 = 5_000;
/// What a purse and a vault need to exist (165 bytes), and the pool's own account (256 bytes).
pub const RENT_COINS: u64 = rent(165);
pub const RENT_POOL: u64 = rent(256);

pub const fn rent(bytes: u64) -> u64 {
    (128 + bytes) * 6_960
}

/// The numbers of a pool: the SOL and the coins that make the price, the two fees that wait in it, and what was left over from rounding.
#[derive(Clone)]
pub struct Pool {
    pub sol: u64,
    pub coins: u64,
    pub project: u64,
    pub creator: u64,
    pub rest: u64,
}

/// What a trader holds: lamports in the wallet, coins in the purse.
#[derive(Clone)]
pub struct Trader {
    pub sol: u64,
    pub coins: u64,
}

pub struct Swap {
    pub trader: u32,
    pub buy: bool,
    /// lamports for a purchase, coins for a sale
    pub paid: u64,
    /// The least that the trader accepts. It is exactly what the formula gives, so a swap that would pay less fails.
    pub least: u64,
    /// for a test: the signature is wrong
    pub forged: bool,
}

impl Pool {
    /// The formula of the swap, as its program has it: X * Y, always rounded in favour of the pool; fees of 0.20 % for the pool and 0.05 % each for the
    /// project and the creator, rounded up. Says what comes out.
    fn trade(&mut self, buy: bool, paid: u64) -> u64 {
        let (sol, coins, paid) = (u128::from(self.sol), u128::from(self.coins), u128::from(paid));
        let fees = |amount: u128| [20, 5, 5].map(|f| (amount * f).div_ceil(10_000));
        let (out, f);
        if buy {
            // the program finds what was paid as "more than the books say", so what an earlier rounding left over counts, too
            let paid = paid + u128::from(self.rest);
            let mut net = paid * 10_000 / 10_030;
            f = fees(net);
            net = net.min(paid - f.iter().sum::<u128>());
            out = coins * net / (sol + net);
            self.sol = (sol + net + f[0]) as u64;
            self.coins = (coins - out) as u64;
            self.rest = (paid - net - f.iter().sum::<u128>()) as u64;
        } else {
            let all = sol * paid / (coins + paid);
            f = fees(all);
            out = all - f.iter().sum::<u128>();
            self.sol = (sol - all + f[0]) as u64;
            self.coins = (coins + paid) as u64;
        }
        self.project += f[1] as u64;
        self.creator += f[2] as u64;
        out as u64
    }
    pub fn lamports(&self) -> u64 {
        RENT_POOL + self.sol + self.project + self.creator + self.rest
    }
}

/// Numbers that look random and are the same every time (xorshift64*).
pub struct Random(u64);

impl Random {
    pub fn new(seed: u64) -> Self {
        Self(0x9E37_79B9_7F4A_7C15 ^ seed.wrapping_mul(0xD134_2543_DE82_EF95))
    }
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    pub fn below(&mut self, n: u64) -> u64 {
        ((u128::from(self.next()) * u128::from(n)) >> 64) as u64
    }
}

/// How often a coin is traded: number i (from 1) has the weight 1 / i^s, as whole numbers added up.
pub struct Law(Vec<u64>);

impl Law {
    pub fn new(coins: usize, s: f64) -> Self {
        let weight = |i: usize| ((1u64 << 40) as f64 * (i as f64).powf(-s)).round() as u64;
        Self((1..=coins).scan(0, |sum, i| { *sum += weight(i); Some(*sum) }).collect())
    }
    fn pick(&self, random: &mut Random) -> usize {
        let point = random.below(self.0[self.0.len() - 1]);
        self.0.partition_point(|sum| *sum <= point)
    }
}

pub struct Market {
    pub pools: Vec<Pool>,
    pub traders: Vec<Trader>,
    pub trades: Vec<u32>,
    pub buys: u64,
    pub sells: u64,
    law: Law,
    random: Random,
}

/// A trader without this many of the coin's smallest units buys, and one without this many lamports sells.
const FEW: u64 = 1_000_000_000;

impl Market {
    /// Every pool begins with 85 SOL and 200 million coins (they have 6 decimals), every trader with 10,000 SOL and 1 million coins.
    pub fn new(coins: usize, wallets: usize, s: f64, seed: u64) -> Self {
        Self {
            pools: vec![Pool { sol: 85_000_000_000, coins: 200_000_000_000_000, project: 0, creator: 0, rest: 0 }; coins],
            traders: vec![Trader { sol: 10_000_000_000_000, coins: 1_000_000_000_000 }; coins * wallets],
            trades: vec![0; coins],
            buys: 0,
            sells: 0,
            law: Law::new(coins, s),
            random: Random::new(seed),
        }
    }
    /// Lets `n` swaps pass that no block has. The counters begin after them.
    pub fn pass(&mut self, n: usize) {
        (0..n).for_each(|_| drop(self.swap()));
        self.trades.fill(0);
        (self.buys, self.sells) = (0, 0);
    }
    /// The next swap: a coin by the law, one of its traders, and heads or tails for buying (0.001 to 0.201 SOL) or selling (1 to 3 % of the purse).
    pub fn swap(&mut self) -> Swap {
        let coin = self.law.pick(&mut self.random);
        let wallets = self.traders.len() / self.pools.len();
        let number = coin * wallets + self.random.below(wallets as u64) as usize;
        let (pool, trader) = (&mut self.pools[coin], &mut self.traders[number]);
        let heads = self.random.below(2) == 0;
        let buy = trader.coins < FEW || trader.sol >= FEW && heads;
        let paid = if buy { 1_000_000 + self.random.below(200_000_000) } else { trader.coins / 100 + self.random.below(trader.coins / 50) };
        let had = pool.lamports();
        let out = pool.trade(buy, paid);
        assert!(out > 0, "nothing comes out");
        if buy {
            trader.sol = trader.sol.checked_sub(paid + FEE).expect("a trader without money");
            trader.coins += out;
            assert_eq!(pool.lamports(), had + paid);
        } else {
            trader.sol = (trader.sol + out).checked_sub(FEE).expect("a trader without money");
            trader.coins -= paid;
            assert_eq!(pool.lamports(), had - out);
        }
        self.trades[coin] += 1;
        *(if buy { &mut self.buys } else { &mut self.sells }) += 1;
        Swap { trader: number as u32, buy, paid, least: out, forged: false }
    }
}

/// The addresses of a coin.
pub struct Coin {
    pub pool: Key,
    pub vault: Key,
    pub mint: Key,
    pub shares: Key,
}

/// The addresses of a trader, and the key that signs.
pub struct Signer {
    pub wallet: Key,
    pub purse: Key,
    pub public: VerifyingKey,
    pub secret: ExpandedSecretKey,
}

pub struct Names {
    pub coins: Vec<Coin>,
    pub signers: Vec<Signer>,
}

/// All addresses and all keys are made from a text and two numbers. They are for this test only: whoever reads this file has them.
fn name(kind: &str, coin: usize, trader: usize) -> Key {
    sha(&[b"rattlesnake swaps ", kind.as_bytes(), &(coin as u64).to_le_bytes(), &(trader as u64).to_le_bytes()])
}

impl Names {
    pub fn new(coins: usize, wallets: usize) -> Self {
        let coin = |i| Coin { pool: name("pool", i, 0), vault: name("vault", i, 0), mint: name("coin", i, 0), shares: name("shares", i, 0) };
        let signer = |n: usize| {
            let (i, j) = (n / wallets, n % wallets);
            let key = SigningKey::from_bytes(&name("person", i, j));
            let public = key.verifying_key();
            Signer { wallet: public.to_bytes(), purse: name("purse", i, j), public, secret: ExpandedSecretKey::from(key.as_bytes()) }
        };
        Self { coins: (0..coins).map(coin).collect(), signers: (0..coins * wallets).into_par_iter().map(signer).collect() }
    }
    /// The coin that this trader trades.
    pub fn coin_of(&self, trader: u32) -> &Coin {
        &self.coins[trader as usize / (self.signers.len() / self.coins.len())]
    }
}

/// The address of the program's data, for state.rs.
pub fn code() -> Key {
    name("the code", 0, 0)
}
