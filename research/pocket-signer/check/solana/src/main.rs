//! What Solana's own code reads in every message of a file (u16 length, message, and so on), one line for each message.
//!
//! "-" means that Solana doesn't take it: it can't be read, or `sanitize` refuses it.
//! "+" means that there are bytes behind the end, which Solana's parser ignores when it's called on its own.
//! A ">" in front means that Solana takes it, but that it's longer than the 4,096 bytes of the largest message.
use solana_message::VersionedMessage as V;

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02X}")).collect()
}

fn line(b: &[u8]) -> Option<String> {
    let m = wincode::deserialize::<V>(b).ok()?;
    if m.sanitize().is_err() {
        return None;
    }
    let again = wincode::serialize(&m).ok()?;
    if again != b {
        assert!(b.starts_with(&again), "other bytes for the same message");
        return Some("+".into());
    }
    let (h, k) = (m.header(), m.static_account_keys());
    let signers = h.num_required_signatures as usize;
    let (read_signed, read_unsigned) = (h.num_readonly_signed_accounts as usize, h.num_readonly_unsigned_accounts as usize);
    let writes = |j: usize| if j < signers { j < signers - read_signed } else { j < k.len() - read_unsigned };
    let keys: Vec<String> = k
        .iter()
        .enumerate()
        .map(|(j, a)| format!("{a}:{}{}", if m.is_signer(j) { "S" } else { "" }, if writes(j) { "W" } else { "" }))
        .collect();
    let calls: Vec<String> =
        m.instructions().iter().map(|x| format!("{}/{}/{}", x.program_id_index, hex(&x.accounts), hex(&x.data))).collect();
    let tables: Vec<String> = m
        .address_table_lookups()
        .unwrap_or(&[])
        .iter()
        .map(|t| format!("{}/{}/{}", t.account_key, hex(&t.writable_indexes), hex(&t.readonly_indexes)))
        .collect();
    let (version, limits) = match &m {
        V::Legacy(_) => ("LEGACY", String::new()),
        V::V0(_) => ("V0", String::new()),
        V::V1(v) => ("V1", format!("{:?}", v.config)),
    };
    let long = if b.len() > 4096 { ">" } else { "" };
    let hash = m.recent_blockhash();
    Some(format!("{long}{version}|{signers}|{hash}|{}|{}|{}|{limits}", keys.join(","), calls.join(","), tables.join(",")))
}

fn main() {
    let d = std::fs::read(std::env::args().nth(1).expect("a file with messages")).unwrap();
    let (mut i, mut out) = (0, String::new());
    while i + 2 <= d.len() {
        let n = d[i] as usize + 256 * d[i + 1] as usize;
        out.push_str(&line(&d[i + 2..i + 2 + n]).unwrap_or("-".into()));
        out.push('\n');
        i += 2 + n;
    }
    print!("{out}");
}
