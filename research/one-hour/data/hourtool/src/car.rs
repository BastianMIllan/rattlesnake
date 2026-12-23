// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0
//! Reader for pieces of an Old Faithful epoch archive (CAR). Every object is checked against its own content id.
use sha2::{Digest, Sha256};
use std::{borrow::Cow, collections::HashMap};

pub enum C<'a> {
    U(u64),
    I(i64),
    B(&'a [u8]),
    A(Vec<C<'a>>),
    Other,
}
fn cbor<'a>(b: &'a [u8], i: &mut usize) -> Result<C<'a>, String> {
    let h = *b.get(*i).ok_or("end of an object")?;
    *i += 1;
    let v = match h & 31 {
        a @ 0..24 => a as u64,
        a @ 24..=27 => {
            let n = 1usize << (a - 24);
            let s = b.get(*i..*i + n).ok_or("end of an object")?;
            *i += n;
            s.iter().fold(0u64, |s, x| s << 8 | *x as u64)
        }
        _ => return Err("length form in the archive".into()),
    };
    Ok(match h >> 5 {
        0 => C::U(v),
        1 => C::I(-1 - v as i64),
        k @ (2 | 3) => {
            let s = b.get(*i..*i + v as usize).ok_or("end of an object")?;
            *i += v as usize;
            if k == 2 { C::B(s) } else { C::Other }
        }
        4 => C::A((0..v).map(|_| cbor(b, i)).collect::<Result<_, _>>()?),
        6 => cbor(b, i)?,
        7 => C::Other,
        _ => return Err("kind of value in the archive".into()),
    })
}
impl<'a> C<'a> {
    pub fn list(&self) -> Result<&[C<'a>], String> {
        if let C::A(v) = self { Ok(v) } else { Err("list expected".into()) }
    }
    pub fn num(&self) -> Result<u64, String> {
        if let C::U(v) = self { Ok(*v) } else { Err("number expected".into()) }
    }
    pub fn signed(&self) -> Result<i64, String> {
        match self {
            C::U(v) => Ok(*v as i64),
            C::I(v) => Ok(*v),
            _ => Err("number expected".into()),
        }
    }
    pub fn bytes(&self) -> Result<&'a [u8], String> {
        if let C::B(v) = self { Ok(v) } else { Err("bytes expected".into()) }
    }
}
pub fn varint(b: &[u8], i: &mut usize) -> Result<u64, String> {
    let (mut v, mut s) = (0u64, 0);
    loop {
        let x = *b.get(*i).ok_or("end inside a number")?;
        *i += 1;
        v |= ((x & 127) as u64) << s;
        if x < 128 {
            return Ok(v);
        }
        s += 7;
        if s >= 64 {
            return Err("number too long".into());
        }
    }
}
/// The checksum that the archive gives for a payload split over several objects (CRC-64, ISO polynomial).
fn crc64(b: &[u8]) -> u64 {
    let mut table = [0u64; 256];
    for (i, t) in table.iter_mut().enumerate() {
        let mut c = i as u64;
        for _ in 0..8 {
            c = if c & 1 == 1 { c >> 1 ^ 0xD800_0000_0000_0000 } else { c >> 1 };
        }
        *t = c;
    }
    !b.iter().fold(!0u64, |c, x| table[(c as u8 ^ x) as usize] ^ c >> 8)
}
fn fnv1a(b: &[u8]) -> u64 {
    b.iter().fold(0xcbf2_9ce4_8422_2325, |h, x| (h ^ *x as u64).wrapping_mul(0x100_0000_01b3))
}
/// The objects of one block, by content id.
pub struct Piece<'a> {
    objects: HashMap<&'a [u8], C<'a>>,
    head: &'a [u8],
}
impl<'a> Piece<'a> {
    pub fn read(raw: &'a [u8]) -> Result<Self, String> {
        let (mut i, mut objects, mut head) = (0, HashMap::new(), None);
        while i < raw.len() {
            let n = varint(raw, &mut i)? as usize;
            let o = raw.get(i..i + n).ok_or("object runs over the end of the piece")?;
            i += n;
            if n < 36 || o[..4] != [1, 0x71, 0x12, 0x20] || Sha256::digest(&o[36..])[..] != o[4..36] {
                return Err(format!("content id of an object of {n} bytes"));
            }
            let mut at = 36;
            let c = cbor(o, &mut at)?;
            if at != n {
                return Err("bytes behind an object".into());
            }
            let kind = c.list()?.first().ok_or("empty object")?.num()?;
            if kind == 2 && head.replace(&o[..36]).is_some() {
                return Err("two blocks in one piece".into());
            }
            objects.insert(&o[..36], c);
        }
        Ok(Self { objects, head: head.ok_or("no block object")? })
    }
    pub fn head(&self) -> Result<&[C<'a>], String> {
        self.objects[self.head].list()
    }
    pub fn find(&self, link: &C<'a>) -> Result<&[C<'a>], String> {
        let b = link.bytes()?;
        let b = if b.len() == 37 && b[0] == 0 { &b[1..] } else { b };
        self.objects.get(b).ok_or("missing object")?.list()
    }
    fn gather(&self, f: &[C<'a>], out: &mut Vec<u8>, parts: &mut u64) -> Result<(), String> {
        if f[0].num()? != 6 {
            return Err("payload object".into());
        }
        out.extend(f[4].bytes()?);
        *parts += 1;
        if let Some(C::A(next)) = f.get(5) {
            for link in next {
                self.gather(self.find(link)?, out, parts)?;
            }
        }
        Ok(())
    }
    /// A payload. Fields of the object: kind, checksum, index, total, data, next. Large payloads are split over several objects.
    pub fn payload(&self, f: &C<'a>, split: &mut u64) -> Result<Cow<'a, [u8]>, String> {
        let f = f.list()?;
        if f.len() < 5 || f.len() > 6 || f[0].num()? != 6 {
            return Err("payload object".into());
        }
        let more = matches!(f.get(5), Some(C::A(v)) if !v.is_empty());
        let total = if let C::U(v) = f[3] { v } else { 1 };
        if !more && total <= 1 {
            return Ok(Cow::Borrowed(f[4].bytes()?));
        }
        *split += 1;
        let (mut out, mut parts) = (vec![], 0);
        self.gather(f, &mut out, &mut parts)?;
        if parts != total {
            return Err(format!("payload in {parts} parts, {total} announced"));
        }
        // the checksum may be stored as a negative number
        let sum = f[1].signed()? as u64;
        if sum != crc64(&out) && sum != fnv1a(&out) {
            return Err(format!("checksum of a payload in {parts} parts"));
        }
        Ok(Cow::Owned(out))
    }
}
/// A protobuf field.
pub enum P<'a> {
    N(u64),
    B(&'a [u8]),
    F,
}
impl<'a> P<'a> {
    pub fn n(&self) -> Result<u64, String> {
        if let P::N(v) = self { Ok(*v) } else { Err("protobuf number expected".into()) }
    }
    pub fn b(&self) -> Result<&'a [u8], String> {
        if let P::B(v) = self { Ok(v) } else { Err("protobuf bytes expected".into()) }
    }
    pub fn key(&self) -> Result<[u8; 32], String> {
        self.b()?.try_into().map_err(|_| "address in a receipt".into())
    }
    pub fn nums(&self, out: &mut Vec<u64>) -> Result<(), String> {
        match self {
            P::N(v) => out.push(*v),
            P::B(b) => {
                let mut i = 0;
                while i < b.len() {
                    out.push(varint(b, &mut i)?);
                }
            }
            P::F => return Err("list of numbers".into()),
        }
        Ok(())
    }
}
pub fn fields<'a>(b: &'a [u8], mut f: impl FnMut(u64, P<'a>) -> Result<(), String>) -> Result<(), String> {
    let mut i = 0;
    while i < b.len() {
        let t = varint(b, &mut i)?;
        let v = match t & 7 {
            0 => P::N(varint(b, &mut i)?),
            1 => {
                i += 8;
                P::F
            }
            2 => {
                let n = varint(b, &mut i)? as usize;
                let s = b.get(i..i + n).ok_or("protobuf field runs over the end")?;
                i += n;
                P::B(s)
            }
            5 => {
                i += 4;
                P::F
            }
            w => return Err(format!("protobuf wire type {w}")),
        };
        if i > b.len() {
            return Err("protobuf field runs over the end".into());
        }
        f(t >> 3, v)?;
    }
    Ok(())
}
