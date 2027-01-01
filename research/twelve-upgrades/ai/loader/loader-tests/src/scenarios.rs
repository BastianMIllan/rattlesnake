// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! What is tried: good cases, careless ones and hostile ones. The bytes of instructions and accounts are written down here by hand, so nothing
//! between a test and the loader corrects them.

use {
    crate::{
        ALL, DEPLOY, EXTEND, WRITE,
        chain::{SOL, Scenario, Tx, key},
        elf,
    },
    solana_account::{Account, AccountSharedData, WritableAccount},
    solana_instruction::{AccountMeta, Instruction},
    solana_pubkey::Pubkey,
    solana_sdk_ids::{bpf_loader_upgradeable, system_program, sysvar},
    solana_system_interface::instruction as system,
};

pub const PROGRAM_LEN: usize = 36;
pub const BUFFER_HEAD: usize = 37;
pub const DATA_HEAD: usize = 45;
/// tag, offset and length in front of the payload of a `Write`
pub const WRITE_HEAD: usize = 16;

pub fn loader_id() -> Pubkey {
    bpf_loader_upgradeable::id()
}
pub fn rent(len: usize) -> u64 {
    solana_genesis_config::GenesisConfig::default().rent.minimum_balance(len)
}
pub fn programdata(program: &Pubkey) -> Pubkey {
    Pubkey::find_program_address(&[program.as_ref()], &loader_id()).0
}
pub fn w(k: Pubkey) -> AccountMeta {
    AccountMeta::new(k, false)
}
pub fn ws(k: Pubkey) -> AccountMeta {
    AccountMeta::new(k, true)
}
pub fn r(k: Pubkey) -> AccountMeta {
    AccountMeta::new_readonly(k, false)
}
pub fn rs(k: Pubkey) -> AccountMeta {
    AccountMeta::new_readonly(k, true)
}
pub fn loader(data: Vec<u8>, accounts: Vec<AccountMeta>) -> Instruction {
    Instruction { program_id: loader_id(), accounts, data }
}
pub fn payload(n: usize) -> Vec<u8> {
    (0..n).map(|i| (i % 251) as u8 + 1).collect()
}

// ---------------------------------------------------------------- data of instructions
/// `says`: the length that stands in front of the payload
pub fn write_data(offset: u32, says: u64, payload: &[u8]) -> Vec<u8> {
    [&1u32.to_le_bytes()[..], &offset.to_le_bytes(), &says.to_le_bytes(), payload].concat()
}
pub fn deploy_data(max: u64) -> Vec<u8> {
    [&2u32.to_le_bytes()[..], &max.to_le_bytes()].concat()
}
pub fn extend_data(more: u32) -> Vec<u8> {
    [6u32.to_le_bytes(), more.to_le_bytes()].concat()
}
pub fn tag(n: u32) -> Vec<u8> {
    n.to_le_bytes().to_vec()
}

// ---------------------------------------------------------------- accounts
pub fn account(lamports: u64, data: Vec<u8>, owner: Pubkey, executable: bool) -> AccountSharedData {
    Account { lamports, data, owner, executable, rent_epoch: u64::MAX }.into()
}
pub fn wallet(lamports: u64) -> AccountSharedData {
    account(lamports, vec![], system_program::id(), false)
}
fn option(k: Option<Pubkey>) -> Vec<u8> {
    k.map_or(vec![0; 33], |k| [&[1u8][..], k.as_ref()].concat())
}
pub fn buffer(authority: Option<Pubkey>, bytes: &[u8]) -> AccountSharedData {
    let data = [&tag(1)[..], &option(authority), bytes].concat();
    account(rent(data.len()), data, loader_id(), false)
}
/// a program account that `DeployWithMaxDataLen` may fill
pub fn empty_program() -> AccountSharedData {
    account(rent(PROGRAM_LEN), vec![0; PROGRAM_LEN], loader_id(), false)
}
/// a program that was deployed in slot 0, `room` bytes longer than its file
pub fn deployed(name: &str, authority: Option<Pubkey>, elf: &[u8], room: usize) -> Vec<(Pubkey, AccountSharedData)> {
    let (program, at) = (key(name), programdata(&key(name)));
    let data = [&tag(3)[..], &0u64.to_le_bytes(), &option(authority), elf, &vec![0; room]].concat();
    vec![
        (program, account(rent(PROGRAM_LEN), [&tag(2)[..], at.as_ref()].concat(), loader_id(), true)),
        (at, account(rent(data.len()), data, loader_id(), false)),
    ]
}
fn caller() -> Vec<(Pubkey, AccountSharedData)> {
    deployed("caller", None, elf("caller"), 0)
}
/// The program "caller" calls the last of these accounts with the others and with the data behind `mode`.
fn by_call(mode: Vec<u8>, inner: Instruction) -> Instruction {
    let data = [mode, inner.data].concat();
    Instruction { program_id: key("caller"), accounts: [inner.accounts, vec![r(inner.program_id)]].concat(), data }
}
pub fn invoke(program: &str) -> Instruction {
    Instruction { program_id: key(program), accounts: vec![r(key("fees"))], data: vec![] }
}

