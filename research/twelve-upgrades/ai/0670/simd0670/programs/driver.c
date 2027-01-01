// The program of all tests. It does nothing by itself: the instruction data is a list of steps, and the tests
// write them. So a test can hand over to a system call whatever a careless or hostile program could.
//
// An operand is a pair (slot, offset) and means the address SLOTS[slot] + offset. Slot 0 holds 0. Behind it six
// slots for each account of the instruction hold the addresses of its key, owner, lamports, length, data and
// marker; then those of STATIC, for the result of a call, and free ones. All steps cost the same, whatever the
// operands are, and the three calls into other programs cost the same number of instructions.
//
// -DV1_LOADER: the input as bpf_loader_deprecated lays it out. -DV2_CALL: the program contains the new system call.
typedef unsigned long u64;
typedef unsigned short u16;
typedef unsigned char u8;

#define HEAP 0x300000000ul
#define SLOTS ((volatile u64 *)HEAP)
#define PER_ACCOUNT 6
#define FIRST_FREE (1 + 255 * PER_ACCOUNT)

// The accounts of a CPI, fixed when the program is compiled: 0 writable, 1 signer, 2 both, 3 neither, and so on
struct cpi_account { u16 index; u8 is_writable; u8 is_signer; };
#define FOUR(i) { i, 1, 0 }, { i + 1, 0, 1 }, { i + 2, 1, 1 }, { i + 3, 0, 0 }
__attribute__((aligned(8), section(".rodata"))) const struct cpi_account STATIC[16] = { FOUR(0), FOUR(4), FOUR(8), FOUR(12) };

#ifdef STATIC_CALLS  // SBPF v3: the call holds the hash of the name
#include "hashes.h"
#define NAME(name) "call " HASH_##name
#else
#define NAME(name) "call " #name
extern u64 sol_invoke_signed_c(void), sol_invoke_signed_rust(void), sol_invoke_signed_v2(void), sol_log_(void), sol_log_data(void),
    sol_set_return_data(void), sol_get_return_data(void), sol_remaining_compute_units(void), sol_get_stack_height(void);
#endif

#define NOP "mov64 r7, r7\n"
#define CASE(k, pad, name) ".Lcase" #k "%=:\n" pad NAME(name) "\nja .Lout%=\n"

static inline u64 call(u64 which, const volatile u64 *args) {
    register u64 w asm("r6") = which;
    register const volatile u64 *a asm("r7") = args;
    register u64 r0 asm("r0");
    asm volatile(
        "ldxdw r1, [r7 + 0]\n"
        "ldxdw r2, [r7 + 8]\n"
        "ldxdw r3, [r7 + 16]\n"
        "ldxdw r4, [r7 + 24]\n"
        "ldxdw r5, [r7 + 32]\n"
        "jeq r6, 0, .Lcase0%=\n"
        "jeq r6, 1, .Lcase1%=\n"
        "jeq r6, 2, .Lcase2%=\n"
        "jeq r6, 3, .Lcase3%=\n"
        "jeq r6, 4, .Lcase4%=\n"
        "jeq r6, 5, .Lcase5%=\n"
        "jeq r6, 6, .Lcase6%=\n"
        "jeq r6, 7, .Lcase7%=\n"
        "jeq r6, 8, .Lcase8%=\n"
        "ja .Lout%=\n"
        CASE(0, NOP NOP, sol_invoke_signed_c)
        CASE(1, NOP, sol_invoke_signed_rust)
#ifdef V2_CALL
        CASE(2, "", sol_invoke_signed_v2)
#else
        CASE(2, "", sol_log_)
#endif
        CASE(3, "", sol_log_)
        CASE(4, "", sol_log_data)
        CASE(5, "", sol_set_return_data)
        CASE(6, "", sol_get_return_data)
        CASE(7, "", sol_remaining_compute_units)
        CASE(8, "", sol_get_stack_height)
        ".Lout%=:\n"
        : "=r"(r0)
        : "r"(w), "r"(a)
        : "r1", "r2", "r3", "r4", "r5", "memory");
    return r0;
}

#define STEPS 0x300024000 // the harness uses the heap below for its own things, and from 0x300030000 on for step 9
#define ADDRESS(i) (SLOTS[p[i]] + p[(i) + 1])

