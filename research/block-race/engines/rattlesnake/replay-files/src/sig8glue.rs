//! sig8 glue. RSX_SIG8 (decimal bit mask, unset = 0 = stock): 1 = the signatures of each entry are
//! checked at once, 2 = those of each slot, 4 = act as if the CPU lacked AVX-512 IFMA (stock path).
//! The check of a group runs inside the clock of the group's first transaction and inside the sigt
//! timer (parsing, hashing, checking); every transaction then gets its verdict where stock calls
//! verify_transaction_view_signatures (via sig8::set_next), so errors come in the stock order.
//! Also the data dump for the micro-benchmark (RS_SIG8_DUMP=path, untimed runs only).
use agave_transaction_view::transaction_view::{SanitizedTransactionView, UnsanitizedTransactionView};
use solana_transaction::versioned::VersionedTransaction;
use std::cell::RefCell;
use std::io::Write;

/// the active mode bits (0 when off or when the CPU lacks the features)
pub(crate) fn on() -> u32 {
    let m = sig8::mode();
    if m & 3 != 0 && sig8::available() { m } else { 0 }
}
pub(crate) fn per_slot() -> bool {
    on() & 2 != 0
}
pub(crate) fn per_entry() -> bool {
    on() & 3 == 1
}
/// shared tables, built before any timed work
pub(crate) fn init() {
    if on() != 0 {
        sig8::init();
    }
}

#[derive(Default)]
struct Group {
    txs: Vec<*const VersionedTransaction>,
    wires: Vec<Option<Vec<u8>>>,
    verdicts: Vec<Option<bool>>,
    cursor: usize,
    ran: bool,
}
thread_local! {
    static G: RefCell<Group> = RefCell::new(Group::default());
}

/// Start a group (no work here: only the addresses of the transactions, which outlive the group).
pub(crate) fn begin<'a>(txs: impl Iterator<Item = &'a VersionedTransaction>) {
    G.with(|g| {
        let mut g = g.borrow_mut();
        g.txs.clear();
        g.txs.extend(txs.map(|t| t as *const _));
        g.wires.clear();
        g.verdicts.clear();
        g.cursor = 0;
        g.ran = false;
    });
}
pub(crate) fn end() {
    begin(std::iter::empty());
}

/// Wire and verdict of `tx` (verdict None: the view does not sanitize, stock never checks it).
/// None when no group is active. The first call of a group serializes all its transactions (as stock
/// does one by one inside the clock) and checks all their signatures at once.
pub(crate) fn take(tx: &VersionedTransaction) -> Option<(Vec<u8>, Option<bool>)> {
    G.with(|g| {
        let mut g = g.borrow_mut();
        if g.txs.is_empty() {
            return None;
        }
        let i = g.cursor;
        assert!(std::ptr::eq(g.txs[i], tx), "sig8: transaction out of group order");
        if !g.ran {
            run(&mut g);
        }
        g.cursor += 1;
        Some((g.wires[i].take().unwrap(), g.verdicts[i]))
    })
}

fn run(g: &mut Group) {
    g.ran = true;
    // SAFETY: begin() got these from slices that live until end()
    g.wires = g.txs.iter().map(|&t| Some(wincode::serialize(unsafe { &*t }).expect("signed message encoding"))).collect();
    let wires = &g.wires;
    g.verdicts = sigt::time(|| {
        let views: Vec<Option<SanitizedTransactionView<&[u8]>>> = wires
            .iter()
            .map(|w| UnsanitizedTransactionView::try_new_unsanitized(&w.as_ref().unwrap()[..]).and_then(|v| v.sanitize()).ok())
            .collect();
        let mut items = Vec::with_capacity(views.len() + 4);
        let mut spans = Vec::with_capacity(views.len());
        for v in &views {
            spans.push(v.as_ref().map(|v| {
                let s = items.len();
                let msg = v.message_data();
                for (sig, key) in v.signatures().iter().zip(v.static_account_keys()) {
                    items.push(sig8::Item { sig: sig.as_ref().try_into().unwrap(), key: key.as_ref().try_into().unwrap(), msg });
                }
                (s, items.len())
            }));
        }
        let mut out = vec![false; items.len()];
        sig8::verify_batch(&items, &mut out);
        spans.iter().map(|s| s.map(|(a, b)| out[a..b].iter().all(|&x| x))).collect()
    });
}

/// One record per entry: b'E', slot u64, entry index u32, transaction count u32, then per transaction
/// b'X' (does not sanitize) or b'T', lanes u32, message length u32, message, lanes x (signature 64, key 32).
/// The lanes are exactly the pairs that verify_transaction_view_signatures checks (zip of signatures and keys).
pub(crate) fn dump_entry(out: &mut impl Write, slot: u64, entry: usize, txs: &[VersionedTransaction]) {
    out.write_all(b"E").unwrap();
    out.write_all(&slot.to_le_bytes()).unwrap();
    out.write_all(&(entry as u32).to_le_bytes()).unwrap();
    out.write_all(&(txs.len() as u32).to_le_bytes()).unwrap();
    for tx in txs {
        let wire = wincode::serialize(tx).unwrap();
        match UnsanitizedTransactionView::try_new_unsanitized(&wire[..]).and_then(|v| v.sanitize()) {
            Err(_) => out.write_all(b"X").unwrap(),
            Ok(v) => {
                let (sigs, keys, msg) = (v.signatures(), v.static_account_keys(), v.message_data());
                let n = sigs.len().min(keys.len());
                out.write_all(b"T").unwrap();
                out.write_all(&(n as u32).to_le_bytes()).unwrap();
                out.write_all(&(msg.len() as u32).to_le_bytes()).unwrap();
                out.write_all(msg).unwrap();
                for i in 0..n {
                    out.write_all(sigs[i].as_ref()).unwrap();
                    out.write_all(keys[i].as_ref()).unwrap();
                }
            }
        }
    }
}

/// Verdicts for a chunk of transactions (RS_CHUNK), nothing when the prototype is off
pub(crate) fn chunk(wires: &[&[u8]]) -> Vec<Option<bool>> {
    if on() & 3 == 0 {
        return Vec::new();
    }
    sigt::time(|| {
        let views: Vec<Option<SanitizedTransactionView<&[u8]>>> =
            wires.iter().map(|w| UnsanitizedTransactionView::try_new_unsanitized(*w).and_then(|v| v.sanitize()).ok()).collect();
        let mut items = Vec::with_capacity(views.len() + 4);
        let mut spans = Vec::with_capacity(views.len());
        for v in &views {
            spans.push(v.as_ref().map(|v| {
                let s = items.len();
                let msg = v.message_data();
                for (sig, key) in v.signatures().iter().zip(v.static_account_keys()) {
                    items.push(sig8::Item { sig: sig.as_ref().try_into().unwrap(), key: key.as_ref().try_into().unwrap(), msg });
                }
                (s, items.len())
            }));
        }
        let mut out = vec![false; items.len()];
        sig8::verify_batch(&items, &mut out);
        spans.iter().map(|s| s.map(|(a, b)| out[a..b].iter().all(|&x| x))).collect()
    })
}
