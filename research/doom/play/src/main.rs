//! play CART PICTURES KEYS OUT [WAD] [SAVE,SAVE,...]: KEYS is a file with lines "picture down key" (key in hex) or "-". Saves pictures as OUT/NNNNN.ppm.
use std::{env, fs, time::Instant};
fn main() {
    let a: Vec<String> = env::args().collect(); let rd = |x: &str| fs::read(format!("{}/{x}", a[1])).unwrap(); let n: u32 = a[2].parse().unwrap();
    let json = String::from_utf8(rd("cart.json")).unwrap(); let len: usize = json.split("\"ram_len\":").nth(1).unwrap().split(',').next().unwrap().parse().unwrap();
    let keys: Vec<(u32, u8, u8)> = if a[3] == "-" { vec![] } else { fs::read_to_string(&a[3]).unwrap().lines().filter(|l| !l.trim().is_empty() && !l.starts_with('#')).map(|l| { let w: Vec<&str> = l.split_whitespace().collect(); (w[0].parse().unwrap(), w[1].parse().unwrap(), u8::from_str_radix(w[2], 16).unwrap()) }).collect() };
    let wad = a.get(5).filter(|x| *x != "-").map(|x| fs::read(x).unwrap()).unwrap_or_default(); let save: Vec<u32> = a.get(6).map(|x| x.split(',').map(|y| y.parse().unwrap()).collect()).unwrap_or_default();
    let mut g = host::Game::new(rd("text.bin"), rd("rodata.bin"), &rd("ram.bin"), len, &wad).unwrap(); let (mut max, mut first, t) = (0, 0, Instant::now()); let mut t1 = t;
    for f in 0..n {
        let k: Vec<(u8, u8)> = keys.iter().filter(|k| k.0 == f).map(|k| (k.1, k.2)).collect();
        match g.picture(f, &k) { Ok(u) => if f == 0 { first = u; t1 = Instant::now(); } else { max = max.max(u); }, Err(e) => { println!("picture {f}: {e}"); std::process::exit(1); } }
        if save.contains(&f) { let (s, p) = (g.screen(), g.palette()); let mut o = b"P6 320 200 255\n".to_vec(); for &c in s { let c = c as usize * 3; o.extend(&p[c..c + 3]); } fs::write(format!("{}/{f:05}.ppm", a[4]), o).unwrap(); }
        if g.head(6) != 0 { let m = g.head(7) as usize; println!("picture {f}: status {} {}", g.head(6), String::from_utf8_lossy(&g.ram()[m..(m + 200).min(g.ram().len())]).split('\0').next().unwrap()); break; }
    }
    let s = t1.elapsed().as_secs_f64(); let rest = g.used - first;
    println!("start {first} instructions; then {} a picture on average, {max} at most; {:.0} million a second, {:.0} pictures a second", rest / (n.max(2) - 1) as u64, rest as f64 / s / 1e6, (n - 1) as f64 / s);
}
