// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0
//! Small helpers: a cursor over bytes, SHA-256, base58.
use sha2::{Digest, Sha256};

pub type R<T> = Result<T, String>;
pub type Key = [u8; 32];

pub struct Cur<'a> {
    pub b: &'a [u8],
    pub i: usize,
}
impl<'a> Cur<'a> {
    pub fn new(b: &'a [u8]) -> Self {
        Self { b, i: 0 }
    }
    pub fn take(&mut self, n: usize) -> R<&'a [u8]> {
        let s = self.b.get(self.i..).and_then(|r| r.get(..n)).ok_or_else(|| format!("{n} bytes wanted at {}, {} there", self.i, self.b.len() - self.i.min(self.b.len())))?;
        self.i += n;
        Ok(s)
    }
    pub fn key(&mut self) -> R<&'a Key> {
        Ok(self.take(32)?.try_into().unwrap())
    }
    pub fn u8(&mut self) -> R<u8> {
        Ok(self.take(1)?[0])
    }
    pub fn u16(&mut self) -> R<u16> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().unwrap()))
    }
    pub fn u32(&mut self) -> R<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    pub fn u64(&mut self) -> R<u64> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }
    /// Length in one to three bytes, seven bits each; only the shortest form is allowed.
    pub fn short(&mut self) -> R<usize> {
        let mut v = 0usize;
        for n in 0..3 {
            let x = self.u8()? as usize;
            if n > 0 && x == 0 {
                return Err("length not in its shortest form".into());
            }
            v |= (x & 127) << (7 * n);
            if x < 128 {
                return if v <= 65535 { Ok(v) } else { Err("length above 65535".into()) };
            }
        }
        Err("length in more than three bytes".into())
    }
    pub fn option(&mut self) -> R<bool> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            x => Err(format!("option byte {x}")),
        }
    }
    pub fn end(&self) -> R<()> {
        if self.i == self.b.len() { Ok(()) } else { Err(format!("{} bytes left over", self.b.len() - self.i)) }
    }
}
pub fn sha(parts: &[&[u8]]) -> Key {
    let mut h = Sha256::new();
    parts.iter().for_each(|p| h.update(p));
    h.finalize().into()
}
pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
const DIGITS: &[u8; 58] = b"123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";
pub fn b58(b: &[u8]) -> String {
    let mut d: Vec<u8> = vec![];
    for x in b {
        let mut c = *x as u32;
        for y in d.iter_mut() {
            c += (*y as u32) << 8;
            *y = (c % 58) as u8;
            c /= 58;
        }
        while c > 0 {
            d.push((c % 58) as u8);
            c /= 58;
        }
    }
    let zeros = b.iter().take_while(|x| **x == 0).count();
    std::iter::repeat_n(b'1', zeros).chain(d.iter().rev().map(|x| DIGITS[*x as usize])).map(char::from).collect()
}
pub fn unb58(s: &str) -> Key {
    let mut o = [0u8; 32];
    for c in s.bytes() {
        let mut v = DIGITS.iter().position(|x| *x == c).unwrap_or_else(|| panic!("{s} is not base58")) as u32;
        for x in o.iter_mut().rev() {
            v += *x as u32 * 58;
            *x = v as u8;
            v >>= 8;
        }
        assert_eq!(v, 0, "{s} is longer than an address");
    }
    assert_eq!(b58(&o), s);
    o
}
pub fn u16_at(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes(b[i..i + 2].try_into().unwrap())
}
pub fn u32_at(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes(b[i..i + 4].try_into().unwrap())
}
pub fn u64_at(b: &[u8], i: usize) -> u64 {
    u64::from_le_bytes(b[i..i + 8].try_into().unwrap())
}
