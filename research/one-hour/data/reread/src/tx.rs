// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0
//! A transaction of any of the three formats, taken apart by hand, and what follows from its bytes alone: signatures, fee, limit of units,
//! and for the simplest ones the whole receipt.
use crate::bytes::{Cur, Key, R, b58, sha, u32_at, u64_at, unb58};
use ring::signature::{ED25519, UnparsedPublicKey};

pub struct Ix<'a> {
    pub program: usize,
    pub accounts: &'a [u8],
    pub data: &'a [u8],
}
pub struct Look<'a> {
    pub table: &'a Key,
    pub writable: &'a [u8],
    pub readonly: &'a [u8],
}
pub struct Tx<'a> {
    /// None: the format without a version
    pub version: Option<u8>,
    pub signatures: &'a [u8],
    pub message: &'a [u8],
    pub signers: usize,
    pub readonly_signers: usize,
    pub readonly_others: usize,
    pub keys: Vec<&'a Key>,
    pub blockhash: &'a Key,
    pub ix: Vec<Ix<'a>>,
    pub look: Vec<Look<'a>>,
    /// only version 1: priority fee, units, bytes of loaded accounts, heap
    pub config: [Option<u64>; 4],
}
/// Programs that the fee rule and the simplest receipts know.
pub struct Programs {
    pub system: Key,
    pub budget: Key,
    pub vote: Key,
    pub tables: Key,
    pub three_thousand: Vec<Key>,
    pub signature_checks: Vec<Key>,
    /// the vote program counts as an ordinary program since a feature; then its default limit is the large one
    pub vote_is_ordinary: bool,
}
impl Programs {
    pub fn new(vote_is_ordinary: bool) -> Self {
        let k = |s: &str| unb58(s);
        let (system, budget) = (k("11111111111111111111111111111111"), k("ComputeBudget111111111111111111111111111111"));
        let (secp, ed) = (k("KeccakSecp256k11111111111111111111111111111"), k("Ed25519SigVerify111111111111111111111111111"));
        Self {
            system,
            budget,
            vote: k("Vote111111111111111111111111111111111111111"),
            tables: k("AddressLookupTab1e1111111111111111111111111"),
            three_thousand: vec![
                system,
                budget,
                k("BPFLoaderUpgradeab1e11111111111111111111111"),
                k("BPFLoader1111111111111111111111111111111111"),
                k("BPFLoader2111111111111111111111111111111111"),
                k("LoaderV411111111111111111111111111111111111"),
                secp,
                ed,
            ],
            signature_checks: vec![secp, ed, k("Secp256r1SigVerify1111111111111111111111111")],
            vote_is_ordinary,
        }
    }
}
/// Reads one transaction and applies the rules that hold for every transaction in a block.
pub fn read<'a>(c: &mut Cur<'a>) -> R<Tx<'a>> {
    let start = c.i;
    let first = *c.b.get(c.i).ok_or("end of the batch inside a transaction")?;
    let mut config = [None; 4];
    let mut look = vec![];
    let (version, signatures, message, head, keys, blockhash, ix);
    if first == 0x81 {
        c.i += 1;
        version = Some(1);
        head = [c.u8()?, c.u8()?, c.u8()?];
        let mask = c.u32()?;
        if mask & !31 != 0 || matches!(mask & 3, 1 | 2) {
            return Err(format!("mask {mask:#x} of a version 1 transaction"));
        }
        blockhash = c.key()?;
        let (n_ix, n_keys) = (c.u8()? as usize, c.u8()? as usize);
        keys = (0..n_keys).map(|_| c.key()).collect::<R<Vec<_>>>()?;
        if mask & 3 == 3 {
            config[0] = Some(c.u64()?);
        }
        for (bit, at) in [(4, 1), (8, 2), (16, 3)] {
            if mask & bit != 0 {
                config[at] = Some(c.u32()? as u64);
            }
        }
        let heads = (0..n_ix).map(|_| Ok((c.u8()? as usize, c.u8()? as usize, c.u16()? as usize))).collect::<R<Vec<_>>>()?;
        ix = heads.into_iter().map(|(program, a, d)| Ok(Ix { program, accounts: c.take(a)?, data: c.take(d)? })).collect::<R<Vec<_>>>()?;
        message = &c.b[start..c.i];
        signatures = c.take(64 * head[0] as usize)?;
    } else {
        let n = c.short()?;
        signatures = c.take(64 * n)?;
        let from = c.i;
        let p = c.u8()?;
        version = (p & 128 != 0).then_some(p & 127);
        if !matches!(version, None | Some(0)) {
            return Err(format!("version {version:?}"));
        }
        head = [if version.is_some() { c.u8()? } else { p }, c.u8()?, c.u8()?];
        let n_keys = c.short()?;
        keys = (0..n_keys).map(|_| c.key()).collect::<R<Vec<_>>>()?;
        blockhash = c.key()?;
        let n_ix = c.short()?;
        ix = (0..n_ix)
            .map(|_| {
                let program = c.u8()? as usize;
                let n = c.short()?;
                let accounts = c.take(n)?;
                let n = c.short()?;
                Ok(Ix { program, accounts, data: c.take(n)? })
            })
            .collect::<R<Vec<_>>>()?;
        if version.is_some() {
            for _ in 0..c.short()? {
                let table = c.key()?;
                let n = c.short()?;
                let writable = c.take(n)?;
                let n = c.short()?;
                look.push(Look { table, writable, readonly: c.take(n)? });
            }
        }
        message = &c.b[from..c.i];
        if n != head[0] as usize {
            return Err(format!("{n} signatures, {} signers", head[0]));
        }
    }
    let (signers, readonly_signers, readonly_others) = (head[0] as usize, head[1] as usize, head[2] as usize);
    let t = Tx { version, signatures, message, signers, readonly_signers, readonly_others, keys, blockhash, ix, look, config };
    let n = t.keys.len();
    if signers == 0 || readonly_signers >= signers || signers + readonly_others > n {
        return Err(format!("head {head:?} with {n} addresses"));
    }
    let most = if t.version == Some(1) { 4096 } else { 1232 };
    if c.i - start > most {
        return Err(format!("{} bytes", c.i - start));
    }
    if t.look.iter().any(|l| l.writable.is_empty() && l.readonly.is_empty()) {
        return Err("lookup without an address".into());
    }
    let all = n + t.loaded();
    if all > 256 {
        return Err(format!("{all} addresses"));
    }
    for x in &t.ix {
        if x.program == 0 || x.program >= n || x.accounts.iter().any(|a| *a as usize >= all) {
            return Err("index of an instruction".into());
        }
    }
    let mut sorted = t.keys.clone();
    sorted.sort_unstable();
    if sorted.windows(2).any(|w| w[0] == w[1]) {
        return Err("an address twice".into());
    }
    Ok(t)
}
impl Tx<'_> {
    pub fn loaded(&self) -> usize {
        self.look.iter().map(|l| l.writable.len() + l.readonly.len()).sum()
    }
    /// Whether the static address may be written.
    pub fn writable(&self, i: usize) -> bool {
        if i < self.signers { i < self.signers - self.readonly_signers } else { i < self.keys.len() - self.readonly_others }
    }
    pub fn signatures_are_right(&self) -> bool {
        (0..self.signers).all(|i| UnparsedPublicKey::new(&ED25519, self.keys[i]).verify(self.message, &self.signatures[64 * i..64 * i + 64]).is_ok())
    }
    /// Limit of units and priority fee.
    fn limits(&self, p: &Programs) -> R<(u64, u64)> {
        if self.version == Some(1) {
            return Ok((self.config[1].unwrap_or(0).min(1_400_000), self.config[0].unwrap_or(0)));
        }
        let (mut limit, mut price, mut seen) = (None, 0u64, [false; 5]);
        let mut default = 0u64;
        for x in &self.ix {
            let k = self.keys[x.program];
            default += if p.three_thousand.contains(k) || (*k == p.vote && !p.vote_is_ordinary) { 3_000 } else { 200_000 };
            if *k != p.budget {
                continue;
            }
            let d = x.data;
            let kind = *d.first().ok_or("empty budget instruction")? as usize;
            let size = if kind == 3 { 9 } else { 5 };
            if !(1..=4).contains(&kind) || d.len() < size || std::mem::replace(&mut seen[kind], true) {
                return Err("budget instruction".into());
            }
            match kind {
                2 => limit = Some(u32_at(d, 1) as u64),
                3 => price = u64_at(d, 1),
                _ => {}
            }
        }
        let limit = limit.unwrap_or(default).min(1_400_000);
        let fee = (price as u128 * limit as u128).div_ceil(1_000_000);
        Ok((limit, u64::try_from(fee).map_err(|_| "priority fee")?))
    }
    /// Fee and limit of units as the bytes of the transaction demand them.
    pub fn fee_and_limit(&self, p: &Programs) -> R<(u64, u64)> {
        let (limit, priority) = self.limits(p)?;
        let checks: u64 = self.ix.iter().filter(|x| p.signature_checks.contains(self.keys[x.program])).map(|x| x.data.first().copied().unwrap_or(0) as u64).sum();
        Ok((5_000 * (self.signers as u64 + checks) + priority, limit))
    }
    /// The first instruction advances a nonce: such a transaction may carry an old blockhash.
    pub fn nonce(&self, p: &Programs) -> bool {
        self.ix.first().is_some_and(|x| *self.keys[x.program] == p.system && x.data.len() >= 4 && u32_at(x.data, 0) == 4)
    }
    /// Only the system program and the budget program are called.
    pub fn simple(&self, p: &Programs) -> bool {
        !self.ix.is_empty() && self.ix.iter().all(|x| *self.keys[x.program] == p.system || *self.keys[x.program] == p.budget)
    }
    /// Digest of the log and the units of a successful transaction that calls only these two programs: 150 units and two lines for each call.
    pub fn simple_receipt(&self) -> ([u8; 8], u32) {
        let mut log = vec![];
        for x in &self.ix {
            let id = b58(self.keys[x.program]);
            for l in [format!("Program {id} invoke [1]"), format!("Program {id} success")] {
                log.extend((l.len() as u32).to_le_bytes());
                log.extend(l.bytes());
            }
        }
        (sha(&[&log])[..8].try_into().unwrap(), 150 * self.ix.len() as u32)
    }
    /// What a successful simple transaction moves to (+) or from (-) its first address, the payer.
    pub fn payer_delta(&self, p: &Programs) -> Option<i128> {
        let mut sum = 0i128;
        for x in &self.ix {
            if *self.keys[x.program] != p.system {
                continue;
            }
            let (kind, d) = (u32_at(x.data.get(..4)?, 0), &x.data[4..]);
            // place of the amount, place of the source, place of the target
            let (amount, from, to) = match kind {
                0 | 13 => (0, 0, 1),
                2 | 5 => (0, 0, 1),
                // address and seed come before the amount
                3 => (40 + u64_at(d.get(..40)?, 32) as usize, 0, 1),
                11 => (0, 0, 2),
                1 | 4 | 6 | 7 | 8 | 9 | 10 | 12 => continue,
                _ => return None,
            };
            if kind == 13 {
                return None; // the source may be missing there
            }
            let n = u64_at(d.get(amount..amount.checked_add(8)?)?, 0) as i128;
            if *x.accounts.get(from)? == 0 {
                sum -= n;
            }
            if *x.accounts.get(to)? == 0 {
                sum += n;
            }
        }
        Some(sum)
    }
}
/// Variant of a stored error, and for an error inside an instruction its number. The rest of the 15 bytes has to be zero.
pub fn error(record: &[u8]) -> R<(u32, Option<u8>)> {
    let n = record[0] as usize;
    if n == 0 {
        return if record[1..16].iter().all(|x| *x == 0) { Err("no error".into()) } else { Err("bytes behind an empty error".into()) };
    }
    if n > 15 || record[1 + n..16].iter().any(|x| *x != 0) {
        return Err("length of an error".into());
    }
    let mut c = Cur::new(&record[1..1 + n]);
    let kind = c.u32()?;
    let mut index = None;
    match kind {
        8 => {
            index = Some(c.u8()?);
            let inner = c.u32()?;
            if inner == 25 {
                c.u32()?;
            } else if inner > 53 {
                return Err(format!("error {inner} of an instruction"));
            }
        }
        30 | 31 | 35 => {
            c.u8()?;
        }
        0..=39 => {}
        _ => return Err(format!("error {kind}")),
    }
    c.end()?;
    Ok((kind, index))
}
