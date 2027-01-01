// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! SIMD-0684, "Loader V3: Allow Prefunded ProgramData": "`DeployWithMaxDataLen` MUST invoke `CreateAccountAllowPrefund` instead of `CreateAccount`
//! to create the programdata account."

use {
    loader_tests::{
        ALL, DEPLOY,
        chain::{Call, Receipt, Record, Scenario, key, stock},
        elf,
        scenarios::{DATA_HEAD, Deploy, PROGRAM_LEN, account, deploys, loader_id, programdata, rent, tag, wallet},
    },
    solana_account::{AccountSharedData, ReadableAccount},
    solana_instruction_error::InstructionError::{self, *},
    solana_pubkey::Pubkey,
    solana_sdk_ids::system_program,
    solana_transaction_error::TransactionError,
};

/// 2370 for the loader and 150 for the system program
const UNITS: u64 = 2520;

fn failed(e: InstructionError) -> Result<(), TransactionError> {
    Err(TransactionError::InstructionError(0, e))
}
fn named(name: &str) -> Scenario {
    deploys().into_iter().find(|s| s.name == format!("deploy/{name}")).unwrap_or_else(|| panic!("{name}"))
}
/// the data of the system program's instruction 13 (or 0): lamports, space, owner
fn create(number: u32, lamports: u64, space: usize) -> Vec<u8> {
    [&number.to_le_bytes()[..], &lamports.to_le_bytes(), &(space as u64).to_le_bytes(), loader_id().as_ref()].concat()
}
/// the ProgramData account as the loader leaves it
fn content(authority: Pubkey, slot: u64, file: &[u8], max: usize) -> Vec<u8> {
    [&tag(3)[..], &slot.to_le_bytes(), &[1], authority.as_ref(), file, &vec![0; max - file.len()]].concat()
}
/// the lines that are not about the start and the end of the loader itself
fn words(tx: &Receipt) -> Vec<&str> {
    let id = loader_id().to_string();
    tx.logs.iter().map(|l| l.as_str()).filter(|l| !l.contains(&id)).collect()
}