// ---------------------------------------------------------------- SIMD-0648
/// One `Write` into a buffer with room for `room` bytes.
pub struct Write {
    pub offset: u32,
    pub says: u64,
    pub payload: Vec<u8>,
    pub room: usize,
    pub accounts: Option<Vec<AccountMeta>>,
    pub signers: Vec<&'static str>,
    pub buffer: Option<AccountSharedData>,
    /// bytes behind the instruction
    pub behind: usize,
}
impl Write {
    pub fn of(n: usize) -> Self {
        Self { offset: 0, says: n as u64, payload: payload(n), room: n, accounts: None, signers: vec!["authority"], buffer: None, behind: 0 }
    }
    pub fn instruction(&self) -> Instruction {
        let accounts = self.accounts.clone().unwrap_or_else(|| vec![w(key("buffer")), rs(key("authority"))]);
        loader([write_data(self.offset, self.says, &self.payload), vec![0xEE; self.behind]].concat(), accounts)
    }
    pub fn scenario(&self, name: &str, touches: u8, change: impl Fn(Tx) -> Tx) -> Scenario {
        let start = self.buffer.clone().unwrap_or_else(|| buffer(Some(key("authority")), &vec![0; self.room]));
        Scenario {
            name: format!("write/{name}"),
            touches,
            accounts: vec![(key("buffer"), start), (key("authority"), wallet(SOL))],
            blocks: vec![vec![change(Tx::new(vec![self.instruction()], &self.signers))]],
            ..Scenario::default()
        }
    }
}
/// The most bytes that one transaction can bring into a buffer. The authority pays the fee, so the message has three keys.
pub fn most(limit: usize, format: impl Fn(Tx) -> Tx) -> usize {
    let size = |n: usize| {
        let tx = format(Tx::new(vec![Write::of(n).instruction()], &["authority"])).paid_by("authority");
        tx.bytes(solana_hash::Hash::default()).len()
    };
    let n = (0..limit).rev().find(|n| size(*n) <= limit).unwrap();
    assert_eq!(size(n), limit);
    n
}
pub fn most_in_v1() -> usize {
    most(4096, Tx::v1)
}
pub fn writes() -> Vec<Scenario> {
    let mut all = vec![];
    let authority = Some(key("authority"));
    let v1 = |tx: Tx| tx.v1();
    // more than 1232 bytes of instruction: only then the feature matters
    let long = |n: usize| if WRITE_HEAD + n > 1232 { WRITE } else { 0 };
    for n in [0, 1, 500, most(1232, |tx| tx)] {
        all.push(Write::of(n).scenario(&format!("legacy-{n}"), 0, |tx| tx.paid_by("authority")));
    }
    for n in [0, 1, 1000, 1215, 1216, 1217, 1218, 1232, 2048, 3000, most_in_v1()] {
        all.push(Write::of(n).scenario(&format!("v1-{n}"), long(n), |tx| v1(tx).paid_by("authority")));
    }
    // More than any transaction of today can carry; the last ones are far more than a call may bring. A message cannot say that it has more.
    for n in [4000, 10_224, 10_225, 20_000, u16::MAX as usize - WRITE_HEAD] {
        all.push(Write::of(n).scenario(&format!("raw-{n}"), WRITE, Tx::raw));
    }
    for n in [100, 3000] {
        // the length in front of the payload is wrong
        let lies = [0, 1, n - 1, n + 1, 1231, 1232, 1233, 3001, 10_240, 1 << 20, 4 << 20, (4 << 20) + 1, 10 << 20, 1 << 30, 1 << 40, 1 << 62];
        let more = [u32::MAX as u64, 1 << 32, (1 << 32) + 100, 1 << 63, u64::MAX - 15, u64::MAX];
        let lies: std::collections::BTreeSet<u64> = lies.map(|x| x as u64).into_iter().chain(more).collect();
        for says in lies {
            let touches = if says <= n as u64 { long(says as usize) } else { 0 };
            all.push(Write { says, room: 3000, ..Write::of(n) }.scenario(&format!("v1-{n}-says-{says}"), touches, v1));
        }
        for cut in [0, 3, 4, 5, 8, 12, 15] {
            let mut s = Write::of(n).scenario(&format!("v1-{n}-cut-to-{cut}"), 0, v1);
            s.blocks[0][0].instructions[0].data.truncate(cut);
            all.push(s);
        }
        let on = long(n);
        let case = |name: &str, w: Write| w.scenario(&format!("v1-{n}-{name}"), on, v1);
        let of = || Write::of(n);
        all.push(case("bytes-behind", Write { behind: 500, ..of() }));
        all.push(case("middle", Write { offset: 77, room: n + 100, ..of() }));
        all.push(case("exactly-to-the-end", Write { offset: 100, room: n + 100, ..of() }));
        all.push(case("one-too-far", Write { offset: 101, room: n + 100, ..of() }));
        all.push(case("offset-max", Write { offset: u32::MAX, room: n + 100, ..of() }));
        all.push(case("no-accounts", Write { accounts: Some(vec![]), signers: vec![], ..of() }));
        all.push(case("one-account", Write { accounts: Some(vec![w(key("buffer"))]), signers: vec![], ..of() }));
        all.push(case("other-authority", Write { accounts: Some(vec![w(key("buffer")), rs(key("other"))]), signers: vec!["other"], ..of() }));
        all.push(case("unsigned", Write { accounts: Some(vec![w(key("buffer")), r(key("authority"))]), signers: vec![], ..of() }));
        all.push(case("readonly-buffer", Write { accounts: Some(vec![r(key("buffer")), rs(key("authority"))]), ..of() }));
        all.push(case("same-account-twice", Write { accounts: Some(vec![w(key("buffer")), w(key("buffer"))]), signers: vec![], ..of() }));
        all.push(case("final-buffer", Write { buffer: Some(buffer(None, &vec![0; n])), ..of() }));
        all.push(case("empty-account", Write { buffer: Some(account(SOL, vec![], loader_id(), false)), ..of() }));
        all.push(case("fresh-account", Write { buffer: Some(account(SOL, vec![0; 5000], loader_id(), false)), ..of() }));
        all.push(case("foreign-buffer", Write { buffer: Some(account(SOL, [&tag(1)[..], &option(authority), &vec![0; n]].concat(), key("other"), false)), ..of() }));
        let program = [&tag(3)[..], &0u64.to_le_bytes(), &option(authority), &vec![0; n]].concat();
        all.push(case("programdata", Write { buffer: Some(account(SOL, program, loader_id(), false)), ..of() }));
        for units in [2369, 2370] {
            all.push(of().scenario(&format!("v1-{n}-units-{units}"), on, |tx| tx.v1().units(units)));
        }
    }
    // By a call the loader takes no `Write` at all, however long it is.
    for (n, says) in [(100, 100), (1217, 1217), (5000, 5000), (10_224, 10_224), (10_225, 10_225), (5000, 5001), (5000, u32::MAX)] {
        let inner = Instruction { data: vec![], ..Write::of(0).instruction() };
        let mode = [&[1u8][..], &(n as u32).to_le_bytes(), &says.to_le_bytes()].concat();
        let mut s = Write { room: n, ..Write::of(0) }.scenario(&format!("by-call-{n}-says-{says}"), 0, |tx| tx);
        s.accounts.extend(caller());
        s.blocks = vec![vec![Tx::new(vec![by_call(mode, inner)], &["authority"])]];
        all.push(s);
    }
    // two long ones in one transaction, the second one is wrong: nothing of the first one stays
    let mut s = Write { room: 3000, ..Write::of(1300) }.scenario("v1-second-fails", WRITE, v1);
    s.blocks[0][0].instructions.push(Write { offset: 2000, ..Write::of(1300) }.instruction());
    all.push(s);
    // a whole program: buffer, long writes, deployment, and it runs in the next block
    let file = elf("large");
    let size = 3700;
    let len = BUFFER_HEAD + file.len();
    let make = vec![
        system::create_account(&key("payer"), &key("buffer"), rent(len), len as u64, &loader_id()),
        loader(tag(0), vec![w(key("buffer")), r(key("authority"))]),
    ];
    let mut first = vec![Tx::new(make, &["payer", "buffer"])];
    for (i, part) in file.chunks(size).enumerate() {
        let one = Write { offset: (i * size) as u32, payload: part.to_vec(), says: part.len() as u64, ..Write::of(0) };
        first.push(Tx::new(vec![one.instruction()], &["authority"]).v1());
    }
    let deploy = Deploy { max: file.len(), ..Deploy::default() };
    all.push(Scenario {
        name: "write/whole-program".into(),
        touches: WRITE | DEPLOY,
        accounts: vec![(key("payer"), wallet(10 * SOL)), (key("authority"), wallet(SOL)), (key("program"), empty_program())],
        blocks: vec![first, vec![Tx::new(vec![deploy.instruction()], &["payer", "authority"])], vec![Tx::new(vec![invoke("program")], &[])]],
        ..Scenario::default()
    });
    all
}

