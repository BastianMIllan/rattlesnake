//! Blocks full of deployments, upgrades, extensions and calls of `sol_alloc_free_`, as a window for the replay program, so that SIMD-0706 is tested
//! through the whole engine: several blocks at once, transactions that run early, and every compiler of Fang.
//!
//!   chain make FROM TO [BLOCKS]     FROM: a recorded window. Slots, headers, footers and ticks stay, the transactions are made here.
//!                                   TO/expected.txt says for every transaction what the feature has to change
//!   chain check TO OFF ON           OFF, ON: files of `--record`, without and with the feature. Every receipt has to be as expected.txt says
//!   chain fill TO RECORD            puts the bank hashes and receipts of a record into the window, so that another run can be compared with them

use {
    simd0706::*,
    solana_account::Account,
    solana_compute_budget_interface::ComputeBudgetInstruction,
    solana_instruction::{AccountMeta, Instruction},
    solana_instruction_error::InstructionError,
    solana_keypair::{Keypair, keypair_from_seed},
    solana_loader_v3_interface::{instruction as loader, state::UpgradeableLoaderState},
    solana_message::Message,
    solana_program_binaries::bpf_loader_upgradeable_program_accounts,
    solana_pubkey::Pubkey,
    solana_rent::Rent,
    solana_sdk_ids::bpf_loader_upgradeable,
    solana_signer::Signer,
    solana_transaction::Transaction,
    solana_transaction_error::TransactionError,
    std::{
        collections::{BTreeMap, BTreeSet},
        fs::{self, File},
        os::unix::fs::FileExt,
        path::Path,
    },
};

type Key = [u8; 32];
const ROW: usize = 384;
const ACCOUNT: usize = 104;
const RECEIPT: usize = 72;
const BANK: usize = 96;
const TICK: usize = 56;
/// a footer: 8 zeros, a marker, lengths; the bank hash begins here
const CONTENT: usize = 14;
const MEMO: &str = "Memo1UhkJRfHyvLMcVucJwxXeuD728EqVDDwQDxFMNo";
const PAYERS: usize = 40;

fn u32_at(b: &[u8], i: usize) -> usize {
    u32::from_le_bytes(b[i..i + 4].try_into().unwrap()) as usize
}
fn u64_at(b: &[u8], i: usize) -> u64 {
    u64::from_le_bytes(b[i..i + 8].try_into().unwrap())
}
fn put32(b: &mut [u8], i: usize, v: usize) {
    b[i..i + 4].copy_from_slice(&(v as u32).to_le_bytes());
}
fn put64(b: &mut [u8], i: usize, v: u64) {
    b[i..i + 8].copy_from_slice(&v.to_le_bytes());
}
fn sha(parts: &[&[u8]]) -> Key {
    use sha2::Digest;
    parts.iter().fold(sha2::Sha256::new(), |h, p| h.chain_update(p)).finalize().into()
}
fn tree<'a>(leaves: impl Iterator<Item = &'a [u8]>) -> Key {
    let mut row: Vec<Key> = leaves.map(|l| sha(&[&[0], l])).collect();
    while row.len() > 1 {
        row = row.chunks(2).map(|two| sha(&[&[1], &two[0], &two[two.len() - 1]])).collect();
    }
    row[0]
}
fn split(block: &[u8]) -> Vec<&[u8]> {
    let count = u32_at(block, 0);
    let mut at = (4 + 4 * count).next_multiple_of(8);
    (1..=count).map(|i| { at += u32_at(block, 4 * i); &block[at - u32_at(block, 4 * i)..at] }).collect()
}

/// What the feature changes in the receipt of a transaction.
#[derive(Clone, Debug, PartialEq)]
enum Change {
    /// nothing at all
    Same,
    /// more units, and the log names them; everything else is the same
    More(u64),
    /// so many units more or less, because an account has another size since an earlier upgrade was refused
    Costs(i64),
    /// this instruction fails with InvalidAccountData, and the transaction costs so many units more; without the feature it succeeds
    Refused(u8, i64),
    /// with the feature it succeeds with so many units, whatever it does without
    Runs(u64),
    /// it succeeds, whatever it does without
    Succeeds,
    /// so many units were allowed and are gone; without the feature the transaction succeeds
    TooFew(u8, u64),
    /// there is no such program, because its deployment was refused
    NoProgram,
}

