//! Does with its first account what the instruction data say, allowed or not. The second account is for lamports.
//!
//! | 0     | what: 0 flip a byte of the data, 1 take lamports, 2 give lamports, 3 another owner, 4 another length,
//! |       | 5 hand back 248 bytes of the data (reading)
//! | 8..16 | the offset, the number of lamports or the length
#![no_std]
#![no_main]
#[macro_use]
mod syscalls;
use syscalls::{instruction, word};

syscall!(sol_set_return_data(data, len));

unsafe fn add(at: *mut u8, n: u64) {
    let at = at.add(72) as *mut u64;
    at.write_unaligned(at.read_unaligned().wrapping_add(n));
}

#[no_mangle]
pub unsafe extern "C" fn entrypoint(input: *const u8) -> u64 {
    let (data, len) = instruction(input);
    if len < 16 {
        return 77;
    }
    let n = word(data.add(8));
    let first = input.add(8) as *mut u8;
    let end = first.add(88 + word(first.add(80)) as usize + 10240) as u64;
    let second = (((end + 7) & !7) + 8) as *mut u8;
    match *data {
        0 => {
            let at = first.add(88 + n as usize);
            at.write_volatile(!at.read_volatile());
        }
        1 => {
            add(first, n.wrapping_neg());
            add(second, n);
        }
        2 => {
            add(first, n);
            add(second, n.wrapping_neg());
        }
        3 => (first.add(40) as *mut u64).write_unaligned(n),
        4 => (first.add(80) as *mut u64).write_unaligned(n),
        5 => sol_set_return_data(first.add(88 + n as usize) as u64, 248),
        _ => return 78,
    }
    0
}
