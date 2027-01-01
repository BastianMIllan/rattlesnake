//! Calls one syscall with the five numbers that the test wrote into the
//! instruction, so that a test can hand over whatever it likes: wrong
//! addresses, wrong lengths, overlaps.
//!
//! Instruction data:
//! | 0      | which syscall, see `call` below
//! | 2..4   | number of calls one after the other, little endian, 0 means 1
//! | 8..48  | the five arguments
//! | 48..56 | address of the bytes to hand back
//! | 56..64 | their length
//! | 64..   | copied to the start of the heap before the call
//!
//! It logs the compute units before and after the calls and what the last call
//! returned, and hands the bytes back as return data. The feature "modexp"
//! leaves `sol_big_mod_exp` in the program: without it the program can be
//! loaded where this syscall is not known.
#![no_std]
#![no_main]
#[macro_use]
mod syscalls;
use syscalls::{instruction, word};

syscall!(sol_log_64_(a, b, c, d, e));
syscall!(sol_log_compute_units_());
syscall!(sol_set_return_data(data, len));
syscall!(sol_memcpy_(to, from, len));
syscall!(sol_curve_validate_point(a, b, c, d, e) -> u64);
syscall!(sol_curve_group_op(a, b, c, d, e) -> u64);
syscall!(sol_curve_multiscalar_mul(a, b, c, d, e) -> u64);
syscall!(sol_curve_decompress(a, b, c, d, e) -> u64);
syscall!(sol_curve_pairing_map(a, b, c, d, e) -> u64);
#[cfg(feature = "modexp")]
syscall!(sol_big_mod_exp(a, b, c, d, e) -> u64);

const HEAP: u64 = 0x3_0000_0000;

type Args = (u64, u64, u64, u64, u64);

/// The notes of the units stand around nothing but the calls. Every syscall
/// goes through the same instructions here, so what is between the notes is the
/// same for all of them but for the price of the syscall.
#[inline(never)]
unsafe fn measured(times: u32, x: &Args, call: unsafe fn(u64, u64, u64, u64, u64) -> u64) -> u64 {
    let mut result = 0;
    sol_log_compute_units_();
    for _ in 0..times {
        result = call(x.0, x.1, x.2, x.3, x.4);
    }
    sol_log_compute_units_();
    result
}
macro_rules! call {
    ($times:expr, $args:expr, $name:ident) => {
        measured($times, $args, |a, b, c, d, e| $name(a, b, c, d, e))
    };
}

#[no_mangle]
pub unsafe extern "C" fn entrypoint(input: *const u8) -> u64 {
    let (data, len) = instruction(input);
    if len < 64 {
        return 77;
    }
    if len > 64 {
        sol_memcpy_(HEAP, data.add(64) as u64, len - 64);
    }
    let times = core::cmp::max(1, *data.add(2) as u32 | (*data.add(3) as u32) << 8);
    let args = (
        word(data.add(8)),
        word(data.add(16)),
        word(data.add(24)),
        word(data.add(32)),
        word(data.add(40)),
    );
    let result = match *data {
        #[cfg(feature = "modexp")]
        0 => call!(times, &args, sol_big_mod_exp),
        1 => call!(times, &args, sol_curve_validate_point),
        2 => call!(times, &args, sol_curve_group_op),
        3 => call!(times, &args, sol_curve_multiscalar_mul),
        4 => call!(times, &args, sol_curve_decompress),
        5 => call!(times, &args, sol_curve_pairing_map),
        _ => return 78,
    };
    sol_log_64_(result, 0, 0, 0, 0);
    let out_len = word(data.add(56));
    if out_len > 0 {
        sol_set_return_data(word(data.add(48)), out_len);
    }
    0
}