// ---------------------------------------------------------------- the text as a small calculation
/// what can stand at place 0
#[derive(Clone, Copy, Debug, PartialEq)]
enum Payer {
    Wallet,
    /// the upgrade authority
    Authority,
    /// owned by the system program, with data
    Data,
    /// owned by another program
    Foreign,
    /// there is no such account
    Nobody,
    ProgramData,
    Program,
    Buffer,
}
use Payer::*;
#[derive(Clone, Debug)]
struct Case {
    payer: Payer,
    signed: bool,
    writable: bool,
    prefund: u64,
    buffer: u64,
    balance: u64,
    room: usize,
}
#[derive(Debug, PartialEq)]
struct Want {
    status: Result<(), InstructionError>,
    /// the payer (None: it is one of the other accounts) and the ProgramData account
    payer: Option<u64>,
    data: u64,
    top_up: Option<u64>,
}
/// Written from the text and from what the system program demands, not from the loader.
fn text(c: &Case) -> Want {
    let required = rent(DATA_HEAD + c.room);
    let own = matches!(c.payer, ProgramData | Program | Buffer);
    let fail = |e| Want { status: Err(e), payer: (!own).then_some(c.balance), data: c.prefund, top_up: None };
    if c.payer == Buffer {
        return fail(AccountBorrowFailed);
    }
    // "The payer MUST still be writable, since it receives the buffer's lamports."
    if !c.writable {
        return fail(ReadonlyLamportChange);
    }
    // "the buffer's lamports are drained to the payer before the CPI", "`programdata_lamports` is the programdata account's balance before the CPI"
    let lamports = c.prefund + if c.payer == ProgramData { c.buffer } else { 0 };
    let top_up = required.saturating_sub(lamports);
    let done = |payer, data| Want { status: Ok(()), payer: (!own).then_some(payer), data, top_up: Some(top_up) };
    if top_up == 0 {
        // "the payer is omitted from the CPI and is not required to sign", "Any lamports in excess of `required_lamports` remain in the programdata
        // account"
        return done(c.balance + c.buffer, lamports);
    }
    // the payer signs, or it is the account for which the loader signs
    if !c.signed && c.payer != ProgramData {
        return fail(PrivilegeEscalation);
    }
    match c.payer {
        // it got its space before the transfer
        Data | ProgramData => fail(InvalidArgument),
        _ if c.balance + c.buffer < top_up => fail(Custom(1)),
        Foreign => fail(ExternalAccountLamportSpend),
        _ => done(c.balance + c.buffer - top_up, required),
    }
}
/// The same for the loader without the feature.
fn before(c: &Case) -> Want {
    let required = rent(DATA_HEAD + c.room);
    let own = matches!(c.payer, ProgramData | Program | Buffer);
    let fail = |e| Want { status: Err(e), payer: (!own).then_some(c.balance), data: c.prefund, top_up: None };
    if c.payer == Buffer {
        return fail(AccountBorrowFailed);
    }
    if !c.writable {
        return fail(ReadonlyLamportChange);
    }
    if !c.signed && c.payer != ProgramData {
        return fail(PrivilegeEscalation);
    }
    if c.prefund > 0 || c.payer == ProgramData {
        return fail(Custom(0));
    }
    match c.payer {
        Data => fail(InvalidArgument),
        _ if c.balance + c.buffer < required => fail(Custom(1)),
        Foreign => fail(ExternalAccountLamportSpend),
        _ => Want { status: Ok(()), payer: Some(c.balance + c.buffer - required), data: required, top_up: Some(required) },
    }
}
fn deploy(c: &Case, i: usize) -> Deploy {
    let mut d = Deploy { id: format!("-{i}"), prefund: c.prefund, buffer_lamports: Some(c.buffer), max: c.room, writable: c.writable, ..Deploy::default() };
    d.payer = match c.payer {
        Authority => d.key("authority"),
        ProgramData => d.at(),
        Program => d.key("program"),
        Buffer => d.key("buffer"),
        _ => d.key("payer"),
    };
    d.signed = c.signed;
    d.payer_account = match c.payer {
        Data => account(c.balance, vec![5; 80], system_program::id(), false),
        Foreign => account(c.balance, vec![], key("other"), false),
        Nobody => AccountSharedData::default(),
        _ => wallet(c.balance),
    };
    d
}
fn cases() -> Vec<Case> {
    let file = elf("small").len();
    let mut all = vec![];
    for payer in [Wallet, Authority, Data, Foreign, Nobody, ProgramData, Program, Buffer] {
        for (signed, writable) in [(true, true), (true, false), (false, true), (false, false)] {
            for room in [file, file + 3000] {
                let need = rent(DATA_HEAD + room);
                for prefund in [0, 1, rent(0), need - 1, need, need + 1, 7 * need] {
                    for more in [0, 1, need] {
                        for balance in [rent(80), need, 2 * need] {
                            // the authority signs anyway; nobody signs for the accounts of the program; who is not there has nothing
                            let fits = match payer {
                                Authority => signed && writable && balance == need,
                                Nobody => !signed && balance == need,
                                // these three are writable at their own place in the instruction, and so everywhere in the transaction
                                ProgramData | Program | Buffer => !signed && writable && balance == need,
                                _ => true,
                            };
                            if fits {
                                let balance = if payer == Nobody { 0 } else { balance };
                                all.push(Case { payer, signed, writable, prefund, buffer: rent(37 + file) + more, balance, room });
                            }
                        }
                    }
                }
            }
        }
    }
    all
}
/// Many deployments, one after the other on one bank, each compared with the text: result, lamports of everybody, the call, units.
#[test]
fn the_text_as_a_calculation() {
    let cases = cases();
    let mut seen = std::collections::BTreeMap::new();
    for (part, list) in cases.chunks(150).enumerate() {
        let deploys: Vec<Deploy> = list.iter().enumerate().map(|(i, c)| deploy(c, i)).collect();
        let mut accounts: Vec<(Pubkey, AccountSharedData)> = deploys.iter().flat_map(|d| d.accounts()).collect();
        for (d, c) in deploys.iter().zip(list).filter(|x| x.1.payer == Authority) {
            accounts.iter_mut().find(|a| a.0 == d.payer).unwrap().1 = wallet(c.balance);
        }
        let s = Scenario { name: format!("calculation-{part}"), accounts, blocks: vec![deploys.iter().map(|d| d.tx()).collect()], ..Scenario::default() };
        for (mask, rule) in [(DEPLOY, text as fn(&Case) -> Want), (0, before)] {
            let r = stock(&s, mask);
            for (i, (c, d)) in list.iter().zip(&deploys).enumerate() {
                let tx = r.tx(0, i);
                let want = rule(c);
                let info = format!("{c:?} feature {} {:?}", mask != 0, tx.logs);
                assert_eq!(tx.status, want.status.clone().map_err(|e| TransactionError::InstructionError(0, e)), "{info}");
                let have = |k| r.lamports(&k);
                if let Some(lamports) = want.payer {
                    assert_eq!(have(d.payer), lamports, "the payer: {info}");
                }
                assert_eq!(have(d.at()), want.data, "the ProgramData account: {info}");
                *seen.entry((mask, format!("{:?}", want.status))).or_insert(0) += 1;
                if want.status.is_err() {
                    assert_eq!(have(d.key("buffer")), c.buffer, "{info}");
                    assert_eq!(r.account(&d.key("program")).unwrap().data, vec![0; PROGRAM_LEN], "{info}");
                    continue;
                }
                assert_eq!(r.account(&d.key("buffer")), None, "{info}");
                let account = r.account(&d.at()).unwrap();
                assert!(account.data == content(d.key("authority"), 1, elf("small"), c.room), "{info}");
                assert_eq!(account.owner, loader_id());
                let more = if c.payer == Program { c.buffer } else { 0 };
                assert_eq!(have(d.key("program")), rent(PROGRAM_LEN) + more, "{info}");
                assert_eq!(tx.units, UNITS, "{info}");
                // "0. [ws] ProgramData account, 1. [ws] Payer, if top_up_lamports > 0", then the buffer as before
                let top_up = want.top_up.unwrap();
                let (number, accounts) = match (mask, top_up) {
                    (0, _) => (0, vec![d.payer, d.at(), d.key("buffer")]),
                    (_, 0) => (13, vec![d.at(), d.key("buffer")]),
                    _ => (13, vec![d.at(), d.payer, d.key("buffer")]),
                };
                let call = Call { program: system_program::id(), accounts, data: create(number, top_up, DATA_HEAD + c.room), height: 2 };
                assert_eq!(tx.calls, [vec![call]], "{info}");
            }
        }
    }
    println!("{} deployments with and without the feature: {seen:?}", cases.len());
    let errors = ["PrivilegeEscalation", "InvalidArgument", "ExternalAccountLamportSpend", "Custom(1)", "ReadonlyLamportChange", "AccountBorrowFailed"];
    for want in errors.map(|e| format!("Err({e})")).into_iter().chain(["Ok(())".into()]) {
        for mask in [0, DEPLOY] {
            assert!(seen.contains_key(&(mask, want.clone())), "{want} never came with {mask}");
        }
    }
}

