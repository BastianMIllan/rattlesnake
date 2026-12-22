//! THROWAWAY prototype support (unproved) for RSX_CROSS: direct looks at accounts that nobody borrows
use super::*;
use std::mem::{offset_of, size_of};

const _: () = assert!(
    size_of::<AccountSharedFields>() == 88
        && offset_of!(AccountSharedFields, key) == 0
        && offset_of!(AccountSharedFields, owner) == 32
        && offset_of!(AccountSharedFields, lamports) == 64
        && offset_of!(AccountSharedFields, payload) == 72
);

impl TransactionAccounts {
    /// `try_borrow_mut` would succeed
    #[inline(always)]
    pub fn free(&self, index: IndexOfAccount) -> bool {
        self.borrow_counters.get(index as usize).is_some_and(|c| c.counter.get() == 0)
    }
    /// The fields of an account: key at 0, owner at 32, lamports at 64, length of the data at 80. The length is right whenever nobody
    /// borrows the account (`AccountRefMut::drop` writes it). None if there is no such account.
    #[inline(always)]
    pub fn head(&self, index: IndexOfAccount) -> Option<*mut u8> {
        self.shared_account_fields.get(index as usize).map(|c| c.get().cast::<u8>())
    }
    /// brings the header of the account's data into the cache. The caller has checked `free`.
    #[inline(always)]
    pub fn ahead(&self, index: IndexOfAccount) {
        #[cfg(target_arch = "x86_64")]
        if let Some(p) = self.private_account_fields.get(index as usize) {
            // SAFETY: nobody has a mutable reference to the fields; a prefetch has no effect on memory
            unsafe { std::arch::x86_64::_mm_prefetch::<{ std::arch::x86_64::_MM_HINT_T0 }>(Arc::as_ptr(&(*p.get()).payload).cast()) };
        }
    }
    /// The executable flag and what `create_memory_region_of_account` maps: address, length, writable. `can` = the account's
    /// `can_data_be_changed` is Ok. Sets the touched flag where `get_data_mut` does. The caller has checked `free`.
    ///
    /// # Safety
    ///
    /// No borrow of the account may be alive.
    #[inline(always)]
    pub unsafe fn data_region(&self, index: IndexOfAccount, can: bool) -> (bool, *mut u8, usize, bool) {
        let p = unsafe { &mut *self.private_account_fields[index as usize].get() };
        if can && Arc::strong_count(&p.payload) == 1 {
            if !solana_sbpf::cross::broken(3) {
                self.touched_flags[index as usize].set(true);
            }
            let d = Arc::make_mut(&mut p.payload);
            return (p.executable, d.as_mut_ptr(), d.len(), true);
        }
        (p.executable, p.payload.as_ptr().cast_mut(), p.payload.len(), false)
    }
    /// state that a program can change, for comparisons
    pub fn digest_cross(&self) -> Vec<(Vec<u8>, Vec<u8>, bool, bool)> {
        (0..self.shared_account_fields.len())
            .map(|i| unsafe {
                let head = std::slice::from_raw_parts(self.shared_account_fields[i].get().cast::<u8>(), 88).to_vec();
                let p = &*self.private_account_fields[i].get();
                (head, p.payload.to_vec(), p.executable, self.touched_flags[i].get())
            })
            .collect()
    }
    /// touched flags alone: (all flags, put them back)
    pub fn flags_cross(&self) -> Vec<bool> {
        self.touched_flags.iter().map(|f| f.get()).collect()
    }
    pub fn set_flags_cross(&self, flags: &[bool]) {
        for (f, v) in self.touched_flags.iter().zip(flags) {
            f.set(*v);
        }
    }
}