// ---------------------------------------------------------------- SIMD-0684
/// One `DeployWithMaxDataLen`.
#[derive(Clone)]
pub struct Deploy {
    /// behind the names of its accounts, for scenarios with several deployments
    pub id: String,
    /// lamports that the ProgramData account has before
    pub prefund: u64,
    /// the account at place 0
    pub payer: Pubkey,
    pub signed: bool,
    pub writable: bool,
    pub payer_account: AccountSharedData,
    pub buffer_lamports: Option<u64>,
    pub elf: &'static [u8],
    pub max: usize,
    /// the ProgramData account is writable
    pub open: bool,
}
impl Default for Deploy {
    fn default() -> Self {
        Self {
            id: String::new(),
            prefund: 0,
            payer: key("payer"),
            signed: true,
            writable: true,
            payer_account: wallet(10 * SOL),
            buffer_lamports: None,
            elf: elf("small"),
            max: elf("small").len(),
            open: true,
        }
    }
}
impl Deploy {
    pub fn required(&self) -> u64 {
        rent(DATA_HEAD + self.max)
    }
    /// one of its accounts
    pub fn key(&self, what: &str) -> Pubkey {
        key(&format!("{what}{}", self.id))
    }
    pub fn at(&self) -> Pubkey {
        programdata(&self.key("program"))
    }
    pub fn metas(&self) -> Vec<AccountMeta> {
        vec![
            AccountMeta { pubkey: self.payer, is_signer: self.signed, is_writable: self.writable },
            AccountMeta { pubkey: self.at(), is_signer: false, is_writable: self.open },
            w(self.key("program")),
            w(self.key("buffer")),
            r(sysvar::rent::id()),
            r(sysvar::clock::id()),
            r(system_program::id()),
            rs(self.key("authority")),
        ]
    }
    pub fn instruction(&self) -> Instruction {
        loader(deploy_data(self.max as u64), self.metas())
    }
    pub fn buffer(&self) -> AccountSharedData {
        let mut b = buffer(Some(self.key("authority")), self.elf);
        if let Some(lamports) = self.buffer_lamports {
            b.set_lamports(lamports);
        }
        b
    }
    pub fn accounts(&self) -> Vec<(Pubkey, AccountSharedData)> {
        let mut all = vec![(self.key("authority"), wallet(SOL)), (self.key("program"), empty_program()), (self.key("buffer"), self.buffer())];
        if !all.iter().any(|a| a.0 == self.payer) && self.payer != self.at() && self.payer_account != AccountSharedData::default() {
            all.push((self.payer, self.payer_account.clone()));
        }
        if self.prefund > 0 {
            all.push((self.at(), wallet(self.prefund)));
        }
        all
    }
    /// names of those who sign, beside the one who pays the fee
    pub fn signers(&self) -> Vec<String> {
        let payer = self.signed && self.payer == self.key("payer");
        [format!("authority{}", self.id)].into_iter().chain(payer.then(|| format!("payer{}", self.id))).collect()
    }
    pub fn tx(&self) -> Tx {
        let signers = self.signers();
        Tx::new(vec![self.instruction()], &signers.iter().map(|s| s.as_str()).collect::<Vec<_>>())
    }
    pub fn scenario(&self, name: &str) -> Scenario {
        Scenario {
            name: format!("deploy/{name}"),
            touches: DEPLOY,
            accounts: self.accounts(),
            // if it was deployed it runs in the next block
            blocks: vec![vec![self.tx()], vec![Tx::new(vec![invoke(&format!("program{}", self.id))], &[])]],
            ..Scenario::default()
        }
    }
}
pub fn deploys() -> Vec<Scenario> {
    let mut all = vec![];
    let need = Deploy::default().required();
    let lone = rent(0);
    let amounts = [0, 1, lone - 1, lone, need - lone, need - 1, need, need + 1, 3 * need, 50 * SOL];
    for prefund in amounts {
        let base = Deploy { prefund, ..Deploy::default() };
        all.push(base.scenario(&format!("prefund-{prefund}")));
        all.push(Deploy { signed: false, ..base.clone() }.scenario(&format!("prefund-{prefund}-unsigned")));
        all.push(Deploy { writable: false, ..base.clone() }.scenario(&format!("prefund-{prefund}-readonly")));
        all.push(Deploy { signed: false, writable: false, ..base.clone() }.scenario(&format!("prefund-{prefund}-unsigned-readonly")));
        all.push(Deploy { open: false, ..base.clone() }.scenario(&format!("prefund-{prefund}-programdata-readonly")));
        all.push(Deploy { payer: key("authority"), ..base.clone() }.scenario(&format!("prefund-{prefund}-authority-pays")));
        all.push(Deploy { payer: key("fees"), signed: true, ..base.clone() }.scenario(&format!("prefund-{prefund}-fee-payer-pays")));
        all.push(Deploy { max: base.max + 5000, ..base.clone() }.scenario(&format!("prefund-{prefund}-more-room")));
        // the file is not a program: it fails after the ProgramData account was made
        all.push(Deploy { elf: b"not a program at all", max: 20, ..base.clone() }.scenario(&format!("prefund-{prefund}-no-program")));
        // somebody who never existed and never signs gets what was in the buffer
        all.push(Deploy { payer_account: AccountSharedData::default(), signed: false, ..base.clone() }.scenario(&format!("prefund-{prefund}-nobody")));
        let mut without = base.scenario(&format!("prefund-{prefund}-no-system-program"));
        without.blocks[0][0].instructions[0].accounts[6] = r(key("other"));
        all.push(without);
        // the other feature on which the text depends is not active
        let mut old = base.scenario(&format!("prefund-{prefund}-without-0312"));
        old.without = vec![agave_feature_set::create_account_allow_prefund::id()];
        all.push(old);
        let mut free = base.scenario(&format!("prefund-{prefund}-no-rent"));
        free.no_rent = true;
        all.push(free);
        for payer in ["programdata", "program", "buffer", "clock", "system", "loader"] {
            let k = match payer {
                "programdata" => base.at(),
                "clock" => sysvar::clock::id(),
                "system" => system_program::id(),
                "loader" => loader_id(),
                name => key(name),
            };
            let mut s = Deploy { payer: k, signed: false, ..base.clone() }.scenario(&format!("prefund-{prefund}-payer-is-{payer}"));
            // those are in every bank already
            s.accounts.retain(|a| ![sysvar::clock::id(), system_program::id(), loader_id()].contains(&a.0));
            all.push(s);
        }
        for (what, start) in [
            ("has-data", account(10 * SOL, vec![7; 80], system_program::id(), false)),
            ("is-foreign", account(10 * SOL, vec![7; 80], key("other"), false)),
            ("is-poor", wallet(lone)),
        ] {
            for signed in [true, false] {
                // what is in the buffer is not enough for so much room
                let max = if what == "is-poor" { base.max + 5000 } else { base.max };
                let d = Deploy { payer_account: start.clone(), signed, max, ..base.clone() };
                all.push(d.scenario(&format!("prefund-{prefund}-payer-{what}{}", if signed { "" } else { "-unsigned" })));
            }
        }
    }
    // the payer has nothing, but the buffer has enough: it is emptied first
    for prefund in [0, need / 2, need] {
        for more in [-1i64, 0, 1] {
            let missing = need.saturating_sub(prefund);
            let d = Deploy {
                prefund,
                payer_account: wallet(lone),
                buffer_lamports: Some((missing + lone).saturating_add_signed(more).max(rent(BUFFER_HEAD + elf("small").len()))),
                ..Deploy::default()
            };
            all.push(d.scenario(&format!("prefund-{prefund}-buffer-pays-{more}")));
        }
    }
    // the payer is the ProgramData account itself: what the buffer has arrives there before the call
    for have in [need - 1, need, need + 1] {
        for prefund in [0, 1, lone] {
            let d = Deploy { prefund, payer: Deploy::default().at(), signed: false, buffer_lamports: Some(have - prefund), max: elf("small").len(), ..Deploy::default() };
            // the buffer needs its own rent
            if have - prefund >= rent(BUFFER_HEAD + d.elf.len()) {
                all.push(d.scenario(&format!("prefund-{prefund}-payer-is-programdata-buffer-has-{}", have - prefund)));
            }
        }
    }
    // Something else than lamports is there already. No chain gets there by itself, the loader must not trust that.
    let taken: [(&str, AccountSharedData); 5] = [
        ("foreign", account(need, vec![], key("other"), false)),
        ("foreign-with-data", account(need, vec![1; 100], key("other"), false)),
        ("system-with-data", account(need, vec![1; 100], system_program::id(), false)),
        ("loader-with-data", account(need, vec![3; 100], loader_id(), false)),
        ("loader-empty", account(need, vec![], loader_id(), false)),
    ];
    for (what, start) in taken {
        for signed in [true, false] {
            let d = Deploy { signed, ..Deploy::default() };
            let mut s = d.scenario(&format!("taken-by-{what}{}", if signed { "" } else { "-unsigned" }));
            s.accounts.push((d.at(), start.clone()));
            all.push(s);
        }
    }
    // Wrong in another way: it fails before the ProgramData account is made, with and without the feature in the same way.
    for prefund in [0, need] {
        let base = Deploy { prefund, ..Deploy::default() };
        // more than 1232 bytes of instruction, but only 12 of them are read
        let mut s = base.scenario(&format!("prefund-{prefund}-bytes-behind"));
        s.blocks[0][0].instructions[0].data.extend(vec![0xEE; 1500]);
        s.blocks[0][0] = s.blocks[0][0].clone().v1();
        all.push(s);
        let mut wrong = |name: &str, change: &dyn Fn(&mut Scenario)| {
            let mut s = base.scenario(&format!("prefund-{prefund}-wrong-{name}"));
            s.touches = 0;
            change(&mut s);
            all.push(s);
        };
        let data = |s: &mut Scenario, d: Vec<u8>| s.blocks[0][0].instructions[0].data = d;
        let meta = |s: &mut Scenario, i: usize, m: AccountMeta| s.blocks[0][0].instructions[0].accounts[i] = m;
        wrong("max-0", &|s| data(s, deploy_data(0)));
        wrong("max-one-too-small", &|s| data(s, deploy_data(elf("small").len() as u64 - 1)));
        wrong("max-one-too-large", &|s| data(s, deploy_data((10 << 20) - 44)));
        wrong("max-of-all", &|s| data(s, deploy_data(u64::MAX)));
        wrong("max-cut", &|s| data(s, deploy_data(1000)[..11].to_vec()));
        wrong("other-address", &|s| meta(s, 1, w(key("other"))));
        wrong("authority-unsigned", &|s| {
            meta(s, 7, r(key("authority")));
            s.blocks[0][0].signers.retain(|n| n != "authority");
        });
        wrong("other-authority", &|s| {
            meta(s, 7, rs(key("other")));
            s.blocks[0][0].signers.retain(|n| n != "authority");
            s.blocks[0][0].signers.push("other".into());
        });
        wrong("buffer-readonly", &|s| meta(s, 3, r(key("buffer"))));
        wrong("no-rent", &|s| meta(s, 4, r(key("other"))));
        wrong("no-clock", &|s| meta(s, 5, r(key("other"))));
        wrong("seven-accounts", &|s| {
            s.blocks[0][0].instructions[0].accounts.pop();
            s.blocks[0][0].signers.retain(|n| n != "authority");
        });
        wrong("three-accounts", &|s| {
            s.blocks[0][0].instructions[0].accounts.truncate(3);
            s.blocks[0][0].signers.retain(|n| n != "authority");
        });
        wrong("program-poor", &|s| s.accounts.iter_mut().find(|a| a.0 == key("program")).unwrap().1.set_lamports(rent(PROGRAM_LEN) - 1));
        wrong("by-call", &|s| {
            s.accounts.extend(caller());
            let inner = s.blocks[0][0].instructions[0].clone();
            s.blocks[0][0].instructions[0] = by_call(vec![0], inner);
        });
        wrong("units", &|s| s.blocks[0][0] = s.blocks[0][0].clone().v1().units(2369));
    }
    // the largest program; no more and no less compute units than it takes
    let big = Deploy { max: (10 << 20) - DATA_HEAD, payer_account: wallet(100 * SOL), ..Deploy::default() };
    all.push(big.scenario("largest"));
    all.push(Deploy { prefund: big.required() - 1, ..big.clone() }.scenario("largest-prefunded"));
    for units in [2519, 2520] {
        for prefund in [0, need] {
            let mut s = Deploy { prefund, ..Deploy::default() }.scenario(&format!("prefund-{prefund}-units-{units}"));
            s.blocks[0][0] = s.blocks[0][0].clone().v1().units(units);
            all.push(s);
        }
    }
    // the ProgramData account twice, and the lamports arrive in the same transaction
    let unsigned = Deploy { signed: false, ..Deploy::default() };
    let mut s = Deploy { prefund: need, ..unsigned.clone() }.scenario("programdata-named-twice");
    s.blocks[0][0].instructions[0].accounts.push(r(unsigned.at()));
    all.push(s);
    for sent in [need - 1, need, need + 1] {
        let mut s = unsigned.scenario(&format!("sent-in-the-same-transaction-{sent}"));
        s.blocks[0][0].instructions.insert(0, system::transfer(&key("fees"), &unsigned.at(), sent));
        all.push(s);
        let mut s = unsigned.scenario(&format!("sent-one-transaction-earlier-{sent}"));
        s.blocks[0].insert(0, Tx::new(vec![system::transfer(&key("fees"), &unsigned.at(), sent)], &[]));
        all.push(s);
    }
    // what follows: it runs, gets a longer file, is closed, and what was too much comes back; the same address never gets a program again
    let d = Deploy { prefund: need + 12_345, signed: false, ..Deploy::default() };
    let mut s = d.scenario("life");
    s.accounts.push((key("buffer-2"), buffer(Some(key("authority")), elf("large"))));
    s.accounts.push((key("buffer-3"), buffer(Some(key("authority")), elf("small"))));
    s.blocks.push(vec![Tx::new(vec![upgrade("program", "buffer-2", "authority", "spill")], &["authority"])]);
    s.blocks.push(vec![Tx::new(vec![invoke("program")], &[])]);
    s.blocks.push(vec![Tx::new(vec![close(d.at(), "spill", Some("authority"), Some("program"))], &["authority"])]);
    let mut again = d.instruction();
    again.accounts[3] = w(key("buffer-3"));
    s.blocks.push(vec![Tx::new(vec![again.clone()], &["authority"]), Tx::new(vec![invoke("program")], &[])]);
    s.blocks.push(vec![Tx::new(vec![system::transfer(&key("fees"), &d.at(), need)], &[]), Tx::new(vec![again], &["authority"])]);
    all.push(s);
    // the way of the command line tools: the program account is made by the same transaction
    for prefund in [0, need / 3, need, 2 * need] {
        let d = Deploy { prefund, ..Deploy::default() };
        let mut s = d.scenario(&format!("prefund-{prefund}-as-the-tools-do"));
        s.accounts.retain(|a| a.0 != key("program"));
        s.blocks[0][0].instructions.insert(0, system::create_account(&key("payer"), &key("program"), rent(PROGRAM_LEN), PROGRAM_LEN as u64, &loader_id()));
        s.blocks[0][0].signers.push("program".into());
        all.push(s);
    }
    all
}
pub fn upgrade(program: &str, buffer: &str, authority: &str, spill: &str) -> Instruction {
    let metas = vec![
        w(programdata(&key(program))),
        w(key(program)),
        w(key(buffer)),
        w(key(spill)),
        r(sysvar::rent::id()),
        r(sysvar::clock::id()),
        rs(key(authority)),
    ];
    loader(tag(3), metas)
}
pub fn close(what: Pubkey, to: &str, authority: Option<&str>, program: Option<&str>) -> Instruction {
    let metas = [w(what), w(key(to))].into_iter().chain(authority.map(|a| rs(key(a)))).chain(program.map(|p| w(key(p))));
    loader(tag(5), metas.collect())
}
/// `new`: None makes it final. The tag 7 wants the signature of the new one.
pub fn authority(what: Pubkey, now: Pubkey, new: Option<Pubkey>, checked: bool) -> Instruction {
    let new = new.map(|k| AccountMeta::new_readonly(k, checked));
    loader(tag(if checked { 7 } else { 4 }), [w(what), rs(now)].into_iter().chain(new).collect())
}

