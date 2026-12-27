//! The same exports as page/, with Solana's own interpreter (solana-sbpf 0.32.0, patched only where it asks the operating system for memory and for
//! 32-bit addresses) in place of our VM. `load` builds the program file (game.so) and takes it through Solana's loader and verifier.
#[allow(dead_code)] // the names that only check/ uses (and the compiler 1.93.0 crashes on the warning)
#[path = "../../src/engine.rs"] mod engine;
use std::cell::UnsafeCell;
struct State { rooms: Vec<Vec<u8>>, keys: Vec<(u8, u8)>, game: Option<engine::Solana>, last: u64, digest: [u8; 16], why: Vec<u8> }
struct Cell(UnsafeCell<State>);
// SAFETY: a WASM instance without shared memory has one thread, and no export calls another one.
unsafe impl Sync for Cell {}
static S: Cell = Cell(UnsafeCell::new(State { rooms: Vec::new(), keys: Vec::new(), game: None, last: 0, digest: [0; 16], why: Vec::new() }));
fn s() -> &'static mut State { unsafe { &mut *S.0.get() } }
fn say(t: &str) { let w = &mut s().why; w.clear(); w.extend(t.bytes().filter(|&b| b != 0)); w.push(0); }
fn take(p: *const u8, n: usize) -> Option<Vec<u8>> {
    if n == 0 { return Some(Vec::new()); }
    let i = s().rooms.iter().position(|r| r.as_ptr() == p && r.len() >= n)?; let mut r = s().rooms.swap_remove(i); r.truncate(n); Some(r)
}
#[unsafe(no_mangle)] pub extern "C" fn room(n: usize) -> *mut u8 { let mut r = vec![0u8; n.max(1)]; let p = r.as_mut_ptr(); s().rooms.push(r); p }
#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)] pub extern "C" fn load(text: *const u8, textn: usize, rodata: *const u8, rodatan: usize, ram: *const u8, ramn: usize, ram_len: usize, wad: *const u8, wadn: usize) -> i32 {
    std::panic::set_hook(Box::new(|p| say(&p.to_string()))); s().game = None; s().keys.clear();
    let (Some(t), Some(r), Some(m), Some(w)) = (take(text, textn), take(rodata, rodatan), take(ram, ramn), take(wad, wadn)) else { say("a file is not in a room"); return 1 };
    if ram_len > host::PIECE || m.len() > ram_len || ram_len < 64 { say("the memory of the game does not fit into one account"); return 2; }
    match engine::elf(&r, &t, 0).and_then(|so| engine::Solana::new(&so, &m, ram_len, engine::levels(ram_len, &w), false)) { Ok(g) => { s().game = Some(g); s().rooms = Vec::new(); say(""); 0 } Err(e) => { say(&e); 3 } }
}
#[unsafe(no_mangle)] pub extern "C" fn key(down: u32, code: u32) { s().keys.push(((down != 0) as u8, code as u8)); }
#[unsafe(no_mangle)] pub extern "C" fn picture(tic: u32) -> f64 {
    let keys = std::mem::take(&mut s().keys); let Some(g) = s().game.as_mut() else { say("nothing is loaded"); return -1.0 };
    let e = g.picture(tic, &keys); if e.how == "returned 0" { s().last = e.used; e.used as f64 } else { say(&format!("{} after {} instructions", e.how, e.used)); -1.0 }
}
#[unsafe(no_mangle)] pub extern "C" fn ram() -> *const u8 { s().game.as_ref().map_or(std::ptr::null(), |g| g.ram().as_ptr()) }
#[unsafe(no_mangle)] pub extern "C" fn digest() -> *const u8 {
    if let Some(g) = s().game.as_ref() { let d = host::digest(g.ram(), s().last); s().digest[..8].copy_from_slice(&d[0].to_le_bytes()); s().digest[8..].copy_from_slice(&d[1].to_le_bytes()); }
    s().digest.as_ptr()
}
#[unsafe(no_mangle)] pub extern "C" fn why() -> *const u8 { if s().why.is_empty() { say(""); } s().why.as_ptr() }
/// The engine wants a random number to hide the addresses of its machine code. There is no machine code in a browser.
fn no_random(b: &mut [u8]) -> Result<(), getrandom::Error> { b.fill(7); Ok(()) }
getrandom::register_custom_getrandom!(no_random);
