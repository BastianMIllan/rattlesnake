// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! Makes the blocks of one trading day on Solana: one signed swap for every trade that all Nasdaq-listed stocks had on Monday, 28 December 2026. That was
//! 44,018,916 trades in 5,785 issues (nasdaqtrader.com). Every issue gets a coin here, with a pool and with traders of its own.
//!
//! Nobody has recorded what such blocks do, so stock Agave has to say it once: its bank hashes are put into the finished window. What every account has to
//! hold in the end is worked out here, from the formula of the swap and the fees alone, and written to books.txt. No engine and no code of Solana has a part
//! in that, so it is a second answer beside the bank hashes.

mod blocks;
mod fill;
mod frame;
mod levels;
mod market;
mod pack;
mod state;
mod window;

use {
    crate::{
        market::{Market, Names, RENT_COINS},
        window::{RECEIPT, now, to58},
    },
    serde_json::{Value, json},
    std::{
        fs::{self, File},
        io::{BufWriter, Write},
        os::unix::fs::symlink,
        path::Path,
        process::exit,
    },
};

const HELP: &str = "nasdaqday make RECORDED TO [options]     writes the window TO; its blocks take the places of the blocks of the window RECORDED
  --swap=FILE        the program of the swap, research/swap/swap.so
  --swaps=N          so many swaps (44018916)
  --after=N          the day has had N swaps before the first block, so this makes a piece from the middle or the end of it (0)
  --per-block=N      so many in a block; only the last one has fewer (17500)
  --coins=N          so many coins, each with a pool (5785)
  --wallets=N        so many traders for each coin, each with a wallet and a purse (4)
  --law=S            coin number i is traded as often as 1 / i^S says (0.85)
  --seed=N           another number gives another day (1)
  --plain            every block stands on its own, without the dictionary blocks.dict: the day has 5.6 GB then instead of 3.7
  --zstd=SETTINGS    how the blocks are packed (1:window=23:hash=20:target=4), see src/pack.rs
  --forge=N          for a test: swap N (from 0) has a wrong signature, and all hashes fit it
  --nowhere          the blocks are not kept: only to see how long it takes and how big it gets
  --threads=N        threads (all processors)
  --quiet=FILE       shares this lock while it works, and lets it go for a moment twice a second or so
nasdaqday books FILE [options]           only works out the books of that day, without making its blocks: the same file as TO/books.txt
nasdaqday fill TO RECORD                 puts the bank hashes of stock Agave into it: replay-hour TO --engine=agave --record=RECORD has written them, with
                                         --banks-only or with the receipts
nasdaqday frame RECORDED TO [--blocks=N]  what `make` needs of the recorded hour, for N blocks (2516): ../frame.tar.xz was made with that
nasdaqday levels TO [--blocks=N] SETTINGS ...   packs some of its blocks with other settings of zstd: size and speed";

/// The trades of all Nasdaq-listed stocks on that day.
const SWAPS: usize = 44_018_916;

struct Options(Vec<String>);

impl Options {
    fn text(&self, name: &str) -> Option<&str> {
        self.0.iter().filter_map(|a| a.strip_prefix("--")?.split_once('=')).rfind(|(n, _)| *n == name).map(|(_, v)| v)
    }
    fn has(&self, name: &str) -> bool {
        self.0.iter().any(|a| a.strip_prefix("--") == Some(name))
    }
    fn get<T: std::str::FromStr>(&self, name: &str, default: T) -> T {
        self.text(name).map_or(default, |v| v.replace(['_', ','], "").parse().unwrap_or_else(|_| panic!("--{name}={v} is not a number")))
    }
}