// ---------------------------------------------------------------- SIMD-0685
pub fn extend_metas(program: &str, payer: Option<&str>) -> Vec<AccountMeta> {
    let payer = payer.map(|p| vec![r(system_program::id()), ws(key(p))]).unwrap_or_default();
    [vec![w(programdata(&key(program))), w(key(program))], payer].concat()
}
pub fn extends() -> Vec<Scenario> {
    let mut all = vec![];
    let accounts = |authority: Option<Pubkey>| {
        let mut all = deployed("program", authority, elf("small"), 0);
        all.extend(caller());
        all.push((key("payer"), wallet(10 * SOL)));
        all.push((key("authority"), wallet(SOL)));
        all
    };
    let signer = Some(key("authority"));
    let mut add = |name: &str, touches: u8, data: Vec<u8>, metas: Vec<AccountMeta>, signers: &[&str]| {
        all.push(Scenario {
            name: format!("extend/{name}"),
            touches,
            accounts: accounts(if name.starts_with("final") { None } else { signer }),
            // it still runs in the same block only if nothing has happened to it
            blocks: vec![
                vec![Tx::new(vec![loader(data, metas)], signers), Tx::new(vec![invoke("program")], &[])],
                vec![Tx::new(vec![invoke("program")], &[])],
            ],
            ..Scenario::default()
        })
    };
    let good = || extend_metas("program", Some("payer"));
    for more in [0, 1, 10_239, 10_240, 10_241, 100_000, (10 << 20) - 45 - elf("small").len() as u32, 10 << 20, i32::MAX as u32, u32::MAX] {
        add(&format!("by-{more}"), EXTEND, extend_data(more), good(), &["payer"]);
    }
    // cut: it was no instruction before, either
    for cut in [4, 5, 7] {
        add(&format!("cut-to-{cut}"), 0, extend_data(10_240)[..cut].to_vec(), good(), &["payer"]);
    }
    add("bytes-behind", EXTEND, [extend_data(10_240), vec![9; 300]].concat(), good(), &["payer"]);
    add("no-payer", EXTEND, extend_data(10_240), extend_metas("program", None), &[]);
    add("no-accounts", EXTEND, extend_data(10_240), vec![], &[]);
    add("one-account", EXTEND, extend_data(10_240), good()[..1].to_vec(), &[]);
    add("unsigned", EXTEND, extend_data(10_240), [&good()[..3], &[w(key("payer"))]].concat(), &[]);
    add("other-program", EXTEND, extend_data(10_240), [&good()[..1], &[w(key("caller"))], &good()[2..]].concat(), &["payer"]);
    add("not-a-program", EXTEND, extend_data(10_240), [&[w(key("other")), w(key("other"))], &good()[2..]].concat(), &["payer"]);
    add("readonly", EXTEND, extend_data(10_240), [&[r(good()[0].pubkey)], &good()[1..]].concat(), &["payer"]);
    add("final", EXTEND, extend_data(10_240), good(), &["payer"]);
    // the numbers beside it mean what they meant
    for other in [8u32, 9, 10, 255, 256, 6 << 8, 6 | 1 << 31, u32::MAX] {
        add(&format!("tag-{other}"), 0, [other.to_le_bytes(), 10_240u32.to_le_bytes()].concat(), good(), &["payer"]);
    }
    let checked = vec![w(programdata(&key("program"))), rs(key("authority")), rs(key("other"))];
    add("tag-7", 0, tag(7), checked, &["authority", "other"]);

    let base = || accounts(signer);
    let mut scenario = |name: &str, touches: u8, blocks: Vec<Vec<Tx>>, more: Vec<(Pubkey, AccountSharedData)>| {
        all.push(Scenario { name: format!("extend/{name}"), touches, accounts: [base(), more].concat(), blocks, ..Scenario::default() })
    };
    let extend = || loader(extend_data(10_240), good());
    let run = || Tx::new(vec![invoke("program")], &[]);
    scenario("by-call", 0, vec![vec![Tx::new(vec![by_call(vec![0], extend())], &["payer"]), run()]], vec![]);
    let send = system::transfer(&key("payer"), &key("spill"), SOL);
    scenario("takes-the-rest-with-it", EXTEND, vec![vec![Tx::new(vec![send, extend()], &["payer"]), run()]], vec![]);
    for units in [2369, 2370, 2520] {
        scenario(&format!("units-{units}"), if units < 2370 { 0 } else { EXTEND }, vec![vec![Tx::new(vec![extend()], &["payer"]).v1().units(units)]], vec![]);
    }
    let large = || vec![(key("buffer"), buffer(signer, elf("large")))];
    let up = || Tx::new(vec![upgrade("program", "buffer", "authority", "spill")], &["authority"]);
    // a longer file needs no extension any more (SIMD-0433)
    scenario("not-needed", 0, vec![vec![up(), run()], vec![run()]], large());
    scenario("then-upgrade", EXTEND, vec![vec![Tx::new(vec![extend()], &["payer"])], vec![up(), run()], vec![run()]], large());
    scenario("and-upgrade", EXTEND, vec![vec![Tx::new(vec![extend(), up().instructions[0].clone()], &["payer", "authority"]), run()], vec![run()]], large());
    // without SIMD-0433 there is no other way to a longer file; the text of SIMD-0685 says MUST all the same
    let mut s = Scenario {
        name: "extend/without-0433".into(),
        touches: EXTEND,
        accounts: [base(), large()].concat(),
        without: vec![agave_feature_set::loader_v3_set_program_data_to_elf_length::id()],
        blocks: vec![vec![Tx::new(vec![loader(extend_data(40_000), good())], &["payer"])], vec![up(), run()], vec![run()]],
        ..Scenario::default()
    };
    all.push(s.clone());
    s.name = "extend/without-0433-not-extended".into();
    s.touches = 0;
    s.blocks.remove(0);
    all.push(s);
    // The way that the text describes for a program that has another program as its authority: hand over, upgrade by more than 10 KiB, hand back.
    let (owner, bump) = Pubkey::find_program_address(&[b"auth"], &key("caller"));
    let mut accounts = deployed("program", Some(owner), elf("small"), 0);
    accounts.extend(caller());
    accounts.push((key("authority"), wallet(SOL)));
    accounts.push((key("buffer"), buffer(signer, elf("large"))));
    let data = programdata(&key("program"));
    let out = Instruction { accounts: vec![w(data), r(owner), r(key("authority"))], ..authority(data, owner, None, false) };
    let hand_over = by_call(vec![2, bump, 1], out);
    let back = authority(data, key("authority"), Some(owner), false);
    let all_three = Tx::new(vec![hand_over.clone(), upgrade("program", "buffer", "authority", "spill"), back], &["authority"]);
    let forgets = Tx::new(vec![upgrade("program", "buffer", "authority", "spill")], &["authority"]);
    all.push(Scenario {
        name: "extend/authority-of-a-program".into(),
        touches: 0,
        accounts,
        blocks: vec![vec![forgets, all_three, run()], vec![run()]],
        ..Scenario::default()
    });
    all
}

