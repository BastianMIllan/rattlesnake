//! FIPS 202, byte-oriented.
const RC: [u64; 24] = [
    0x1,
    0x8082,
    0x800000000000808a,
    0x8000000080008000,
    0x808b,
    0x80000001,
    0x8000000080008081,
    0x8000000000008009,
    0x8a,
    0x88,
    0x80008009,
    0x8000000a,
    0x8000808b,
    0x800000000000008b,
    0x8000000000008089,
    0x8000000000008003,
    0x8000000000008002,
    0x8000000000000080,
    0x800a,
    0x800000008000000a,
    0x8000000080008081,
    0x8000000000008080,
    0x80000001,
    0x8000000080008008,
];
const ROT: [[u32; 5]; 5] =
    [[0, 36, 3, 41, 18], [1, 44, 10, 45, 2], [62, 6, 43, 15, 61], [28, 55, 25, 21, 56], [27, 20, 39, 8, 14]];
pub fn f1600(a: &mut [u64; 25]) {
    for rc in RC {
        let mut c = [0u64; 5];
        for x in 0..5 {
            c[x] = a[x] ^ a[x + 5] ^ a[x + 10] ^ a[x + 15] ^ a[x + 20];
        }
        for x in 0..5 {
            let d = c[(x + 4) % 5] ^ c[(x + 1) % 5].rotate_left(1);
            for y in 0..5 {
                a[x + 5 * y] ^= d;
            }
        }
        let mut b = [0u64; 25];
        for x in 0..5 {
            for y in 0..5 {
                b[y + 5 * ((2 * x + 3 * y) % 5)] = a[x + 5 * y].rotate_left(ROT[x][y]);
            }
        }
        for y in 0..5 {
            for x in 0..5 {
                a[x + 5 * y] = b[x + 5 * y] ^ (!b[(x + 1) % 5 + 5 * y] & b[(x + 2) % 5 + 5 * y]);
            }
        }
        a[0] ^= rc;
    }
}
pub struct Shake {
    s: [u64; 25],
    rate: usize,
    pos: usize,
    squeezing: bool,
}
impl Shake {
    pub fn new(bits: usize) -> Self {
        Shake { s: [0; 25], rate: 200 - bits / 4, pos: 0, squeezing: false }
    }
    pub fn absorb(&mut self, d: &[u8]) -> &mut Self {
        for &b in d {
            self.s[self.pos / 8] ^= (b as u64) << (8 * (self.pos % 8));
            self.pos += 1;
            if self.pos == self.rate {
                f1600(&mut self.s);
                self.pos = 0;
            }
        }
        self
    }
    pub fn squeeze(&mut self, out: &mut [u8]) {
        if !self.squeezing {
            self.s[self.pos / 8] ^= 0x1f << (8 * (self.pos % 8));
            self.s[(self.rate - 1) / 8] ^= 0x80 << (8 * ((self.rate - 1) % 8));
            f1600(&mut self.s);
            self.pos = 0;
            self.squeezing = true;
        }
        for o in out {
            if self.pos == self.rate {
                f1600(&mut self.s);
                self.pos = 0;
            }
            *o = (self.s[self.pos / 8] >> (8 * (self.pos % 8))) as u8;
            self.pos += 1;
        }
    }
}
/// H of FIPS 204: SHAKE256.
pub fn h(parts: &[&[u8]], out: &mut [u8]) {
    let mut s = Shake::new(256);
    for p in parts {
        s.absorb(p);
    }
    s.squeeze(out);
}
