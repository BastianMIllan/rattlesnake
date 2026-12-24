// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! load --rpc=127.0.0.1:P[,127.0.0.1:P ...] --faucet=FILE --seconds=N [--rate=PER-SECOND] [--seed=N] [--deploy=SECONDS] [--read=PER-SECOND] [--out=FILE] [--fang=I] [--mainnet=FILE] [--burst=MS]
//!
//! Work for a test cluster of our own: transfers, tokens of both token programs, memos, new token accounts, lookup tables, nonces, transactions that must fail, and programs that are
//! made at random, deployed, called, replaced and closed while it runs; with --mainnet also transactions of mainnet, whose programs and accounts are in the genesis. Reads and trial runs go to every node, and the trial runs of node I (--fang) are compared with those of another.
//! Every ten seconds one line of JSON with what became of the transactions. All keys come from the seed.

mod rpc;
mod tx;

use {
    base64::{prelude::BASE64_STANDARD, Engine},
    rpc::Rpc,
    serde_json::json,
    solana_keypair::Keypair,
    solana_pubkey::Pubkey,
    solana_signer::Signer,
    std::{
        collections::{BTreeMap, VecDeque},
        io::Write,
        sync::{
            atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
            mpsc, Arc, Mutex, RwLock,
        },
        time::{Duration, Instant},
    },
    tx::*,
};

const USERS: usize = 160;
const SYSTEM: Key = [0; 32];
const TOKEN: &str = "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA";
const TOKEN22: &str = "TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb";
const ATA: &str = "ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL";
const MEMO: [&str; 3] = ["Memo1UhkJRfHyvLMcVucJwxXeuD728EqVDDwQDxFMNo", "MemoSq4gqABAXKb96qnH8TysNcWxMyWCqXgDLGmfcHr", "Memo4c2pN8afCj432Lb7RMVKi9PbQnnW7ewFFaV3oAH"];
const BUDGET: &str = "ComputeBudget111111111111111111111111111111";
const LOADER: &str = "BPFLoaderUpgradeab1e11111111111111111111111";
const TABLES: &str = "AddressLookupTab1e1111111111111111111111111";
const RENT: &str = "SysvarRent111111111111111111111111111111111";
const CLOCK: &str = "SysvarC1ock11111111111111111111111111111111";
const HASHES: &str = "SysvarRecentB1ockHashes11111111111111111111";

const KINDS: [&str; 17] = [
    "transfer", "token", "token22", "memo", "new-account", "table", "nonce", "several", "random-program", "burn-mint", "fail-token", "fail-transfer", "fail-units", "fail-memo", "fail-owner", "close", "mainnet",
];
/// how often each kind comes
const WEIGHTS: [usize; 17] = [18, 24, 9, 5, 5, 5, 2, 6, 14, 3, 3, 2, 2, 1, 1, 2, 5];

struct User {
    pair: Keypair,
    key: Key,
    /// token accounts for the mint of each token program
    tokens: [Key; 2],
    nonce: Keypair,
}
struct Programs {
    /// address, accounts, open
    list: Vec<(Key, Vec<Key>, bool)>,
    versions: u64,
}
/// A transaction of mainnet whose signer is a key of ours (mainnet.py): the message, where its blockhash is, the key, and the last blockhash that it had
struct Template {
    message: Vec<u8>,
    hash_at: usize,
    pair: Keypair,
    last: Mutex<Key>,
}
struct World {
    templates: Vec<Template>,
    users: Vec<User>,
    boss: Keypair,
    mints: [Key; 2],
    table: Option<(Key, Vec<Key>)>,
    hash: RwLock<(Key, u64)>,
    programs: RwLock<Programs>,
    nonces: Mutex<Vec<Option<Key>>>,
    ends: Vec<String>,
    end: AtomicBool,
}
struct Sent {
    signature: String,
    kind: usize,
    time: Instant,
    asked: u32,
}

fn key_of(seed: u64, name: &str, n: u64) -> Keypair {
    let mut secret = [0u8; 32];
    let mut r = Random(name.bytes().fold(seed ^ n.wrapping_mul(0xD6E8_FEB8_6659_FD93), |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01B3)));
    secret.chunks_exact_mut(8).for_each(|c| c.copy_from_slice(&r.next().to_le_bytes()));
    Keypair::new_from_array(secret)
}
fn derived(seeds: &[&[u8]], program: &Key) -> (Key, u8) {
    let (key, bump) = Pubkey::find_program_address(seeds, &Pubkey::new_from_array(*program));
    (key.to_bytes(), bump)
}
fn le(tag: u32, numbers: &[u64]) -> Vec<u8> {
    tag.to_le_bytes().into_iter().chain(numbers.iter().flat_map(|n| n.to_le_bytes())).collect()
}

