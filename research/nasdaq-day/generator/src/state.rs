// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! The accounts before the first block: what every block of the chain needs (votes, clock, features, the leaders), as it was in the recording; and the
//! accounts of the market: the program of the swap, and for every coin a pool, a vault, the coin itself, and a wallet and a purse for each trader.

use {
    crate::{
        market::{Market, Names, RENT_COINS, RENT_POOL, code, rent},
        window::{ACCOUNT, Key, from58, put32, put64, u32_at, u64_at},
    },
    std::{
        collections::HashSet,
        fs::{self, File},
        io::{BufWriter, Write},
        os::unix::fs::FileExt,
        path::Path,
    },
};

pub const PROGRAM: &str = "HqNpftoR7UBzCEm4tt6uiXfE8FjkzqgbZAZdPpmkDTKd";
/// The owner of all vaults: an address that only the program of the swap can sign for, with this bump.
pub const AUTHORITY: &str = "45pPzQ6HnoSQCZeEJpkasX9ELYFh8cb327xpzNBLtfpe";
const BUMP: u8 = 254;
pub const TOKEN: &str = "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA";
/// The code of the token program lies in an account of its own.
const TOKEN_CODE: &str = "3gvYRKWyXRR9xKWe1ZjPhLY5ZJRN7KDB4rFZFGoJfFk2";
const LOADER: &str = "BPFLoaderUpgradeab1e11111111111111111111111";

/// Why an account is on the list of the recording (accounts.idx, at 94): 8 a fixed account of the chain, 16 a feature, 32 a vote account, 64 credited at the
/// end of a block. The others are there because a recorded transaction names them, and no recorded transaction is left.
const NEEDED: u8 = 8 | 16 | 32 | 64;

/// `row`: of accounts.idx
pub fn is_needed(row: &[u8]) -> bool {
    row[94] & NEEDED != 0 || [TOKEN, TOKEN_CODE].iter().any(|k| from58(k)[..] == row[..32])
}

struct Account {
    row: [u8; ACCOUNT],
    data: Vec<u8>,
}

fn account(address: Key, owner: Key, lamports: u64, executable: bool, data: Vec<u8>) -> Account {
    let mut row = [0; ACCOUNT];
    row[..32].copy_from_slice(&address);
    row[32..64].copy_from_slice(&owner);
    put64(&mut row, 64, lamports);
    put64(&mut row, 72, u64::MAX);
    put32(&mut row, 88, data.len());
    row[92] = executable.into();
    row[93] = 1;
    Account { row, data }
}

/// An account of the token program: which coin, whose, how many.
fn holds(mint: &Key, owner: &Key, amount: u64) -> Vec<u8> {
    let mut d = vec![0; 165];
    d[..32].copy_from_slice(mint);
    d[32..64].copy_from_slice(owner);
    put64(&mut d, 64, amount);
    d[108] = 1;
    d
}