/// The code of a program in one of the two worlds.
#[derive(Clone)]
struct Now {
    file: usize,
    /// changed in this block; it can be called from the next one on
    since: usize,
}
struct Program {
    id: Pubkey,
    off: Now,
    /// None: never deployed
    on: Option<Now>,
    /// length of the file's account, without and with the feature. An upgrade makes it as long as the new file (SIMD-0433)
    size: [usize; 2],
}

/// What a call through another program costs for this account: a unit for every 250 bytes.
fn units_of_account(size: usize) -> i64 {
    ((size + UpgradeableLoaderState::size_of_programdata_metadata()) / 250) as i64
}

struct Maker {
    files: Vec<TestFile>,
    payers: Vec<Keypair>,
    authority: Keypair,
    programs: Vec<Program>,
    proxy: Pubkey,
    /// allocates(n) for these n
    allocators: Vec<(u64, Pubkey)>,
    memo: Pubkey,
    accounts: BTreeMap<Pubkey, Option<Account>>,
    random: u64,
    number: u64,
    keys: u64,
}

impl Maker {
    fn random(&mut self, below: usize) -> usize {
        self.random ^= self.random << 13;
        self.random ^= self.random >> 7;
        self.random ^= self.random << 17;
        (self.random >> 11) as usize % below
    }
    fn key(&mut self) -> Keypair {
        self.keys += 1;
        keypair_from_seed(&sha(&[b"SIMD-0706", &self.keys.to_le_bytes()])).unwrap()
    }
    fn add(&mut self, elf: &[u8]) -> Pubkey {
        let id = self.key().pubkey();
        let [(a, mut program), (b, mut data)] = bpf_loader_upgradeable_program_accounts(&id, elf, &self.authority.pubkey(), &Rent::default());
        (program.rent_epoch, data.rent_epoch) = (u64::MAX, u64::MAX);
        self.accounts.insert(a, Some(program));
        self.accounts.insert(b, Some(data));
        id
    }
    fn buffer(&mut self, elf: &[u8]) -> Pubkey {
        let id = self.key().pubkey();
        let mut data = wincode::serialize(&UpgradeableLoaderState::Buffer { authority_address: Some(self.authority.pubkey()) }).unwrap();
        data.resize(UpgradeableLoaderState::size_of_buffer_metadata(), 0);
        data.extend(elf);
        self.accounts.insert(id, Some(Account { lamports: 10_000_000_000, data, owner: bpf_loader_upgradeable::id(), executable: false, rent_epoch: u64::MAX }));
        id
    }
    /// An instruction without accounts, never the same twice.
    fn ask(&mut self, program: Pubkey, asked: u8) -> Instruction {
        self.number += 1;
        let mut data = vec![asked];
        data.extend(self.number.to_le_bytes());
        Instruction { program_id: program, accounts: vec![], data }
    }
    /// The transactions of a block, each with what the feature changes.
    fn block(&mut self, block: usize, hash: &Key) -> Vec<(Transaction, Change, String)> {
        let mut out: Vec<(Vec<Instruction>, Vec<Keypair>, Change, String)> = vec![];
        // programs that change in this block; each only once
        let mut touched = BTreeSet::new();
        let count = self.files.len();
        for _ in 0..90 {
            match self.random(16) {
                // the first Memo program: 4n+2 calls for n accounts, none without
                0 | 1 => {
                    let n = self.random(6);
                    let signers: Vec<Keypair> = (0..n).map(|_| self.key()).collect();
                    signers.iter().for_each(|k| drop(self.accounts.insert(k.pubkey(), None)));
                    self.number += 1;
                    let data = format!("memo {}", self.number).into_bytes();
                    let accounts = signers.iter().map(|k| AccountMeta::new_readonly(k.pubkey(), true)).collect();
                    let calls = if n == 0 { 0 } else { 4 * n as u64 + 2 };
                    let change = if calls == 0 { Change::Same } else { Change::More(calls * BASE_COST) };
                    out.push((vec![Instruction { program_id: self.memo, accounts, data }], signers, change, format!("memo {n}")));
                }
                // allocations, directly or through another program
                2..=4 => {
                    let i = self.random(self.allocators.len());
                    let (times, program) = self.allocators[i];
                    let mut call = self.ask(program, 0);
                    let direct = self.random(2) == 0;
                    if !direct {
                        call = through(&self.proxy, call);
                    }
                    let change = if times == 0 { Change::Same } else { Change::More(times * BASE_COST) };
                    out.push((vec![call], vec![], change, format!("allocates {times} times, direct {direct}")));
                }
                // enough units for the old price, not for the new one
                5 => {
                    let (times, program) = self.allocators[2];
                    let limit = 150 + allocates_units(times) + (times - 1) * BASE_COST;
                    let call = self.ask(program, 0);
                    let limited = ComputeBudgetInstruction::set_compute_unit_limit(limit as u32);
                    // out of units inside the last call
                    out.push((vec![limited, call], vec![], Change::TooFew(1, limit), "too few units".into()));
                }
                // calls of programs that change
                6..=10 => {
                    let i = self.random(self.programs.len());
                    let asked = u8::from(self.random(4) == 0);
                    let id = self.programs[i].id;
                    let call = self.ask(id, asked);
                    let p = &self.programs[i];
                    let (off_ready, file) = (p.off.since < block, &self.files[p.off.file]);
                    let change = match &p.on {
                        None => Change::NoProgram,
                        Some(on) if on.file == p.off.file && on.since == p.off.since => match file.alloc_calls[asked as usize] {
                            0 => Change::Same,
                            n if off_ready => Change::More(n * BASE_COST),
                            _ => Change::Same,
                        },
                        // here the two worlds have different code. Only what needs no syscall is in the model
                        Some(on) if on.since < block => match (asked, self.files[on.file].alloc_calls[0]) {
                            (0, calls) => Change::Runs(self.files[on.file].units + calls * BASE_COST),
                            _ => continue,
                        },
                        Some(_) => continue,
                    };
                    let name = format!("calls {} asked {asked}, with the feature {:?}", file.name, p.on.as_ref().map(|o| self.files[o.file].name));
                    out.push((vec![call], vec![], change, name));
                }
                // a new program
                11 | 12 => {
                    let file = self.random(count);
                    let (elf, bad, name) = (self.files[file].elf.clone(), self.files[file].number.is_some(), self.files[file].name);
                    let (program, buffer) = (self.key(), self.buffer(&elf));
                    self.accounts.insert(program.pubkey(), None);
                    self.accounts.insert(program_data(&program.pubkey()), None);
                    let payer = self.payers[out.len() % PAYERS].pubkey();
                    let room = elf.len() + self.random(3) * 500;
                    let all = deploy(&payer, &program.pubkey(), &buffer, &self.authority.pubkey(), 10_000_000, room);
                    let id = program.pubkey();
                    let new = Now { file, since: block };
                    self.programs.push(Program { id, off: new.clone(), on: (!bad).then_some(new), size: [room; 2] });
                    touched.insert(self.programs.len() - 1);
                    let change = if bad { Change::Refused(1, 0) } else { Change::Same };
                    out.push((all, vec![program, self.authority.insecure_clone()], change, format!("deploys {name}")));
                    // the buffer is still there only if the deployment was refused
                    if bad && self.random(2) == 0 {
                        let close = loader::close(&buffer, &payer, &self.authority.pubkey());
                        out.push((vec![close], vec![self.authority.insecure_clone()], Change::Succeeds, format!("closes the buffer of {name}")));
                    }
                }
                // an upgrade, directly or through another program
                13 | 14 => {
                    let (i, file) = (self.random(self.programs.len()), self.random(count));
                    let (elf, bad, name) = (self.files[file].elf.clone(), self.files[file].number.is_some(), self.files[file].name);
                    // a program that isn't there with the feature has nothing to say here
                    if self.programs[i].on.is_none() || elf.len() > self.programs[i].size[0].min(self.programs[i].size[1]) || !touched.insert(i) {
                        continue;
                    }
                    let buffer = self.buffer(&elf);
                    let payer = self.payers[out.len() % PAYERS].pubkey();
                    let mut u = upgrade(&self.programs[i].id, &buffer, &self.authority.pubkey(), &payer);
                    let direct = self.random(2) == 0;
                    if !direct {
                        u = through(&self.proxy, u);
                    }
                    let p = &mut self.programs[i];
                    // one instruction less: the other program doesn't get to its `exit`
                    let more = if direct { 0 } else { units_of_account(p.size[1]) - units_of_account(p.size[0]) };
                    let change = match bad {
                        true => Change::Refused(0, if direct { 0 } else { more - 1 }),
                        false if more == 0 => Change::Same,
                        false => Change::Costs(more),
                    };
                    p.off = Now { file, since: block };
                    p.size[0] = elf.len();
                    if !bad {
                        p.on = Some(p.off.clone());
                        p.size[1] = elf.len();
                    }
                    out.push((vec![u], vec![self.authority.insecure_clone()], change, format!("upgrades to {name}, direct {direct}")));
                }
                // a program grows
                _ => {
                    let i = self.random(self.programs.len());
                    let p = &self.programs[i];
                    // only where both worlds have the same code
                    if p.on.as_ref().is_none_or(|on| on.file != p.off.file || on.since != p.off.since) || !touched.insert(i) {
                        continue;
                    }
                    let payer = self.payers[out.len() % PAYERS].pubkey();
                    let more = loader::extend_program(&p.id, Some(&payer), 10_240);
                    let bad = self.files[p.off.file].number.is_some();
                    let name = format!("extends {}", self.files[p.off.file].name);
                    let p = &mut self.programs[i];
                    p.off.since = block;
                    p.size[0] += 10_240;
                    if !bad {
                        p.on = Some(p.off.clone());
                        p.size[1] += 10_240;
                    }
                    let change = if bad { Change::Refused(0, 0) } else { Change::Same };
                    out.push((vec![more], vec![], change, name));
                }
            }
        }
        out.into_iter()
            .enumerate()
            .map(|(i, (instructions, signers, change, name))| {
                let payer = &self.payers[i % PAYERS];
                let mut all = vec![payer];
                all.extend(&signers);
                let message = Message::new(&instructions, Some(&payer.pubkey()));
                (Transaction::new(&all, message, (*hash).into()), change, name)
            })
            .collect()
    }
}

