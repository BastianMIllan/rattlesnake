// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0
//
// For a control of the race: a thread that wants to sleep looks for SPIN_US microseconds whether it still has to, before it asks the kernel. Nothing of the
// program is changed: this library is loaded in front of the C library (LD_PRELOAD), and the threads, locks and channels of Rust sleep through its function
// syscall(). If the value has changed, the answer is the one that the kernel gives as well; whoever wakes a thread changes the value first.
#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <linux/futex.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/syscall.h>
#include <unistd.h>
#include <x86intrin.h>

// ticks of the time stamp counter in a microsecond: 4.2 GHz on the PC of the race. For another one: cc -DTICKS_PER_US=...
#ifndef TICKS_PER_US
#define TICKS_PER_US 4200
#endif

static long (*kernel)(long, ...);
static uint64_t ticks, slept, spared;

__attribute__((constructor)) static void begin(void) {
    kernel = (long (*)(long, ...))dlsym(RTLD_NEXT, "syscall");
    const char *us = getenv("SPIN_US");
    ticks = (us ? strtoull(us, 0, 10) : 0) * TICKS_PER_US;
}

__attribute__((destructor)) static void end(void) {
    if (ticks) fprintf(stderr, "ROW spin %llu of %llu waits were over before the thread slept\n", (unsigned long long)spared, (unsigned long long)(spared + slept));
}

long syscall(long number, ...) {
    long x[6];
    va_list a;
    va_start(a, number);
    for (int i = 0; i < 6; i++) x[i] = va_arg(a, long);
    va_end(a);
    if (number == SYS_futex && ticks) {
        long what = x[1] & FUTEX_CMD_MASK;
        if (what == FUTEX_WAIT || what == FUTEX_WAIT_BITSET) {
            const uint32_t *word = (const uint32_t *)x[0], old = (uint32_t)x[2];
            uint64_t from = __rdtsc();
            do {
                if (__atomic_load_n(word, __ATOMIC_ACQUIRE) != old) {  // the kernel would say the same: the value is another one
                    __atomic_fetch_add(&spared, 1, __ATOMIC_RELAXED);
                    errno = EAGAIN;
                    return -1;
                }
                for (int k = 0; k < 4; k++) _mm_pause();
            } while (__rdtsc() - from < ticks);
            __atomic_fetch_add(&slept, 1, __ATOMIC_RELAXED);
        }
    }
    return kernel(number, x[0], x[1], x[2], x[3], x[4], x[5]);
}
