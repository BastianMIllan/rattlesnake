// CPI stack coverage for the pinned Agave 4.5.1 Rust syscall, sBPF V0.
// Run before effects. On false fetch the entire suspended stack. Retain
// cpi_native::config, originals, validate, permission checks and syscall.
// The guard cannot authenticate a snapshot, program, or live bank.
#![forbid(unsafe_code)]

type Region<'a> = (u64, bool, std::borrow::Cow<'a,[u8]>);
const RO: u64 = 1 << 32;
const STACK: u64 = 2 << 32;
const HEAP: u64 = 3 << 32;
const INPUT: u64 = 4 << 32;
const STACK_LEN: u64 = 262_144;
const RESERVE: u64 = 10_240;
const MAX_DATA: u64 = 10 << 20;
macro_rules! require {
    ($e:expr) => {
        if !($e) {
            return None;
        }
    };
}
#[inline]
fn word(b: &[u8], offset: usize) -> Option<u64> {
    Some(u64::from_le_bytes(
        b.get(offset..)?.get(..8)?.try_into().ok()?,
    ))
}
#[inline]
fn at<'a>(r: &'a Region<'_>, ptr: u64, len: u64, align: u64) -> Option<&'a [u8]> {
    require!(ptr % align == 0);
    let off = ptr.checked_sub(r.0)?;
    r.2.get(usize::try_from(off).ok()?..usize::try_from(off.checked_add(len)?).ok()?)
}
fn envelope([ix, infos, ni, groups, ng]: [u64; 5]) -> Option<(u64, u64)> {
    require!(matches!(ni, 1 | 3 | 4) && ng <= 1);
    require!((STACK..=STACK + STACK_LEN - 80).contains(&ix));
    let (mut lo, mut hi) = (ix, ix + 80);
    if infos < HEAP {
        require!((STACK..=STACK + STACK_LEN - 48 * ni).contains(&infos));
        lo = lo.min(infos);
        hi = hi.max(infos + 48 * ni);
    }
    if ng == 1 {
        require!((STACK..=STACK + STACK_LEN - 16).contains(&groups));
        lo = lo.min(groups & !4095);
        hi = hi.max((groups + 16 + 4095) & !4095);
    }
    Some((lo & !63, (hi + 63) & !63))
}

// Whole heap allocations used for lamports Rc (32 bytes) and data Rc
// (40 bytes) must be disjoint. In particular the writable data length
// at Rc+32 cannot overwrite another cell, any descriptor, seed or vector.
#[derive(Default)]
struct Cells {
    spans: [(u64, u64); 8],
    used: usize,
}
impl Cells {
    fn clear(&self, a: u64, n: u64) -> Option<()> {
        let end = a.checked_add(n)?;
        require!(
            self.spans[..self.used]
                .iter()
                .all(|&(lo, hi)| hi <= a || end <= lo)
        );
        Some(())
    }
    fn claim<'a>(&mut self, heap: &'a Region, a: u64, n: u64) -> Option<&'a [u8]> {
        let view = at(heap, a, n, 8)?;
        self.clear(a, n)?;
        *self.spans.get_mut(self.used)? = (a, a.checked_add(n)?);
        self.used += 1;
        Some(view)
    }
}

fn signer_seeds(group: u64, stack: &Region, heap: &Region, ro: &[u8], cells: &Cells) -> Option<()> {
    let g = at(stack, group, 16, 8)?;
    let n = word(g, 8)?;
    require!((1..=16).contains(&n));
    for s in at(stack, word(g, 0)?, 16 * n, 8)?.chunks_exact(16) {
        let (ptr, len) = (word(s, 0)?, word(s, 8)?);
        require!((1..=32).contains(&len));
        match ptr >> 32 {
            1 => {
                require!(ptr.checked_add(len)? <= RO + ro.len() as u64);
            }
            2 => {
                at(stack, ptr, len, 1)?;
            }
            3 => {
                at(heap, ptr, len, 1)?;
                cells.clear(ptr, len)?;
            }
            _ => return None,
        }
    }
    Some(())
}

fn tail<'r>(t: &'r Region<'_>, n: usize) -> Option<(&'r [u8], &'r [u8])> {
    let (addr, w, body) = t;
    require!(*w && (INPUT..INPUT + RO).contains(addr));
    require!(body.len() <= 16_384 && *addr + body.len() as u64 <= INPUT + RO);
    let offset = body.len().checked_sub(8 * n)?;
    require!((*addr + offset as u64) % 8 == 0);
    Some((&body[..offset], &body[offset..]))
}

