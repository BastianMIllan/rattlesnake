# writes calls.h: the system calls that robot.c uses, with the hashes of their names
def murmur3(b, seed=0):
    m = 0xffffffff; h = seed
    rot = lambda x, r: ((x << r) | (x >> (32 - r))) & m
    n = len(b) // 4 * 4
    for i in range(0, n, 4):
        k = int.from_bytes(b[i:i+4], "little") * 0xcc9e2d51 & m
        h = (rot(h ^ (rot(k, 15) * 0x1b873593 & m), 13) * 5 + 0xe6546b64) & m
    k = int.from_bytes(b[n:], "little")
    if b[n:]: h ^= rot(k * 0xcc9e2d51 & m, 15) * 0x1b873593 & m
    h ^= len(b)
    h = (h ^ h >> 16) * 0x85ebca6b & m
    h = (h ^ h >> 13) * 0xc2b2ae35 & m
    return h ^ h >> 16
calls = [("void", "sol_log_64_", "(u64, u64, u64, u64, u64)"), ("u64", "sol_invoke_signed_c", "(const Ix *, const Info *, u64, const void *, u64)"),
         ("u64", "sol_get_stack_height", "(void)"), ("void", "sol_set_return_data", "(const u8 *, u64)"), ("void", "sol_log_compute_units_", "(void)")]
assert murmur3(b"abort") == 0xb6fc1a11
print("// made by calls.py")
for ret, name, args in calls: print(f"CALL({ret}, {name}, 0x{murmur3(name.encode()):08x}, {args});")