// ---------------------------------------------------------------- the other instructions of the loader
pub fn others() -> Vec<Scenario> {
    let mut all = vec![];
    let signer = Some(key("authority"));
    let accounts = [
        deployed("program", signer, elf("small"), 100),
        deployed("final-program", None, elf("small"), 0),
        caller(),
        vec![
            (key("authority"), wallet(SOL)),
            (key("payer"), wallet(10 * SOL)),
            (key("buffer"), buffer(signer, elf("seven"))),
            (key("fresh"), account(SOL, vec![0; 500], loader_id(), false)),
        ],
    ]
    .concat();
    let data = programdata(&key("program"));
    let mut list: Vec<(&str, Instruction, Vec<&str>)> = vec![
        ("initialize", loader(tag(0), vec![w(key("fresh")), r(key("authority"))]), vec![]),
        ("initialize-again", loader(tag(0), vec![w(key("buffer")), r(key("authority"))]), vec![]),
        ("upgrade", upgrade("program", "buffer", "authority", "spill"), vec!["authority"]),
        ("upgrade-final", upgrade("final-program", "buffer", "authority", "spill"), vec!["authority"]),
        ("upgrade-other-authority", upgrade("program", "buffer", "other", "spill"), vec!["other"]),
        ("authority", authority(data, key("authority"), Some(key("other")), false), vec!["authority"]),
        ("authority-none", authority(data, key("authority"), None, false), vec!["authority"]),
        ("authority-checked", authority(data, key("authority"), Some(key("other")), true), vec!["authority", "other"]),
        ("authority-of-buffer", authority(key("buffer"), key("authority"), Some(key("other")), false), vec!["authority"]),
        ("close-buffer", close(key("buffer"), "spill", Some("authority"), None), vec!["authority"]),
        ("close-fresh", close(key("fresh"), "spill", None, None), vec![]),
        ("close-program", close(data, "spill", Some("authority"), Some("program")), vec!["authority"]),
        ("close-final", close(programdata(&key("final-program")), "spill", Some("authority"), Some("final-program")), vec!["authority"]),
        ("nothing", loader(vec![], vec![w(key("buffer"))]), vec![]),
    ];
    // Only what an instruction reads counts for the old limit of 1232 bytes: bytes behind it were never looked at, and that stays.
    let long: Vec<_> = list
        .iter()
        .map(|(name, i, signers)| (*name, Instruction { data: [i.data.clone(), vec![0xEE; 1500]].concat(), ..i.clone() }, signers.clone()))
        .collect();
    let called: Vec<_> = list.iter().map(|(name, i, signers)| (*name, by_call(vec![0], i.clone()), signers.clone())).collect();
    for (kind, list) in [("", std::mem::take(&mut list)), ("-bytes-behind", long), ("-by-call", called)] {
        for (name, i, signers) in list {
            let tx = Tx::new(vec![i], &signers).v1();
            let after = ["program", "final-program"].map(|p| Tx::new(vec![invoke(p)], &[])).to_vec();
            let blocks = vec![[vec![tx], after.clone()].concat(), after];
            all.push(Scenario { name: format!("other/{name}{kind}"), touches: 0, accounts: accounts.clone(), blocks, ..Scenario::default() });
        }
    }
    all
}

