// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! What the instruction data tells ../program/robot.c to do. Accounts are numbers in the list of the instruction.

pub const WRITE: u8 = 1;
pub const SIGN: u8 = 2;

pub type Op = Vec<u8>;

/// a call to another program: `accounts` are (number, flags), `data` is an `Op` if the other one is a robot, too
pub fn call(program: u8, accounts: &[(u8, u8)], data: &[u8]) -> Op {
    let mut op = vec![1, program, accounts.len() as u8];
    accounts.iter().for_each(|a| op.extend([a.0, a.1]));
    op.extend(data);
    op
}
/// compares r3, r4 and r5 and the slice behind r4 with what the input region says; 101 to 103 if they are something else
pub fn slice() -> Op {
    vec![2]
}
/// logs the height of the stack
pub fn height() -> Op {
    vec![3]
}
pub fn write(account: u8, at: u8, value: u8) -> Op {
    vec![4, account, at, value]
}
/// ends with this error; 0 is none
pub fn end(code: u8) -> Op {
    vec![5, code]
}
/// 201 to 203 if a frame of the stack or the heap is not empty, and fills both
pub fn zero() -> Op {
    vec![6]
}
pub fn repeat(times: u8, op: &[u8]) -> Op {
    [&[7, times], op].concat()
}
pub fn then(first: &[u8], second: &[u8]) -> Op {
    let n = u16::try_from(first.len()).unwrap().to_le_bytes();
    [&[8, n[0], n[1]], first, second].concat()
}
/// writes into entry `i` of the slice behind r4
pub fn poke(i: u8) -> Op {
    vec![9, i]
}
pub fn burn(n: u8) -> Op {
    vec![10, n]
}
pub fn give_back(data: &[u8]) -> Op {
    [&[11], data].concat()
}
/// logs the units that are left
pub fn units() -> Op {
    vec![12]
}
/// reads the entry that is `i` behind the last one of the slice
pub fn beyond(i: u8) -> Op {
    vec![13, i]
}
