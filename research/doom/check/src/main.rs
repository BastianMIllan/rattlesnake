//! check so CART                                             writes CART/game.so and says what Solana's loader and verifier think of it
//! check run CART PICTURES KEYS|- [WAD|-] [--interp N] [--no-jit] [--alone]   our VM against Solana's JIT (all pictures) and interpreter (the first N)
//! check flip CART PICTURES KEYS|- [WAD|-] [--runs N] [--seed S]              one bit of one register flipped once in Solana's interpreter: is it seen?
//!   --control: the same without the flip, nothing may be seen then
mod engine;
use engine::*;
use solana_sbpf::{error::ProgramResult, interpreter::Interpreter};
use std::{collections::HashMap, env, fs, process::exit, time::Instant};
use vm::{Fault, Outcome, Table};

struct Cart { dir: String, text: Vec<u8>, rodata: Vec<u8>, ram: Vec<u8>, len: usize, entry: u64 }
fn cart(dir: &str) -> Cart {
    let rd = |x: &str| fs::read(format!("{dir}/{x}")).unwrap_or_else(|e| { println!("{dir}/{x}: {e}"); exit(2) }); let json = String::from_utf8(rd("cart.json")).unwrap();
    let num = |k: &str| json.split(&format!("\"{k}\":")).nth(1).unwrap().split([',', '}']).next().unwrap().trim().parse::<u64>().unwrap();
    Cart { dir: dir.into(), text: rd("text.bin"), rodata: rd("rodata.bin"), ram: rd("ram.bin"), len: num("ram_len") as usize, entry: num("entry") }
}
/// The same format as play/: lines "picture down key", key in hex.
fn keys(path: &str) -> HashMap<u32, Vec<(u8, u8)>> {
    let mut m: HashMap<u32, Vec<(u8, u8)>> = HashMap::new(); if path == "-" { return m; }
    for l in fs::read_to_string(path).unwrap().lines().filter(|l| !l.trim().is_empty() && !l.starts_with('#')) {
        let w: Vec<&str> = l.split_whitespace().collect(); m.entry(w[0].parse().unwrap()).or_default().push((w[1].parse().unwrap(), u8::from_str_radix(w[2], 16).unwrap()));
    } m
}
/// Our VM, and what it needs to say how a picture ended.
struct Ours { game: host::Game, before: Vec<u8>, secs: f64 }
impl Ours {
    fn new(c: &Cart, wad: &[u8]) -> Ours {
        let mut game = host::Game::new(c.text.clone(), c.rodata.clone(), &c.ram, c.len, wad).unwrap_or_else(|e| { println!("our VM: {e}"); exit(2) }); game.entry = c.entry;
        Ours { game, before: vec![], secs: 0.0 }
    }
    fn picture(&mut self, tic: u32, k: &[(u8, u8)]) -> End {
        self.before.clone_from(&self.game.mem[2].bytes); let (u, t) = (self.game.used, Instant::now()); let r = self.game.picture(tic, k); self.secs += t.elapsed().as_secs_f64();
        let used = self.game.used - u; if r.is_ok() { return End { how: "returned 0".into(), used }; }
        // `host` gives the end as a text for people. The same picture once more, for the kind of the end.
        self.game.mem[2].bytes.copy_from_slice(&self.before); self.game.mem[1].bytes.fill(0); let mut regs = [0u64; 11]; regs[1] = host::INPUT; regs[2] = self.game.mem.last().unwrap().start + 8; regs[10] = host::STACK + 4096;
        let mem = std::mem::take(&mut self.game.mem); let (how, s) = match vm::run_table(true, &self.game.text, host::TEXT, &Table::new(vec![]), &[], BUDGET, self.game.entry, regs, mem) {
            Outcome::Exited(r0, s) => (format!("returned {r0}"), s), Outcome::Running(s) => ("running".into(), s),
            Outcome::Faulted(f, s) => { let w = match f { Fault::ExceededMaxInstructions => "out of budget".into(), Fault::ExecutionOverrun => "ran past the end".into(), Fault::DivideByZero => "division by zero".into(), Fault::InvalidInstruction => "invalid instruction".into(),
                Fault::UnsupportedInstruction => "unsupported instruction".into(), Fault::CallDepthExceeded => "too many calls".into(), Fault::CallOutsideTextSegment => "call outside of the code".into(),
                Fault::AccessViolation(st, a, n) => format!("{} of {n} bytes at {a:#x} refused", if st { "store" } else { "load" }), _ => "another fault".to_string() }; (format!("{w} at instruction {}, {} calls deep", s.pc, s.frames.len()), s) }
        };
        assert_eq!(s.used, used); self.game.mem = s.mem; End { how, used }
    }
}
/// The first difference, if there is one.
fn compare(o: &Ours, a: &End, s: &Solana, b: &End) -> Option<String> {
    if a.how != b.how { return Some(format!("ours {}, Solana's {}", a.how, b.how)); } if a.used != b.used { return Some(format!("ours {} instructions, Solana's {}", a.used, b.used)); }
    for (x, y, start, name) in [(&o.game.mem[2].bytes, &s.account, host::INPUT, "account 0"), (&o.game.mem[1].bytes, &s.stack, host::STACK, "the stack")] {
        if x.len() != y.len() { return Some(format!("{name}: ours has {} bytes, Solana's {}", x.len(), y.len())); }
        if x != y { let i = x.iter().zip(y).position(|(p, q)| p != q).unwrap(); return Some(format!("{name}, address {:#x}: ours {:02x}, Solana's {:02x}; {} bytes differ", start + i as u64, x[i], y[i], x.iter().zip(y).filter(|(p, q)| p != q).count())); }
    } None
}
fn so(c: &Cart) -> Vec<u8> {
    let calls: Vec<String> = c.text.chunks(8).enumerate().filter(|(_, i)| i[0] == 0x85 && i[1] >> 4 == 0).map(|(n, i)| format!("{n}: {:#010x}", u32::from_le_bytes(i[4..8].try_into().unwrap()))).collect();
    if !calls.is_empty() { println!("{} syscalls in the code (instruction: hash): {}", calls.len(), calls[..calls.len().min(8)].join(", ")); }
    engine::elf(&c.rodata, &c.text, c.entry).unwrap_or_else(|e| { println!("no program file: {e}"); exit(1) })
}
fn solana(c: &Cart, l: &(std::sync::Arc<Vec<(u64, Vec<u8>)>>, u64), jit: bool) -> Solana {
    let f = fs::read(format!("{}/game.so", c.dir)).unwrap_or_else(|_| { println!("no game.so: run `check so {}` first", c.dir); exit(2) });
    let s = Solana::new(&f, &c.ram, c.len, l.clone(), jit).unwrap_or_else(|e| { println!("{e}"); exit(1) });
    if s.text() != &c.text[..] || s.rodata() != &c.rodata[..] { println!("game.so does not hold the bytes of text.bin and rodata.bin: run `check so {}` again", c.dir); exit(1); } s
}
fn main() {
    let mut a: Vec<String> = env::args().skip(1).collect();
    let mut flag = |name: &str, value: bool| -> Option<String> { let i = a.iter().position(|x| x == name)?; a.remove(i); Some(if value { a.remove(i) } else { String::new() }) };
    let interp: Option<u32> = flag("--interp", true).map(|x| x.parse().unwrap()); let nojit = flag("--no-jit", false).is_some(); let alone = flag("--alone", false).is_some();
    let runs: u32 = flag("--runs", true).map_or(20, |x| x.parse().unwrap()); let control = flag("--control", false).is_some(); let seed: u64 = flag("--seed", true).map_or(1, |x| x.parse().unwrap());
    if a.len() < 2 || (a[0] != "so" && a.len() < 4) { println!("check so CART | check run CART PICTURES KEYS [WAD] [--interp N] [--no-jit] [--alone] | check flip CART PICTURES KEYS [WAD] [--runs N] [--seed S]"); exit(2); }
    let c = cart(&a[1]);
    if a[0] == "so" {
        let f = so(&c); fs::write(format!("{}/game.so", c.dir), &f).unwrap(); let s = solana(&c, &levels(c.len, &[]), true);
        println!("game.so {} bytes: loaded by Executable::from_elf, accepted by RequisiteVerifier, compiled by the JIT; {} bytes read-only data and {} instructions, the same bytes as our VM runs", f.len(), s.rodata().len(), s.text().len() / 8); return;
    }
    let n: u32 = a[2].parse().unwrap(); let k = keys(&a[3]); let wad = a.get(4).filter(|x| *x != "-").map(|x| fs::read(x).unwrap()).unwrap_or_default(); let l = levels(c.len, &wad);
    if a[0] == "flip" { return flip(&c, n, &k, &wad, &l, runs, seed, control); }
    let few = interp.unwrap_or(n).min(n); let mut o = Ours::new(&c, &wad); let mut jit = (!nojit).then(|| solana(&c, &l, true)); let mut int = (few > 0).then(|| solana(&c, &l, false));
    let (mut tj, mut ti, mut done, mut jc, mut ic, mut iu) = (0.0, 0.0, 0u32, 0u32, 0u32, 0u64); let t = Instant::now(); let none = vec![];
    let time = |s: &mut Solana, f: u32, k: &[(u8, u8)]| { let t = Instant::now(); let e = s.picture(f, k); (e, t.elapsed().as_secs_f64()) };
    for f in 0..n {
        let k = k.get(&f).unwrap_or(&none); if f == few { int = None; }
        let (e, j, i) = if alone { (o.picture(f, k), jit.as_mut().map(|s| time(s, f, k)), int.as_mut().map(|s| time(s, f, k))) }
            else { std::thread::scope(|x| { let j = jit.as_mut().map(|s| x.spawn(|| time(s, f, k))); let i = int.as_mut().map(|s| x.spawn(|| time(s, f, k))); (o.picture(f, k), j.map(|h| h.join().unwrap()), i.map(|h| h.join().unwrap())) }) };
        for (name, s, r) in [("JIT", &jit, &j), ("interpreter", &int, &i)] { if let (Some(s), Some(r)) = (s, r) { if let Some(d) = compare(&o, &e, s, &r.0) { println!("DIFFERENT at picture {f}, Solana's {name}: {d}"); exit(1); } } }
        if let Some(r) = j { tj += r.1; jc += 1; } if let Some(r) = i { ti += r.1; ic += 1; iu += e.used; } done += 1;
        if e.how != "returned 0" { println!("picture {f} ended early in all engines, the same way: {}", e.how); break; }
        if o.game.head(6) != 0 { println!("picture {f}: status {} {}", o.game.head(6), o.game.message()); break; }
    }
    let bytes = o.game.mem[2].bytes.len() + o.game.mem[1].bytes.len(); let u = o.game.used; let d = host::digest(o.game.ram(), u);
    println!("no difference. {done} pictures, {u} instructions in our VM; after every picture: end, count and {bytes} bytes of memory");
    println!("Solana's JIT: {jc} pictures, {} instructions; Solana's interpreter: {ic} pictures, {iu} instructions", if jc > 0 { u } else { 0 });
    let v = |u: u64, s: f64| if s > 0.0 { u as f64 / s / 1e6 } else { 0.0 };
    println!("million instructions a second: ours {:.0}, JIT {:.0}, interpreter {:.0}; {:.1} s in all; digest {:016x}{:016x}", v(u, o.secs), v(u, tj), v(iu, ti), t.elapsed().as_secs_f64(), d[0], d[1]);
}