// ---------------------------------------------------------------- the activation
pub const DAYS: usize = 6;

/// In every block the same: a write of 3000 bytes, a deployment with one lamport on the ProgramData account, one with so many that the payer need not
/// sign, an `ExtendProgram`; the program of each deployment runs one block later.
pub fn days() -> Scenario {
    let mut s = Scenario { name: "days".into(), touches: ALL, ..Scenario::default() };
    for b in 0..DAYS {
        let mut txs = vec![];
        let (written, writer) = (format!("written-{b}"), format!("writer-{b}"));
        let mut write = Write::of(3000);
        write.accounts = Some(vec![AccountMeta::new(key(&written), false), AccountMeta::new_readonly(key(&writer), true)]);
        s.accounts.push((key(&written), buffer(Some(key(&writer)), &[0; 3000])));
        s.accounts.push((key(&writer), wallet(1_000_000_000)));
        txs.push(Tx::new(vec![write.instruction()], &[&writer]).v1());
        for (kind, prefund, signed) in [("a", 1, true), ("b", Deploy::default().required(), false)] {
            let mut d = Deploy { id: format!("-{kind}-{b}"), prefund, signed, ..Deploy::default() };
            d.payer = d.key("payer");
            s.accounts.extend(d.accounts());
            txs.push(d.tx());
        }
        let old = format!("old-{b}");
        s.accounts.extend(deployed(&old, Some(key("nobody")), elf("small"), 0));
        let more = vec![AccountMeta::new(programdata(&key(&old)), false), AccountMeta::new(key(&old), false)];
        let paid = [more, vec![AccountMeta::new_readonly(system_program::id(), false), AccountMeta::new(key("rich"), true)]].concat();
        txs.push(Tx::new(vec![loader(extend_data(10_240), paid)], &["rich"]));
        if b > 0 {
            for kind in ["a", "b"] {
                txs.push(Tx::new(vec![invoke(&format!("program-{kind}-{}", b - 1))], &[]));
            }
        }
        s.blocks.push(txs);
    }
    s.accounts.push((key("rich"), wallet(1_000_000_000_000)));
    s
}

