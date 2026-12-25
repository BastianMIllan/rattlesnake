//! A case: family (u16), expected answer (u8: 0 refuse, 1 accept, 255 unknown), a zero byte, then the four
//! lengths (u32, little-endian) of public key, context, message, signature, then those bytes.
#[derive(Clone, Debug, Default)]
pub struct Case {
    pub fam: u16,
    pub exp: u8,
    pub pk: Vec<u8>,
    pub ctx: Vec<u8>,
    pub msg: Vec<u8>,
    pub sig: Vec<u8>,
}

impl Case {
    pub fn write(&self, out: &mut Vec<u8>) {
        out.extend(self.fam.to_le_bytes());
        out.push(self.exp);
        out.push(0);
        for f in [&self.pk, &self.ctx, &self.msg, &self.sig] {
            out.extend((f.len() as u32).to_le_bytes());
        }
        for f in [&self.pk, &self.ctx, &self.msg, &self.sig] {
            out.extend(f);
        }
    }
}
pub fn read_all(d: &[u8]) -> Vec<Case> {
    let mut v = Vec::new();
    let mut p = 0;
    while p < d.len() {
        let fam = u16::from_le_bytes([d[p], d[p + 1]]);
        let exp = d[p + 2];
        let l: Vec<usize> = (0..4)
            .map(|i| u32::from_le_bytes(d[p + 4 + 4 * i..p + 8 + 4 * i].try_into().unwrap()) as usize)
            .collect();
        p += 20;
        let mut take = |n: usize| {
            let r = d[p..p + n].to_vec();
            p += n;
            r
        };
        v.push(Case { fam, exp, pk: take(l[0]), ctx: take(l[1]), msg: take(l[2]), sig: take(l[3]) });
    }
    v
}
/// Answers: 1 accepted, 0 refused by verify, 2 refused when the key or signature was read, 3 an error that is not
/// "invalid signature" (its name is printed), 9 panic.
pub fn runner(name: &str, f: fn(&[u8], &[u8], &[u8], &[u8]) -> u8) {
    let a: Vec<String> = std::env::args().collect();
    let cases = read_all(&std::fs::read(&a[1]).unwrap());
    std::panic::set_hook(Box::new(|_| {}));
    let mut out = Vec::with_capacity(cases.len());
    for c in &cases {
        out.push(std::panic::catch_unwind(|| f(&c.pk, &c.ctx, &c.msg, &c.sig)).unwrap_or(9));
    }
    std::fs::write(&a[2], &out).unwrap();
    if a.len() > 3 {
        eprintln!("{name}: {} cases", cases.len());
    }
}
