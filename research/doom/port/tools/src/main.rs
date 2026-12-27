//! bench CART PICTURES KEYS WAD [hash FILE] [prof SYMS FROM] [save DIR F,F,..] [quiet] : measures the DOOM cart. KEYS as in play.
//! gt FILE: the numbers in KEYS are game tics; writes the same keys with picture numbers to FILE, for play.
//! hash: per picture "picture gametic wipe hash" of the 64000 bytes and the palette. prof: own interpreter from picture FROM on, counts per function and the real call depth.
use std::{collections::HashMap, env, fs, time::Instant};
use vm::{alu32_op, alu64_op, decode, fetch, rel, taken, target, Kind, Res};
fn fnv(b: &[u8], mut h: u64) -> u64 { for &c in b { h = (h ^ c as u64).wrapping_mul(0x100_0000_01b3); } h }
struct Prof { hits: Vec<u64>, calls: HashMap<(u64, u64), u64>, depth: usize, deep: Vec<u64> }
fn run(g: &mut host::Game, tic: u32, keys: &[(u8, u8)], p: &mut Prof) -> Result<u64, String> {
    g.mem.last_mut().unwrap().bytes = host::instruction(tic, keys); g.mem[1].bytes.fill(0);
    let mut r = [0u64; 11]; r[1] = host::INPUT; r[2] = g.mem.last().unwrap().start + 8; r[10] = host::STACK + 4096; let (mut pc, mut used) = (0u64, 0u64); let mut fr: Vec<([u64; 5], u64, u64)> = vec![]; let mut me = 0u64;
    let Game { text, mem } = Game { text: &g.text, mem: &mut g.mem };
    loop {
        let i = fetch(text, pc); p.hits[pc as usize] += 1; used += 1; let (d, s) = (i.dst as usize, i.src as usize); let sx = i.imm as u32 as i32 as i64 as u64;
        macro_rules! at { ($a:expr, $n:expr) => {{ let a = $a; let k = mem.iter().position(|m| m.start <= a && a - m.start + $n <= m.bytes.len() as u64).ok_or(format!("fault pc {pc} address {a:x} depth {}", fr.len()))?; (k, (a - mem[k].start) as usize) }} }
        let n = match i.opc / 8 % 4 { 0 => 4usize, 1 => 2, 2 => 1, _ => 8 }; let off = i.off as u16 as i16 as i64 as u64;
        match decode(true, i.opc) {
            Kind::Alu32(o, x) => { match alu32_op(o, r[d], if x { r[s] } else { sx }) { Res::Val(v) => r[d] = v, _ => return Err(format!("alu32 pc {pc}")) } pc += 1; }
            Kind::Alu64(o, x) => { match alu64_op(o, r[d], if x { r[s] } else { sx }) { Res::Val(v) => r[d] = v, _ => return Err(format!("alu64 pc {pc}")) } pc += 1; }
            Kind::Lddw => { r[d] = i.imm | fetch(text, pc + 1).imm << 32; pc += 2; }
            Kind::Load => { let (k, a) = at!(r[s].wrapping_add(off), n as u64); let mut b = [0u8; 8]; b[..n].copy_from_slice(&mem[k].bytes[a..a + n]); r[d] = u64::from_le_bytes(b); pc += 1; }
            Kind::StoreImm | Kind::StoreReg => { let v = if matches!(decode(true, i.opc), Kind::StoreImm) { sx } else { r[s] }; let (k, a) = at!(r[d].wrapping_add(off), n as u64); if !mem[k].writable { return Err(format!("write to read only pc {pc}")); } mem[k].bytes[a..a + n].copy_from_slice(&v.to_le_bytes()[..n]); pc += 1; }
            Kind::Jump(c, x) => { pc = if taken(c, r[d], if x { r[s] } else { sx }) { target(pc, i.off) } else { pc + 1 }; }
            Kind::Jump32(..) => return Err("jump32".into()),
            Kind::CallImm | Kind::CallReg => { let t = if matches!(decode(true, i.opc), Kind::CallImm) { rel(pc, i.imm) } else { (r[d] - host::TEXT) / 8 }; *p.calls.entry((me, t)).or_default() += 1; fr.push(([r[6], r[7], r[8], r[9], r[10]], pc + 1, me)); me = t; if fr.len() > p.depth { p.depth = fr.len(); p.deep = fr.iter().map(|f| f.2).chain([t]).collect(); } r[10] += 4096; pc = t; }
            Kind::Exit => match fr.pop() { None => { g.used += used; return Ok(used); } Some((q, back, m)) => { r[6..=10].copy_from_slice(&q); pc = back; me = m; } },
            _ => return Err(format!("unknown opcode at {pc}")),
        }
    }
}
struct Game<'a> { text: &'a Vec<u8>, mem: &'a mut Vec<vm::Region> }
fn main() {
    let a: Vec<String> = env::args().collect(); let rd = |x: &str| fs::read(format!("{}/{x}", a[1])).unwrap(); let n: u32 = a[2].parse().unwrap(); let opt = |x: &str| a.iter().position(|y| y == x);
    let json = String::from_utf8(rd("cart.json")).unwrap(); let len: usize = json.split("\"ram_len\":").nth(1).unwrap().split(',').next().unwrap().parse().unwrap();
    let keys: Vec<(u32, u8, u8)> = if a[3] == "-" { vec![] } else { fs::read_to_string(&a[3]).unwrap().lines().map(|l| l.split('#').next().unwrap()).filter(|l| !l.trim().is_empty()).map(|l| { let w: Vec<&str> = l.split_whitespace().collect(); (w[0].parse().unwrap(), w[1].parse().unwrap(), u8::from_str_radix(w[2], 16).unwrap()) }).collect() };
    let mut g = host::Game::new(rd("text.bin"), rd("rodata.bin"), &rd("ram.bin"), len, &fs::read(&a[4]).unwrap()).unwrap();
    let prof = opt("prof").map(|i| (a[i + 1].clone(), a[i + 2].parse::<u32>().unwrap())); let save = opt("save").map(|i| (a[i + 1].clone(), a[i + 2].split(',').map(|x| x.parse().unwrap()).collect::<Vec<u32>>()));
    let gt = opt("gt").map(|i| a[i + 1].clone()); let mut made = String::new(); let mut p = Prof { hits: vec![0; g.text.len() / 8 + 1], calls: HashMap::new(), depth: 0, deep: vec![] }; let mut out = String::new(); let (mut first, mut all, mut stack, mut last) = (0, vec![], 0, 0); let mut t = Instant::now();
    for f in 0..n {
        let now = if gt.is_none() { f } else if f == 0 || g.head(9) != 0 { u32::MAX } else { g.head(8) };
        let k: Vec<(u8, u8)> = keys.iter().filter(|k| k.0 == now).map(|k| (k.1, k.2)).collect(); if gt.is_some() { for x in &k { made += &format!("{f} {} {:x}\n", x.0, x.1); } } let pr = prof.as_ref().is_some_and(|x| f >= x.1);
        let r = if pr { run(&mut g, f, &k, &mut p) } else { g.picture(f, &k) };
        match r { Ok(u) => { if f == 0 { first = u; t = Instant::now(); } else { all.push((u, f)); } } Err(e) => { println!("picture {f}: {e} {}", g.message()); std::process::exit(1); } }
        if g.head(6) != 0 { println!("picture {f}: status {} {}", g.head(6), g.message()); break; } last = f;
        if opt("depth").is_some() { let s = &g.mem[1].bytes; if let Some(q) = s.iter().rposition(|&x| x != 0) { stack = stack.max(q / 4096 + 1); } }
        if opt("hash").is_some() { out += &format!("{f} {} {} {:016x}\n", g.head(8), g.head(9), fnv(g.palette(), fnv(g.screen(), 0xcbf2_9ce4_8422_2325))); }
        if let Some((d, l)) = &save { if l.contains(&f) { let (s, p) = (g.screen(), g.palette()); let mut o = b"P6 320 200 255\n".to_vec(); for &c in s { let c = c as usize * 3; o.extend(&p[c..c + 3]); } fs::write(format!("{d}/{f:05}.ppm"), o).unwrap(); } }
    }
    let s = t.elapsed().as_secs_f64(); let sum: u64 = all.iter().map(|x| x.0).sum(); let c = all.len().max(1) as u64; all.sort(); let d = host::digest(g.ram(), g.used);
    println!("start {first}; {} pictures: average {}, median {}, 99% {}, most {} (picture {}), {} above 6 million; {:.0} pictures a second, {:.0} million instructions a second; sounds {}, gametic {}, last {last}", c, sum / c, all[all.len() / 2].0, all[all.len() * 99 / 100].0, all.last().unwrap().0, all.last().unwrap().1, all.iter().filter(|x| x.0 > 6_000_000).count(), c as f64 / s, sum as f64 / s / 1e6, g.head(5), g.head(8));
    println!("above 6 million: {:?}", all.iter().rev().filter(|x| x.0 > 6_000_000).take(12).collect::<Vec<_>>()); println!("digest {:016x}{:016x}{}", d[0], d[1], if stack > 0 { format!(", stack frames touched {stack}") } else { String::new() });
    if let Some(f) = gt { fs::write(f, made).unwrap(); }
    if let Some(i) = opt("hash") { fs::write(&a[i + 1], out).unwrap(); }
    if let Some((sy, _)) = prof {
        let mut syms: Vec<(u64, u64, String)> = fs::read_to_string(sy).unwrap().lines().filter_map(|l| { let w: Vec<&str> = l.split_whitespace().collect(); if w.len() >= 8 && w[3] == "FUNC" { Some(((u64::from_str_radix(w[1], 16).unwrap() - host::TEXT) / 8, w[2].parse::<u64>().unwrap() / 8, w[7].to_string())) } else { None } }).collect(); syms.sort();
        let name = |pc: u64| syms.iter().rfind(|s| s.0 <= pc).map(|s| s.2.clone()).unwrap_or_default(); let tot: u64 = p.hits.iter().sum(); let mut v: Vec<(u64, u64, String)> = syms.iter().map(|s| (p.hits[s.0 as usize..((s.0 + s.1) as usize).min(p.hits.len())].iter().sum(), s.0, s.2.clone())).collect(); v.sort(); v.reverse();
        let np = (n - a[opt("prof").unwrap() + 2].parse::<u32>().unwrap()) as u64; println!("per picture {}; call depth {} : {}", tot / np, p.depth + 1, p.deep.iter().map(|&x| name(x)).collect::<Vec<_>>().join(" > "));
        for x in v.iter().take(28) { let ncalls: u64 = p.calls.iter().filter(|c| c.0.1 == x.1).map(|c| *c.1).sum(); let peak = p.hits[x.1 as usize..].iter().take(syms.iter().find(|s| s.0 == x.1).unwrap().1 as usize).max().unwrap() / np; println!("{:9} {:5.1}% {:7} calls {:7} peak  {}", x.0 / np, x.0 as f64 * 100.0 / tot as f64, ncalls / np, peak, x.2); }
    }
}