// ---------------------------------------------------------------- by chance
struct Dice(u64);
impl Dice {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ z >> 30).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ z >> 27).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ z >> 31
    }
    fn of(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn one_in(&mut self, n: usize) -> bool {
        self.of(n) == 0
    }
    fn pick<T: Clone>(&mut self, from: &[T]) -> T {
        from[self.of(from.len())].clone()
    }
}
/// Which feature may change something: that follows from the first bytes of the data for the loader.
fn touched(txs: &[Vec<Tx>]) -> u8 {
    let bit = |i: &Instruction| match i.data.first_chunk::<4>().map(|t| u32::from_le_bytes(*t)) {
        Some(1) => WRITE,
        Some(2) => DEPLOY,
        Some(6) => EXTEND,
        _ => 0,
    };
    txs.iter().flatten().flat_map(|tx| &tx.instructions).filter(|i| i.program_id == loader_id()).map(bit).fold(0, |a, b| a | b)
}
/// Instructions of the loader that are nearly right, on accounts that are used again and again.
pub fn by_chance(seed: u64) -> Scenario {
    let mut d = Dice(seed.wrapping_mul(0xD6E8_FEB8_6659_FD93));
    // some scenarios have only one of the three instructions beside the others, so the other two features must not matter there
    let kinds: Vec<usize> = match seed % 4 {
        0 => vec![1, 0, 3, 4, 5, 7, 8],
        1 => vec![2, 2, 2, 0, 3, 5, 8],
        2 => vec![6, 6, 3, 4, 5, 7, 8],
        _ => vec![0, 1, 1, 2, 2, 2, 3, 4, 5, 6, 6, 7, 8, 8],
    };
    let people = ["authority", "other", "payer"];
    let new = ["new-0", "new-1", "new-2", "new-3", "new-4", "new-5"];
    let old = ["old-0", "old-1", "old-2"];
    let buffers = ["buffer-0", "buffer-1", "buffer-2", "buffer-3", "buffer-4", "buffer-5"];
    let files = ["small", "seven", "large"];
    let mut accounts = caller();
    for p in people {
        accounts.push((key(p), wallet(10 * SOL)));
    }
    for (i, p) in new.iter().enumerate() {
        accounts.push((key(p), empty_program()));
        let need = rent(DATA_HEAD + elf(files[i % 3]).len());
        let before = d.pick(&[0, 0, 1, rent(0), need - 1, need, need + 1, 5 * need]);
        if before > 0 {
            accounts.push((programdata(&key(p)), wallet(before)));
        }
    }
    for p in old {
        accounts.extend(deployed(p, Some(key(d.pick(&people))), elf(d.pick(&files)), 0));
    }
    for (i, b) in buffers.iter().enumerate() {
        accounts.push((key(b), buffer(Some(key(d.pick(&["authority", "authority", "other"]))), elf(files[i % 3]))));
    }
    accounts.push((key("fresh"), account(SOL, vec![0; 4000], loader_id(), false)));
    let every: Vec<Pubkey> = accounts.iter().map(|a| a.0).chain([system_program::id(), sysvar::rent::id(), sysvar::clock::id(), loader_id(), key("nobody")]).collect();
    let instruction = |d: &mut Dice| {
        let person = d.pick(&["authority", "authority", "authority", "other"]);
        let b = d.pick(&buffers);
        let (n, o) = (d.pick(&new), d.pick(&old));
        let any = d.pick(&[n, o]);
        let mut i = match d.pick(&kinds) {
            0 => loader(tag(0), vec![w(key(d.pick(&["fresh", b]))), r(key(person))]),
            1 => {
                let len = d.pick(&[0, 10, 700, 1215, 1216, 1217, 2500, 3000]);
                let says = if d.one_in(5) { d.next() >> d.of(64) } else { len as u64 };
                loader(write_data(d.pick(&[0, 0, 5, 500, 25_000]), says, &payload(len)), vec![w(key(b)), rs(key(person))])
            }
            2 => {
                let i = new.iter().position(|x| *x == n).unwrap();
                let (b, file) = (if d.one_in(4) { b } else { buffers[i] }, elf(files[i % 3]));
                let payer = d.pick(&[key("payer"), key("payer"), key(person), programdata(&key(n)), key(n), key(b), key("nobody")]);
                let deploy = Deploy { payer, signed: d.of(3) != 0, writable: !d.one_in(8), max: file.len() + d.pick(&[0, 0, 0, 1, 999]), ..Deploy::default() };
                let mut i = deploy.instruction();
                i.accounts[1] = w(programdata(&key(n)));
                i.accounts[2] = w(key(n));
                i.accounts[3] = w(key(b));
                i.accounts[7] = rs(key(person));
                i
            }
            3 => upgrade(any, b, person, "spill"),
            4 => authority(d.pick(&[programdata(&key(any)), key(b)]), key(person), d.pick(&[None, Some(key("other")), Some(key("authority"))]), false),
            5 => match d.of(2) {
                0 => close(key(d.pick(&["fresh", b])), "spill", Some(person), None),
                _ => close(programdata(&key(any)), "spill", Some(person), Some(any)),
            },
            6 => loader(extend_data(d.pick(&[0, 1, 10_240, 10_240, 20_000, 40_000, u32::MAX])), extend_metas(any, Some("payer"))),
            7 => authority(d.pick(&[programdata(&key(any)), key(b)]), key(person), Some(key(d.pick(&people))), true),
            _ => return invoke(any),
        };
        // one mistake
        if d.one_in(3) && !i.accounts.is_empty() {
            let at = d.of(i.accounts.len());
            match d.of(8) {
                0 => i.accounts[at].is_writable ^= true,
                1 => i.accounts[at].is_signer = false,
                2 => i.accounts[at].pubkey = d.pick(&every),
                3 => i.accounts.truncate(at),
                4 => i.accounts[at] = d.pick(&i.accounts),
                5 => i.data.truncate(d.of(20)),
                6 => i.data.extend(vec![0xEE; d.of(300)]),
                _ => {
                    let at = d.of(i.data.len().min(17));
                    i.data[at] ^= 1 << d.of(8);
                }
            }
        }
        i
    };
    let mut blocks = vec![];
    for _ in 0..4 {
        let mut txs = vec![];
        for _ in 0..10 {
            let mut list = vec![instruction(&mut d)];
            if d.one_in(4) {
                list.push(instruction(&mut d));
            }
            // only these can sign; the others are asked for nothing
            let mut signers: Vec<&str> = vec![];
            for m in list.iter_mut().flat_map(|i| &mut i.accounts) {
                match people.iter().find(|p| key(p) == m.pubkey) {
                    Some(p) if m.is_signer && !signers.contains(p) => signers.push(p),
                    Some(_) => (),
                    None => m.is_signer = false,
                }
            }
            let mut tx = Tx::new(list, &signers).v1();
            if tx.bytes(solana_hash::Hash::default()).len() > 4096 {
                tx.instructions.truncate(1);
                let wanted: Vec<Pubkey> = tx.instructions[0].accounts.iter().filter(|m| m.is_signer).map(|m| m.pubkey).collect();
                tx.signers.retain(|s| s == "fees" || wanted.contains(&key(s)));
            }
            txs.push(tx);
        }
        blocks.push(txs);
    }
    Scenario { name: format!("chance/{seed}"), touches: touched(&blocks), accounts, blocks, ..Scenario::default() }
}
pub const CHANCES: u64 = 120;

pub fn all() -> Vec<Scenario> {
    let mut all = [writes(), deploys(), extends(), others(), (0..CHANCES).map(by_chance).collect()].concat();
    let mut seen = std::collections::HashSet::new();
    all.retain(|s| {
        assert!(seen.insert(s.name.clone()), "two scenarios with the name {}", s.name);
        assert!(s.touches <= ALL);
        true
    });
    all
}
