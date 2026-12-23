// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0
//! Everything about one block that needs nothing but the block, its row, the row before it and its receipts.
use crate::{
    bytes::{Cur, Key, R, b58, hex, sha, u16_at, u32_at, u64_at},
    tx::{self, Programs, Tx},
};

pub const ROW: usize = 384;
pub const REC: usize = 72;

/// Digest of nothing: no line of a log, no inner instruction.
pub fn digest(b: &[u8]) -> [u8; 8] {
    sha(&[b])[..8].try_into().unwrap()
}
#[derive(Default)]
pub struct Sums {
    pub transactions: u64,
    pub failed: u64,
    pub signatures: u64,
    pub units: u64,
    pub fees: u64,
    pub entries: u64,
    pub cut: u64,
    pub versions: [u64; 3],
    pub fee_only: u64,
    pub simple: u64,
    pub body: u64,
    pub without_transactions: u64,
    pub errors: std::collections::BTreeMap<u32, u64>,
}
impl Sums {
    pub fn add(&mut self, o: &Sums) {
        self.transactions += o.transactions;
        self.failed += o.failed;
        self.signatures += o.signatures;
        self.units += o.units;
        self.fees += o.fees;
        self.entries += o.entries;
        self.cut += o.cut;
        (0..3).for_each(|i| self.versions[i] += o.versions[i]);
        self.fee_only += o.fee_only;
        self.simple += o.simple;
        self.body += o.body;
        self.without_transactions += o.without_transactions;
        for (k, v) in &o.errors {
            *self.errors.entry(*k).or_default() += v;
        }
    }
}
#[derive(Default)]
pub struct Facts {
    pub body: Vec<u8>,
    /// from, to of every entry batch in the body
    pub batches: Vec<(usize, usize)>,
    /// slot and block id that certificates in the footer speak of, and whether it is a certificate of finality (else one that rewards votes)
    pub certificates: Vec<(u64, Key, bool)>,
    pub sums: Sums,
    pub problems: Vec<String>,
}
struct Footer {
    bank_hash: Key,
    nanos: u64,
    certificates: Vec<(u64, Key, bool)>,
}
/// Marker: u16 version 1, u8 kind, u16 length, then for header and footer u8 version 1 and the fields.
fn marker(b: &[u8], kind: u8) -> R<Cur<'_>> {
    let mut c = Cur::new(b);
    let (zero, version, k, len) = (c.u64()?, c.u16()?, c.u8()?, c.u16()? as usize);
    if (zero, version, k, len) != (0, 1, kind, b.len() - 13) || c.u8()? != 1 {
        return Err(format!("marker of kind {kind} expected, found {}", hex(&b[..b.len().min(14)])));
    }
    Ok(c)
}
fn header(b: &[u8]) -> R<(u64, Key)> {
    let mut c = marker(b, 1)?;
    let r = (c.u64()?, *c.key()?);
    c.end()?;
    Ok(r)
}
fn footer(b: &[u8]) -> R<Footer> {
    let mut c = marker(b, 0)?;
    let (bank_hash, nanos) = (*c.key()?, c.u64()?);
    let n = c.u8()? as usize;
    c.take(n)?;
    let mut certificates = vec![];
    if c.option()? {
        certificates.push((c.u64()?, *c.key()?, true));
        for more in [true, false] {
            c.take(96)?;
            let n = c.u16()? as usize;
            c.take(n)?;
            if !more || !c.option()? {
                break;
            }
        }
    }
    if c.option()? {
        c.take(8 + 96)?;
        let n = c.short()?;
        c.take(n)?;
    }
    if c.option()? {
        certificates.push((c.u64()?, *c.key()?, false));
        c.take(96)?;
        let n = c.short()?;
        c.take(n)?;
    }
    c.end()?;
    Ok(Footer { bank_hash, nanos, certificates })
}
/// Root of the tree over all signatures of an entry. A lone hash at the end of a level is paired with itself.
fn signature_root(mut level: Vec<Key>) -> Key {
    while level.len() > 1 {
        level = level.chunks(2).map(|p| sha(&[&[1], &p[0], p.last().unwrap()])).collect();
    }
    level[0]
}
/// Calls `f` for every transaction of a batch, in order, and `entry` for every entry with its hashes, its hash and its number of transactions.
pub fn walk<'a>(batch: &'a [u8], mut f: impl FnMut(Tx<'a>) -> R<()>, mut entry: impl FnMut(u64, &'a Key, u64) -> R<()>) -> R<()> {
    let mut c = Cur::new(batch);
    let n = c.u64()?;
    if n == 0 {
        return Err("empty batch".into());
    }
    for _ in 0..n {
        let (hashes, tip, count) = (c.u64()?, c.key()?, c.u64()?);
        for _ in 0..count {
            f(tx::read(&mut c)?)?;
        }
        entry(hashes, tip, count)?;
    }
    c.end()
}
pub fn unpack(row: &[u8], packed: &[u8]) -> R<Vec<u8>> {
    let raw = u64_at(row, 296) as usize;
    if u32_at(row, 16) & 2 == 0 {
        return if raw == packed.len() || raw == 0 { Ok(packed.to_vec()) } else { Err("length of a block that is not packed".into()) };
    }
    if zstd::zstd_safe::find_frame_compressed_size(packed) != Ok(packed.len()) {
        return Err("not exactly one frame".into());
    }
    if !matches!(zstd::zstd_safe::get_frame_content_size(packed), Ok(Some(n)) if n == raw as u64) || raw > 64 << 20 {
        return Err("unpacked length".into());
    }
    let b = zstd::bulk::decompress(packed, raw).map_err(|e| format!("frame: {e}"))?;
    if b.len() == raw { Ok(b) } else { Err("unpacked length".into()) }
}
/// Components of an unpacked block: from, to.
pub fn components(b: &[u8]) -> R<Vec<(usize, usize)>> {
    let mut c = Cur::new(b);
    let n = c.u32()? as usize;
    let lens = (0..n).map(|_| c.u32()).collect::<R<Vec<_>>>()?;
    let from = (c.i + 7) & !7;
    if c.take(from - c.i)?.iter().any(|x| *x != 0) {
        return Err("bytes between the lengths and the first component".into());
    }
    let mut out = vec![];
    for l in lens {
        let a = c.i;
        c.take(l as usize)?;
        out.push((a, c.i));
    }
    c.end()?;
    Ok(out)
}
/// `prev` is the row of the last block before this one (the parent).
pub fn check(row: &[u8], prev: &[u8], packed: &[u8], recs: &[u8], p: &Programs, with_signatures: bool) -> Facts {
    let mut f = Facts::default();
    if let Err(e) = inner(row, prev, packed, recs, p, with_signatures, &mut f) {
        f.problems.push(e);
    }
    let slot = u64_at(row, 0);
    f.problems.iter_mut().for_each(|e| *e = format!("slot {slot}: {e}"));
    f
}
#[allow(clippy::too_many_arguments)]
fn inner(row: &[u8], prev: &[u8], packed: &[u8], recs: &[u8], p: &Programs, with_signatures: bool, f: &mut Facts) -> R<()> {
    let bad = &mut f.problems;
    let mut same = |what: &str, a: &dyn std::fmt::Debug, b: &dyn std::fmt::Debug| {
        let (a, b) = (format!("{a:?}"), format!("{b:?}"));
        if a != b {
            bad.push(format!("{what}: row {a}, should be {b}"));
        }
    };
    // the row against the row before
    same("parent slot", &u64_at(row, 8), &u64_at(prev, 0));
    same("block height", &u64_at(row, 72), &(u64_at(prev, 72) + 1));
    same("block id of the parent", &hex(&row[192..224]), &hex(&prev[160..192]));
    same("unused bytes", &row[92..96].iter().chain(&row[304..ROW]).any(|x| *x != 0), &false);
    if u64_at(row, 80) < u64_at(prev, 80) {
        same("time, not before the parent", &u64_at(row, 80), &u64_at(prev, 80));
    }
    let body = unpack(row, packed)?;
    let parts = components(&body)?;
    same("components", &u32_at(row, 20), &parts.len());
    if parts.len() < 3 {
        return Err("a block has at least header, footer and tick".into());
    }
    let part = |i: usize| &body[parts[i].0..parts[i].1];
    let last = parts.len() - 1;
    let (parent, parent_id) = header(part(0))?;
    let foot = footer(part(last - 1))?;
    same("parent slot in the header", &u64_at(row, 8), &parent);
    same("parent block id in the header", &hex(&row[192..224]), &hex(&parent_id));
    same("bank hash in the footer", &hex(&row[224..256]), &hex(&foot.bank_hash));
    same("time in the footer", &u64_at(row, 80), &(foot.nanos / 1_000_000_000));
    same("length of the header marker", &u32_at(row, 288), &(part(0).len() - 8));
    same("length of the footer marker", &u32_at(row, 292), &(part(last - 1).len() - 8));
    f.certificates = foot.certificates;
    f.batches = (1..=last).filter(|i| *i != last - 1).map(|i| parts[i]).collect();
    let mut s = Sums { body: body.len() as u64, ..Default::default() };
    let mut chain: Key = prev[256..288].try_into().unwrap();
    let count = recs.len() / REC;
    let (none, no_return, no_loaded) = (digest(&[]), digest(&[0]), digest(&[0; 8]));
    let mut at = 0usize;
    let mut errors: Vec<String> = vec![];
    for (k, (a, b)) in f.batches.iter().enumerate() {
        let is_last = k + 1 == f.batches.len();
        let leaves = std::cell::RefCell::new(vec![]);
        let (mut entries, mut ticks) = (0u64, 0u64);
        let r = walk(
            &body[*a..*b],
            |t| {
                let i = at;
                at += 1;
                leaves.borrow_mut().extend(t.signatures.chunks_exact(64).map(|x| sha(&[&[0], x])));
                if i >= count {
                    return Err(format!("transaction {i} without a receipt"));
                }
                let r = &recs[REC * i..REC * i + REC];
                if let Err(e) = receipt(&t, r, p, &none, &no_return, &no_loaded, &mut s) {
                    errors.push(format!("transaction {i}: {e}"));
                }
                if with_signatures && !t.signatures_are_right() {
                    errors.push(format!("transaction {i}: signature"));
                }
                Ok(())
            },
            |hashes, tip, n| {
                entries += 1;
                ticks += u64::from(n == 0);
                let leaves = std::mem::take(&mut *leaves.borrow_mut());
                if hashes > 0 || n > 0 {
                    for _ in 1..hashes {
                        chain = sha(&[&chain]);
                    }
                    chain = if n == 0 { sha(&[&chain]) } else { sha(&[&chain, &signature_root(leaves)]) };
                }
                if chain != *tip {
                    return Err(format!("hash chain breaks at entry {entries} of batch {k}"));
                }
                Ok(())
            },
        );
        s.entries += entries;
        if let Err(e) = r {
            errors.push(e);
            break;
        }
        if is_last && (entries, ticks) != (1, 1) || !is_last && ticks > 0 {
            errors.push(format!("batch {k}: {entries} entries, {ticks} of them ticks"));
        }
    }
    if at != count {
        errors.push(format!("{at} transactions, {count} receipts"));
    }
    s.without_transactions = u64::from(at == 0);
    same("blockhash", &hex(&row[256..288]), &hex(&chain));
    same("transactions", &u32_at(row, 48), &at);
    same("entries", &u32_at(row, 52), &s.entries);
    same("failed transactions", &u32_at(row, 56), &s.failed);
    same("signatures", &u32_at(row, 60), &s.signatures);
    same("sum of the units", &u64_at(row, 64), &s.units);
    f.problems.append(&mut errors);
    f.sums = s;
    f.body = body;
    Ok(())
}
/// One receipt against its transaction.
fn receipt(t: &Tx, r: &[u8], p: &Programs, none: &[u8; 8], no_return: &[u8; 8], no_loaded: &[u8; 8], s: &mut Sums) -> R<()> {
    let (fee, units, flags) = (u64_at(r, 16), u32_at(r, 32) as u64, u32_at(r, 36));
    s.transactions += 1;
    s.signatures += t.signers as u64;
    s.units += units;
    s.fees += fee;
    s.failed += u64::from(r[0] != 0);
    s.cut += u64::from(flags & 1);
    s.versions[t.version.map_or(0, |v| v as usize + 1)] += 1;
    let failed = if r[0] == 0 {
        if r[1..16].iter().any(|x| *x != 0) {
            return Err("bytes behind an empty error".into());
        }
        false
    } else {
        let (kind, index) = tx::error(r)?;
        *s.errors.entry(kind).or_default() += 1;
        if index.is_some_and(|i| i as usize >= t.ix.len()) {
            return Err(format!("error in instruction {index:?} of {}", t.ix.len()));
        }
        true
    };
    let (want, limit) = t.fee_and_limit(p)?;
    if fee != want {
        return Err(format!("fee {fee}, its bytes demand {want}"));
    }
    if units > limit {
        return Err(format!("{units} units, limit {limit}"));
    }
    let part = |i: usize| &r[40 + 8 * i..48 + 8 * i];
    if t.look.is_empty() && part(3) != no_loaded {
        return Err("loaded addresses although it names no table".into());
    }
    match flags & !1 {
        0 => {}
        // charged but not run
        6 if flags == 6 => {
            s.fee_only += 1;
            if !failed || matches!(tx::error(r)?.0, 8 | 31) || part(0) != none || part(1) != none || part(2) != no_return {
                return Err("flags say that it did not run, the rest says something else".into());
            }
        }
        _ => return Err(format!("flags {flags}")),
    }
    if !failed && t.simple(p) {
        let (log, sum) = t.simple_receipt();
        if units != sum as u64 || part(0) != log || part(1) != none || part(2) != no_return {
            return Err(format!(
                "receipt of a simple transaction: {units} units (should be {sum}), log {} inner {} return {}",
                part(0) == log,
                part(1) == none,
                part(2) == no_return
            ));
        }
        s.simple += 1;
    }
    Ok(())
}
/// Leader fields of a row against schedule, list of ranks and published rank map.
pub fn leader(row: &[u8], schedule: &[u8], ranks: &[(Key, Key)], published: &[u64]) -> R<()> {
    let slot = u64_at(row, 0);
    let place = u16_at(schedule, 2 * ((slot % 432_000) / 4) as usize) as usize;
    let (vote, identity) = ranks.get(place).ok_or("place in the schedule")?;
    if (u16_at(row, 88) as usize, u16_at(row, 90) as u64, &row[96..128], &row[128..160]) != (place, published[place], &identity[..], &vote[..]) {
        return Err(format!("slot {slot}: leader in the row is not {} of the schedule", b58(identity)));
    }
    Ok(())
}
