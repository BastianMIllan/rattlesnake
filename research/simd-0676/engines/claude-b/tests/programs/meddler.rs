//! Tries to change an account in the ways a program has: with its own instructions, or through the system program.
//!
//! Accounts: the target, another account of this program, the system program; then whatever a call wants to see.
//! Instruction data: byte 0 is what to do, see `entrypoint`; bytes 8..16 a number; from byte 16 on the seeds of the
//! target (the name of 12 bytes and the epoch of 8, then the bump).
#![no_std]
#![no_main]

extern "C" {
    fn sol_invoke_signed_c(instruction: *const Call, infos: *const Info, n: u64, signers: *const Signer, m: u64) -> u64;
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {}
}

#[repr(C)]
struct Meta {
    key: *const u8,
    writable: bool,
    signer: bool,
}
#[repr(C)]
struct Call {
    program: *const u8,
    metas: *const Meta,
    metas_len: u64,
    data: *const u8,
    data_len: u64,
}
#[repr(C)]
struct Info {
    key: *const u8,
    lamports: *const u64,
    data_len: u64,
    data: *const u8,
    owner: *const u8,
    rent_epoch: u64,
    signer: bool,
    writable: bool,
    executable: bool,
}
#[repr(C)]
struct Seed {
    at: *const u8,
    len: u64,
}
#[repr(C)]
struct Signer {
    seeds: *const Seed,
    len: u64,
}

unsafe fn word(at: *const u8) -> u64 {
    core::ptr::read_unaligned(at as *const u64)
}
/// The header of an account in the input, and where the next one begins
unsafe fn next(at: *mut u8) -> *mut u8 {
    let end = at.add(88 + word(at.add(80)) as usize + 10240) as u64;
    (((end + 7) & !7) + 8) as *mut u8
}
unsafe fn info(a: *mut u8, signer: bool) -> Info {
    Info {
        key: a.add(8),
        owner: a.add(40),
        lamports: a.add(72) as *const u64,
        data_len: word(a.add(80)),
        data: a.add(88),
        rent_epoch: 0,
        signer,
        writable: true,
        executable: false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn entrypoint(input: *mut u8) -> u64 {
    let n = word(input);
    let target = input.add(8);
    let mine = next(target);
    let mut at = next(mine);
    let system = at;
    for _ in 2..n {
        at = next(at);
    }
    let data = at.add(8);
    let amount = word(data.add(8));
    let lamports = |a: *mut u8| a.add(72) as *mut u64;
    match *data {
        // look at it only
        0 => return if word(target.add(80)) > 0 && *target.add(88) != 1 { 100 } else { 0 },
        // one byte of the data
        1 => *target.add(88 + amount as usize) ^= 1,
        // take lamports out of it
        2 => {
            *lamports(target) -= amount;
            *lamports(mine) += amount;
        }
        // put lamports into it
        3 => {
            *lamports(mine) -= amount;
            *lamports(target) += amount;
        }
        // another length
        4 => *(target.add(80) as *mut u64) = amount,
        // another owner: this program
        5 => core::ptr::copy_nonoverlapping(mine.add(40), target.add(40), 32),
        // the system program, with the signature of the address if this program could give it: 6 transfer out of it, 7 another owner,
        // 8 another length, 9 transfer into it from this program's own address
        what => {
            let mut bytes = [0u8; 52];
            let len = match what {
                6 | 9 => {
                    bytes[0] = 2;
                    core::ptr::copy_nonoverlapping(data.add(8), bytes.as_mut_ptr().add(4), 8);
                    12
                }
                7 => {
                    bytes[0] = 1;
                    core::ptr::copy_nonoverlapping(mine.add(40), bytes.as_mut_ptr().add(4), 32);
                    36
                }
                _ => {
                    bytes[0] = 8;
                    core::ptr::copy_nonoverlapping(data.add(8), bytes.as_mut_ptr().add(4), 8);
                    12
                }
            };
            let (from, to) = if what == 9 { (mine, target) } else { (target, mine) };
            let metas = [
                Meta { key: from.add(8), writable: true, signer: true },
                Meta { key: to.add(8), writable: true, signer: false },
            ];
            let call = Call {
                program: system.add(8),
                metas: metas.as_ptr(),
                metas_len: if what == 6 || what == 9 { 2 } else { 1 },
                data: bytes.as_ptr(),
                data_len: len,
            };
            let infos = [info(target, false), info(mine, false)];
            let seeds = [
                Seed { at: data.add(16), len: 12 },
                Seed { at: data.add(28), len: 8 },
                Seed { at: data.add(36), len: 1 },
            ];
            let signer = Signer { seeds: seeds.as_ptr(), len: 3 };
            return sol_invoke_signed_c(&call, infos.as_ptr(), 2, &signer, 1);
        }
    }
    0
}