/// What has to be there for the market. `code_of_swap`: research/swap/swap.so.
fn market(names: &Names, market: &Market, code_of_swap: &[u8]) -> Vec<Account> {
    let [program, authority, token, loader] = [PROGRAM, AUTHORITY, TOKEN, LOADER].map(from58);
    let system = [0; 32];
    let mut program_data = vec![0; 45]; // u32 3, u64 slot, and no key that could change the program
    program_data[0] = 3;
    program_data[4] = 1;
    program_data.extend(code_of_swap);
    let mut list = vec![
        account(program, loader, rent(36), true, [&[2, 0, 0, 0], &code()[..]].concat()),
        account(code(), loader, rent(program_data.len() as u64), false, program_data),
        account(authority, system, 1_000_000, false, vec![]),
    ];
    let wallets = names.signers.len() / names.coins.len();
    for (i, (coin, pool)) in names.coins.iter().zip(&market.pools).enumerate() {
        let of_coin = i * wallets..(i + 1) * wallets;
        let mut d = vec![0; 256];
        d[..8].copy_from_slice(b"rattswap");
        // SOL, coins, the two fees that wait; shares, what the account itself needs; the three fees; decimals
        for (at, v) in [(8, pool.sol), (16, pool.coins), (24, pool.project), (32, pool.creator)] {
            put64(&mut d, at, v);
        }
        for (at, v) in [(40, 1_000_000_000), (48, RENT_POOL), (160, 20), (168, 5), (176, 5), (184, 6)] {
            put64(&mut d, at, v);
        }
        d[64..96].copy_from_slice(&coin.vault);
        d[96..128].copy_from_slice(&coin.mint);
        d[128..160].copy_from_slice(&names.signers[of_coin.start].wallet); // who gets the creator's fee
        d[192..201].copy_from_slice(b"authority");
        d[201] = BUMP;
        d[208..240].copy_from_slice(&coin.shares);
        list.push(account(coin.pool, program, pool.lamports(), false, d));
        let mut vault = holds(&coin.mint, &authority, pool.coins);
        vault[129] = 1; // nobody else may close it
        vault[133..165].copy_from_slice(&authority);
        list.push(account(coin.vault, token, RENT_COINS, false, vault));
        let mut mint = vec![0; 82]; // nobody can print or freeze this coin
        put64(&mut mint, 36, 1_000_000_000_000_000);
        mint[44] = 6;
        mint[45] = 1;
        list.push(account(coin.mint, token, rent(82), false, mint));
        for (signer, trader) in names.signers[of_coin.clone()].iter().zip(&market.traders[of_coin]) {
            list.push(account(signer.wallet, system, trader.sol, false, vec![]));
            list.push(account(signer.purse, token, RENT_COINS, false, holds(&coin.mint, &signer.wallet, trader.coins)));
        }
    }
    list
}

/// Writes accounts.idx and accounts.bin, sorted by address.
pub fn write(from: &Path, to: &Path, names: &Names, numbers: &Market, code_of_swap: &[u8]) -> serde_json::Value {
    let mut list = market(names, numbers, code_of_swap);
    let added = list.len();
    let taken: HashSet<Key> = list.iter().map(|a| a.row[..32].try_into().unwrap()).collect();
    assert_eq!(taken.len(), added, "two accounts with one address");
    let index = fs::read(from.join("accounts.idx")).expect("accounts.idx");
    let old = File::open(from.join("accounts.bin")).expect("accounts.bin");
    for row in index.chunks_exact(ACCOUNT) {
        let address: Key = row[..32].try_into().unwrap();
        if taken.contains(&address) || !is_needed(row) {
            continue;
        }
        let mut data = vec![0; if row[93] == 0 { 0 } else { u32_at(row, 88) }];
        old.read_exact_at(&mut data, u64_at(row, 80)).unwrap();
        list.push(Account { row: row.try_into().unwrap(), data });
    }
    list.sort_by(|a, b| a.row[..32].cmp(&b.row[..32]));
    let mut data = BufWriter::new(File::create(to.join("accounts.bin")).unwrap());
    let mut rows = Vec::with_capacity(list.len() * ACCOUNT);
    let mut at = 0;
    for a in &mut list {
        if a.row[93] != 0 {
            put64(&mut a.row, 80, at);
            data.write_all(&a.data).unwrap();
            let next = (at + a.data.len() as u64).next_multiple_of(8);
            data.write_all(&[0; 8][..(next - at) as usize - a.data.len()]).unwrap();
            at = next;
        }
        rows.extend(a.row);
    }
    data.flush().unwrap();
    fs::write(to.join("accounts.idx"), &rows).unwrap();
    let present = list.iter().filter(|a| a.row[93] != 0).count();
    println!("accounts: {} of the chain and {added} of the market, {:.1} MB", present - added, (at as usize + rows.len()) as f64 / 1e6);
    serde_json::json!({"present": present, "absent": list.len() - present, "bytes": at, "of_the_market": added})
}
