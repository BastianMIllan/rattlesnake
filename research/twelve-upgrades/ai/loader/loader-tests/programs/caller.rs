// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! A program that calls the last of its accounts, with the other accounts and with what its instruction data says. Built by build.sh.
//!
//! Data: `0, data..` calls with this data. `1, n (u32), k (u32)` calls with a `Write` of the loader that has `n` bytes of payload and says that it has
//! `k`. `2, bump, i, data..` calls with this data, and account `i`, the program's address for the seeds "auth" and `bump`, signs.
#![no_std]
#![no_main]

use core::{ptr::null, slice::from_raw_parts};

#[repr(C)]
struct Meta {
    key: *const u8,
    writable: bool,
    signer: bool,
}
#[repr(C)]
struct Instruction {
    program: *const u8,
    metas: *const Meta,
    metas_len: u64,
    data: *const u8,
    data_len: u64,
}
#[repr(C)]
struct Info {
    key: *const u8,
    lamports: *mut u64,
    data_len: u64,
    data: *mut u8,
    owner: *const u8,
    rent_epoch: u64,
    signer: bool,
    writable: bool,
    executable: bool,
}
#[repr(C)]
struct Seeds {
    at: *const [u64; 2],
    len: u64,
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {}
}

const MOST: usize = 32;
const HEAP: *mut u8 = 0x3_0000_0000 as *mut u8;

#[no_mangle]
pub unsafe extern "C" fn entrypoint(input: *mut u8) -> u64 {
    let n = *(input as *const u64) as usize;
    if n == 0 || n > MOST {
        return 100;
    }
    let infos = HEAP as *mut Info;
    let metas = HEAP.add(MOST * size_of::<Info>()) as *mut Meta;
    let mut at = input.add(8);
    for i in 0..n {
        if *at != 255 {
            infos.add(i).write(core::ptr::read(infos.add(*at as usize)));
            at = at.add(8);
        } else {
            let len = *(at.add(80) as *const u64);
            let end = at.add(88 + len as usize + 10240);
            let end = end.add((end as usize).wrapping_neg() & 7);
            infos.add(i).write(Info {
                key: at.add(8),
                lamports: at.add(72) as *mut u64,
                data_len: len,
                data: at.add(88),
                owner: at.add(40),
                rent_epoch: *(end as *const u64),
                signer: *at.add(1) != 0,
                writable: *at.add(2) != 0,
                executable: *at.add(3) != 0,
            });
            at = end.add(8);
        }
        let x = &*infos.add(i);
        metas.add(i).write(Meta { key: x.key, writable: x.writable, signer: x.signer });
    }
    let given = from_raw_parts(at.add(8), *(at as *const u64) as usize);
    let mut data = (null::<u8>(), 0u64);
    let mut bump = 0u8;
    let mut signs = false;
    match given[0] {
        0 => data = (given.as_ptr().add(1), given.len() as u64 - 1),
        1 => {
            let number = |at: usize| u32::from_le_bytes([given[at], given[at + 1], given[at + 2], given[at + 3]]);
            let out = HEAP.add(8192);
            (out as *mut u32).write(1);
            (out.add(4) as *mut u32).write(0);
            (out.add(8) as *mut u64).write(number(5) as u64);
            for k in 0..number(1) as usize {
                out.add(16 + k).write(k as u8);
            }
            data = (out, 16 + number(1) as u64);
        }
        2 => {
            bump = given[1];
            signs = true;
            (*metas.add(given[2] as usize)).signer = true;
            data = (given.as_ptr().add(3), given.len() as u64 - 3);
        }
        _ => return 101,
    }
    let seed = [[b"auth".as_ptr() as u64, 4], [&bump as *const u8 as u64, 1]];
    let seeds = Seeds { at: seed.as_ptr(), len: 2 };
    let call = Instruction { program: (*infos.add(n - 1)).key, metas, metas_len: n as u64 - 1, data: data.0, data_len: data.1 };
    // the number of a system call is the hash of its name
    let invoke: extern "C" fn(*const Instruction, *const Info, u64, *const Seeds, u64) -> u64 =
        core::mem::transmute(0xa22b9c85u64 as usize);
    invoke(&call, infos, n as u64, &seeds, signs as u64)
}