u64 entrypoint(const u8 *input) {
    u64 n = *(const u64 *)input;
    const u8 *at = input + 8;
    SLOTS[0] = 0;
    for (u64 i = 0; i < n; i++) {
        volatile u64 *s = SLOTS + 1 + i * PER_ACCOUNT;
        u8 first = *at;
        if (first != 0xff) {
            volatile u64 *from = SLOTS + 1 + (u64)first * PER_ACCOUNT;
            for (int k = 0; k < PER_ACCOUNT - 1; k++) s[k] = from[k];
            s[5] = (u64)at;
#ifdef V1_LOADER
            at += 1;
#else
            at += 8;
#endif
            continue;
        }
        s[5] = (u64)at;
#ifdef V1_LOADER
        s[0] = (u64)at + 3;
        s[2] = (u64)at + 35;
        s[3] = (u64)at + 43;
        s[4] = (u64)at + 51;
        u64 end = s[4] + *(const u64 *)s[3];
        s[1] = end;
        at = (const u8 *)(end + 32 + 1 + 8);
#else
        s[0] = (u64)at + 8;
        s[1] = (u64)at + 40;
        s[2] = (u64)at + 72;
        s[3] = (u64)at + 80;
        s[4] = (u64)at + 88;
        u64 end = s[4] + *(const u64 *)s[3] + 10240;
        at = (const u8 *)(((end + 7) & ~7ul) + 8);
#endif
    }
    SLOTS[FIRST_FREE] = (u64)STATIC;

    // The steps are followed from a copy, so that a step which writes too far in the input can not change those behind it.
    volatile u64 *copy = (volatile u64 *)STEPS;
    const volatile u64 *steps = (const volatile u64 *)(at + 8);
    for (u64 i = 0; i < *(const u64 *)at / 8; i++) copy[i] = steps[i];
    const u64 *p = (const u64 *)STEPS;
    p += 1; // any number, so that no two transactions are the same
    for (;;) {
        u64 what = *p++;
        if (what == 0) { // END: value
            return p[0];
        } else if (what == 1) { // BYTES: to, length, the bytes (filled up to 8)
            volatile u8 *to = (volatile u8 *)ADDRESS(0);
            u64 len = p[2];
            const u8 *from = (const u8 *)(p + 3);
            for (u64 i = 0; i < len; i++) to[i] = from[i];
            p += 3 + (len + 7) / 8;
        } else if (what == 2) { // COPY: to, from, length
            volatile u8 *to = (volatile u8 *)ADDRESS(0);
            const volatile u8 *from = (const volatile u8 *)ADDRESS(2);
            u64 len = p[4];
            for (u64 i = 0; i < len; i++) to[i] = from[i];
            p += 5;
        } else if (what == 3) { // ADD: to, number
            *(volatile u64 *)ADDRESS(0) += p[2];
            p += 3;
        } else if (what == 4) { // POINTER: to, the operand whose address is written there
            u64 value = ADDRESS(2);
            *(volatile u64 *)ADDRESS(0) = value;
            p += 4;
        } else if (what == 5) { // CALL: which, five operands
            u64 args[5];
            for (int i = 0; i < 5; i++) ((volatile u64 *)args)[i] = ADDRESS(1 + 2 * i);
            SLOTS[FIRST_FREE + 1] = call(p[0], args);
            p += 11;
        } else if (what == 6) { // CHECK: from, the number that has to stand there, the error if not
            if (*(const volatile u64 *)ADDRESS(0) != p[2]) return p[3];
            p += 4;
        } else if (what == 7) { // FILL: to, length, byte
            volatile u8 *to = (volatile u8 *)ADDRESS(0);
            u64 len = p[2];
            for (u64 i = 0; i < len; i++) to[i] = (u8)p[3];
            p += 4;
        } else if (what == 8) { // BURN: turns
            for (volatile u64 i = 0; i < p[0]; i++) {}
            p += 1;
        } else if (what == 9) { // ACCOUNTS: where to, how many, for each: index, writable, signer (as in cpi_account)
            // What the two older calls need for these accounts, at fixed distances: SolAccountMeta, SolAccountInfo,
            // AccountMeta, AccountInfo and what its two pointers lead to.
            u64 to = p[0], count = p[1];
            p += 2;
            for (u64 i = 0; i < count; i++) {
                u64 a = p[i], index = a & 0xffff;
                if (index >= n) continue; // only the new call can say this
                volatile u64 *s = SLOTS + 1 + index * PER_ACCOUNT;
                volatile u64 *meta = (volatile u64 *)(to + i * 16);
                meta[0] = s[0];
                ((volatile u16 *)meta)[4] = a >> 16; // writable, signer
                volatile u64 *info = (volatile u64 *)(to + 0x1000 + i * 56);
                info[0] = s[0];
                info[1] = s[2];
                info[2] = *(const volatile u64 *)s[3];
                info[3] = s[4];
                info[4] = s[1];
                info[5] = 0;
                volatile u8 *rust_meta = (volatile u8 *)(to + 0x5000 + i * 34);
                for (int k = 0; k < 4; k++) ((volatile u64 *)rust_meta)[k] = ((const volatile u64 *)s[0])[k];
                rust_meta[32] = a >> 24; // signer
                rust_meta[33] = a >> 16; // writable
                volatile u64 *box = (volatile u64 *)(to + 0xb000 + i * 72);
                box[3] = s[2];
                box[4 + 3] = s[4];
                box[4 + 4] = *(const volatile u64 *)s[3];
                volatile u64 *rust_info = (volatile u64 *)(to + 0x8000 + i * 48);
                rust_info[0] = s[0];
                rust_info[1] = (u64)box;
                rust_info[2] = (u64)(box + 4);
                rust_info[3] = s[1];
                rust_info[4] = 0;
            }
            p += count;
        } else {
            return 0xdead0000 + what;
        }
    }
}
