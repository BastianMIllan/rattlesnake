"""The number of a system call in SBPF v3 is the Murmur3 hash (32 bits, seed 0) of its name."""
import re, os
def murmur3(data):
    m, h = 0xffffffff, 0
    rot = lambda x, r: ((x << r) | (x >> (32 - r))) & m
    for i in range(0, len(data) // 4 * 4, 4):
        k = int.from_bytes(data[i:i + 4], "little") * 0xcc9e2d51 & m
        h ^= rot(k, 15) * 0x1b873593 & m
        h = (rot(h, 13) * 5 + 0xe6546b64) & m
    tail = data[len(data) // 4 * 4:]
    if tail:
        h ^= rot(int.from_bytes(tail, "little") * 0xcc9e2d51 & m, 15) * 0x1b873593 & m
    h ^= len(data)
    for f in (0x85ebca6b, 0xc2b2ae35):
        h = (h ^ (h >> (16 if f == 0x85ebca6b else 13))) * f & m
    return h ^ (h >> 16)
source = open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "driver.c")).read()
for name in sorted(set(re.findall(r"CASE\(\d, [^,]*, (\w+)\)", source))):
    print("#define HASH_%s \"%d\"" % (name, murmur3(name.encode())))
