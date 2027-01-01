//! Hands its instruction data to the program that is its first account: a call
//! between programs.
#![no_std]
#![no_main]
#[macro_use]
mod syscalls;
use syscalls::instruction;

syscall!(sol_invoke_signed_c(instruction, infos, infos_len, seeds, seeds_len) -> u64);

const HEAP: u64 = 0x3_0000_0000;

#[repr(C)]
struct Instruction {
    program_id: u64,
    accounts: u64,
    accounts_len: u64,
    data: u64,
    data_len: u64,
}

#[no_mangle]
pub unsafe extern "C" fn entrypoint(input: *const u8) -> u64 {
    let (data, data_len) = instruction(input);
    let call = Instruction {
        // 8 bytes for the number of accounts, 8 for the flags of the first one
        program_id: input.add(16) as u64,
        accounts: HEAP,
        accounts_len: 0,
        data: data as u64,
        data_len,
    };
    // no accounts and no seeds, but the addresses of these lists have to be good
    sol_invoke_signed_c(&call as *const _ as u64, HEAP, 0, HEAP, 0)
}
