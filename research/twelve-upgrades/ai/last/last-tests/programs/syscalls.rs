// Each system call as a function of numbers. The old program format finds them
// by name when it is loaded, the new one (v3) has their hashes in the code.
#[cfg(not(target_feature = "static-syscalls"))]
macro_rules! syscall {
    ($name:ident($($arg:ident),*) $(-> $ret:ty)?) => {
        extern "C" {
            fn $name($($arg: u64),*) $(-> $ret)?;
        }
    };
}
#[cfg(target_feature = "static-syscalls")]
macro_rules! syscall {
    ($name:ident($($arg:ident),*) $(-> $ret:ty)?) => {
        #[inline(always)]
        unsafe fn $name($($arg: u64),*) $(-> $ret)? {
            #[repr(usize)]
            enum Code {
                It = crate::syscalls::hash(stringify!($name).as_bytes()),
            }
            let call: extern "C" fn($($arg: u64),*) $(-> $ret)? = core::mem::transmute(Code::It);
            call($($arg),*)
        }
    };
}

/// murmur3_32 with the seed 0
#[cfg(target_feature = "static-syscalls")]
pub const fn hash(name: &[u8]) -> usize {
    const fn mix(k: u32) -> u32 {
        k.wrapping_mul(0xcc9e2d51).rotate_left(15).wrapping_mul(0x1b873593)
    }
    let mut h: u32 = 0;
    let mut i = 0;
    while i + 4 <= name.len() {
        let k = u32::from_le_bytes([name[i], name[i + 1], name[i + 2], name[i + 3]]);
        h = (h ^ mix(k)).rotate_left(13).wrapping_mul(5).wrapping_add(0xe6546b64);
        i += 4;
    }
    let mut k = 0;
    let mut j = name.len();
    while j > i {
        j -= 1;
        k = k << 8 | name[j] as u32;
    }
    h = (h ^ mix(k)) ^ name.len() as u32;
    h = (h ^ h >> 16).wrapping_mul(0x85ebca6b);
    h = (h ^ h >> 13).wrapping_mul(0xc2b2ae35);
    (h ^ h >> 16) as usize
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {}
}

pub unsafe fn word(at: *const u8) -> u64 {
    core::ptr::read_unaligned(at as *const u64)
}

/// Where the instruction data is, and its length: behind the accounts.
pub unsafe fn instruction(input: *const u8) -> (*const u8, u64) {
    let accounts = word(input);
    let mut at = input.add(8);
    for _ in 0..accounts {
        at = if *at == 0xff {
            let end = at.add(88 + word(at.add(80)) as usize + 10240) as u64;
            (((end + 7) & !7) + 8) as *const u8
        } else {
            at.add(8)
        };
    }
    (at.add(8), word(at))
}