// ---- instructions
fn transfer(from: Key, to: Key, lamports: u64) -> Ix {
    Ix { program: SYSTEM, metas: vec![ws(from), w(to)], data: le(2, &[lamports]) }
}
fn create(from: Key, new: Key, lamports: u64, space: u64, owner: Key) -> Ix {
    Ix { program: SYSTEM, metas: vec![ws(from), ws(new)], data: [le(0, &[lamports, space]), owner.to_vec()].concat() }
}
fn budget(units: u32, price: u64) -> Vec<Ix> {
    let one = |data: Vec<u8>| Ix { program: id(BUDGET), metas: vec![], data };
    vec![one([vec![2], units.to_le_bytes().to_vec()].concat()), one([vec![3], price.to_le_bytes().to_vec()].concat())]
}
fn token_ix(which: usize, metas: Vec<Meta>, data: Vec<u8>) -> Ix {
    Ix { program: token_program(which), metas, data }
}
fn token_program(which: usize) -> Key {
    id([TOKEN, TOKEN22][which])
}
fn token_transfer(which: usize, from: &User, to: &User, mint: Key, amount: u64, checked: bool) -> Ix {
    if checked {
        token_ix(which, vec![w(from.tokens[which]), r(mint), w(to.tokens[which]), rs(from.key)], [vec![12], amount.to_le_bytes().to_vec(), vec![6]].concat())
    } else {
        token_ix(which, vec![w(from.tokens[which]), w(to.tokens[which]), rs(from.key)], [vec![3], amount.to_le_bytes().to_vec()].concat())
    }
}
fn new_token_account(payer: Key, owner: Key, which: usize, mint: Key, idempotent: bool) -> (Key, Ix) {
    let program = token_program(which);
    let (key, _) = derived(&[&owner, &program, &mint], &id(ATA));
    (key, Ix { program: id(ATA), metas: vec![ws(payer), w(key), r(owner), r(mint), r(SYSTEM), r(program)], data: vec![u8::from(idempotent)] })
}
fn memo(which: usize, signer: Key, text: Vec<u8>) -> Ix {
    Ix { program: id(MEMO[which]), metas: if which == 0 { vec![] } else { vec![rs(signer)] }, data: text }
}

struct Wants {
    ixs: Vec<Ix>,
    keys: Vec<Keypair>,
}

/// Sends these transactions, again and again until each one is on the chain. The errors of those that failed.
fn settle(world: &World, payer: &Keypair, wants: Vec<Wants>) -> Vec<String> {
    let mut rpcs: Vec<Rpc> = world.ends.iter().map(|e| Rpc::new(e)).collect();
    let mut open: Vec<(Wants, Vec<String>)> = wants.into_iter().map(|x| (x, vec![])).collect();
    let (mut errors, mut turn, begin) = (vec![], 0, Instant::now());
    while !open.is_empty() && !world.end.load(Relaxed) {
        let n = rpcs.len();
        let hash = (0..n).find_map(|i| rpcs[(turn + i) % n].blockhash("confirmed").ok());
        turn += 1;
        let Some((hash, _)) = hash else {
            std::thread::sleep(Duration::from_millis(500));
            continue;
        };
        for part in open.chunks_mut(64) {
            let list: Vec<String> = part
                .iter_mut()
                .map(|(x, names)| {
                    let (bytes, name) = transaction(payer, &x.keys.iter().collect::<Vec<_>>(), &x.ixs, &hash, None);
                    names.push(name);
                    BASE64_STANDARD.encode(bytes)
                })
                .collect();
            let _ = rpcs[turn % n].send(&list);
        }
        // a new try with a new hash only when the old one had its time
        for _ in 0..24 {
            std::thread::sleep(Duration::from_millis(400));
            let asked: Vec<String> = open.iter().map(|(_, names)| names.last().unwrap().clone()).collect();
            let mut found = vec![];
            for part in asked.chunks(256) {
                let some = (0..n).find_map(|i| rpcs[(turn + i) % n].statuses(part).ok());
                found.extend(some.unwrap_or_else(|| vec![None; part.len()]));
            }
            let mut i = 0;
            open.retain(|_| {
                let status = &found[i];
                i += 1;
                if let Some((_, Some(e))) = status {
                    errors.push(e.clone());
                }
                status.is_none()
            });
            if open.is_empty() {
                break;
            }
        }
        if begin.elapsed() > Duration::from_secs(600) {
            errors.push(format!("{} not on the chain after ten minutes", open.len()));
            break;
        }
    }
    errors
}