fn make(from: &Path, to: &Path, blocks: usize) {
    fs::create_dir_all(to).unwrap();
    let index = fs::read(from.join("slots.idx")).unwrap();
    let recorded = File::open(from.join("blocks.bin")).unwrap();
    let mut maker = Maker {
        files: files(),
        payers: vec![],
        authority: keypair_from_seed(&[7; 32]).unwrap(),
        programs: vec![],
        proxy: Pubkey::default(),
        allocators: vec![],
        memo: MEMO.parse().unwrap(),
        accounts: BTreeMap::new(),
        random: 0x0706_0706_0706_0706,
        number: 0,
        keys: 0,
    };
    let wallet = |lamports| Some(Account { lamports, rent_epoch: u64::MAX, ..Account::default() });
    for _ in 0..PAYERS {
        let k = maker.key();
        maker.accounts.insert(k.pubkey(), wallet(1_000_000_000_000));
        maker.payers.push(k);
    }
    let authority = maker.authority.pubkey();
    maker.accounts.insert(authority, wallet(1_000_000_000));
    maker.proxy = maker.add(&passes_on());
    for times in [0, 1, 3, 40, 1000] {
        let id = maker.add(&allocates(times, 8, 0));
        maker.allocators.push((times.into(), id));
    }
    // programs that were there before: some are like those that the feature refuses
    for file in 0..maker.files.len() {
        for _ in 0..2 {
            let mut elf = maker.files[file].elf.clone();
            elf.resize(2_000, 0);
            let id = maker.add(&elf);
            let now = Now { file, since: 0 };
            maker.programs.push(Program { id, off: now.clone(), on: Some(now), size: [elf.len(); 2] });
        }
    }

    let (mut rows, mut bytes, mut expected) = (index[..ROW].to_vec(), vec![], String::new());
    let mut last: Key = index[256..288].try_into().unwrap();
    let mut hashes = vec![last];
    let (mut total, mut slots) = (0, 0);
    for (i, row) in index[ROW..].chunks_exact(ROW).enumerate().take(blocks) {
        let mut row = row.to_vec();
        slots += 1;
        assert!(row[16] & 1 == 0, "skipped slots are not in this window");
        let mut old = vec![0; u64_at(&row, 32) as usize];
        recorded.read_exact_at(&mut old, u64_at(&row, 24)).unwrap();
        if row[16] & 2 != 0 {
            old = zstd::bulk::decompress(&old, u64_at(&row, 296) as usize).unwrap();
        }
        let parts = split(&old);
        let [header, .., footer, tick] = parts[..] else { panic!("a block without header, footer and tick") };
        assert!(footer[..11] == [0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0] && tick.len() == TICK);
        // the blockhash that a transaction names is a few blocks old
        let hash = hashes[hashes.len().saturating_sub(1 + i % 3)];
        let txs = maker.block(i + 1, &hash);
        let (mut batches, mut entries, mut signatures) = (vec![], 0, 0);
        for batch in txs.chunks(24) {
            let mut b = (batch.len().div_ceil(6) as u64).to_le_bytes().to_vec();
            for entry in batch.chunks(6) {
                let all: Vec<_> = entry.iter().flat_map(|(t, ..)| &t.signatures).collect();
                last = sha(&[&last, &tree(all.iter().map(|s| s.as_ref()))]);
                b.extend(1u64.to_le_bytes());
                b.extend(last);
                b.extend((entry.len() as u64).to_le_bytes());
                entry.iter().for_each(|(t, ..)| b.extend(wincode::serialize(t).unwrap()));
                entries += 1;
                signatures += all.len();
            }
            batches.push(b);
        }
        last = sha(&[&last]);
        hashes.push(last);
        let mut tick = tick.to_vec();
        tick[16..48].copy_from_slice(&last);
        let all: Vec<&[u8]> = [header].into_iter().chain(batches.iter().map(|b| &b[..])).chain([footer, &tick[..]]).collect();
        let mut block = vec![0; (4 + 4 * all.len()).next_multiple_of(8)];
        put32(&mut block, 0, all.len());
        all.iter().enumerate().for_each(|(i, p)| put32(&mut block, 4 + 4 * i, p.len()));
        all.iter().for_each(|p| block.extend(*p));
        put32(&mut row, 16, 0);
        put32(&mut row, 20, all.len());
        put64(&mut row, 24, bytes.len() as u64);
        put64(&mut row, 32, block.len() as u64);
        put64(&mut row, 40, total as u64);
        for (at, v) in [(48, txs.len()), (52, entries + 1), (56, 0), (60, signatures), (288, header.len()), (292, footer.len())] {
            put32(&mut row, at, v);
        }
        put64(&mut row, 64, 0);
        put64(&mut row, 296, block.len() as u64);
        row[256..288].copy_from_slice(&last);
        total += txs.len();
        rows.extend(&row);
        block.resize(block.len().next_multiple_of(8), 0);
        bytes.extend(block);
        for (n, (_, change, name)) in txs.iter().enumerate() {
            expected += &format!("{}\t{n}\t{change:?}\t{name}\n", u64_at(&row, 0));
        }
    }
    fs::write(to.join("slots.idx"), &rows).unwrap();
    fs::write(to.join("blocks.bin"), &bytes).unwrap();
    fs::write(to.join("receipts.bin"), []).unwrap();
    fs::write(to.join("expected.txt"), expected).unwrap();

    // what every block of the chain needs, as it was, and the accounts from above
    let old = fs::read(from.join("accounts.idx")).unwrap();
    let old_data = File::open(from.join("accounts.bin")).unwrap();
    let mut list: BTreeMap<Key, ([u8; ACCOUNT], Vec<u8>)> = BTreeMap::new();
    for row in old.chunks_exact(ACCOUNT).filter(|r| r[94] & (8 | 16 | 32 | 64) != 0 || r[..32] == maker.memo.to_bytes()) {
        let mut data = vec![0; if row[93] == 0 { 0 } else { u32_at(row, 88) }];
        old_data.read_exact_at(&mut data, u64_at(row, 80)).unwrap();
        list.insert(row[..32].try_into().unwrap(), (row.try_into().unwrap(), data));
    }
    for (address, account) in &maker.accounts {
        let mut row = [0; ACCOUNT];
        row[..32].copy_from_slice(address.as_ref());
        let mut data = vec![];
        if let Some(a) = account {
            row[32..64].copy_from_slice(a.owner.as_ref());
            put64(&mut row, 64, a.lamports);
            put64(&mut row, 72, u64::MAX);
            put32(&mut row, 88, a.data.len());
            (row[92], row[93]) = (a.executable.into(), 1);
            data.clone_from(&a.data);
        }
        assert!(list.insert(address.to_bytes(), (row, data)).is_none(), "{address} is there twice");
    }
    let (mut index, mut data, mut present) = (vec![], vec![], 0);
    for (row, content) in list.values_mut() {
        put64(row, 80, data.len() as u64);
        data.extend(&*content);
        data.resize(data.len().next_multiple_of(8), 0);
        index.extend(&*row);
        present += usize::from(row[93] != 0);
    }
    fs::write(to.join("accounts.idx"), &index).unwrap();
    fs::write(to.join("accounts.bin"), &data).unwrap();
    let about: serde_json::Value = serde_json::from_slice(&fs::read(from.join("window.json")).unwrap()).unwrap();
    let about = serde_json::json!({
        "format": about["format"], "parent": about["parent"], "shred_version": about["shred_version"], "epoch": about["epoch"],
        "slots": slots, "produced": slots, "skipped": 0, "totals": {"transactions": total},
        "accounts": {"present": present, "absent": list.len() - present, "bytes": data.len()},
        "sources": {"blocks": "made up, for the tests of SIMD-0706"},
    });
    fs::write(to.join("window.json"), serde_json::to_string_pretty(&about).unwrap()).unwrap();
    let _ = fs::remove_file(to.join("parent"));
    std::os::unix::fs::symlink(from.join("parent"), to.join("parent")).unwrap();
    println!("{slots} blocks, {total} transactions, {} accounts", list.len());
}

