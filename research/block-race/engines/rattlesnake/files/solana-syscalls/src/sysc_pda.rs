//! THROWAWAY prototype (unproved), RSX_SYSC bit 8: memo of whole program address derivations.
//! A derivation is a pure function of the concatenated seed bytes, the program id and the kind (with or without a bump
//! search), once the inputs are accepted (at most 16 seeds of at most 32 bytes; the bump search only with fewer than 16).
//! The memo keeps its result; the caller repeats every unit charge of the stock loop, in the same order.
use {solana_program_runtime::solana_sbpf::sysc, solana_pubkey::Pubkey, std::cell::Cell};

/// seed bytes kept in an entry; longer keys are not remembered
pub const CAP: usize = 128;
const LOG2: u32 = 13;
pub const FIND: u8 = 1;
pub const CREATE: u8 = 2;

#[repr(C, align(64))]
struct Ent {
    hash: u64,
    len: u16,
    kind: u8,
    /// FIND: the bump found, 0 = none of 255..1; CREATE: 1 = an address, 0 = on the curve
    bump: u8,
    pid: [u8; 32],
    addr: [u8; 32],
    key: [u8; CAP],
}
thread_local! {
    static TAB: Cell<*mut Ent> = const { Cell::new(std::ptr::null_mut()) };
}
/// the memo, allocated and touched before the first use
pub fn ready() {
    let p = table().cast::<u8>();
    for i in (0..std::mem::size_of::<Ent>() << LOG2).step_by(4096) {
        unsafe { p.add(i).write_volatile(0) };
    }
}
#[cold]
#[inline(never)]
fn table() -> *mut Ent {
    unsafe {
        let l = std::alloc::Layout::from_size_align(std::mem::size_of::<Ent>() << LOG2, 4096).unwrap();
        let p = std::alloc::alloc_zeroed(l).cast::<Ent>();
        assert!(!p.is_null());
        TAB.with(|t| t.set(p));
        p
    }
}

pub struct Key {
    hash: u64,
    pid: [u8; 32],
    len: usize,
    kind: u8,
    buf: [u8; CAP],
}
#[inline(always)]
fn word(b: &[u8], i: usize) -> u64 { u64::from_le_bytes(b[i..i + 8].try_into().unwrap()) }
#[inline(always)]
fn mix(h: u64, w: u64) -> u64 { (h ^ w).wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(29) }

/// the key of a derivation; None: too long to remember
#[inline(always)]
pub fn key(kind: u8, seeds: &[&[u8]], pid: &Pubkey) -> Option<Key> {
    let mut k = Key { hash: 0, pid: pid.to_bytes(), len: 0, kind, buf: [0; CAP] };
    for s in seeds {
        if k.len + s.len() > CAP {
            sysc::count(143, 1);
            return None;
        }
        k.buf[k.len..k.len + s.len()].copy_from_slice(s);
        k.len += s.len();
    }
    let mut h = (k.len as u64) << 8 | kind as u64;
    for i in 0..k.len.div_ceil(8) {
        h = mix(h, word(&k.buf, 8 * i));
    }
    for i in 0..4 {
        h = mix(h, word(pid.as_ref(), 8 * i));
    }
    k.hash = h;
    Some(k)
}
#[inline(always)]
unsafe fn slot(k: &Key) -> *mut Ent {
    let mut p = TAB.with(|t| t.get());
    if p.is_null() {
        p = table();
    }
    p.add((k.hash >> (64 - LOG2)) as usize)
}
/// (bump or found flag, address) of a remembered derivation
#[inline(always)]
pub fn lookup(k: &Key) -> Option<(u8, [u8; 32])> {
    sysc::count(140, 1);
    unsafe {
        let e = &*slot(k);
        if e.hash == k.hash && e.len as usize == k.len && e.kind == k.kind && e.pid == k.pid && e.key[..k.len] == k.buf[..k.len] {
            sysc::count(141, 1);
            return Some((e.bump, e.addr));
        }
    }
    None
}
/// VERIFY: a remembered search result against the stock search
#[cold]
#[inline(never)]
pub fn verify_find(seeds: &[&[u8]], pid: &Pubkey, bump: u8, addr: &[u8; 32]) {
    let want = Pubkey::try_find_program_address(seeds, pid);
    let got = if bump == 0 { None } else { Some((Pubkey::from(*addr), bump)) };
    assert_eq!(want, got, "RSX_SYSC VERIFY find");
    sysc::count(151, 1);
}
/// VERIFY: a remembered address against the stock derivation
#[cold]
#[inline(never)]
pub fn verify_create(seeds: &[&[u8]], pid: &Pubkey, found: u8, addr: &[u8; 32]) {
    let want = Pubkey::create_program_address(seeds, pid).ok();
    let got = if found == 1 { Some(Pubkey::from(*addr)) } else { None };
    assert_eq!(want, got, "RSX_SYSC VERIFY create");
    sysc::count(152, 1);
}
/// random derivations, each remembered and then looked up again, against the stock functions; small table, so slots collide
pub fn selftest(n: u64) -> u64 {
    let mut x = 0x1234_5678_9abc_def0u64;
    let mut rnd = || { x ^= x << 13; x ^= x >> 7; x ^= x << 17; x };
    let mut hits = 0;
    let mut keep: Vec<(Vec<Vec<u8>>, Pubkey)> = Vec::new();
    for i in 0..n {
        // a mix of new inputs and inputs seen before, seed counts 0..15, lengths 0..32
        let (seeds, pid) = if i % 3 == 2 && !keep.is_empty() {
            keep[(rnd() % keep.len() as u64) as usize].clone()
        } else {
            let k = (rnd() % 16) as usize;
            let seeds: Vec<Vec<u8>> = (0..k).map(|_| { let l = (rnd() % 33) as usize; (0..l).map(|_| (rnd() % 4) as u8).collect() }).collect();
            let pid = Pubkey::from(std::array::from_fn::<u8, 32, _>(|_| (rnd() % 3) as u8));
            keep.push((seeds.clone(), pid));
            (seeds, pid)
        };
        let s: Vec<&[u8]> = seeds.iter().map(|v| v.as_slice()).collect();
        for kind in [FIND, CREATE] {
            let Some(k) = key(kind, &s, &pid) else { continue };
            match lookup(&k) {
                Some((b, a)) => {
                    hits += 1;
                    if kind == FIND { verify_find(&s, &pid, b, &a) } else { verify_create(&s, &pid, b, &a) }
                }
                None => {
                    if kind == FIND {
                        match Pubkey::try_find_program_address(&s, &pid) {
                            Some((a, b)) => insert(&k, b, &a.to_bytes()),
                            None => insert(&k, 0, &[0; 32]),
                        }
                    } else {
                        match Pubkey::create_program_address(&s, &pid) {
                            Ok(a) => insert(&k, 1, &a.to_bytes()),
                            Err(_) => insert(&k, 0, &[0; 32]),
                        }
                    }
                }
            }
        }
    }
    hits
}
#[inline(always)]
pub fn insert(k: &Key, bump: u8, addr: &[u8; 32]) {
    sysc::count(142, 1);
    unsafe {
        let e = &mut *slot(k);
        e.hash = k.hash;
        e.len = k.len as u16;
        e.kind = k.kind;
        e.bump = bump;
        e.pid = k.pid;
        e.addr = *addr;
        e.key[..k.len].copy_from_slice(&k.buf[..k.len]);
    }
}