fn setup(world: &mut World, faucet: &Keypair) {
    let f = faucet.pubkey().to_bytes();
    let boss = world.boss.pubkey().to_bytes();
    let mut money: Vec<Ix> = world.users.iter().map(|u| transfer(f, u.key, 200_000_000_000)).collect();
    money.push(transfer(f, boss, 5_000_000_000_000));
    let wants = money.chunks(16).map(|c| Wants { ixs: c.to_vec(), keys: vec![] }).collect();
    let step = |name: &str, errors: Vec<String>| println!("setup {name}: {} errors {}", errors.len(), errors.first().cloned().unwrap_or_default());
    step("money", settle(world, faucet, wants));
    let boss_pair = world.boss.insecure_clone();
    // the mints: 82 bytes, six decimals, the boss makes the tokens
    let mints = (0..2).map(|n| {
        let pair = key_of(world.users[0].key[0] as u64, "mint", n as u64);
        let key = pair.pubkey().to_bytes();
        world.mints[n] = key;
        let init = token_ix(n, vec![w(key)], [vec![20, 6], boss.to_vec(), vec![0]].concat());
        Wants { ixs: vec![create(boss, key, 10_000_000, 82, token_program(n)), init], keys: vec![pair] }
    });
    let mints: Vec<_> = mints.collect();
    step("mints", settle(world, &boss_pair, mints));
    for n in 0..2 {
        let mint = world.mints[n];
        for u in &mut world.users {
            u.tokens[n] = new_token_account(boss, u.key, n, mint, true).0;
        }
        let wants = world.users.chunks(3).map(|c| Wants {
            ixs: [budget(400_000, n as u64 + 1), c.iter().flat_map(|u| {
                let give = token_ix(n, vec![w(mint), w(u.tokens[n]), rs(boss)], [vec![7], 1_000_000_000_000u64.to_le_bytes().to_vec()].concat());
                [new_token_account(boss, u.key, n, mint, true).1, give]
            }).collect()].concat(),
            keys: vec![],
        });
        let wants: Vec<_> = wants.collect();
        step("token accounts", settle(world, &boss_pair, wants));
    }
    // nonces: 80 bytes
    let wants = world.users[..32].iter().map(|u| {
        let n = u.nonce.pubkey().to_bytes();
        let init = Ix { program: SYSTEM, metas: vec![w(n), r(id(HASHES)), r(id(RENT))], data: [le(6, &[]), u.key.to_vec()].concat() };
        Wants { ixs: vec![create(boss, n, 10_000_000, 80, SYSTEM), init], keys: vec![u.nonce.insecure_clone()] }
    });
    let wants: Vec<_> = wants.collect();
    step("nonces", settle(world, &boss_pair, wants));
    // a lookup table with the token accounts of the users
    let mut rpc = Rpc::new(&world.ends[0]);
    let slot = (0..100).find_map(|_| match rpc.call("getSlot", json!([{"commitment": "finalized"}])) {
        Ok(v) => v.as_u64(),
        Err(_) => { std::thread::sleep(Duration::from_millis(300)); None }
    }).expect("a slot");
    let (table, bump) = derived(&[&boss, &slot.to_le_bytes()], &id(TABLES));
    let content: Vec<Key> = world.users[..40].iter().flat_map(|u| u.tokens).chain(world.mints).collect();
    let make = Ix { program: id(TABLES), metas: vec![w(table), rs(boss), ws(boss), r(SYSTEM)], data: [le(0, &[slot]), vec![bump]].concat() };
    step("table", settle(world, &boss_pair, vec![Wants { ixs: vec![make], keys: vec![] }]));
    for part in content.chunks(20) {
        let more = Ix { program: id(TABLES), metas: vec![w(table), rs(boss), ws(boss), r(SYSTEM)], data: [le(2, &[part.len() as u64]), part.concat()].concat() };
        step("table content", settle(world, &boss_pair, vec![Wants { ixs: vec![more], keys: vec![] }]));
    }
    world.table = Some((table, content));
}

/// A transaction of mainnet with this blockhash. The same one cannot go twice with one hash.
fn mainnet(world: &World, random: &mut Random, hash: &Key) -> Option<(Vec<u8>, String)> {
    for _ in 0..12 {
        let t = &world.templates[random.below(world.templates.len().max(1))];
        let mut last = t.last.lock().unwrap();
        if *last != *hash {
            *last = *hash;
            let mut message = t.message.clone();
            message[t.hash_at..t.hash_at + 32].copy_from_slice(hash);
            let signature = t.pair.sign_message(&message);
            return Some(([&[1], signature.as_ref(), &message].concat(), bs58::encode(signature.as_ref()).into_string()));
        }
    }
    None
}

