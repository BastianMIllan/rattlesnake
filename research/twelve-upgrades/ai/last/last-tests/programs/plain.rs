//! Says which version it is, for deployments and upgrades. The feature "fees"
//! adds a call of `sol_get_fees_sysvar`, a syscall that the chain can take away.
#![no_std]
#![no_main]
#[macro_use]
mod syscalls;

syscall!(sol_log_64_(a, b, c, d, e));
#[cfg(feature = "fees")]
syscall!(sol_get_fees_sysvar(to) -> u64);

const VERSION: u64 = if cfg!(feature = "second") { 2 } else { 1 };

#[no_mangle]
pub unsafe extern "C" fn entrypoint(_input: *const u8) -> u64 {
    #[cfg(feature = "fees")]
    sol_get_fees_sysvar(0x3_0000_0000);
    sol_log_64_(VERSION, 0, 0, 0, 0);
    0
}