// ---------------------------------------------------------------- single points
/// An account without lamports: everybody ends with the same lamports and the same accounts as before the upgrade, for the same units.
#[test]
fn without_prefunding_the_outcome_is_the_old_one() {
    let mut tried = 0;
    for s in deploys().iter().filter(|s| s.name.starts_with("deploy/prefund-0") && !s.name.contains("0312") && !s.name.contains("payer-is-programdata")) {
        let (off, on) = (stock(s, 0), stock(s, DEPLOY));
        assert_eq!(off.tx(0, 0).status, on.tx(0, 0).status, "{}", s.name);
        assert_eq!(off.tx(0, 0).units, on.tx(0, 0).units, "{}", s.name);
        for (a, b) in off.0.iter().zip(&on.0) {
            assert!(a.accounts == b.accounts && a.hash == b.hash, "{}", s.name);
        }
        tried += 1;
    }
    assert!(tried > 30, "{tried}");
}
/// No word more than before from the loader; the system program has its own words.
#[test]
fn what_the_log_says() {
    let need = Deploy::default().required();
    let program = format!("Deployed program {}", key("program"));
    let system = system_program::id();
    for s in ["prefund-0", "prefund-1", &format!("prefund-{need}"), &format!("prefund-{need}-unsigned")] {
        let r = stock(&named(s), DEPLOY);
        assert_eq!(r.tx(0, 0).status, Ok(()), "{s}");
        assert_eq!(words(r.tx(0, 0)), [format!("Program {system} invoke [2]"), format!("Program {system} success"), program.clone()]);
    }
    let last = |name: &str, mask: u8| {
        let r = stock(&named(name), mask);
        assert_ne!(r.tx(0, 0).status, Ok(()), "{name}");
        words(r.tx(0, 0)).join("\n")
    };
    let at = Deploy::default().at();
    let says = |name: &str, mask: u8, text: &str| assert!(last(name, mask).contains(text), "{name}: {}", last(name, mask));
    says("prefund-1", 0, "Create Account: account ");
    says("prefund-0-unsigned", DEPLOY, &format!("{}'s signer privilege escalated", key("payer")));
    says("prefund-0-programdata-readonly", DEPLOY, &format!("{at}'s writable privilege escalated"));
    says("prefund-1-payer-has-data", DEPLOY, "Transfer: `from` must not carry data");
    says("prefund-1-payer-is-poor", DEPLOY, "Transfer: insufficient lamports");
    says("taken-by-system-with-data", DEPLOY, "Allocate: account ");
}
/// "An unsigned payer only ever receives lamports": an account that signs nothing never has less afterwards than before.
#[test]
fn who_has_not_signed_never_pays() {
    let mut tried = 0;
    for s in deploys() {
        for mask in [DEPLOY, ALL] {
            let r = stock(&s, mask);
            let signed: Vec<Pubkey> = s.blocks.iter().flatten().flat_map(|tx| &tx.signers).map(|n| key(n)).collect();
            for (k, a) in &s.accounts {
                // the buffer is emptied, the program is closed in one scenario
                if signed.contains(k) || *k == key("buffer") || s.name.contains("life") {
                    continue;
                }
                assert!(r.lamports(k) >= a.lamports(), "{}: {k} has lost {}", s.name, a.lamports() - r.lamports(k));
                tried += 1;
            }
        }
    }
    println!("{tried} accounts have lost nothing");
}
/// The text speaks of lamports only. An address that is taken by more than these stays taken: `CreateAccountAllowPrefund` refuses it.
#[test]
fn a_taken_address_stays_taken() {
    for what in ["foreign", "foreign-with-data", "system-with-data", "loader-with-data", "loader-empty"] {
        for who in ["", "-unsigned"] {
            let r = stock(&named(&format!("taken-by-{what}{who}")), DEPLOY);
            assert_eq!(r.tx(0, 0).status, failed(Custom(0)), "{what}{who}");
        }
    }
}
/// "This proposal depends on SIMD-0312": without it the instruction that MUST be invoked does not exist.
#[test]
fn without_simd_0312() {
    let need = Deploy::default().required();
    for prefund in [0, 1, need, need + 1] {
        let s = named(&format!("prefund-{prefund}-without-0312"));
        assert_eq!(stock(&s, DEPLOY).tx(0, 0).status, failed(InvalidInstructionData), "{prefund}");
        let want = if prefund == 0 { Ok(()) } else { failed(Custom(0)) };
        assert_eq!(stock(&s, 0).tx(0, 0).status, want, "{prefund}");
    }
}
/// Rent of zero is no way around the one lamport that the loader asks for everywhere (`1.max(..)`).
#[test]
fn a_chain_without_rent() {
    let at = programdata(&key("program"));
    let on = stock(&named("prefund-0-no-rent"), DEPLOY);
    assert_eq!(on.tx(0, 0).status, Ok(()));
    assert_eq!(on.lamports(&at), 1);
    assert_eq!(on.tx(0, 0).calls[0][0].data[4..12], 1u64.to_le_bytes());
    let on = stock(&named("prefund-1-no-rent"), DEPLOY);
    assert_eq!(on.tx(0, 0).status, Ok(()));
    assert_eq!(on.tx(0, 0).calls[0][0].accounts, [at, key("buffer")]);
}
#[test]
fn lamports_that_arrive_in_the_same_transaction_or_block() {
    let (need, at) = (Deploy::default().required(), programdata(&key("program")));
    for sent in [need - 1, need, need + 1] {
        let same = stock(&named(&format!("sent-in-the-same-transaction-{sent}")), DEPLOY);
        let earlier = stock(&named(&format!("sent-one-transaction-earlier-{sent}")), DEPLOY);
        if sent < need {
            assert_eq!(same.tx(0, 0).status, Err(TransactionError::InstructionError(1, PrivilegeEscalation)));
            assert_eq!(earlier.tx(0, 1).status, failed(PrivilegeEscalation));
        } else {
            assert_eq!((same.tx(0, 0).status.clone(), earlier.tx(0, 1).status.clone()), (Ok(()), Ok(())));
            assert_eq!((same.lamports(&at), earlier.lamports(&at)), (sent, sent));
        }
    }
}
/// Deployed with too many lamports by somebody who has not signed for the payment, run, upgraded to a longer file, closed.
#[test]
fn a_whole_life() {
    let r = stock(&named("life"), DEPLOY);
    let (at, need) = (programdata(&key("program")), Deploy::default().required());
    for b in 0..5 {
        assert_eq!(r.tx(b, 0).status, Ok(()), "{b}");
    }
    assert_eq!(r.0[1].accounts[&at].lamports, need + 12_345);
    let after = r.0[2].accounts[&at].lamports + r.0[2].accounts.get(&key("spill")).map_or(0, |a| a.lamports);
    assert_eq!(after, need + 12_345 + rent(37 + elf("large").len()), "an upgrade loses nothing");
    assert_eq!(r.0[4].accounts.get(&at), None);
    assert_eq!(r.0[4].accounts[&key("spill")].lamports, after, "all of it comes back");
    // the address of a closed program stays without a program: the program account says so, not the lamports
    assert_eq!(r.tx(5, 0).status, failed(AccountAlreadyInitialized));
    assert_eq!(r.tx(6, 1).status, failed(AccountAlreadyInitialized));
}
#[test]
fn the_largest_program_and_the_exact_units() {
    let max = (10 << 20) - DATA_HEAD;
    for (name, top_up) in [("largest", rent(10 << 20)), ("largest-prefunded", 1)] {
        let r = stock(&named(name), DEPLOY);
        assert_eq!(r.tx(0, 0).status, Ok(()), "{name}");
        assert_eq!(r.tx(0, 0).calls[0][0].data, create(13, top_up, DATA_HEAD + max));
        assert_eq!((r.tx(0, 0).units, r.tx(1, 0).status.clone()), (UNITS, Ok(())));
    }
    let need = Deploy::default().required();
    for prefund in [0, need] {
        assert_eq!(stock(&named(&format!("prefund-{prefund}-units-2520")), DEPLOY).tx(0, 0).status, Ok(()));
        assert_eq!(stock(&named(&format!("prefund-{prefund}-units-2519")), DEPLOY).tx(0, 0).status, failed(ComputationalBudgetExceeded));
    }
}
/// The payer is a sysvar or a program: nobody can write to these, so nobody can give them the lamports of the buffer.
#[test]
fn a_payer_that_nobody_can_write() {
    let need = Deploy::default().required();
    for payer in ["clock", "system", "loader"] {
        for prefund in [0, need] {
            let r = stock(&named(&format!("prefund-{prefund}-payer-is-{payer}")), DEPLOY);
            assert_eq!(r.tx(0, 0).status, failed(ReadonlyLamportChange), "{payer}");
        }
    }
}
/// Everything that fails before the account is made fails as before.
#[test]
fn other_mistakes() {
    let mut tried = std::collections::BTreeSet::new();
    for s in deploys().iter().filter(|s| s.name.contains("-wrong-")) {
        let (off, on): (Record, Record) = (stock(s, 0), stock(s, DEPLOY));
        assert!(off == on, "{}", s.name);
        assert_ne!(on.tx(0, 0).status, Ok(()), "{}", s.name);
        tried.insert(format!("{:?}", on.tx(0, 0).status));
    }
    println!("{tried:?}");
    assert!(tried.len() >= 9);
}