fn error(e: &TransactionError) -> [u8; 16] {
    let bytes = bincode::serialize(e).unwrap();
    let mut out = [0; 16];
    out[0] = bytes.len() as u8;
    out[1..1 + bytes.len()].copy_from_slice(&bytes);
    out
}

fn check(dir: &Path, off: &Path, on: &Path) {
    let expected = fs::read_to_string(dir.join("expected.txt")).unwrap();
    let rows = fs::read(dir.join("slots.idx")).unwrap();
    let blocks = rows.len() / ROW - 1;
    let [off, on] = [off, on].map(|p| {
        let all = fs::read(p).unwrap();
        assert_eq!(all.len(), BANK * blocks + RECEIPT * expected.lines().count(), "{}", p.display());
        all[BANK * blocks..].to_vec()
    });
    let (mut wrong, mut counts) = (0, BTreeMap::<String, [usize; 3]>::new());
    for ((line, a), b) in expected.lines().zip(off.chunks_exact(RECEIPT)).zip(on.chunks_exact(RECEIPT)) {
        let [_, _, change, name] = line.split('\t').collect::<Vec<_>>()[..] else { panic!("{line}") };
        let number = |i| change.split(['(', ')', ',']).nth(i).unwrap().trim().parse::<i64>().unwrap();
        let instruction = |i, e| error(&TransactionError::InstructionError(i, e));
        let (units_off, units_on) = (u32_at(a, 32) as i64, u32_at(b, 32) as i64);
        // everything but the units (32..36), the log (40..48) and the balance of the payer (24..32): payers pay for deployments that one world refuses
        let rest = |r: &[u8]| [&r[..24], &r[36..40], &r[48..]].concat();
        let kind = change.split('(').next().unwrap();
        let fine = match kind {
            "Same" => rest(a) == rest(b) && a[32..48] == b[32..48],
            "More" | "Costs" => rest(a) == rest(b) && units_on == units_off + number(1) && a[0] == 0 && a[40..48] != b[40..48],
            "Refused" => a[0] == 0 && b[..16] == instruction(number(1) as u8, InstructionError::InvalidAccountData) && units_on == units_off + number(2),
            "Runs" => b[0] == 0 && units_on == number(1),
            "Succeeds" => b[0] == 0,
            "TooFew" => a[0] == 0 && b[..16] == instruction(number(1) as u8, InstructionError::ComputationalBudgetExceeded) && units_on == number(2),
            "NoProgram" => b[..16] == error(&TransactionError::ProgramAccountNotFound),
            _ => panic!("{line}"),
        };
        let c = counts.entry(kind.into()).or_default();
        c[0] += 1;
        c[1] += usize::from(a[0] != 0);
        c[2] += usize::from(b[0] != 0);
        if !fine {
            wrong += 1;
            if wrong <= 12 {
                println!("NOT AS EXPECTED {line}\n   off {name}: error {:?} units {units_off}\n   on: error {:?} units {units_on}", &a[..16], &b[..16]);
            }
        }
    }
    for (kind, [all, off, on]) in counts {
        println!("{kind:10} {all:6} transactions, failed without the feature {off:5}, with it {on:5}");
    }
    println!("{} transactions, {wrong} not as expected", expected.lines().count());
    std::process::exit((wrong != 0).into());
}

