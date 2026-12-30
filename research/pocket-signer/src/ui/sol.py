"""Small helpers shared by demos.py and link.py: base58, compact-u16, CRC-16, TEST KEY."""
import hashlib
B58 = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"
TEST_SEED = bytes(range(32))   # public TEST KEY, never use it for anything real
TEST_PUB = bytes.fromhex("03a107bff3ce10be1d70dd18e74bc09967e4d6309ba50d5f1ddc8664125531b8")

def b58enc(b):
    n = int.from_bytes(b, "big"); s = ""
    while n: n, r = divmod(n, 58); s = B58[r] + s
    return "1" * (len(b) - len(b.lstrip(b"\0"))) + s

def b58dec(s, size=32):
    n = 0
    for c in s: n = n * 58 + B58.index(c)
    return n.to_bytes(size, "big")

def cu16(n):
    out = b""
    while True:
        if n < 128: return out + bytes([n])
        out += bytes([n & 127 | 128]); n >>= 7

def crc16(b, crc=0xFFFF):
    """CRC-16/CCITT-FALSE: polynomial 0x1021, start 0xFFFF, high bit first."""
    for x in b:
        crc ^= x << 8
        for _ in range(8):
            crc = (crc << 1 ^ 0x1021 if crc & 0x8000 else crc << 1) & 0xFFFF
    return crc

def made_up(name):
    return hashlib.sha256(b"pocket signer, made-up address: " + name.encode()).digest()
