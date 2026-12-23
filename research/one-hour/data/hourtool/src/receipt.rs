// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0
//! The recorded receipt of one transaction (TransactionStatusMeta) and the small record that is made from it.
use crate::car::fields;
use sha2::{Digest, Sha256};
use solana_transaction_error::TransactionError;

/// Agave's limit for the log of one transaction. The archive holds whole logs.
pub const LOG_LIMIT: usize = 10_000;

pub struct Inner<'a> {
    pub program: u32,
    pub accounts: &'a [u8],
    pub data: &'a [u8],
    pub height: u32,
}
#[derive(Default)]
pub struct Receipt<'a> {
    pub err: Option<&'a [u8]>,
    pub fee: u64,
    pub units: Option<u64>,
    pub pre: Vec<u64>,
    pub post: Vec<u64>,
    pub logs: Vec<&'a [u8]>,
    pub inner: Vec<(u32, Vec<Inner<'a>>)>,
    pub ret: Option<([u8; 32], &'a [u8])>,
    pub writable: Vec<[u8; 32]>,
    pub readonly: Vec<[u8; 32]>,
    pub mints: Vec<&'a [u8]>,
    /// The validator took the fee but did not run the transaction: there is no log (2) and no list of inner instructions (4), not even an empty one.
    pub missing: u32,
}
/// Everything is read; a field that is not known is an error.
pub fn read(b: &[u8]) -> Result<Receipt<'_>, String> {
    let mut r = Receipt::default();
    fields(b, |f, v| {
        match f {
            1 => fields(v.b()?, |g, w| {
                if g != 1 {
                    return Err(format!("field {g} in an error"));
                }
                let raw = w.b()?;
                let e: TransactionError = bincode::deserialize(raw).map_err(|e| format!("error in a receipt: {e}"))?;
                if bincode::serialize(&e).map_err(|e| e.to_string())? != raw || raw.len() > 15 || raw.is_empty() {
                    return Err("encoding of an error".into());
                }
                r.err = Some(raw);
                Ok(())
            })?,
            2 => r.fee = v.n()?,
            3 => v.nums(&mut r.pre)?,
            4 => v.nums(&mut r.post)?,
            5 => {
                let (mut index, mut list) = (0, vec![]);
                fields(v.b()?, |g, w| {
                    match g {
                        1 => index = w.n()? as u32,
                        2 => {
                            let mut x = Inner { program: 0, accounts: &[], data: &[], height: 0 };
                            fields(w.b()?, |h, y| {
                                match h {
                                    1 => x.program = y.n()? as u32,
                                    2 => x.accounts = y.b()?,
                                    3 => x.data = y.b()?,
                                    4 => x.height = y.n()? as u32,
                                    _ => return Err(format!("field {h} in an inner instruction")),
                                }
                                Ok(())
                            })?;
                            if x.height == 0 {
                                return Err("inner instruction without a height".into());
                            }
                            list.push(x);
                        }
                        _ => return Err(format!("field {g} in inner instructions")),
                    }
                    Ok(())
                })?;
                if list.is_empty() {
                    return Err("empty list of inner instructions".into());
                }
                r.inner.push((index, list));
            }
            6 => {
                let l = v.b()?;
                std::str::from_utf8(l).map_err(|_| "text in a log")?;
                r.logs.push(l);
            }
            7 | 8 => fields(v.b()?, |g, w| {
                match g {
                    2 => r.mints.push(w.b()?),
                    1 | 3 | 4 | 5 => {}
                    _ => return Err(format!("field {g} in a token balance")),
                }
                Ok(())
            })?,
            12 => r.writable.push(v.key()?),
            13 => r.readonly.push(v.key()?),
            14 => {
                let (mut id, mut data) = (None, &[][..]);
                fields(v.b()?, |g, w| {
                    match g {
                        1 => id = Some(w.key()?),
                        2 => data = w.b()?,
                        _ => return Err(format!("field {g} in return data")),
                    }
                    Ok(())
                })?;
                r.ret = Some((id.ok_or("return data without a program")?, data));
            }
            // "not recorded" flags
            10 => r.missing |= if v.n()? != 0 { 4 } else { 0 },
            11 => r.missing |= if v.n()? != 0 { 2 } else { 0 },
            15 => {
                v.n()?;
            }
            16 => r.units = Some(v.n()?),
            17 => {} // cost units: a figure of the block builder
            _ => return Err(format!("field {f} in a receipt")),
        }
        Ok(())
    })?;
    Ok(r)
}
fn first8(h: Sha256) -> [u8; 8] {
    h.finalize()[..8].try_into().unwrap()
}
fn put(h: &mut Sha256, b: &[u8]) {
    h.update((b.len() as u32).to_le_bytes());
    h.update(b);
}
/// The log as a validator keeps it: a line that would bring the sum to the limit is left out, the first time with a remark; later shorter lines may fit.
pub fn logs(full: &[&[u8]], limit: usize) -> ([u8; 8], bool) {
    let mut h = Sha256::new();
    let (mut sum, mut said) = (0usize, false);
    for l in full {
        if sum + l.len() >= limit {
            if !said {
                put(&mut h, b"Log truncated");
                said = true;
            }
        } else {
            sum += l.len();
            put(&mut h, l);
        }
    }
    (first8(h), said)
}
pub fn inner(v: &[(u32, Vec<Inner>)]) -> [u8; 8] {
    let mut h = Sha256::new();
    for (index, list) in v {
        h.update(index.to_le_bytes());
        h.update((list.len() as u32).to_le_bytes());
        for x in list {
            h.update(x.program.to_le_bytes());
            put(&mut h, x.accounts);
            put(&mut h, x.data);
            h.update(x.height.to_le_bytes());
        }
    }
    first8(h)
}
pub fn ret(v: &Option<([u8; 32], &[u8])>) -> [u8; 8] {
    let mut h = Sha256::new();
    match v {
        None => h.update([0]),
        Some((id, data)) => {
            h.update([1]);
            h.update(id);
            put(&mut h, data);
        }
    }
    first8(h)
}
pub fn loaded(writable: &[[u8; 32]], readonly: &[[u8; 32]]) -> [u8; 8] {
    let mut h = Sha256::new();
    for list in [writable, readonly] {
        h.update((list.len() as u32).to_le_bytes());
        for k in list {
            h.update(k);
        }
    }
    first8(h)
}
/// The record of 72 bytes, see FORMAT.md.
pub fn record(r: &Receipt) -> Result<([u8; 72], bool), String> {
    let mut o = [0u8; 72];
    if let Some(e) = r.err {
        o[0] = e.len() as u8;
        o[1..1 + e.len()].copy_from_slice(e);
    }
    let (log, was_cut) = logs(&r.logs, LOG_LIMIT);
    if r.missing & 2 != 0 && !r.logs.is_empty() || r.missing & 4 != 0 && !r.inner.is_empty() {
        return Err("log or inner instructions although the receipt says there are none".into());
    }
    let units = u32::try_from(r.units.ok_or("receipt without units")?).map_err(|_| "units")?;
    o[16..24].copy_from_slice(&r.fee.to_le_bytes());
    o[24..32].copy_from_slice(&r.post.first().ok_or("receipt without balances")?.to_le_bytes());
    o[32..36].copy_from_slice(&units.to_le_bytes());
    o[36..40].copy_from_slice(&(u32::from(was_cut) | r.missing).to_le_bytes());
    o[40..48].copy_from_slice(&log);
    o[48..56].copy_from_slice(&inner(&r.inner));
    o[56..64].copy_from_slice(&ret(&r.ret));
    o[64..72].copy_from_slice(&loaded(&r.writable, &r.readonly));
    Ok((o, was_cut))
}