/// One transaction of this kind
fn make(world: &World, random: &mut Random, kind: usize, hash: &Key) -> (Vec<u8>, String) {
    let n = world.users.len();
    let a = &world.users[random.below(n)];
    let b = &world.users[(random.below(n - 1) + 1 + world.users.iter().position(|u| u.key == a.key).unwrap()) % n];
    let some = random.next();
    let mut extra: Vec<&Keypair> = vec![];
    let fee = |units: u32| budget(units, some % 100_000);
    let coin = |which: usize, amount: u64, checked: bool| token_transfer(which, a, b, world.mints[which], amount, checked);
    let mut own = vec![];
    if KINDS[kind] == "mainnet" && !world.templates.is_empty() && let Some(done) = mainnet(world, random, hash) {
        return done;
    }
    let ixs: Vec<Ix> = match KINDS[kind] {
        "mainnet" => vec![transfer(a.key, b.key, 1 + some % 1_000_000)],
        "transfer" => (0..1 + some % 3).map(|i| transfer(a.key, world.users[random.below(n)].key, 1 + (some >> 8) % 1_000_000 + i)).collect(),
        "token" => [fee(30_000), vec![coin(0, some % 1000, some & 1024 != 0)]].concat(),
        "token22" => [fee(60_000), vec![coin(1, some % 1000, true)]].concat(),
        "memo" => {
            let which = random.below(3);
            let text: String = (0..20 + random.below(200)).map(|_| ['a', 'e', ' ', 'z', 'ü', '1', '€'][random.below(7)]).collect();
            [fee(200_000), vec![memo(which, a.key, text.into_bytes()), transfer(a.key, b.key, 5)]].concat()
        }
        "new-account" | "close" => {
            let owner = key_of(some, "new", some);
            let which = random.below(2);
            let (key, ix) = new_token_account(a.key, owner.pubkey().to_bytes(), which, world.mints[which], random.below(2) == 0);
            let mut list = [fee(300_000), vec![ix]].concat();
            if KINDS[kind] == "close" {
                list.push(token_ix(which, vec![w(key), w(a.key), rs(owner.pubkey().to_bytes())], vec![9]));
                own.push(owner);
            }
            list
        }
        "table" => {
            let (from, to) = (&world.users[random.below(40)], &world.users[random.below(40)]);
            let (table, content) = world.table.as_ref().unwrap();
            let which = random.below(2);
            let ixs = [fee(60_000), vec![token_transfer(which, from, to, world.mints[which], some % 500, true)]].concat();
            return transaction(&from.pair, &[], &ixs, hash, Some((table, content)));
        }
        "nonce" => {
            let i = random.below(32);
            let u = &world.users[i];
            let value = world.nonces.lock().unwrap()[i].take();
            let key = u.nonce.pubkey().to_bytes();
            let advance = Ix { program: SYSTEM, metas: vec![w(key), r(id(HASHES)), rs(u.key)], data: le(4, &[]) };
            // some of these fail behind the nonce: it has to go on all the same
            let amount = if some % 4 == 0 { u64::MAX / 2 } else { some % 1000 };
            return transaction(&u.pair, &[], &[advance, transfer(u.key, b.key, amount)], &value.unwrap_or(*hash), None);
        }
        "several" => [fee(300_000), vec![coin(0, 1, true), memo(1, a.key, some.to_string().into_bytes()), coin(1, 2, true), coin(0, some % 50, false), transfer(a.key, b.key, 1)]].concat(),
        "random-program" => {
            let programs = world.programs.read().unwrap();
            if programs.list.is_empty() {
                vec![transfer(a.key, b.key, 1 + some % 1_000_000)]
            } else {
                // the newest ones more often
                let len = programs.list.len();
                let place = if random.below(3) == 0 { random.below(len) } else { len - 1 - random.below(len.min(6)) };
                let (program, accounts, _) = &programs.list[place];
                let calls = (0..1 + random.below(3)).map(|_| Ix { program: *program, metas: vec![w(accounts[random.below(accounts.len())])], data: random.next().to_le_bytes().to_vec() });
                [fee(1_400_000), calls.collect()].concat()
            }
        }
        "burn-mint" => {
            let which = random.below(2);
            let boss = world.boss.pubkey().to_bytes();
            extra.push(&world.boss);
            let mint = world.mints[which];
            let amount = (some % 100_000).to_le_bytes().to_vec();
            [fee(60_000), vec![
                token_ix(which, vec![w(mint), w(a.tokens[which]), rs(boss)], [vec![7], amount.clone()].concat()),
                token_ix(which, vec![w(a.tokens[which]), w(mint), rs(a.key)], [vec![8], amount].concat()),
            ]].concat()
        }
        "fail-token" => [fee(60_000), vec![coin(random.below(2), u64::MAX / 3 + some % 1000, some & 1024 != 0)]].concat(),
        "fail-transfer" => vec![transfer(a.key, b.key, 5 + some % 1000), transfer(a.key, b.key, 1 << 60 | some % 1000)],
        "fail-units" => {
            let units = 200 + (some % 9000) as u32;
            [budget(units, some % 1000), vec![coin(0, 3, true), memo(1, a.key, vec![b'x'; 150]), coin(1, 3, true)]].concat()
        }
        "fail-memo" => [fee(100_000), vec![memo(1 + random.below(2), a.key, vec![b'a', b'b', 0xff, 0xfe, some as u8])]].concat(),
        "fail-owner" => {
            let mut ix = coin(random.below(2), 1 + some % 100, true);
            ix.metas[0] = w(b.tokens[usize::from(ix.program == id(TOKEN22))]);
            [fee(60_000), vec![ix]].concat()
        }
        _ => unreachable!(),
    };
    extra.extend(own.iter());
    transaction(&a.pair, &extra, &ixs, hash, None)
}