fn fill(dir: &Path, record: &Path) {
    let mut rows = fs::read(dir.join("slots.idx")).unwrap();
    let mut bytes = fs::read(dir.join("blocks.bin")).unwrap();
    let record = fs::read(record).unwrap();
    let count = rows.len() / ROW - 1;
    let receipts = &record[BANK * count..];
    for (row, bank) in rows.chunks_exact_mut(ROW).skip(1).zip(record.chunks_exact(BANK)) {
        row[224..256].copy_from_slice(&bank[..32]);
        row[96..160].copy_from_slice(&bank[32..]);
        let mine: Vec<&[u8]> = receipts[u64_at(row, 40) as usize * RECEIPT..][..u32_at(row, 48) * RECEIPT].chunks_exact(RECEIPT).collect();
        put32(row, 56, mine.iter().filter(|r| r[0] != 0).count());
        put64(row, 64, mine.iter().map(|r| u32_at(r, 32) as u64).sum());
        let footer = (u64_at(row, 24) + u64_at(row, 32)) as usize - TICK - u32_at(row, 292);
        bytes[footer + CONTENT..][..32].copy_from_slice(&bank[..32]);
    }
    fs::write(dir.join("slots.idx"), rows).unwrap();
    fs::write(dir.join("blocks.bin"), bytes).unwrap();
    fs::write(dir.join("receipts.bin"), receipts).unwrap();
    println!("filled: {count} bank hashes, {} receipts", receipts.len() / RECEIPT);
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match &args.iter().map(|a| &a[..]).collect::<Vec<_>>()[..] {
        ["make", from, to, rest @ ..] => make(from.as_ref(), to.as_ref(), rest.first().map_or(64, |n| n.parse().unwrap())),
        ["check", dir, off, on] => check(dir.as_ref(), off.as_ref(), on.as_ref()),
        ["fill", dir, record] => fill(dir.as_ref(), record.as_ref()),
        _ => panic!("chain make FROM TO [BLOCKS] | check DIR OFF ON | fill DIR RECORD"),
    }
}