// Rewalk the serialized direct-mapped ABI. Infer each original reservation
// from the next metadata start, including zero-length and resized accounts.
// C88 rechecks these addresses and direct access against live Agave metadata.
fn parameters(regs: &[Region], program: &[u8]) -> Option<()> {
    let count = word(&regs[2].2, 0)?;
    require!((1..=255).contains(&count));
    let (before, table) = tail(regs.last()?, count as usize)?;
    let mut logical = 0usize;
    let mut seen = [0u64; 4];
    for j in (2..regs.len()).step_by(2) {
        let (base, w, body) = &regs[j];
        require!(*w && (INPUT..INPUT + RO).contains(base));
        require!(body.len() <= 16_384 && *base + body.len() as u64 <= INPUT + RO);
        let pad = (8 - (base & 7)) & 7;
        if j == 2 {
            require!(*base == INPUT);
        } else {
            require!(word(body, pad as usize)? == u64::MAX);
        }
        let mut pos = pad as usize + 8; // account count, or rent epoch
        let final_part = j + 1 == regs.len();
        while logical < count as usize {
            let dup = *body.get(pos)?;
            if dup == 255 {
                break;
            }
            // A repeated serialized account points to the first entry.
            require!((dup as usize) < logical && word(body, pos)? == u64::from(dup));
            let original = word(table, 8 * dup as usize)?;
            require!(word(table, logical * 8)? == original && original < *base + pos as u64);
            logical += 1;
            pos += 8;
        }
        if final_part {
            require!(logical == count as usize);
            let n = word(before, pos)?;
            require!(n <= 10_240);
            let p = pos + 8 + n as usize;
            require!(before.len() == p + 32 + ((8 - (n as usize % 8)) % 8));
            let caller = before.get(p..p + 32)?;
            let mut executable = false;
            for k in (3..regs.len()).step_by(2) {
                let m = regs[k - 1].2.last_chunk::<88>()?;
                if regs[k].1 {
                    require!(m[2] == 1 && m[3] == 0 && &m[40..72] == caller);
                }
                if &m[8..40] == program {
                    require!(m[3] == 1);
                    executable = true;
                }
            }
            require!(executable);
            return Some(());
        }
        require!(logical < count as usize && body.len() == pos + 88);
        let md = body.get(pos..)?;
        let (addr, _, data) = &regs[j + 1];
        require!(*addr == *base + body.len() as u64 && (*addr % 8) == 0);
        require!(word(table, 8 * logical)? == *addr - 88);
        require!(md[0] == 255 && md[1..4].iter().all(|&b| b <= 1));
        let orig = regs[j + 2].0.checked_sub(*addr + RESERVE)?;
        let stored = u32::from_le_bytes(md[4..8].try_into().ok()?);
        require!(orig <= MAX_DATA && u64::from(stored) == orig);
        let len = data.len() as u64;
        require!(len <= MAX_DATA && len <= orig + RESERVE && word(md, 80)? == len);
        // Reject a second direct record with the same key. A one-byte
        // filter is only an optimization, collisions use full comparison.
        let bucket = usize::from(md[8]) / 64;
        let bit = 1u64 << (md[8] % 64);
        if seen[bucket] & bit != 0 {
            for prev in (2..j).step_by(2) {
                require!(regs[prev].2.last_chunk::<88>()?[8..40] != md[8..40]);
            }
        }
        seen[bucket] |= bit;
        logical += 1;
    }
    None
}

pub(super) fn select(args: [u64; 5], ro_start: u64, ro: &[u8], regs: &[Region]) -> Option<[usize;4]> {
    require!(ro_start == RO && !ro.is_empty() && ro.len() as u64 <= RO);
    require!((5..=515).contains(&regs.len()) && regs.len() % 2 == 1);
    let (stack, heap) = (&regs[0], &regs[1]);
    let (lo, hi) = envelope(args)?;
    require!(stack.0 == lo && stack.1 && stack.2.len() as u64 == hi - lo);
    require!(
        heap.0 == HEAP
            && heap.1
            && (32768..=262144).contains(&heap.2.len())
            && heap.2.len() % 1024 == 0
    );
    let [r1, r2, r3, r4, r5] = args;
    let ix = at(stack, r1, 80, 8)?;
    let (mp, n, dp, d) = (word(ix, 0)?, word(ix, 16)?, word(ix, 24)?, word(ix, 40)?);
    require!((1..=4).contains(&n) && word(ix, 8)? == n);
    require!((1..=1024).contains(&d) && word(ix, 32)? == d);
    let metas = at(heap, mp, 34 * n, 1)?;
    at(heap, dp, d, 1)?;
    require!(mp + 34 * n <= dp || dp + d <= mp);
    parameters(regs, &ix[48..80])?;
    let infos = at(if r2 < HEAP { stack } else { heap }, r2, 48 * r3, 8)?;
    let mut cells = Cells::default();
    let mut picked = [0usize; 4];
    let mut keys: [&[u8]; 4] = [&[]; 4];
    for (i, info) in infos.chunks_exact(48).enumerate() {
        let lp = cells.claim(heap, word(info, 8)?, 32)?;
        let slice = cells.claim(heap, word(info, 16)?, 40)?;
        let data = word(slice, 24)?;
        // Leading metadata is writable for owner, lamports and the
        // serialized length, even for read-only direct account data.
        let j = (3..regs.len()).step_by(2).find(|&j| regs[j].0 == data)?;
        picked[i] = j;
        let md = regs[j - 1].2.last_chunk::<88>()?;
        require!(word(info, 0)? == data - 80 && word(info, 24)? == data - 48);
        require!(word(lp, 24)? == data - 16 && word(slice, 32)? == regs[j].2.len() as u64);
        require!(info[40..43] == md[1..4]);
        // Reject duplicate infos even if their Rc pointers differ.
        require!(!keys[..i].contains(&&md[8..40]));
        keys[i] = &md[8..40];
    }
    cells.clear(mp, 34 * n)?;
    cells.clear(dp, d)?;
    cells.clear(r2, 48 * r3)?;
    if r5 == 1 {
        signer_seeds(r4, stack, heap, ro, &cells)?;
    }
    let mut used = 0u8;
    for m in metas.chunks_exact(34) {
        require!(m[32] <= 1 && m[33] <= 1);
        let i = keys.iter().position(|&k| k == &m[..32])?;
        require!(used & (1 << i) == 0 && m[33] <= infos[i * 48 + 41]);
        require!(m[32] <= infos[i * 48 + 40] || r5 == 1);
        used |= 1 << i;
    }
    Some(picked)
}
