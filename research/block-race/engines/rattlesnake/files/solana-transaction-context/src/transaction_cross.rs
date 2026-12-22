//! THROWAWAY prototype support (unproved) for RSX_CROSS: looks at the instruction stack without building views
use super::*;

/// one entry of the instruction trace
#[derive(Clone, Copy)]
pub struct Ix<'x> {
    pub index: usize,
    /// u16::MAX = no program
    pub program: u16,
    pub accounts: &'x [InstructionAccount],
    pub dedup: &'x [u8],
    pub data: &'x [u8],
}

/// a deduplication map on its way into the transaction context
pub enum Map<'m> {
    Own(Vec<u8>),
    Lent(&'m [u8]),
}
impl Map<'_> {
    #[inline(always)]
    pub fn len(&self) -> usize {
        match self {
            Map::Own(v) => v.len(),
            Map::Lent(s) => s.len(),
        }
    }
}

impl<'ix_data> TransactionContext<'ix_data> {
    #[inline(always)]
    fn dedup_len(&self) -> usize {
        self.accounts.len().min(MAX_ACCOUNTS_PER_TRANSACTION)
    }
    #[inline(always)]
    pub(super) fn dedup_at(&self, index: usize) -> Option<&[u8]> {
        if solana_sbpf::cross::on(solana_sbpf::cross::FLAT) {
            let n = self.dedup_len();
            self.flat_dedup.get(index * n..(index + 1) * n)
        } else {
            self.deduplication_maps.get(index).map(|m| &**m)
        }
    }
    #[inline(always)]
    pub(super) fn push_dedup(&mut self, map: Map) {
        if solana_sbpf::cross::on(solana_sbpf::cross::FLAT) {
            assert_eq!(map.len(), self.dedup_len(), "length of a deduplication map");
            if self.flat_dedup.capacity() == 0 {
                self.flat_dedup.reserve(16 * map.len());
            }
            self.flat_dedup.extend_from_slice(match &map {
                Map::Own(v) => v,
                Map::Lent(s) => s,
            });
            if solana_sbpf::cross::broken(11) {
                let n = self.flat_dedup.len();
                self.flat_dedup[n - map.len()..].reverse();
            }
        } else {
            self.deduplication_maps.push(match map {
                Map::Own(v) => v.into_boxed_slice(),
                Map::Lent(s) => s.into(),
            });
        }
    }
    #[inline(always)]
    fn ix(&self, index: usize) -> Option<Ix<'_>> {
        Some(Ix {
            index,
            program: self.instruction_trace.get(index)?.program_account_index_in_tx,
            accounts: self.instruction_accounts.get(index)?,
            dedup: self.dedup_at(index)?,
            data: self.instruction_data.get(index)?,
        })
    }
    /// the instruction that `push` would start, if it has been configured
    #[inline(always)]
    pub fn next_cross(&self) -> Option<Ix<'_>> {
        self.ix(if self.instruction_stack.is_empty() { self.next_top_level_instruction_index } else { self.instruction_trace.len().checked_sub(1)? })
    }
    /// the instruction that runs
    #[inline(always)]
    pub fn current_cross(&self) -> Option<Ix<'_>> {
        self.ix(*self.instruction_stack.last()?)
    }
    /// program `key` is on the stack and is not the one that runs (the test of `InvokeContext::push`)
    #[inline(always)]
    pub fn reentrant(&self, key: &Pubkey) -> bool {
        let same = |index: usize| {
            self.instruction_trace.get(index).and_then(|f| self.accounts.account_key(f.program_account_index_in_tx)).is_some_and(|k| k == key)
        };
        let Some(last) = self.instruction_stack.last() else { return false };
        !same(*last) && self.instruction_stack.iter().any(|i| same(*i))
    }
    /// `set_return_data(key, Vec::new())`
    #[inline(always)]
    pub fn reset_return_data(&mut self, key: &Pubkey) {
        self.transaction_frame.return_data_pubkey = *key;
        self.transaction_frame.return_data_scratchpad.set_len(0);
        self.return_data_bytes.clear();
    }
    /// `pop`
    #[inline(always)]
    pub fn pop_cross(&mut self) -> Result<(), InstructionError> {
        let plain = self
            .instruction_stack
            .last()
            .and_then(|i| self.instruction_trace.get(*i))
            .is_some_and(|f| f.program_account_index_in_tx != u16::MAX && self.accounts.free(f.program_account_index_in_tx))
            && self.lamports_delta.get() == 0;
        if !plain {
            return self.pop();
        }
        self.instruction_stack.pop();
        if let Some(i) = self.instruction_stack.last() {
            self.transaction_frame.current_executing_instruction = *i as u16;
        }
        Ok(())
    }
    /// undo `configure_instruction_at_index` of a CPI that was not started (only for the comparison with the stock path)
    pub fn unconfigure_cross(&mut self, before: TransactionFrameCopy) {
        self.deduplication_maps.pop();
        self.flat_dedup.truncate(self.flat_dedup.len().saturating_sub(self.dedup_len()));
        self.instruction_accounts.pop();
        self.instruction_data.pop();
        if let Some(f) = self.instruction_trace.last_mut() {
            *f = InstructionFrame::default();
        }
        self.transaction_frame.total_number_of_instructions_in_trace = before.0;
        self.transaction_frame.cpi_data_scratchpad = VmSlice::new(before.1, before.2);
        self.transaction_frame.cpi_accounts_scratchpad = VmSlice::new(before.3, before.4);
    }
    pub fn frame_cross(&self) -> TransactionFrameCopy {
        let f = &self.transaction_frame;
        TransactionFrameCopy(f.total_number_of_instructions_in_trace, f.cpi_data_scratchpad.ptr(), f.cpi_data_scratchpad.len(), f.cpi_accounts_scratchpad.ptr(), f.cpi_accounts_scratchpad.len())
    }
    /// everything around the stack, for comparisons
    pub fn digest_cross(&self) -> String {
        format!(
            "{:?} {:?} {:?} {:?} {} {} {} {:?}",
            self.instruction_stack, self.instruction_trace, self.transaction_frame, self.return_data_bytes, self.next_top_level_instruction_index, self.lamports_delta.get(), self.accounts.resize_delta(), self.instruction_accounts
        )
    }
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct TransactionFrameCopy(u16, u64, u64, u64, u64);