/// Which registers an instruction reads (bit r for register r). A return reads r0 only at the very end, a call passes everything on.
fn reads(i: &[u8]) -> u16 {
    let (dst, src) = (1u16 << (i[1] & 15), 1u16 << (i[1] >> 4)); let x = i[0] & 8 != 0;
    match i[0] & 7 { 0 => 0, 1 => src, 2 => dst, 3 => dst | src,
        5 | 6 => if i[0] == 0x85 || i[0] == 0x95 || i[0] == 0x05 { 0 } else if i[0] == 0x8d { dst } else { dst | if x { src } else { 0 } },
        _ => if i[0] == 0xdc || i[0] == 0xd4 || i[0] & 0xf0 == 0x80 { dst } else { (if i[0] & 0xf0 == 0xb0 { 0 } else { dst }) | if x { src } else { 0 } } }
}
fn flip(c: &Cart, n: u32, k: &HashMap<u32, Vec<(u8, u8)>>, wad: &[u8], l: &(std::sync::Arc<Vec<(u64, Vec<u8>)>>, u64), runs: u32, seed: u64, control: bool) {
    let mut x = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1; let mut rnd = |m: u64| { x ^= x << 13; x ^= x >> 7; x ^= x << 17; (x >> 11) % m };
    let mut plan: Vec<(u32, u64, usize, u32)> = (0..runs).map(|_| (rnd(n as u64) as u32, rnd(1 << 40), rnd(11) as usize, rnd(64) as u32)).collect(); plan.sort();
    let mut o = Ours::new(c, wad); let mut good = solana(c, l, false); let mut bad = solana(c, l, false); let (none, mut seen, mut at) = (vec![], 0, 0); let mut blind: HashMap<String, u32> = HashMap::new();
    for f in 0..n {
        let k = k.get(&f).unwrap_or(&none); let here: Vec<_> = plan.iter().filter(|p| p.0 == f).copied().collect(); let before = if here.is_empty() { vec![] } else { o.game.mem[2].bytes.clone() }; let e = o.picture(f, k);
        for (_, r, reg, bit) in here {
            at += 1; let place = r % e.used; bad.account.copy_from_slice(&before); good.account.copy_from_slice(&before); let mut path: Option<String> = None; let mut read = None; let mut endless = false;
            // The clean and the changed run side by side, until their registers agree again or their ways part.
            let mut b = End { how: String::new(), used: 0 };
            let g = good.with(f, k, |vg, eg, fg, _| { start(vg, eg); b = bad.with(f, k, |vb, eb, fb, _| { start(vb, eb); {
                let mut ig = Interpreter::new(vg, eg, vg_regs(vg), fg); let mut ib = Interpreter::new(vb, eb, vg_regs(vb), fb); let text = eb.get_text_bytes().1;
                let (mut more, mut left, mut watch) = (true, place, false); let (mut held, mut steps) = (0u16, 0u64);
                while more {
                    steps += 1; if steps > 4 * e.used { endless = true; break; }   // a flipped bit can make a loop endless
                    if left == 0 && !watch && path.is_none() { if !control { ib.reg[reg] ^= 1 << bit; } watch = true; held = 1 << reg; } else if left > 0 { left -= 1; }
                    let pc = ib.reg[11] as usize; let i = &text[pc * 8..pc * 8 + 8]; if watch && reads(i) & held != 0 { read.get_or_insert(format!("instruction {pc} (code {:02x})", i[0])); }
                    more = ib.step(); if watch { let m2 = ig.step(); held = (0..11).filter(|&r| ig.reg[r] != ib.reg[r]).fold(0, |m, r| m | 1 << r);
                        if ig.reg[11] != ib.reg[11] || m2 != more { watch = false; path = Some("other way".into()); } else if held == 0 { watch = false; path = Some(format!("gone after instruction {pc} (code {:02x})", i[0])); } } else if path.is_none() { ig.step(); }
                } }
                finish(vb) }); finish(vg) });
            let _ = g; if endless { b.how = "still running after four times the instructions".into(); } let place = format!("run {at}: picture {f}, before instruction {place} of {}, r{reg} bit {bit}", e.used);
            match compare(&o, &e, &bad, &b) { Some(d) => { seen += 1; println!("{place}: SEEN, {d}"); }
                None => { let why = match (&read, path.as_deref()) { (None, Some("other way")) => "other way without a read".into(), (None, _) => "nobody read the register before it was overwritten or the picture ended".to_string(), (Some(_), Some("other way")) => "it changed the way for a while, with the same result in the end".into(), (Some(_), _) => "it was read, but the result did not depend on this bit".into() };
                    println!("{place}: not seen: {why}; first read by {}; {}", read.as_deref().unwrap_or("nobody"), path.as_deref().unwrap_or("different until the end")); *blind.entry(why).or_default() += 1; } }
        }
    }
    println!("{seen} of {runs} seen"); for (w, n) in blind { println!("{n} not seen: {w}"); }
}
fn vg_regs(v: &solana_sbpf::vm::EbpfVm<Meter>) -> [u64; 12] { v.registers }

fn start(v: &mut solana_sbpf::vm::EbpfVm<Meter>, e: &solana_sbpf::elf::Executable<Meter>) { v.registers[11] = e.get_entrypoint_instruction_offset() as u64; v.previous_instruction_meter = BUDGET; v.due_insn_count = 0; v.program_result = ProgramResult::Ok(0); }
/// What execute_program does after the last step.
fn finish(v: &mut solana_sbpf::vm::EbpfVm<Meter>) -> (u64, ProgramResult) {
    use solana_sbpf::vm::ContextObject; let d = v.due_insn_count; v.context().consume(d); let used = BUDGET - v.context().get_remaining(); (used, std::mem::replace(&mut v.program_result, ProgramResult::Ok(0)))
}