/// Deploys, replaces and closes programs, all the time.
fn deployer(world: &World, seed: u64, pause: Duration, say: &Mutex<std::fs::File>) {
    let mut random = Random(seed ^ 0xDE9107);
    let boss = world.boss.pubkey().to_bytes();
    let loader = id(LOADER);
    let mut pairs: Vec<Keypair> = vec![];
    for round in 0u64.. {
        if world.end.load(Relaxed) {
            return;
        }
        let began = Instant::now();
        let size = match round % 7 { 6 => 1500 + random.below(2500), n => 20 + 40 * n as usize + random.below(100) };
        let turns = if size > 1000 { 1 + random.below(20) } else { 1 + random.below(1500) } as i32;
        let elf = random_program(&mut random, size, turns);
        // a buffer: 37 bytes and the file
        let buffer = key_of(seed, "buffer", round);
        let bkey = buffer.pubkey().to_bytes();
        let space = 37 + elf.len() as u64;
        let init = Ix { program: loader, metas: vec![w(bkey), r(boss)], data: le(0, &[]) };
        let rent = |bytes: u64| (bytes + 128) * 6960;
        let mut errors = settle(world, &world.boss, vec![Wants { ixs: vec![create(boss, bkey, rent(space), space, loader), init], keys: vec![buffer.insecure_clone()] }]);
        let writes = elf.chunks(900).enumerate().map(|(i, c)| Wants {
            ixs: vec![Ix { program: loader, metas: vec![w(bkey), rs(boss)], data: [le(1, &[]), (i as u32 * 900).to_le_bytes().to_vec(), (c.len() as u64).to_le_bytes().to_vec(), c.to_vec()].concat() }],
            keys: vec![],
        });
        errors.extend(settle(world, &world.boss, writes.collect()));
        // two of three rounds replace the code of a program that is there
        let what;
        if pairs.len() >= 3 && round % 3 != 0 {
            let place = pairs.len() - 1 - random.below(3);
            let key = pairs[place].pubkey().to_bytes();
            let (data, _) = derived(&[&key], &loader);
            let ix = Ix { program: loader, metas: vec![w(data), w(key), w(bkey), w(boss), r(id(RENT)), r(id(CLOCK)), rs(boss)], data: le(3, &[]) };
            errors.extend(settle(world, &world.boss, vec![Wants { ixs: vec![ix], keys: vec![] }]));
            what = format!("replaced {}", text(&key));
        } else {
            let pair = key_of(seed, "program", round);
            let key = pair.pubkey().to_bytes();
            let (data, _) = derived(&[&key], &loader);
            let ix = Ix { program: loader, metas: vec![ws(boss), w(data), w(key), w(bkey), r(id(RENT)), r(id(CLOCK)), r(SYSTEM), rs(boss)], data: le(2, &[40_000]) };
            errors.extend(settle(world, &world.boss, vec![Wants { ixs: vec![create(boss, key, rent(36), 36, loader), ix], keys: vec![pair.insecure_clone()] }]));
            // its accounts
            let accounts: Vec<Keypair> = (0..6).map(|i| key_of(seed, "state", round << 8 | i)).collect();
            let ixs = accounts.iter().map(|a| create(boss, a.pubkey().to_bytes(), rent(64), 64, key)).collect::<Vec<_>>();
            errors.extend(settle(world, &world.boss, ixs.chunks(6).map(|c| Wants { ixs: c.to_vec(), keys: accounts.iter().map(|a| a.insecure_clone()).collect() }).collect()));
            world.programs.write().unwrap().list.push((key, accounts.iter().map(|a| a.pubkey().to_bytes()).collect(), true));
            pairs.push(pair);
            what = format!("deployed {}", text(&key));
            // and an old one is closed; calls of it go on and fail
            if pairs.len() % 5 == 0 {
                let place = pairs.len() - 5;
                let key = pairs[place].pubkey().to_bytes();
                let (data, _) = derived(&[&key], &loader);
                let ix = Ix { program: loader, metas: vec![w(data), w(boss), rs(boss), w(key)], data: le(5, &[]) };
                errors.extend(settle(world, &world.boss, vec![Wants { ixs: vec![ix], keys: vec![] }]));
                world.programs.write().unwrap().list[place].2 = false;
            }
        }
        world.programs.write().unwrap().versions += 1;
        let _ = writeln!(say.lock().unwrap(), "{}", json!({"deploy": round, "what": what, "bytes": elf.len(), "size": size, "turns": turns, "errors": errors, "seconds": began.elapsed().as_secs_f32()}));
        while began.elapsed() < pause && !world.end.load(Relaxed) {
            std::thread::sleep(Duration::from_millis(200));
        }
    }
}

