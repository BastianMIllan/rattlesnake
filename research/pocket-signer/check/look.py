"""Looks at signer.gbc without the assembler: header, checksums, and whether the bytes that Lean wrote stand in it unchanged."""
import hashlib, os, sys
R = os.path.dirname(os.path.dirname(os.path.abspath(__file__))); r = open(R + "/signer.gbc", "rb").read(); bad = []
def check(name, ok): print("  %-58s %s" % (name, "ok" if ok else "WRONG")); bad.append(name) if not ok else None
sym = {}
for l in open(R + "/signer.sym"):
    p = l.split()
    if len(p) >= 2 and ":" in p[0]: b, a = p[0].split(":"); sym[p[1]] = (int(b, 16), int(a, 16))
def at(name): b, a = sym[name]; return a if a < 0x4000 else b * 0x4000 + a - 0x4000
check("size 2 MiB, header says 128 banks, MBC5, no RAM", len(r) == 1 << 21 and r[0x148] == 6 and r[0x147] == 0x19 and r[0x149] == 0)
check("only for the Game Boy Color ($143 = $C0)", r[0x143] == 0xC0)
x = 0
for b in r[0x134:0x14D]: x = (x - b - 1) & 255
check("header checksum", r[0x14D] == x)
check("checksum of the whole file", int.from_bytes(r[0x14E:0x150], "big") == (sum(r) - r[0x14E] - r[0x14F]) & 0xFFFF)
logo = bytes.fromhex("ceed6666cc0d000b03730083000c000d0008111f8889000edccc6ee6ddddd999bbbb67636e0eecccdddc999fbbb9333e")
check("logo bytes that the console asks for", r[0x104:0x134] == logo)
for f, l in (("main", "RdMain"), ("subs", "RdSubs"), ("refuse", "RdRefuse")):
    c = open(R + "/build/lean/%s.code" % f, "rb").read(); p = at("rd_" + l)
    check("%s.code from Lean (%d bytes) stands at %s" % (f, len(c), l), r[p:p+len(c)] == c)
check("Read in bank 1, Sign in bank 16", sym["Read"] == (1, 0x4000) and sym["Sign"] == (16, 0x4000))
print("  SHA-256 of signer.gbc: " + hashlib.sha256(r).hexdigest())
sys.exit(1 if bad else 0)
