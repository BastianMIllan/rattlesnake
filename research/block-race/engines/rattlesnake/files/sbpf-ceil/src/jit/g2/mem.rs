//! PROTOTYPE (unproved): memcpy, memmove, memset and memcmp of the guest without leaving the guest code.
//! Generated code calls them like a syscall: rsi, rdx, rcx, r8 = arguments (guest addresses), rdi = state, ebp = units left.
//! Every guest register except r0 keeps its value. Whatever is not the usual case (long, not enough units, overlap, an address
//! outside of one region, an account that is not writable yet, an unaligned result) goes to the syscall itself before anything
//! has changed.
use super::*;

core::arch::global_asm!(
    r#"
    // r11 = \addr -> r10 = its row; \miss if the guess of the page is not the region that holds \size bytes from there
    .macro RSM_LOOK addr, size, lim, miss
    mov r11, \addr
    rorx r10, r11, {PAGE}
    and r10d, {MASK}
    movsxd r10, dword ptr [rdi + 4*r10 + {GUESS}]
    sub r11, qword ptr [rdi + r10]
    add r11, \size
    jc \miss
    cmp r11, qword ptr [rdi + r10 + \lim]
    ja \miss
    .endm
    // the first row of the page, then the next one; rax is lost
    .macro RSM_MISS addr, size, lim, hit, slow
    mov r11, \addr
    cmp r11, qword ptr [rdi + {BOUND}]
    jae \slow
    mov rax, r11
    shr rax, {PAGE}
    movsxd r10, dword ptr [rdi + 4*rax + {FIRST}]
    test r10d, r10d
    je \slow
    sub r11, qword ptr [rdi + r10]
    add r11, \size
    jc 77f
    cmp r11, qword ptr [rdi + r10 + \lim]
    jbe 78f
77: mov r11, \addr
    add r10, {ROW}
    sub r11, qword ptr [rdi + r10]
    add r11, \size
    jc \slow
    cmp r11, qword ptr [rdi + r10 + \lim]
    ja \slow
78: mov dword ptr [rdi + 4*rax + {GUESS}], r10d
    jmp \hit
    .endm
    .macro RSM_HOST reg
    mov r11, qword ptr [rdi + r10 + {DL}]
    add r11, \reg
    .endm
    .macro RSM_PAY
    sub ebp, {BASE}
    xor eax, eax
    ret
    .endm
    .macro RSM_START
    cmp rcx, qword ptr [rdi + {MLIM}]
    jae 90f
    cmp ebp, {BASE}
    jl 90f
    .endm
    .macro RSM_MOVE f
    test ecx, ecx
    je 80f
    RSM_LOOK rsi, rcx, {WR}, 60f
21: RSM_HOST rsi
    push r11
    RSM_LOOK rdx, rcx, {RD}, 61f
22: RSM_HOST rdx
    pop rax
    lea r10d, [rcx - 16]
    cmp r10d, 16
    ja 30f
    vmovdqu xmm0, xmmword ptr [r11]
    vmovdqu xmm1, xmmword ptr [r11 + rcx - 16]
    vmovdqu xmmword ptr [rax], xmm0
    vmovdqu xmmword ptr [rax + rcx - 16], xmm1
80: RSM_PAY
30: cmp ecx, 16
    ja 40f
    cmp ecx, 8
    jb 31f
    mov r10, qword ptr [r11]
    mov r11, qword ptr [r11 + rcx - 8]
    mov qword ptr [rax], r10
    mov qword ptr [rax + rcx - 8], r11
    RSM_PAY
31: cmp ecx, 4
    jb 32f
    mov r10d, dword ptr [r11]
    mov r11d, dword ptr [r11 + rcx - 4]
    mov dword ptr [rax], r10d
    mov dword ptr [rax + rcx - 4], r11d
    RSM_PAY
32: cmp ecx, 1
    je 33f
    movzx r10d, word ptr [r11]
    movzx r11d, byte ptr [r11 + rcx - 1]
    mov word ptr [rax], r10w
    mov byte ptr [rax + rcx - 1], r11b
    RSM_PAY
33: movzx r10d, byte ptr [r11]
    mov byte ptr [rax], r10b
    RSM_PAY
40: cmp ecx, 64
    ja 41f
    vmovdqu ymm0, ymmword ptr [r11]
    vmovdqu ymm1, ymmword ptr [r11 + rcx - 32]
    vmovdqu ymmword ptr [rax], ymm0
    vmovdqu ymmword ptr [rax + rcx - 32], ymm1
    vzeroupper
    RSM_PAY
    // more than 64 bytes: the host buffers must not overlap either
41: mov r10, r11
    sub r10, rax
    cmp r10, rcx
    jb 90f
    neg r10
    cmp r10, rcx
    jb 90f
    vmovdqu ymm1, ymmword ptr [r11 + rcx - 32]
    lea r10, [rcx - 1]
    and r10, -32
42: vmovdqu ymm0, ymmword ptr [r11 + r10 - 32]
    vmovdqu ymmword ptr [rax + r10 - 32], ymm0
    sub r10, 32
    jne 42b
    vmovdqu ymmword ptr [rax + rcx - 32], ymm1
    vzeroupper
    RSM_PAY
60: RSM_MISS rsi, rcx, {WR}, 21b, 90f
61: RSM_MISS rdx, rcx, {RD}, 22b, 91f
91: add rsp, 8
90: mov r10, qword ptr [rdi + \f]
    jmp qword ptr [rdi + {SYSR}]
    .endm

    .text
    .p2align 6
    .globl rsm_memcpy
rsm_memcpy:
    RSM_START
    mov r11, rdx
    sub r11, rsi
    cmp r11, rcx
    jb 90f
    neg r11
    cmp r11, rcx
    jb 90f
    RSM_MOVE {FCPY}

    .p2align 6
    .globl rsm_memmove
rsm_memmove:
    RSM_START
    RSM_MOVE {FMOV}

    .p2align 6
    .globl rsm_memset
rsm_memset:
    RSM_START
    test ecx, ecx
    je 80f
    RSM_LOOK rsi, rcx, {WR}, 60f
21: RSM_HOST rsi
    vmovd xmm0, edx
    vpbroadcastb ymm0, xmm0
    cmp ecx, 32
    jb 30f
    lea r10, [rcx - 1]
    and r10, -32
    je 24f
23: vmovdqu ymmword ptr [r11 + r10 - 32], ymm0
    sub r10, 32
    jne 23b
24: vmovdqu ymmword ptr [r11 + rcx - 32], ymm0
79: vzeroupper
80: RSM_PAY
30: cmp ecx, 16
    jb 31f
    vmovdqu xmmword ptr [r11], xmm0
    vmovdqu xmmword ptr [r11 + rcx - 16], xmm0
    jmp 79b
31: cmp ecx, 8
    jb 32f
    vmovq qword ptr [r11], xmm0
    vmovq qword ptr [r11 + rcx - 8], xmm0
    jmp 79b
32: cmp ecx, 4
    jb 33f
    vmovd dword ptr [r11], xmm0
    vmovd dword ptr [r11 + rcx - 4], xmm0
    jmp 79b
33: mov byte ptr [r11], dl
    mov byte ptr [r11 + rcx - 1], dl
    mov r10d, ecx
    shr r10d, 1
    mov byte ptr [r11 + r10], dl
    jmp 79b
60: RSM_MISS rsi, rcx, {WR}, 21b, 90f
90: mov r10, qword ptr [rdi + {FSET}]
    jmp qword ptr [rdi + {SYSR}]

    .p2align 6
    .globl rsm_memcmp
rsm_memcmp:
    RSM_START
    RSM_LOOK r8, 4, {WR}, 60f
21: RSM_HOST r8
    test r11b, 3
    jne 90f
    push r11
    xor eax, eax
    test ecx, ecx
    je 70f
    RSM_LOOK rsi, rcx, {RD}, 61f
22: RSM_HOST rsi
    push r11
    RSM_LOOK rdx, rcx, {RD}, 62f
23: RSM_HOST rdx
    pop rax
    xor r10d, r10d
    sub ecx, 32
    jb 40f
    // whole blocks of 32, then the last 32 bytes
25: vmovdqu ymm0, ymmword ptr [rax + r10]
    vpxor ymm0, ymm0, ymmword ptr [r11 + r10]
    vptest ymm0, ymm0
    jne 50f
    add r10d, 32
    cmp r10d, ecx
    jbe 25b
    sub r10d, 32
    cmp r10d, ecx
    je 26f
    mov r10d, ecx
    vmovdqu ymm0, ymmword ptr [rax + r10]
    vpxor ymm0, ymm0, ymmword ptr [r11 + r10]
    vptest ymm0, ymm0
    jne 50f
26: xor eax, eax
    add ecx, 32
70: pop r11
    mov dword ptr [r11], eax
    vzeroupper
    RSM_PAY
    // ymm0 = difference of the block at r10
50: vpxor xmm1, xmm1, xmm1
    vpcmpeqb ymm0, ymm0, ymm1
    add rax, r10
    add r11, r10
    vpmovmskb r10d, ymm0
    not r10d
    tzcnt r10d, r10d
    movzx eax, byte ptr [rax + r10]
    movzx r11d, byte ptr [r11 + r10]
    sub eax, r11d
    add ecx, 32
    jmp 70b
40: cmp ecx, -16
    jl 41f
    vmovdqu xmm0, xmmword ptr [rax]
    vpxor xmm0, xmm0, xmmword ptr [r11]
    vptest xmm0, xmm0
    jne 50b
    lea r10d, [rcx + 16]
    vmovdqu xmm0, xmmword ptr [rax + r10]
    vpxor xmm0, xmm0, xmmword ptr [r11 + r10]
    vptest xmm0, xmm0
    jne 50b
    jmp 26b
41: cmp ecx, -24
    jl 42f
    vmovq xmm0, qword ptr [rax]
    vmovq xmm1, qword ptr [r11]
    vpxor xmm0, xmm0, xmm1
    vptest xmm0, xmm0
    jne 50b
    lea r10d, [rcx + 24]
    vmovq xmm0, qword ptr [rax + r10]
    vmovq xmm1, qword ptr [r11 + r10]
    vpxor xmm0, xmm0, xmm1
    vptest xmm0, xmm0
    jne 50b
    jmp 26b
42: cmp ecx, -28
    jl 43f
    vmovd xmm0, dword ptr [rax]
    vmovd xmm1, dword ptr [r11]
    vpxor xmm0, xmm0, xmm1
    vptest xmm0, xmm0
    jne 50b
    lea r10d, [rcx + 28]
    vmovd xmm0, dword ptr [rax + r10]
    vmovd xmm1, dword ptr [r11 + r10]
    vpxor xmm0, xmm0, xmm1
    vptest xmm0, xmm0
    jne 50b
    jmp 26b
    // one to three bytes
43: vpxor xmm0, xmm0, xmm0
    vpinsrb xmm1, xmm0, byte ptr [r11 + r10], 0
    vpinsrb xmm0, xmm0, byte ptr [rax + r10], 0
    vpxor xmm0, xmm0, xmm1
    vptest xmm0, xmm0
    jne 50b
    inc r10d
    sub r10d, 32
    cmp r10d, ecx
    lea r10d, [r10 + 32]
    jne 43b
    jmp 26b
60: RSM_MISS r8, 4, {WR}, 21b, 90f
61: RSM_MISS rsi, rcx, {RD}, 22b, 91f
62: RSM_MISS rdx, rcx, {RD}, 23b, 92f
92: add rsp, 8
91: add rsp, 8
90: mov r10, qword ptr [rdi + {FCMP}]
    jmp qword ptr [rdi + {SYSR}]

    // test: rdi = state, rsi = {{f, rsi, rdx, rcx, r8, units, r0}}
    .p2align 4
    .globl rsm_try
rsm_try:
    push rbp
    push rbx
    mov rbx, rsi
    mov rax, qword ptr [rbx]
    mov rsi, qword ptr [rbx + 8]
    mov rdx, qword ptr [rbx + 16]
    mov rcx, qword ptr [rbx + 24]
    mov r8, qword ptr [rbx + 32]
    mov rbp, qword ptr [rbx + 40]
    call rax
    mov qword ptr [rbx + 8], rsi
    mov qword ptr [rbx + 16], rdx
    mov qword ptr [rbx + 24], rcx
    mov qword ptr [rbx + 32], r8
    mov ebp, ebp
    mov qword ptr [rbx + 40], rbp
    mov qword ptr [rbx + 48], rax
    pop rbx
    pop rbp
    ret
    // test: stands for the syscall path
    .globl rsm_slow
rsm_slow:
    mov eax, 0x51
    ret
"#,
    PAGE = const PAGE,
    MASK = const (1 << 22) - 1,
    GUESS = const GUESS,
    FIRST = const FIRST,
    ROW = const ROW,
    DL = const DL,
    RD = const lim(0, false),
    WR = const lim(0, true),
    BOUND = const slot(BOUND),
    MLIM = const slot(MLIM),
    BASE = const MBASE,
    FCPY = const slot(FCPY),
    FCMP = const slot(FCPY + 1),
    FSET = const slot(FCPY + 2),
    FMOV = const slot(FCPY + 3),
    SYSR = const slot(SYSR),
);
unsafe extern "C" {
    fn rsm_memcpy();
    fn rsm_memcmp();
    fn rsm_memset();
    fn rsm_memmove();
    fn rsm_slow();
    fn rsm_try(st: *mut u8, a: *mut u64);
}
/// in the order of the names
pub const NAMES: [&[u8]; 4] = [b"sol_memcpy_", b"sol_memcmp_", b"sol_memset_", b"sol_memmove_"];
pub fn routines() -> [u64; 4] { [rsm_memcpy as usize as u64, rsm_memcmp as usize as u64, rsm_memset as usize as u64, rsm_memmove as usize as u64] }