fn main() {
    let (options, words): (Vec<String>, Vec<String>) = std::env::args().skip(1).partition(|a| a.starts_with("--"));
    for o in &options {
        let (name, value) = o.split_once('=').map_or((&o[..], ""), |(n, _)| (n, "="));
        if !HELP.contains(&format!("{name}{value}")) {
            eprintln!("no option {o}\n{HELP}");
            exit(2);
        }
    }
    let options = Options(options);
    rayon::ThreadPoolBuilder::new().num_threads(options.get("threads", 0)).build_global().unwrap();
    match words.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["make", from, to] => make(from.as_ref(), to.as_ref(), &options),
        ["books", file] => {
            let (names, mut market) = morning(&options);
            (0..options.get("swaps", SWAPS)).for_each(|_| drop(market.swap()));
            books(file.as_ref(), &names, &market);
            tell(&market);
        }
        ["fill", to, record] => fill::fill(to.as_ref(), record.as_ref()),
        ["frame", from, to] => frame::write(from.as_ref(), to.as_ref(), options.get("blocks", SWAPS.div_ceil(17_500))),
        ["levels", to, ..] => levels::try_all(to.as_ref(), options.get("blocks", 32), &words[2..]),
        _ => {
            eprintln!("{HELP}");
            exit(2);
        }
    }
}

/// The market before the first block.
fn morning(o: &Options) -> (Names, Market) {
    let (coins, wallets) = (o.get("coins", 5_785), o.get("wallets", 4));
    let mut market = Market::new(coins, wallets, o.get("law", 0.85), o.get("seed", 1));
    market.pass(o.get("after", 0));
    (Names::new(coins, wallets), market)
}

fn make(from: &Path, to: &Path, o: &Options) {
    let begin = now();
    let code = fs::read(o.text("swap").expect("--swap=FILE, the program of the swap")).expect("--swap");
    let _ = fs::remove_dir_all(to);
    fs::create_dir_all(to).unwrap();
    symlink(fs::canonicalize(from.join("parent")).expect("parent"), to.join("parent")).unwrap();

    let (names, mut market) = morning(o);
    let wallets = names.signers.len() / names.coins.len();
    let accounts = state::write(from, to, &names, &market, &code);
    let sums = |m: &Market| {
        let lamports: u64 = m.pools.iter().map(market::Pool::lamports).chain(m.traders.iter().map(|t| t.sol)).sum();
        let coins = |i: usize| m.pools[i].coins + m.traders[i * wallets..(i + 1) * wallets].iter().map(|t| t.coins).sum::<u64>();
        (lamports, (0..m.pools.len()).map(coins).collect::<Vec<_>>())
    };
    let before = sums(&market);
    println!("{:.1} s: the accounts are written", now() - begin);

    let plan = blocks::Plan {
        from,
        to,
        swaps: o.get("swaps", SWAPS),
        per_block: o.get("per-block", 17_500),
        settings: o.text("zstd").unwrap_or("1:window=23:hash=20:target=4"),
        dictionary: !o.has("plain"),
        keep: !o.has("nowhere"),
        forge: o.text("forge").map(|_| o.get("forge", 0)),
        quiet: o.text("quiet").map(|f| File::open(f).expect("--quiet")),
    };
    let counts = blocks::write(&plan, &names, &mut market);
    // the replay that records looks only at the length of this file, so it can be one big hole
    File::create(to.join("receipts.bin")).unwrap().set_len((counts.swaps * RECEIPT) as u64).unwrap();
    // no coin is lost and none is new, and of the SOL only the fees are gone
    let after = sums(&market);
    assert_eq!((before.0 - counts.swaps as u64 * market::FEE, before.1), after);
    books(&to.join("books.txt"), &names, &market);
    about(from, to, &counts, &market, accounts);

    println!("{} blocks in {} slots with {} swaps; the most purchases in a block: {}", counts.blocks, counts.slots, counts.swaps, counts.purchases);
    tell(&market);
    println!(
        "{:.0} MB, unpacked {:.0} MB: {:.1} and {:.1} bytes for a swap. {:.1} s",
        counts.packed as f64 / 1e6, counts.unpacked as f64 / 1e6, counts.packed as f64 / counts.swaps as f64, counts.unpacked as f64 / counts.swaps as f64, now() - begin,
    );
}

