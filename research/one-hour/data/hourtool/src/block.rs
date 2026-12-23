// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0
//! One slot of the archive: checked, and turned into the bytes that a validator gets plus one small record per receipt.
use crate::{
    car::{C, Piece, fields},
    receipt,
    uses::{CREDITED, END, INVOKED, Key, LOADED, MINT, NAMED, TABLE, Uses},
};
use solana_entry::{
    block_component::{BlockComponent, BlockFooterV1, BlockHeaderV1, VersionedBlockFooter, VersionedBlockHeader, VersionedBlockMarker},
    entry::Entry,
};
use solana_hash::Hash;
use solana_transaction::versioned::VersionedTransaction;

pub const ROW: usize = 384;
pub const SKIPPED: u32 = 1;
pub const PACKED: u32 = 2;
pub const PARENT: u32 = 4;

/// Places of the fields of a row, see FORMAT.md.
pub struct Row(pub [u8; ROW]);
impl Row {
    pub fn put(&mut self, at: usize, b: &[u8]) {
        self.0[at..at + b.len()].copy_from_slice(b);
    }
    pub fn u64(&self, at: usize) -> u64 {
        u64::from_le_bytes(self.0[at..at + 8].try_into().unwrap())
    }
    pub fn u32(&self, at: usize) -> u32 {
        u32::from_le_bytes(self.0[at..at + 4].try_into().unwrap())
    }
    pub fn hash(&self, at: usize) -> Hash {
        Hash::new_from_array(self.0[at..at + 32].try_into().unwrap())
    }
}
#[derive(Default)]
pub struct Counts {
    pub transactions: u64,
    pub failed: u64,
    pub signatures: u64,
    pub units: u64,
    pub entries: u64,
    pub cut: u64,
    pub split: u64,
    pub raw: u64,
    pub packed: u64,
    pub versions: [u64; 3],
    pub rewards: [u64; 8],
    pub notes: Vec<String>,
}
fn header(m: &VersionedBlockMarker) -> Option<&BlockHeaderV1> {
    let VersionedBlockMarker::V1(m) = m;
    m.as_block_header().map(|VersionedBlockHeader::V1(h)| h)
}
fn footer(m: &VersionedBlockMarker) -> Option<&BlockFooterV1> {
    let VersionedBlockMarker::V1(m) = m;
    m.as_block_footer().map(|VersionedBlockFooter::V1(f)| f)
}
fn marker(b: &[u8]) -> Result<VersionedBlockMarker, String> {
    let m: VersionedBlockMarker = wincode::deserialize(b).map_err(|e| format!("marker: {e}"))?;
    if wincode::serialize(&m).map_err(|e| e.to_string())? != b {
        return Err("encoding of a marker".into());
    }
    Ok(m)
}
pub fn component(b: &[u8]) -> Result<BlockComponent, String> {
    let c: BlockComponent = wincode::deserialize(b).map_err(|e| format!("component: {e}"))?;
    if wincode::serialize(&c).map_err(|e| e.to_string())? != b {
        return Err("encoding of a component".into());
    }
    Ok(c)
}
/// The components inside the bytes of a block: `u32 n, u32 length[n]`, zeros up to a multiple of 8, the components.
pub fn split(b: &[u8]) -> Vec<&[u8]> {
    let w = |i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap()) as usize;
    let n = w(0);
    let mut at = (4 + 4 * n + 7) & !7;
    let out = (0..n)
        .map(|i| {
            let s = &b[at..at + w(4 + 4 * i)];
            at += s.len();
            s
        })
        .collect();
    assert_eq!(at, b.len());
    out
}
fn unbase58(b: &[u8]) -> Result<Key, String> {
    let mut k = [0u8; 32];
    match bs58::decode(b).onto(&mut k) {
        Ok(32) => Ok(k),
        _ => Err("base58 address".into()),
    }
}
/// `tip` is the hash of the last entry of the block before; without it the first entry has to be checked later.
/// Returns the row, the packed block, the records.
pub fn slot(raw: &[u8], slot: u64, tip: Option<Hash>, uses: &mut Uses, n: &mut Counts) -> Result<(Row, Vec<u8>, Vec<u8>), String> {
    let piece = Piece::read(raw)?;
    let head = piece.head()?;
    if head[1].num()? != slot {
        return Err("another slot".into());
    }
    let meta = head[4].list()?;
    if meta.len() != 5 {
        return Err(format!("{} fields in the block meta", meta.len()));
    }
    let marks = meta[3].list()?;
    if marks.len() != 2 {
        return Err(format!("{} markers", marks.len()));
    }
    let (hb, fb) = (marks[0].bytes()?, marks[1].bytes()?);
    let (hm, fm) = (marker(hb)?, marker(fb)?);
    let hd = header(&hm).ok_or("first marker is no header")?;
    let ft = footer(&fm).ok_or("second marker is no footer")?;
    let (parent, time, height) = (meta[0].num()?, meta[1].signed()?, meta[2].num()?);
    if hd.parent_slot != parent {
        return Err("parent slot of the header".into());
    }
    let id: Key = meta[4].bytes()?.try_into().map_err(|_| "block id")?;

    // entries as they are in the ledger; the borders of the data sets from the list that the archive keeps
    let (ends, links) = (head[2].list()?, head[3].list()?);
    if ends.len() != links.len() || links.is_empty() {
        return Err("list of shred borders".into());
    }
    let mut parts: Vec<Vec<u8>> = vec![[&[0u8; 8][..], hb].concat()];
    let (mut open, mut open_n) = (vec![0u8; 8], 0u64);
    let mut records = vec![];
    let mut count = 0u64;
    let mut wires = vec![];
    let mut metas = vec![];
    let mut last_shred = -1i64;
    for (i, link) in links.iter().enumerate() {
        let e = piece.find(link)?;
        if e[0].num()? != 1 {
            return Err("entry object".into());
        }
        let own = e[3].list()?;
        open.extend(e[1].num()?.to_le_bytes());
        open.extend(e[2].bytes()?);
        open.extend((own.len() as u64).to_le_bytes());
        for t in own {
            let t = piece.find(t)?;
            if t[0].num()? != 0 || t[3].num()? != slot || t[4].num()? != count {
                return Err("order of the transactions".into());
            }
            count += 1;
            let wire = piece.payload(&t[1], &mut n.split)?;
            open.extend(&wire[..]);
            wires.push(wire);
            let m = piece.payload(&t[2], &mut n.split)?;
            metas.push(zstd::decode_all(&m[..]).map_err(|e| format!("receipt: {e}"))?);
        }
        open_n += 1;
        let end = ends[i].list()?;
        if end[0].num()? != i as u64 {
            return Err("list of shred borders".into());
        }
        let shred = end[1].signed()?;
        let last = i + 1 == links.len();
        if shred >= 0 {
            if shred <= last_shred {
                return Err("shred borders go backwards".into());
            }
            last_shred = shred;
        } else if last {
            n.notes.push(format!("{slot}: the last entry has no shred border"));
        }
        if shred >= 0 || last {
            open[..8].copy_from_slice(&open_n.to_le_bytes());
            if last {
                if open_n != 1 || !own.is_empty() {
                    n.notes.push(format!("{slot}: last data set has {open_n} entries, last entry {} transactions", own.len()));
                }
                parts.push([&[0u8; 8][..], fb].concat());
            }
            parts.push(std::mem::replace(&mut open, vec![0u8; 8]));
            open_n = 0;
        }
    }
    // the same bytes through Agave's own types: entries, hash chain, signatures
    let mut chain = tip;
    let mut at = 0usize;
    let mut failed = 0u64;
    let mut signatures = 0u64;
    let mut units = 0u64;
    let mut blockhash = Hash::default();
    let mut empty_before_last = 0;
    for (p, bytes) in parts.iter().enumerate() {
        let entries: Vec<Entry> = match component(bytes)? {
            BlockComponent::BlockMarker(_) => continue,
            BlockComponent::EntryBatch(v) => v,
        };
        for (q, e) in entries.iter().enumerate() {
            if let Some(h) = &chain {
                if !e.verify(h) {
                    return Err(format!("hash of entry {q} in part {p}"));
                }
            }
            chain = Some(e.hash);
            blockhash = e.hash;
            if e.transactions.is_empty() && p + 1 < parts.len() {
                empty_before_last += 1;
            }
            for tx in &e.transactions {
                transaction(tx, &wires[at], &metas[at], slot, at as u32, uses, n, &mut records, &mut failed, &mut signatures, &mut units)
                    .map_err(|e| format!("transaction {at}: {e}"))?;
                at += 1;
            }
        }
    }
    if empty_before_last > 0 {
        n.notes.push(format!("{slot}: {empty_before_last} entries without transactions before the last one"));
    }
    if at as u64 != count {
        return Err("number of transactions".into());
    }
    match &head[5] {
        // a block that earned nothing has the content id of nothing (raw, identity, length 0) in place of a link
        C::B([0, 1, 0x55, 0, 0]) if count == 0 => {}
        C::B(_) => rewards(&piece, &head[5], slot, uses, n)?,
        _ => n.notes.push(format!("{slot}: no list of rewards")),
    }
    // the bytes of the block
    let mut block = (parts.len() as u32).to_le_bytes().to_vec();
    for p in &parts {
        block.extend((p.len() as u32).to_le_bytes());
    }
    block.resize((block.len() + 7) & !7, 0);
    for p in &parts {
        block.extend(p);
    }
    let packed = zstd::bulk::compress(&block, 3).map_err(|e| e.to_string())?;
    if zstd::bulk::decompress(&packed, block.len()).map_err(|e| e.to_string())? != block {
        return Err("packing".into());
    }
    let mut r = Row([0; ROW]);
    r.put(0, &slot.to_le_bytes());
    r.put(8, &parent.to_le_bytes());
    r.put(16, &PACKED.to_le_bytes());
    r.put(20, &(parts.len() as u32).to_le_bytes());
    r.put(32, &(packed.len() as u64).to_le_bytes());
    r.put(48, &(count as u32).to_le_bytes());
    r.put(52, &(links.len() as u32).to_le_bytes());
    r.put(56, &(failed as u32).to_le_bytes());
    r.put(60, &(signatures as u32).to_le_bytes());
    r.put(64, &units.to_le_bytes());
    r.put(72, &height.to_le_bytes());
    r.put(80, &time.to_le_bytes());
    r.put(160, &id);
    r.put(192, hd.parent_block_id.as_bytes());
    r.put(224, ft.bank_hash.as_ref());
    r.put(256, blockhash.as_ref());
    r.put(288, &(hb.len() as u32).to_le_bytes());
    r.put(292, &(fb.len() as u32).to_le_bytes());
    r.put(296, &(block.len() as u64).to_le_bytes());
    n.transactions += count;
    n.failed += failed;
    n.signatures += signatures;
    n.units += units;
    n.entries += links.len() as u64;
    n.raw += block.len() as u64;
    n.packed += packed.len() as u64;
    Ok((r, packed, records))
}
#[allow(clippy::too_many_arguments)]
fn transaction(
    tx: &VersionedTransaction,
    wire: &[u8],
    meta: &[u8],
    slot: u64,
    at: u32,
    uses: &mut Uses,
    n: &mut Counts,
    records: &mut Vec<u8>,
    failed: &mut u64,
    signatures: &mut u64,
    units: &mut u64,
) -> Result<(), String> {
    if wincode::serialize(tx).map_err(|e| e.to_string())? != wire {
        return Err("encoding of a transaction".into());
    }
    if tx.verify_and_hash_message().is_err() {
        return Err("signature".into());
    }
    let r = receipt::read(meta)?;
    let keys = tx.message.static_account_keys();
    let tables = tx.message.address_table_lookups().unwrap_or_default();
    let (w, o) = tables.iter().fold((0, 0), |s, t| (s.0 + t.writable_indexes.len(), s.1 + t.readonly_indexes.len()));
    if (w, o) != (r.writable.len(), r.readonly.len()) {
        return Err(format!("{w}+{o} addresses from tables, {}+{} in the receipt", r.writable.len(), r.readonly.len()));
    }
    let all: Vec<Key> = keys.iter().map(|k| k.to_bytes()).chain(r.writable.iter().copied()).chain(r.readonly.iter().copied()).collect();
    if r.pre.len() != all.len() || r.post.len() != all.len() {
        return Err("number of balances".into());
    }
    for (i, k) in all.iter().enumerate() {
        let flag = if i < keys.len() { NAMED } else { NAMED | LOADED };
        uses.used(*k, flag, slot, at, r.pre[i], r.post[i]);
    }
    for t in tables {
        uses.mark(t.account_key.to_bytes(), TABLE);
    }
    let program = |i: usize| all.get(i).copied().ok_or("program index");
    for x in tx.message.instructions() {
        uses.mark(program(x.program_id_index as usize)?, INVOKED);
    }
    for (_, list) in &r.inner {
        for x in list {
            uses.mark(program(x.program as usize)?, INVOKED);
        }
    }
    for m in &r.mints {
        uses.mark(unbase58(m)?, MINT);
    }
    let (rec, cut) = receipt::record(&r)?;
    records.extend(rec);
    n.cut += u64::from(cut);
    n.versions[match tx.version() {
        solana_transaction::versioned::TransactionVersion::Legacy(_) => 0,
        solana_transaction::versioned::TransactionVersion::Number(0) => 1,
        _ => 2,
    }] += 1;
    *failed += u64::from(r.err.is_some());
    *signatures += tx.signatures.len() as u64;
    *units += r.units.unwrap_or(0);
    Ok(())
}
/// What the bank paid at the end of the block, as the archive lists it.
fn rewards<'a>(piece: &Piece<'a>, link: &C<'a>, slot: u64, uses: &mut Uses, n: &mut Counts) -> Result<(), String> {
    let o = piece.find(link)?;
    if o[0].num()? != 5 || o[1].num()? != slot {
        return Err("rewards object".into());
    }
    let b = piece.payload(&o[2], &mut n.split)?;
    if b.is_empty() {
        n.notes.push(format!("{slot}: empty list of rewards"));
        return Ok(());
    }
    let b = zstd::decode_all(&b[..]).map_err(|e| format!("rewards: {e}"))?;
    fields(&b, |f, v| {
        if f != 1 {
            n.notes.push(format!("{slot}: field {f} in the rewards"));
            return Ok(());
        }
        let (mut key, mut paid, mut post, mut kind) = (None, 0i64, 0u64, 0u64);
        fields(v.b()?, |g, w| {
            match g {
                1 => key = Some(unbase58(w.b()?)?),
                2 => paid = w.n()? as i64,
                3 => post = w.n()?,
                4 => kind = w.n()?,
                _ => {}
            }
            Ok(())
        })?;
        n.rewards[(kind as usize).min(7)] += 1;
        uses.used(key.ok_or("reward without an address")?, CREDITED, slot, END, post.wrapping_sub(paid as u64), post);
        Ok(())
    })
}
