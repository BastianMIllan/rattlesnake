//! THROWAWAY prototype support (unproved) for RSX_CROSS: a memory mapping that the next call at the same depth uses again
use super::*;

thread_local! {
    /// `region_index_lookup` for lists of 0, 1, 2 .. regions, filled when needed
    static ORDER: UnsafeCell<Vec<Vec<usize>>> = const { UnsafeCell::new(Vec::new()) };
}

/// Does not compile when the mapping gets a new field: `recycle` has to give it the value that a new mapping has.
#[allow(dead_code)]
fn all_fields(m: &MemoryMapping) {
    let MemoryMapping {
        access_violation_handler: _,
        lazy: _, // stays empty, the lean entry is off with lazy buffers
        max_call_depth: _,
        stack_frame_size: _,
        sbpf_version: _,
        initialized: _,
        ty: _,
        generation: _,
        hw: _,
        hwt: _,
        windows: _,
        last: _,
        notes: _, // valid up to `noted`
        noted: _,
    } = m;
}

impl MemoryMapping {
    /// The region list of a mapping that is out of use. The mapping must go through `recycle` before its next use.
    #[inline(always)]
    pub fn regions_vec(&mut self) -> &mut Vec<MemoryRegion> {
        self.initialized = false;
        match &mut self.ty {
            MemoryMappingType::Unaligned(m) => &mut m.regions,
            MemoryMappingType::Aligned(_) => unreachable!(),
        }
    }

    /// The state that `new_uninitialized_shared` followed by `initialize` leaves for the present region list.
    /// `built` = number of regions for which `region_index_lookup` holds the search order.
    ///
    /// # Safety
    ///
    /// Refer to [`MemoryMapping::new_uninitialized`].
    #[inline(always)]
    pub unsafe fn recycle(&mut self, config: &Config, sbpf_version: SBPFVersion, handler: SharedHandler, built: &mut usize) -> Result<(), EbpfError> {
        self.access_violation_handler = Handler::Shared(handler);
        self.max_call_depth = config.max_call_depth as i64;
        self.stack_frame_size = config.stack_frame_size as i64;
        self.sbpf_version = sbpf_version;
        // never the generation of an earlier use: code that caches regions compares it
        self.generation += 1;
        self.hw[0].set(0);
        self.hw[1].set(0);
        self.windows = crate::cross::on(crate::cross::HEAPW) && crate::prof::shape(crate::prof::S_G2);
        let heap = self.get_regions().get(2).map_or(0, |r| r.host_buffer().len());
        self.hwt.set(if self.windows { heap as u64 } else { u64::MAX });
        self.last.set(2);
        self.noted.set(usize::MAX);
        let MemoryMappingType::Unaligned(m) = &mut self.ty else { unreachable!() };
        m.cache.get_mut().flush();
        let n = m.regions.len();
        // in order and without overlap: then the stable sort and the overlap check of `initialize` do nothing
        let mut ordered = true;
        let mut end = 0;
        for r in m.regions.iter() {
            ordered &= end <= r.vm_addr;
            end = r.vm_addr_range().end;
        }
        if ordered && *built != n && n < 600 {
            // SAFETY: thread local, and nothing below comes back here
            ORDER.with(|o| unsafe {
                let o = &mut *o.get();
                if o.len() <= n {
                    o.resize_with(n + 1, Vec::new);
                }
                if o[n].len() == n && n > 0 {
                    m.region_index_lookup.clear();
                    m.region_index_lookup.extend_from_slice(&o[n]);
                    m.region_addresses.resize(n, 0);
                    *built = n;
                }
            });
        }
        if ordered && *built == n {
            for (a, i) in m.region_addresses.iter_mut().zip(m.region_index_lookup.iter()) {
                *a = m.regions[*i].vm_addr;
            }
            self.initialized = true;
            return Ok(());
        }
        *built = 0;
        m.region_addresses.clear();
        m.region_addresses.resize(n, 0);
        m.region_index_lookup.clear();
        m.region_index_lookup.resize(n, 0);
        let result = m.initialize();
        if result.is_ok() {
            *built = n;
            if n < 600 {
                ORDER.with(|o| unsafe {
                    let o = &mut *o.get();
                    if o.len() <= n {
                        o.resize_with(n + 1, Vec::new);
                    }
                    o[n] = m.region_index_lookup.clone();
                    if crate::cross::broken(12) {
                        o[n].reverse();
                    }
                });
            }
        }
        self.initialized = result.is_ok();
        result
    }

    /// The mapping is out of use: lets go of the handler, which holds the accounts of the transaction
    #[inline(always)]
    pub fn release(&mut self) {
        self.access_violation_handler = Handler::Own(Box::new(default_access_violation_handler));
        self.initialized = false;
    }

    /// Guest start, host start, length and writability of a region without gaps, None for a gapped one
    #[inline(always)]
    pub fn plain(&self, index: usize) -> Option<(u64, u64, u64, bool)> {
        let r = self.get_regions().get(index)?;
        let h = r.host_buffer();
        (r.vm_gap_shift == 63).then(|| (r.vm_addr, h.ptr().cast::<u8>() as u64, h.len() as u64, h.is_mutable()))
    }

    /// Host code wrote to the guest's stack or heap through an address that `probe` gave
    #[inline(always)]
    pub fn mark_written(&self, vm_addr: u64, len: u64) {
        self.touch(vm_addr, len);
    }

    /// `replace_region`, but a region that is equal to the present one stays where it is, and with it everything that was derived
    /// from the region list
    ///
    /// # Safety
    ///
    /// Refer to [`MemoryMapping::new_uninitialized`].
    #[inline(always)]
    pub unsafe fn replace_if_new(&mut self, index: usize, region: MemoryRegion) -> Result<(), EbpfError> {
        if self.get_regions().get(index) == Some(&region) && !crate::cross::broken(1) {
            crate::cross::count(0);
            return Ok(());
        }
        crate::cross::count(1);
        if crate::cross::broken(2) {
            return Ok(());
        }
        self.replace_region(index, region)
    }
}