/// Reads and trial runs at every node. The trial runs of memos do not depend on the state of a bank, so two nodes have to say the same.
fn reader(world: &World, seed: u64, per_second: f64, fang: usize, counts: &[AtomicU64; 10]) {
    let mut random = Random(seed ^ 0x4EAD);
    let mut rpcs: Vec<Rpc> = world.ends.iter().map(|e| Rpc::new(e)).collect();
    let pause = Duration::from_secs_f64(1.0 / per_second.max(0.01));
    for turn in 0u64.. {
        if world.end.load(Relaxed) {
            return;
        }
        std::thread::sleep(pause);
        let hash = world.hash.read().unwrap().0;
        let i = random.below(rpcs.len());
        let run = |rpc: &mut Rpc, bytes: &[u8], which: &str| rpc.call("simulateTransaction", json!([BASE64_STANDARD.encode(bytes), {"encoding": "base64", "sigVerify": turn % 2 == 0, "commitment": which}]));
        let good = match turn % 8 {
            0 => {
                let list: Vec<String> = (0..60).map(|_| text(&world.users[random.below(world.users.len())].tokens[0])).collect();
                rpcs[i].call("getMultipleAccounts", json!([list, {"encoding": "base64", "commitment": "processed"}])).is_ok()
            }
            1 if turn % 80 == 1 => rpcs[i].call("getProgramAccounts", json!([TOKEN, {"encoding": "base64", "commitment": "processed", "dataSlice": {"offset": 64, "length": 8}, "filters": [{"dataSize": 165}]}])).is_ok(),
            1 => rpcs[i].call("getTokenAccountBalance", json!([text(&world.users[0].tokens[1]), {"commitment": "processed"}])).is_ok(),
            2 | 3 if fang < rpcs.len() && rpcs.len() > 1 => {
                // the same transaction, only tried, on the same finished block of Fang's node and of another one
                let kind = random.below(KINDS.len() - 1);
                let (bytes, _) = make(world, &mut random, if kind == 6 { 3 } else { kind }, &hash);
                let other = (fang + 1 + random.below(rpcs.len() - 1)) % rpcs.len();
                match (run(&mut rpcs[fang], &bytes, "confirmed"), run(&mut rpcs[other], &bytes, "confirmed")) {
                    (Ok(x), Ok(y)) => {
                        let same_block = x["context"]["slot"] == y["context"]["slot"];
                        let (x, y) = (&x["value"], &y["value"]);
                        if same_block {
                            let same = ["err", "logs", "unitsConsumed", "returnData"].iter().all(|f| x[f] == y[f]);
                            counts[if same { 2 } else { 3 }].fetch_add(1, Relaxed);
                            if !same {
                                eprintln!("TRIAL RUNS DIFFER: {x} {y}");
                            }
                        }
                        true
                    }
                    _ => false,
                }
            }
            4 | 5 if fang < rpcs.len() && rpcs.len() > 1 => {
                // the same accounts from Fang's node and from another one: when both answer for the same block they have to be the same
                let list: Vec<String> = (0..90)
                    .map(|n| {
                        let u = &world.users[random.below(world.users.len())];
                        text(if n % 3 == 2 { &u.key } else { &u.tokens[n % 3] })
                    })
                    .collect();
                let how = json!([list, {"encoding": "base64", "commitment": if turn % 2 == 0 { "confirmed" } else { "finalized" }}]);
                let other = (fang + 1 + random.below(rpcs.len() - 1)) % rpcs.len();
                match (rpcs[fang].call("getMultipleAccounts", how.clone()), rpcs[other].call("getMultipleAccounts", how)) {
                    (Ok(x), Ok(y)) => {
                        if x["context"]["slot"] == y["context"]["slot"] {
                            let same = x["value"] == y["value"];
                            counts[if same { 6 } else { 7 }].fetch_add(1, Relaxed);
                            if !same {
                                eprintln!("ACCOUNTS DIFFER at slot {}: {} {}", x["context"]["slot"], x["value"], y["value"]);
                            }
                        }
                        true
                    }
                    _ => false,
                }
            }
            _ => {
                let kind = random.below(KINDS.len() - 1);
                let (bytes, _) = make(world, &mut random, if kind == 6 { 0 } else { kind }, &hash);
                counts[4].fetch_add(1, Relaxed);
                run(&mut rpcs[i], &bytes, "processed").is_ok()
            }
        };
        counts[usize::from(!good)].fetch_add(1, Relaxed);
    }
}

