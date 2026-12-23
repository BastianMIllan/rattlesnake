// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0
//! Reads a snapshot archive (tar of account files inside independent zstd frames) in parts and keeps the accounts of a list.
//! The bytes come through named pipes, so this program needs no network and a broken connection is no concern of it.
use crate::uses::{Key, KeyMap};
use serde_json::json;
use std::{
    collections::HashMap,
    fs::{self, File},
    io::{BufRead, Read, Write},
    sync::Arc,
};
use zstd::zstd_safe;

/// content of a full frame of the archive
const FRAME: usize = 32 << 20;
const MAGIC: [u8; 4] = [0x28, 0xb5, 0x2f, 0xfd];
/// bytes before the data of a stored account
pub const META: usize = 136;

struct Input {
    f: File,
    /// place in the archive of the first byte of `hold`
    pos: u64,
    hold: Vec<u8>,
    open: bool,
}
impl Input {
    fn more(&mut self) -> bool {
        let n = self.hold.len();
        self.hold.resize(n + (1 << 20), 0);
        let mut got = 0;
        while self.open && got < 1 << 20 {
            match self.f.read(&mut self.hold[n + got..]) {
                Ok(0) => self.open = false,
                Ok(k) => got += k,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => panic!("pipe: {e}"),
            }
        }
        self.hold.truncate(n + got);
        got > 0
    }
    /// The frame that starts at the current place, unpacked. None: no frame starts here, or the bytes end inside it.
    fn frame(&mut self, z: &mut zstd::bulk::Decompressor, out: &mut Vec<u8>) -> Option<()> {
        loop {
            if self.hold.len() >= 18 {
                if self.hold[..4] != MAGIC {
                    return None;
                }
                if let Ok(n) = zstd_safe::find_frame_compressed_size(&self.hold) {
                    out.clear();
                    out.reserve(FRAME);
                    if z.decompress_to_buffer(&self.hold[..n], out).is_err() {
                        return None;
                    }
                    self.hold.drain(..n);
                    self.pos += n as u64;
                    return Some(());
                }
                if self.hold.len() > 4 * FRAME {
                    return None; // a frame never gets that long: these bytes only look like the start of one
                }
            }
            if !self.more() {
                return None;
            }
        }
    }
    /// Goes to the first real start of a full frame at or after this byte and unpacks it. Returns its place.
    fn sync(&mut self, z: &mut zstd::bulk::Decompressor, out: &mut Vec<u8>) -> Option<u64> {
        loop {
            let at = self.hold.windows(4).position(|w| w == MAGIC);
            let Some(i) = at.filter(|i| i + 18 <= self.hold.len()) else {
                let cut = at.unwrap_or(self.hold.len().saturating_sub(3));
                self.hold.drain(..cut);
                self.pos += cut as u64;
                if !self.more() {
                    return None;
                }
                continue;
            };
            self.hold.drain(..i);
            self.pos += i as u64;
            let start = self.pos;
            if matches!(zstd_safe::get_frame_content_size(&self.hold[..18]), Ok(Some(n)) if n == FRAME as u64) && self.frame(z, out).is_some() && out.len() == FRAME {
                return Some(start);
            }
            assert_eq!(self.pos, start, "a frame with another size than it says");
            self.hold.drain(..1);
            self.pos += 1;
        }
    }
}
/// name, size, is a file
fn header(h: &[u8]) -> Option<(String, usize, bool)> {
    if &h[257..262] != b"ustar" {
        return None;
    }
    let octal = |b: &[u8]| -> Option<u64> {
        if b[0] & 0x80 != 0 {
            return Some(b[1..].iter().fold(0u64, |s, x| s << 8 | *x as u64));
        }
        let t = std::str::from_utf8(b).ok()?.trim_matches(|c| c == '\0' || c == ' ');
        u64::from_str_radix(if t.is_empty() { "0" } else { t }, 8).ok()
    };
    let sum: u64 = h.iter().enumerate().map(|(i, x)| if (148..156).contains(&i) { 32 } else { *x as u64 }).sum();
    if octal(&h[148..156])? != sum {
        return None;
    }
    let end = h[..100].iter().position(|x| *x == 0).unwrap_or(100);
    let name = std::str::from_utf8(&h[..end]).ok()?.to_owned();
    let file = matches!(h[156], b'0' | 0);
    assert!(file || h[156] == b'5', "unexpected entry in the archive: {name}");
    Some((name, if file { octal(&h[124..136])? as usize } else { 0 }, file))
}
/// slot and number of an account file
fn account_file(name: &str) -> Option<(u64, u64)> {
    let (a, b) = name.strip_prefix("accounts/")?.split_once('.')?;
    Some((a.parse().ok()?, b.parse().ok()?))
}
struct Part {
    i: u64,
    a: u64,
    b: u64,
    size: u64,
    pipe: String,
}
fn u64_at(b: &[u8], i: usize) -> u64 {
    u64::from_le_bytes(b[i..i + 8].try_into().unwrap())
}
/// Frames whose first byte lies in [a, b) belong to this part. Its last file is read to the end, also beyond b.
fn part(p: &Part, want: &KeyMap<u32>, parent: u64, out: &str) -> Result<String, String> {
    let mut input = Input { f: File::open(&p.pipe).map_err(|e| e.to_string())?, pos: p.a, hold: vec![], open: true };
    let mut z = zstd::bulk::Decompressor::new().unwrap();
    let mut frame = vec![];
    let mut buf: Vec<u8> = vec![]; // unpacked and not used yet
    let mut base = 0u64; // place of buf[0] in the unpacked bytes of this part
    let mut starts: Vec<(u64, u64)> = vec![]; // place in the unpacked bytes, place of the frame in the archive
    let (mut first, mut over, mut limit) = (None, None, None);
    let mut synced = p.a == 0;
    let mut best: KeyMap<(u64, Vec<u8>)> = Default::default();
    let mut files: Vec<u8> = vec![];
    let (mut frames, mut count, mut records, mut twice) = (0u64, 0u64, 0u64, 0u64);
    let mut end = "";
    while end.is_empty() {
        let start;
        if first.is_none() && p.a > 0 {
            start = input.sync(&mut z, &mut frame).ok_or("no frame found")?;
            first = Some(start);
        } else {
            start = input.pos;
            first.get_or_insert(start);
            if start >= p.size {
                return Err("the archive ended without its end mark".into());
            }
            if start >= p.b && over.is_none() {
                over = Some(start);
                limit = Some(base + buf.len() as u64);
                if buf.is_empty() || !synced {
                    end = "handed over";
                    break;
                }
            }
            input.frame(&mut z, &mut frame).ok_or_else(|| format!("broken frame at byte {start}"))?;
        }
        frames += 1;
        starts.push((base + buf.len() as u64, start));
        buf.extend_from_slice(&frame);
        let mut i = 0usize;
        while !synced && i + 512 <= buf.len() {
            // what comes before the first file header belongs to the part before
            if header(&buf[i..i + 512]).is_some_and(|h| account_file(&h.0).is_some()) { synced = true } else { i += 512 }
        }
        while synced && i + 512 <= buf.len() {
            if limit.is_some_and(|l| base + i as u64 >= l) {
                end = "handed over";
                break;
            }
            let Some((name, len, _)) = header(&buf[i..i + 512]) else {
                if buf[i..i + 512].iter().any(|x| *x != 0) {
                    return Err(format!("lost the tar structure behind {frames} frames"));
                }
                end = "end of archive";
                break;
            };
            let j = i + 512 + len;
            if j > buf.len() {
                break;
            }
            if let Some((slot, id)) = account_file(&name) {
                if slot > parent {
                    return Err(format!("{name} is newer than the snapshot"));
                }
                let b = &buf[i + 512..j];
                let (mut at, mut n) = (0usize, 0u64);
                while at < b.len() {
                    if at + META > b.len() {
                        return Err(format!("{name}: rest of {} bytes", b.len() - at));
                    }
                    let len = u64_at(b, at + 8) as usize;
                    if len > 10 << 20 || at + META + len > b.len() {
                        return Err(format!("{name}: account runs over the end"));
                    }
                    n += 1;
                    let key: Key = b[at + 16..at + 48].try_into().unwrap();
                    if want.contains_key(&key) {
                        let row = &b[at..at + META + len];
                        match best.entry(key) {
                            std::collections::hash_map::Entry::Vacant(e) => {
                                e.insert((slot, row.to_vec()));
                            }
                            std::collections::hash_map::Entry::Occupied(mut e) => {
                                twice += u64::from(e.get().0 == slot);
                                if slot > e.get().0 {
                                    e.insert((slot, row.to_vec()));
                                }
                            }
                        }
                    }
                    at += (META + len + 7) & !7;
                }
                let place = base + i as u64;
                let f = starts.partition_point(|s| s.0 <= place) - 1;
                for v in [slot, id, starts[f].1, place - starts[f].0, len as u64, n] {
                    files.extend(v.to_le_bytes());
                }
                count += 1;
                records += n;
            }
            i += 512 + ((len + 511) & !511);
        }
        let i = i.min(buf.len());
        base += i as u64;
        buf.drain(..i);
        let keep = starts.partition_point(|s| s.0 <= base).saturating_sub(1);
        starts.drain(..keep);
    }
    drop(input);
    let mut rows = vec![];
    let found = best.len();
    let mut keys: Vec<_> = best.into_iter().collect();
    keys.sort_unstable_by_key(|x| x.0);
    for (_, (slot, row)) in keys {
        rows.extend(slot.to_le_bytes());
        rows.extend((row.len() as u32).to_le_bytes());
        rows.extend(row);
    }
    let name = format!("{out}/part-{}", p.i);
    crate::write(&format!("{name}.files"), &files);
    crate::write(&format!("{name}.bin"), &rows);
    let info = json!({"i":p.i,"a":p.a,"b":p.b,"first":first,"over":over,"end":end,"frames":frames,"files":count,"records":records,"found":found,"bytes":rows.len(),"twice_in_one_slot":twice});
    crate::write(&format!("{name}.json"), info.to_string().as_bytes());
    Ok(info.to_string())
}
pub fn read_want(path: &str) -> KeyMap<u32> {
    fs::read(path).unwrap().chunks_exact(36).map(|r| (r[..32].try_into().unwrap(), u32::from_le_bytes(r[32..].try_into().unwrap()))).collect()
}
/// scan WANT PARENT OUT; every line of the standard input is a part: number, first byte, end, size of the archive, pipe. Answers "done NUMBER" or "failed NUMBER why".
pub fn scan(a: &[String]) {
    let want = Arc::new(read_want(&a[0]));
    let parent: u64 = a[1].parse().unwrap();
    let out = a[2].clone();
    println!("ready {}", want.len());
    std::io::stdout().flush().unwrap();
    let mut threads = vec![];
    for l in std::io::stdin().lock().lines() {
        let l = l.unwrap();
        let w: Vec<&str> = l.split_whitespace().collect();
        let n = |i: usize| w[i].parse::<u64>().unwrap();
        let p = Part { i: n(0), a: n(1), b: n(2), size: n(3), pipe: w[4].to_owned() };
        let (want, out) = (want.clone(), out.clone());
        threads.push(std::thread::spawn(move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| part(&p, &want, parent, &out))).unwrap_or_else(|_| Err("panic".into()));
            match r {
                Ok(_) => println!("done {}", p.i),
                Err(e) => println!("failed {} {e}", p.i),
            }
            std::io::stdout().flush().unwrap();
        }));
    }
    for t in threads {
        t.join().unwrap();
    }
}
/// The newest state of every account in the files of all parts: slot of the account file, row as stored.
pub fn merge(files: &[String]) -> (HashMap<Key, (u64, Vec<u8>)>, u64) {
    let mut best: HashMap<Key, (u64, Vec<u8>)> = HashMap::new();
    let mut twice = 0;
    for f in files {
        let b = fs::read(f).unwrap_or_else(|e| panic!("{f}: {e}"));
        let mut i = 0;
        while i < b.len() {
            let slot = u64_at(&b, i);
            let n = u32::from_le_bytes(b[i + 8..i + 12].try_into().unwrap()) as usize;
            let row = &b[i + 12..i + 12 + n];
            i += 12 + n;
            let key: Key = row[16..48].try_into().unwrap();
            match best.get(&key) {
                Some(o) if o.0 == slot => {
                    twice += 1;
                    assert_eq!(o.1[8..], row[8..], "two states of one account in slot {slot}");
                }
                Some(o) if o.0 > slot => {}
                _ => {
                    best.insert(key, (slot, row.to_vec()));
                }
            }
        }
    }
    (best, twice)
}
