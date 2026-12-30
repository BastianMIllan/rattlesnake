#!/usr/bin/env python3
"""Host side of the link port.
  link.py frame MESSAGE.bin OUT.bin [--pad N]   build the frame (N idle bytes behind it, so that the answer can be clocked out)
  link.py check MESSAGE.bin SERIAL-OUT.bin      find the answer in what the device sent, check it with `cryptography`
Frame to the device:   "RTX1", length u16 LE (1..4096), message, CRC-16 u16 LE over length and message
Answer of the device:  "RSG1", status u8, reason u8, public key 32, signature 64, CRC-16 u16 LE over status..signature
  status 0 signed, 1 refused by the person (B), 2 refused by the device (reason = code of the reader, 255 = key is no signer)
  If it isn't signed, the signature is 64 zero bytes.
CRC-16/CCITT-FALSE. Bytes between frames: device sends $A5 = ready for a frame, $5A = busy; the host sends $00.
Electrically: the host gives the clock (the device is the slave), one byte at a time, 8 bits, high bit first, with at least 1 ms between two bytes.
After reading or signing, the device can start to listen in the middle of a byte. Then everything it sends is late by 1 to 7 bits: `answer` looks for
that, and a host has to send the missing bits once before its next frame."""
import sys, struct
from sol import *
MAGIC, ANSWER = b"RTX1", b"RSG1"
ALEN = 4 + 2 + 32 + 64 + 2

def frame(m):
    assert 1 <= len(m) <= 4096
    body = struct.pack("<H", len(m)) + m
    return MAGIC + body + struct.pack("<H", crc16(body))

def answer(raw):
    """Last complete answer with a right checksum, or None: (status, reason, public key, signature). It may be late by a few bits."""
    for k in range(8):
        a = answer_in((int.from_bytes(raw, "big") << k & (1 << 8 * len(raw)) - 1).to_bytes(len(raw), "big"))
        if a: return a
    return None

def answer_in(raw):
    at = raw.rfind(ANSWER)
    while at >= 0:
        a = raw[at:at + ALEN]
        if len(a) == ALEN and struct.unpack("<H", a[-2:])[0] == crc16(a[4:-2]):
            return a[4], a[5], a[6:38], a[38:102]
        at = raw.rfind(ANSWER, 0, at)
    return None

def signature_ok(m, pub, sig):
    from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PublicKey, Ed25519PrivateKey
    from cryptography.exceptions import InvalidSignature
    if pub != TEST_PUB: return False, "public key is not the TEST KEY"
    try: Ed25519PublicKey.from_public_bytes(pub).verify(sig, m)
    except InvalidSignature: return False, "signature is wrong"
    if Ed25519PrivateKey.from_private_bytes(TEST_SEED).sign(m) != sig: return False, "valid, but not the RFC 8032 bytes"
    return True, "signature is right and the same bytes as `cryptography` makes"

def main():
    if len(sys.argv) < 4: sys.exit(__doc__)
    m = open(sys.argv[2], "rb").read()
    if sys.argv[1] == "frame":
        pad = int(sys.argv[sys.argv.index("--pad") + 1]) if "--pad" in sys.argv else 0
        open(sys.argv[3], "wb").write(frame(m) + bytes(pad)); return
    a = answer(open(sys.argv[3], "rb").read())
    if a is None: sys.exit("no complete answer found")
    st, why, pub, sig = a
    if st: print("not signed:", {1: "refused by the person", 2: "refused by the device"}.get(st, st), "reason", why); sys.exit(2)
    ok, text = signature_ok(m, pub, sig)
    print("public key", b58enc(pub)); print("signature ", b58enc(sig)); print(text)
    sys.exit(0 if ok else 1)
if __name__ == "__main__": main()
