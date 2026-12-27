//! Runs a game program picture by picture in our VM. One picture is one call; the game's memory is the data of account 0.
use vm::{Outcome, Region, Table};
pub const RAM: usize = 0x60;
pub const INPUT: u64 = 0x4_0000_0000;
pub const TEXT: u64 = 0x1_0000_0000;
pub const STACK: u64 = 0x2_0000_0000;
pub const PIECE: usize = 10 * 1024 * 1024;
/// One account in Solana's own layout.
pub fn account(first: Option<u64>, n: u8, writable: bool, data: &[u8], len: usize) -> Vec<u8> {
    let mut b = Vec::with_capacity(len + 10240 + 120); if let Some(c) = first { b.extend(c.to_le_bytes()); }
    b.extend([0xff, 0, writable as u8, 0, 0, 0, 0, 0]); b.extend([n; 32]); b.extend([7u8; 32]); b.extend(1u64.to_le_bytes()); b.extend((len as u64).to_le_bytes());
    let at = b.len(); b.extend(data); b.resize(at + len + 10240, 0); while b.len() % 8 != 0 { b.push(0); } b.extend(u64::MAX.to_le_bytes()); b
}
/// The instruction: time in tics (35 a second) and the keys that changed.
pub fn instruction(tic: u32, keys: &[(u8, u8)]) -> Vec<u8> {
    let mut d = tic.to_le_bytes().to_vec(); d.extend((keys.len() as u32).to_le_bytes()); for k in keys { d.extend([k.0, k.1]); }
    let mut b = (d.len() as u64).to_le_bytes().to_vec(); b.extend(d); b.extend([7u8; 32]); b
}
pub struct Game { pub text: Vec<u8>, pub entry: u64, pub mem: Vec<Region>, table: Table, pub used: u64 }
impl Game {
    pub fn new(text: Vec<u8>, rodata: Vec<u8>, ram: &[u8], ram_len: usize, wad: &[u8]) -> Result<Game, String> {
        if !vm::verify(true, &text) { return Err("the verifier refused the program".into()); }
        let pieces: Vec<&[u8]> = wad.chunks(PIECE).collect(); let first = account(Some(1 + pieces.len() as u64), 1, true, ram, ram_len);
        let mut at = INPUT + first.len() as u64; let mut mem = vec![Region { start: 0, bytes: rodata, writable: false }, Region { start: STACK, bytes: vec![0; 64 * 4096], writable: true }, Region { start: INPUT, bytes: first, writable: true }];
        for (i, p) in pieces.iter().enumerate() { let b = account(None, i as u8 + 2, false, p, p.len()); let n = b.len() as u64; mem.push(Region { start: at, bytes: b, writable: false }); at += n; }
        mem.push(Region { start: at, bytes: vec![], writable: false }); Ok(Game { text, entry: 0, mem, table: Table::new(vec![]), used: 0 })
    }
    /// One picture. Says how many instructions it took.
    pub fn picture(&mut self, tic: u32, keys: &[(u8, u8)]) -> Result<u64, String> {
        self.mem.last_mut().unwrap().bytes = instruction(tic, keys); self.mem[1].bytes.fill(0);
        let mut regs = [0u64; 11]; regs[1] = INPUT; regs[2] = self.mem.last().unwrap().start + 8; regs[10] = STACK + 4096;
        match vm::run_table(true, &self.text, TEXT, &self.table, &[], 1 << 40, self.entry, regs, std::mem::take(&mut self.mem)) {
            Outcome::Exited(r0, s) => { self.mem = s.mem; self.used += s.used; if r0 == 0 { Ok(s.used) } else { Err(format!("the program returned {r0}")) } }
            Outcome::Faulted(_, s) => { let what = format!("fault at instruction {} after {}, {} calls deep, registers {:x?}", s.pc, s.used, s.frames.len(), s.regs); self.used += s.used; self.mem = s.mem; Err(format!("{}{what}", self.message())) }
            Outcome::Running(_) => Err("still running".into()),
        }
    }
    /// The text of the game's own error, if there is one.
    pub fn message(&self) -> String {
        if self.head(6) == 0 { return String::new(); } let m = self.head(7) as usize; let r = self.ram(); if m >= r.len() { return String::new(); }
        format!("[{}] ", String::from_utf8_lossy(&r[m..(m + 200).min(r.len())]).split('\0').next().unwrap())
    }
    pub fn ram(&self) -> &[u8] { &self.mem[2].bytes[RAM..] }
    pub fn head(&self, i: usize) -> u32 { u32::from_le_bytes(self.ram()[i * 4..i * 4 + 4].try_into().unwrap()) }
    pub fn screen(&self) -> &[u8] { let o = self.head(2) as usize; &self.ram()[o..o + 64000] }
    pub fn palette(&self) -> &[u8] { let o = self.head(3) as usize; &self.ram()[o..o + 768] }
}
/// 128 bits over the game's memory and the instructions used: two engines agree if these agree.
pub fn digest(ram: &[u8], used: u64) -> [u64; 2] {
    let (mut a, mut b) = (0xcbf2_9ce4_8422_2325u64 ^ used, 0x9e37_79b9_7f4a_7c15u64.wrapping_add(used)); let (w, rest) = ram.as_chunks::<8>();
    for c in w { let v = u64::from_le_bytes(*c); a = (a ^ v).wrapping_mul(0x100_0000_01b3).rotate_left(23); b = (b.rotate_left(5) ^ v).wrapping_mul(0x517c_c1b7_2722_0a95); }
    for &c in rest { a = (a ^ c as u64).wrapping_mul(0x100_0000_01b3); b = (b.rotate_left(5) ^ c as u64).wrapping_mul(0x517c_c1b7_2722_0a95); } [a, b]
}