/// Random calls against a model in Rust. Returns how many ended natively and how many went to the syscall.
pub unsafe fn selftest(rounds: u64, seed: u64) -> (u64, u64) {
    let x = std::cell::Cell::new(seed | 1);
    let rnd = |n: u64| { let mut y = x.get(); y ^= y << 13; y ^= y >> 7; y ^= y << 17; x.set(y); (y >> 11) % n };
    let st = fresh();
    let s = &mut *st;
    let p = st.cast::<u8>().add(BIAS);
    s.s[SYSR] = rsm_slow as usize as u64;
    s.s[MLIM] = 2500;
    let f = routines();
    let (mut fast, mut slow) = (0, 0);
    for _ in 0..rounds {
        // regions of the input area: some touch each other, some are read only or empty behind the end
        let n = 1 + rnd(12) as usize;
        let mut buf: Vec<Vec<u8>> = vec![];
        let mut reg: Vec<(u64, bool)> = vec![];
        let mut at = 4u64 << 32;
        for k in 0..n {
            let len = [1, 3, 8, 88, 165, 1 + rnd(300), 5000, 9000][rnd(8) as usize];
            let few = 2 + rnd(3);
            buf.push((0..len).map(|_| rnd(few) as u8).collect());
            reg.push((at, rnd(4) != 0));
            put(&mut s.rows[R_IN + k], at, buf[k].as_mut_ptr() as u64, len, if reg[k].1 { len } else { 0 });
            at += len + [0, 0, 8, 10248][rnd(4) as usize];
        }
        s.rows[R_IN + n].0.fill(0);
        let first = firsts(st).add(4 << (32 - PAGE));
        for i in 0..64 { *first.add(i) = 0; *guess(st).add((4 << (32 - PAGE)) + i) = 0; }
        let mut np = 0usize;
        for k in 0..n { let end = ((reg[k].0 - (4 << 32) + buf[k].len() as u64 + (1 << PAGE) - 1) >> PAGE) as usize; while np < end { *first.add(np) = roff(R_IN + k); np += 1; } }
        for _ in 0..60 {
            let pick = |len: u64| -> u64 {
                let k = rnd(n as u64) as usize;
                let room = buf[k].len() as u64;
                let o = match rnd(8) { 0 => room.wrapping_sub(len), 1 => room, 2 => 0, 3 => rnd(room + 20).wrapping_sub(10), _ => if room > len { rnd(room - len + 1) } else { 0 } };
                match rnd(60) { 0 => rnd(7) << 32, 1 => u64::MAX - rnd(40), _ => reg[k].0.wrapping_add(o) }
            };
            let len = [rnd(4), 8, 32, rnd(20), rnd(70), rnd(300), rnd(2600)][rnd(7) as usize];
            let (a, mut b) = (pick(len), pick(len));
            let out = pick(4) & if len % 5 != 0 { !3 } else { !0 };
            if len % 7 == 3 { b = a.wrapping_add(len / 2); }
            let op = rnd(4) as usize;
            let units = [1000u64, 10, 9, 0, (-5i32) as u32 as u64, 2_000_000_000][if rnd(3) == 0 { rnd(6) as usize } else { 0 }];
            // the model; only the first two regions of a page are found natively
            let find = |v: u64, l: u64, w: bool| -> Option<(usize, usize)> {
                let k = (0..n).find(|k| v >= reg[*k].0 && v - reg[*k].0 < buf[*k].len() as u64 && l <= buf[*k].len() as u64 - (v - reg[*k].0) && (!w || reg[*k].1))?;
                let f = rnum(*firsts(st).add((v >> PAGE) as usize));
                (k + R_IN == f || k + R_IN == f + 1).then(|| (k, (v - reg[k].0) as usize))
            };
            let l = len as usize;
            let apart = |a: u64, b: u64| if a > b { a - b >= len } else { b - a >= len };
            let mut want = buf.clone();
            let before = want.clone();
            let paid = len < 2500 && units as u32 as i32 >= MBASE;
            let ok = paid && match op {
                0 | 3 => len == 0 || (op == 3 || apart(a, b)) && match (find(a, len, true), find(b, len, false)) {
                    (Some(d), Some(e)) if len <= 64 || d.0 != e.0 || apart(d.1 as u64, e.1 as u64) => { let t = buf[e.0][e.1..e.1 + l].to_vec(); want[d.0][d.1..d.1 + l].copy_from_slice(&t); true }
                    _ => false,
                },
                2 => len == 0 || find(a, len, true).is_some_and(|d| { want[d.0][d.1..d.1 + l].fill(b as u8); true }),
                _ => match (find(out, 4, true), len == 0, find(a, len, false), find(b, len, false)) {
                    (Some(o), true, ..) => { want[o.0][o.1..o.1 + 4].fill(0); (buf[o.0].as_ptr() as usize + o.1) % 4 == 0 }
                    (Some(o), _, Some(d), Some(e)) => {
                        let r = (0..l).map(|i| buf[d.0][d.1 + i] as i32 - buf[e.0][e.1 + i] as i32).find(|x| *x != 0).unwrap_or(0);
                        want[o.0][o.1..o.1 + 4].copy_from_slice(&r.to_le_bytes());
                        (buf[o.0].as_ptr() as usize + o.1) % 4 == 0
                    }
                    _ => false,
                },
            };
            let mut arg = [f[op], a, b, len, out, units, 7];
            rsm_try(p, arg.as_mut_ptr());
            let left = if ok { (units as u32).wrapping_sub(MBASE as u32) } else { units as u32 } as u64;
            assert_eq!(arg[1..], [a, b, len, out, left, if ok { 0 } else { 0x51 }], "op {op} units {units}");
            if !ok { want = before; }
            assert!(want == buf, "bytes: op {op} a {a:x} b {b:x} len {len}");
            if ok { fast += 1; } else { slow += 1; }
        }
    }
    (fast, slow)
}