/// Some numbers of the day.
fn tell(market: &Market) {
    let n = market.pools.len();
    println!("{} purchases and {} sales of {n} coins by {} traders", market.buys, market.sells, market.traders.len());
    let list: Vec<String> = [1, 10, 100, 1_000, n].iter().filter(|i| **i <= n).map(|i| format!("number {i}: {}", market.trades[i - 1])).collect();
    println!("trades of a coin: {}; without any: {}", list.join(", "), market.trades.iter().filter(|t| **t == 0).count());
    let range = |what: &str, list: Vec<u64>, unit: f64| format!("{what} {:.3} to {:.3}", *list.iter().min().unwrap() as f64 / unit, *list.iter().max().unwrap() as f64 / unit);
    let (sol, million) = (1e9, 1e12);
    println!(
        "in the end: {}, {}, {}, {}",
        range("SOL in a pool", market.pools.iter().map(|p| p.sol).collect(), sol),
        range("million coins in a pool", market.pools.iter().map(|p| p.coins).collect(), million),
        range("SOL of a trader", market.traders.iter().map(|t| t.sol).collect(), sol),
        range("million coins of a trader", market.traders.iter().map(|t| t.coins).collect(), million),
    );
}

/// What every account of the market has to hold after the last block.
fn books(file: &Path, names: &Names, market: &Market) {
    let mut out = BufWriter::new(File::create(file).unwrap());
    let wallets = names.signers.len() / names.coins.len();
    writeln!(out, "# what the accounts of the day have to hold after its last block, worked out from the formula of the swap and the fees alone").unwrap();
    writeln!(out, "# pool ADDRESS LAMPORTS and in its data: SOL and COINS that make the price, the fees that wait for PROJECT and CREATOR").unwrap();
    writeln!(out, "# vault, purse ADDRESS LAMPORTS COINS; wallet ADDRESS LAMPORTS").unwrap();
    for (i, (coin, p)) in names.coins.iter().zip(&market.pools).enumerate() {
        writeln!(out, "pool {} {} {} {} {} {}", to58(&coin.pool), p.lamports(), p.sol, p.coins, p.project, p.creator).unwrap();
        writeln!(out, "vault {} {RENT_COINS} {}", to58(&coin.vault), p.coins).unwrap();
        for (signer, trader) in names.signers[i * wallets..].iter().zip(&market.traders[i * wallets..(i + 1) * wallets]) {
            writeln!(out, "wallet {} {}", to58(&signer.wallet), trader.sol).unwrap();
            writeln!(out, "purse {} {RENT_COINS} {}", to58(&signer.purse), trader.coins).unwrap();
        }
    }
    out.flush().unwrap();
}

/// window.json: what the replay asks for (epoch, shred version) and where the blocks come from.
fn about(from: &Path, to: &Path, counts: &blocks::Counts, market: &Market, accounts: Value) {
    let old: Value = serde_json::from_slice(&fs::read(from.join("window.json")).expect("window.json")).unwrap();
    let new = json!({
        "format": old["format"], "parent": old["parent"], "shred_version": old["shred_version"], "epoch": old["epoch"],
        "slots": counts.slots, "produced": counts.blocks, "skipped": counts.slots - counts.blocks,
        "totals": {"transactions": counts.swaps, "failed": 0, "signatures": counts.swaps, "entries": counts.entries, "bytes_of_blocks": counts.unpacked,
            "purchases": market.buys, "sales": market.sells},
        "accounts": accounts,
        "sources": {"blocks": "made up: slots, headers, footers and ticks of recorded blocks, and signed swaps in them",
            "accounts": "votes, clock, features and leaders as recorded; everything of the market is made up",
            "bank hashes": "stock Agave", "books.txt": "the formula of the swap and the fees, without any engine"},
    });
    fs::write(to.join("window.json"), serde_json::to_string_pretty(&new).unwrap()).unwrap();
}