fn main() {
    let option = |name: &str| std::env::args().find_map(|a| a.strip_prefix(&format!("--{name}=")).map(str::to_string));
    let number = |name: &str, usual: f64| option(name).map_or(usual, |v| v.parse().expect("a number"));
    let ends: Vec<String> = option("rpc").expect("--rpc").split(',').map(str::to_string).collect();
    let seed = number("seed", 1.0) as u64;
    let rate = number("rate", 500.0);
    let fang = number("fang", 1e9) as usize;
    let faucet: Vec<u8> = serde_json::from_str(&std::fs::read_to_string(option("faucet").expect("--faucet")).unwrap()).unwrap();
    let faucet = Keypair::new_from_array(faucet[..32].try_into().unwrap());
    let out = Arc::new(Mutex::new(std::fs::OpenOptions::new().create(true).append(true).open(option("out").unwrap_or("/dev/stdout".into())).unwrap()));
    let users = (0..USERS as u64)
        .map(|i| {
            let pair = key_of(seed, "user", i);
            User { key: pair.pubkey().to_bytes(), pair, tokens: [[0; 32]; 2], nonce: key_of(seed, "nonce", i) }
        })
        .collect();
    let templates = option("mainnet").map_or(vec![], |file| {
        let list: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
        let one = |t: &serde_json::Value| {
            let secret: Vec<u8> = t["secret"].as_array().unwrap().iter().map(|b| b.as_u64().unwrap() as u8).collect();
            Template {
                message: BASE64_STANDARD.decode(t["message"].as_str().unwrap()).unwrap(),
                hash_at: t["hash_at"].as_u64().unwrap() as usize,
                pair: Keypair::new_from_array(secret.try_into().unwrap()),
                last: Mutex::default(),
            }
        };
        list.as_array().unwrap().iter().map(one).collect()
    });
    let mut world = World {
        templates,
        users,
        boss: key_of(seed, "boss", 0),
        mints: [[0; 32]; 2],
        table: None,
        hash: RwLock::default(),
        programs: RwLock::new(Programs { list: vec![], versions: 0 }),
        nonces: Mutex::new(vec![None; 32]),
        ends,
        end: AtomicBool::new(false),
    };
    setup(&mut world, &faucet);
    println!("setup is through");
    let world = Arc::new(world);
    let (tally, queue): (Arc<Mutex<BTreeMap<(usize, String), u64>>>, Arc<Mutex<VecDeque<Sent>>>) = Default::default();
    let reads: Arc<[AtomicU64; 10]> = Arc::default();
    let refused = Arc::new(AtomicU64::new(0));
    let begin = Instant::now();
    let end = begin + Duration::from_secs_f64(number("seconds", 60.0));
    let mut threads = vec![];

    // the newest hash, from whichever node answers: mostly "confirmed", now and then "processed", which a fork may drop again. And the values of the nonces
    {
        let world = world.clone();
        threads.push(std::thread::spawn(move || {
            let mut rpcs: Vec<Rpc> = world.ends.iter().map(|e| Rpc::new(e)).collect();
            for turn in 0usize.. {
                if world.end.load(Relaxed) {
                    return;
                }
                let n = rpcs.len();
                if let Some(new) = (0..n).find_map(|i| rpcs[(turn + i) % n].blockhash(if turn % 8 == 0 { "processed" } else { "confirmed" }).ok()) {
                    *world.hash.write().unwrap() = new;
                }
                if turn % 4 == 0 {
                    let list: Vec<String> = world.users[..32].iter().map(|u| text(&u.nonce.pubkey().to_bytes())).collect();
                    if let Ok(v) = rpcs[turn / 4 % n].call("getMultipleAccounts", json!([list, {"encoding": "base64", "commitment": "confirmed"}])) {
                        let values = v["value"].as_array().unwrap().iter().map(|a| {
                            let data = BASE64_STANDARD.decode(a["data"][0].as_str()?).ok()?;
                            data.get(40..72)?.try_into().ok()
                        });
                        *world.nonces.lock().unwrap() = values.collect();
                    }
                }
                std::thread::sleep(Duration::from_millis(700));
            }
        }));
    }
    while world.hash.read().unwrap().0 == [0; 32] {
        std::thread::sleep(Duration::from_millis(50));
    }

    // one sender for each node
    let mut senders = vec![];
    for e in &world.ends {
        let (send, receive) = mpsc::sync_channel::<(Vec<String>, Vec<Sent>)>(4);
        senders.push(send);
        let (mut rpc, queue, refused) = (Rpc::new(e), queue.clone(), refused.clone());
        threads.push(std::thread::spawn(move || {
            while let Ok((list, sent)) = receive.recv() {
                match rpc.send(&list) {
                    Ok(taken) => {
                        refused.fetch_add((list.len() - taken) as u64, Relaxed);
                        queue.lock().unwrap().extend(sent);
                    }
                    Err(_) => {
                        refused.fetch_add(list.len() as u64, Relaxed);
                        std::thread::sleep(Duration::from_millis(300));
                    }
                }
            }
        }));
    }

    // what became of them
    {
        let (world, queue, tally, reads) = (world.clone(), queue.clone(), tally.clone(), reads.clone());
        threads.push(std::thread::spawn(move || {
            let mut rpcs: Vec<Rpc> = world.ends.iter().map(|e| Rpc::new(e)).collect();
            let mut turn = 0;
            loop {
                let last = world.end.load(Relaxed);
                let wait = |s: &Sent| Duration::from_secs(if s.asked == 0 { 5 } else { 25 });
                let mut some = vec![];
                {
                    let mut q = queue.lock().unwrap();
                    while some.len() < 256 && q.front().is_some_and(|s| s.time.elapsed() > wait(s)) {
                        some.push(q.pop_front().unwrap());
                    }
                    if some.is_empty() && last && q.is_empty() {
                        return;
                    }
                }
                if some.is_empty() {
                    std::thread::sleep(Duration::from_millis(100));
                    continue;
                }
                turn += 1;
                let n = rpcs.len();
                let list: Vec<String> = some.iter().map(|s| s.signature.clone()).collect();
                let found = if fang < n && n > 1 {
                    // Fang's node and another one: the same result for every transaction that both have in the same slot
                    let other = (fang + 1 + turn % (n - 1)) % n;
                    match (rpcs[fang].statuses(&list), rpcs[other].statuses(&list)) {
                        (Ok(x), Ok(y)) => {
                            for (i, pair) in x.iter().zip(&y).enumerate() {
                                if let (Some((slot, a)), Some((same, b))) = pair {
                                    if slot == same {
                                        reads[if a == b { 8 } else { 9 }].fetch_add(1, Relaxed);
                                        if a != b {
                                            eprintln!("RESULTS DIFFER at slot {slot}: {} {a:?} {b:?}", list[i]);
                                        }
                                    }
                                }
                            }
                            Some(x.into_iter().zip(y).map(|(a, b)| a.or(b)).collect::<Vec<_>>())
                        }
                        (Ok(x), _) | (_, Ok(x)) => Some(x),
                        _ => (0..n).find_map(|i| rpcs[(turn + i) % n].statuses(&list).ok()),
                    }
                } else {
                    (0..n).find_map(|i| rpcs[(turn + i) % n].statuses(&list).ok())
                };
                let Some(found) = found else {
                    queue.lock().unwrap().extend(some);
                    std::thread::sleep(Duration::from_millis(500));
                    continue;
                };
                let mut t = tally.lock().unwrap();
                for (mut s, status) in some.into_iter().zip(found) {
                    let word = match status {
                        None if s.asked < 2 => {
                            s.asked += 1;
                            queue.lock().unwrap().push_back(s);
                            continue;
                        }
                        None => "missing".to_string(),
                        Some((_, None)) => "ok".to_string(),
                        Some((_, Some(e))) => e,
                    };
                    *t.entry((s.kind, word)).or_default() += 1;
                }
            }
        }));
    }

    if number("deploy", 8.0) > 0.0 {
        let (world, out, pause) = (world.clone(), out.clone(), Duration::from_secs_f64(number("deploy", 8.0)));
        threads.push(std::thread::spawn(move || deployer(&world, seed, pause, &out)));
    }
    if number("read", 10.0) > 0.0 {
        let (world, reads, per_second) = (world.clone(), reads.clone(), number("read", 10.0));
        threads.push(std::thread::spawn(move || reader(&world, seed, per_second, fang, &reads)));
    }

    // the transactions: every --burst milliseconds a part (usual: 100), in quiet and in busy half minutes. Large parts make full blocks: a leader sends at least 64 shreds
    // for every 50 ms in which something comes in, so a steady trickle fills the disks of all nodes with padding
    let makers = 3;
    let burst = number("burst", 100.0).max(10.0) as u64;
    let made = Arc::new(AtomicU64::new(0));
    for m in 0..makers {
        let (world, senders, made) = (world.clone(), senders.clone(), made.clone());
        threads.push(std::thread::spawn(move || {
            let mut random = Random(seed ^ 0x10AD ^ (m as u64) << 40 ^ std::process::id() as u64);
            let total: usize = WEIGHTS.iter().sum();
            let (mut debt, mut last) = (0.0, Instant::now());
            while !world.end.load(Relaxed) {
                std::thread::sleep(Duration::from_millis(burst - begin.elapsed().as_millis() as u64 % burst));
                let half_minute = begin.elapsed().as_secs() / 30;
                let factor = [1.0, 0.3, 1.5, 1.0, 2.5, 0.1, 1.0, 0.6][half_minute as usize % 8];
                debt = (debt + last.elapsed().as_secs_f64() * rate * factor / makers as f64).min(rate);
                last = Instant::now();
                while debt >= 1.0 {
                    let n = (debt as usize).min(48);
                    debt -= n as f64;
                    let hash = world.hash.read().unwrap().0;
                    let (mut list, mut sent) = (vec![], vec![]);
                    for _ in 0..n {
                        let mut place = random.below(total);
                        let kind = WEIGHTS.iter().position(|w| if place < *w { true } else { place -= w; false }).unwrap();
                        let (bytes, signature) = make(&world, &mut random, kind, &hash);
                        list.push(BASE64_STANDARD.encode(bytes));
                        sent.push(Sent { signature, kind, time: Instant::now(), asked: 0 });
                    }
                    made.fetch_add(n as u64, Relaxed);
                    let start = random.below(senders.len());
                    let mut parcel = (list, sent);
                    for i in 0..senders.len() {
                        match senders[(start + i) % senders.len()].try_send(parcel) {
                            Ok(()) => break,
                            Err(mpsc::TrySendError::Full(back) | mpsc::TrySendError::Disconnected(back)) => parcel = back,
                        }
                    }
                }
            }
        }));
    }
    drop(senders);

    let report = |last: bool| {
        let t = tally.lock().unwrap();
        let mut kinds: BTreeMap<&str, [u64; 3]> = BTreeMap::new();
        let mut errors: BTreeMap<&str, u64> = BTreeMap::new();
        for ((kind, word), n) in t.iter() {
            let place = match word.as_str() { "ok" => 0, "missing" => 2, _ => 1 };
            kinds.entry(KINDS[*kind]).or_default()[place] += n;
            if place == 1 {
                *errors.entry(word).or_default() += n;
            }
        }
        let sum = |i: usize| kinds.values().map(|k| k[i]).sum::<u64>();
        let r: Vec<u64> = reads.iter().map(|c| c.load(Relaxed)).collect();
        let line = json!({
            "seconds": begin.elapsed().as_secs(), "last": last, "made": made.load(Relaxed), "not_taken": refused.load(Relaxed), "ok": sum(0), "failed": sum(1), "missing": sum(2),
            "kinds": kinds, "errors": errors, "programs": world.programs.read().unwrap().list.len(), "versions": world.programs.read().unwrap().versions,
            "reads": {"good": r[0], "bad": r[1], "trial_runs_equal": r[2], "trial_runs_different": r[3], "other_trial_runs": r[4], "lists_of_accounts_equal": r[6], "lists_of_accounts_different": r[7], "results_equal": r[8], "results_different": r[9]},
        });
        let _ = writeln!(out.lock().unwrap(), "{line}");
    };
    while Instant::now() < end {
        std::thread::sleep(Duration::from_secs(10).min(end.saturating_duration_since(Instant::now())));
        report(false);
    }
    world.end.store(true, Relaxed);
    threads.into_iter().for_each(|t| t.join().unwrap());
    report(true);
    println!("through");
}
