// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0
//
// oneby WINDOW FLAT OUT : the transactions of a window, one after the other, on lean-svm-jit. One line for each: units and outcome
use lean_svm_jit::{memory::RuntimeAccount, syscalls::RentData, LiteSVM};
use solana_address::Address;
use solana_message::{compiled_instruction::CompiledInstruction, legacy::Message, MessageHeader, VersionedMessage};
use solana_transaction::versioned::VersionedTransaction;
use std::{collections::{HashMap, HashSet}, fmt::Write, fs};

const V3: Address = Address::from_str_const("BPFLoaderUpgradeab1e11111111111111111111111");
const V1: Address = Address::from_str_const("BPFLoader1111111111111111111111111111111111");
const RENT: Address = Address::from_str_const("SysvarRent111111111111111111111111111111111");

struct R<'a>(&'a [u8]);
impl<'a> R<'a> {
    fn take(&mut self, n: usize) -> &'a [u8] { let (a, b) = self.0.split_at(n); self.0 = b; a }
    fn u8(&mut self) -> u8 { self.take(1)[0] }
    fn u32(&mut self) -> usize { u32::from_le_bytes(self.take(4).try_into().unwrap()) as usize }
    fn u64(&mut self) -> u64 { u64::from_le_bytes(self.take(8).try_into().unwrap()) }
    fn key(&mut self) -> Address { Address::new_from_array(self.take(32).try_into().unwrap()) }
    fn short(&mut self) -> usize { let mut v = 0; for i in 0.. { let b = self.u8() as usize; v |= (b & 127) << (7 * i); if b < 128 { break } } v }
}
fn transaction(b: &[u8]) -> VersionedTransaction {
    let mut r = R(b);
    let signatures = (0..r.short()).map(|_| <[u8; 64]>::try_from(r.take(64)).unwrap().into()).collect();
    let header = MessageHeader { num_required_signatures: r.u8(), num_readonly_signed_accounts: r.u8(), num_readonly_unsigned_accounts: r.u8() };
    let account_keys = (0..r.short()).map(|_| r.key()).collect();
    let recent_blockhash = <[u8; 32]>::try_from(r.take(32)).unwrap().into();
    let instructions = (0..r.short()).map(|_| {
        let program_id_index = r.u8(); let n = r.short(); let accounts = r.take(n).to_vec(); let n = r.short();
        CompiledInstruction { program_id_index, accounts, data: r.take(n).to_vec() }
    }).collect();
    assert!(r.0.is_empty());
    VersionedTransaction { signatures, message: VersionedMessage::Legacy(Message { header, account_keys, recent_blockhash, instructions }) }
}
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let read = |f: &str| fs::read(format!("{}/{f}", a[1])).unwrap();
    let (index, data) = (read("accounts.idx"), read("accounts.bin"));
    let mut accounts: HashMap<[u8; 32], RuntimeAccount> = HashMap::new();
    for row in index.chunks(104) {
        let mut r = R(row);
        let (key, owner, lamports, rent_epoch, at, len, executable, there) = (r.key(), r.key(), r.u64(), r.u64(), r.u64() as usize, r.u32(), r.u8(), r.u8());
        if there != 0 { accounts.insert(key.to_bytes(), RuntimeAccount { lamports, data: data[at..at + len].to_vec(), owner: owner.to_bytes(), executable: executable != 0, rent_epoch }); }
    }
    let flat = fs::read(&a[2]).unwrap();
    let mut r = R(&flat);
    let blocks: Vec<(u64, Vec<VersionedTransaction>)> = (0..r.u32()).map(|_| (r.u64(), (0..r.u32()).map(|_| { let n = r.u32(); transaction(r.take(n)) }).collect())).collect();
    let mut svm = LiteSVM::new().with_blockhash_check(false);
    #[cfg(feature = "upgrade")] { svm.engine.simd_0706 = std::env::var("OFF").is_err(); }
    let rent = &accounts[&RENT.to_bytes()].data;
    svm.engine.set_rent(RentData { lamports_per_byte_year: u64::from_le_bytes(rent[..8].try_into().unwrap()), exemption_threshold: f64::from_le_bytes(rent[8..16].try_into().unwrap()), burn_percent: rent[16] });
    // the programs that are called, with the code that their accounts have
    let named: HashSet<[u8; 32]> = blocks.iter().flat_map(|b| &b.1).flat_map(|t| t.message.static_account_keys()).map(|k| k.to_bytes()).collect();
    let (mut loaded, mut refused) = (0, 0);
    for key in &named {
        let Some(x) = accounts.get(key).filter(|x| x.executable) else { continue };
        let code = if x.owner == V1.to_bytes() { &x.data[..] } else if x.owner == V3.to_bytes() && x.data[..4] == [2, 0, 0, 0] { &accounts[&x.data[4..36]].data[45..] } else { continue };
        if svm.engine.add_program_bytes(*key, code).is_ok() { loaded += 1 } else { refused += 1 }
    }
    for (k, x) in accounts { svm.engine.accounts.insert(k, x); }
    let mut out = String::new();
    for (slot, transactions) in blocks {
        svm.warp_to_slot(slot);
        for t in transactions {
            let payer = t.message.static_account_keys()[0].to_bytes();
            let result = svm.send_transaction(t);
            let left = svm.engine.accounts.get(&payer).map_or(0, |a| a.lamports);
            match result {
                Ok(m) => writeln!(out, "{} {left} ok", m.compute_units_consumed),
                Err(e) => writeln!(out, "{} {left} {:?}", e.meta.compute_units_consumed, e.err),
            }.unwrap();
        }
    }
    fs::write(&a[3], out).unwrap();
    println!("{loaded} programs loaded, {refused} refused");
}
