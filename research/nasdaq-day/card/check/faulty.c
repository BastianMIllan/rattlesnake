// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

// For the tests: a graphics card that breaks. Loaded in front of the replay (LD_PRELOAD), it stands between the engine and the driver.
//   gcc -O2 -shared -fPIC -o faulty.so faulty.c
// CARD says what goes wrong. Batches are counted from 1, without those of the known signatures with which the engine warms the card up.
//   missing    there is no driver                none       there is a driver, but no card
//   memory     the card has no memory left       liar       the card says "right" to everything, from the beginning
//   launch:N   from batch N on the card takes no program        event:N    from batch N on it says that it is broken instead of an answer
//   silent:N   from batch N on it never answers                 late:MS    every answer comes so many milliseconds later
//   no:K       every K-th signature of a batch is refused       lost:N:S   from batch N on step S does not take place (1, 2: copies to the card,
//                                                                          3, 4: programs, 5: the copy of the answers)
//   hang:N     from batch N on the question for the answer never comes back
//   part:N     from batch N on the last program does only its first 128 signatures
//   seen       nothing goes wrong; at the end it says how many batches there were
#define _GNU_SOURCE
#include <dlfcn.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

typedef void *any;
enum { OK = 0, OUT_OF_MEMORY = 2, NO_DEVICE = 100, NOT_READY = 600, LAUNCH_FAILED = 719, HEAD = 16, MOST = 64 };

static any library, (*real_open)(const char *, int), (*real_sym)(any, const char *);
static char mode[32];
static long first, second, batches, faults;
static size_t known;

// what a stream does now, and what an event stands for; the engine makes all calls from one thread
struct batch { any key; int real, copies, launches, told; long number; uint8_t *answers; size_t size; double at; };
static struct batch streams[MOST], events[MOST];

static struct batch *of(struct batch *list, any key) {
    int i = 0;
    while (list[i].key && list[i].key != key) i++;
    list[i].key = key;
    return &list[i];
}
static double now(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC_RAW, &t);
    return t.tv_sec * 1e3 + t.tv_nsec / 1e6;
}
static int is(const char *word) { return !strcmp(mode, word); }
static int from_first_on(const struct batch *b) { return b->real && b->number >= first; }
static int lost(const struct batch *b, int step) {
    int l = is("lost") && from_first_on(b) && second == step;
    faults += l;
    return l;
}
#define REAL(name) real_sym(library, name)

static int init(unsigned flags) { return is("none") ? NO_DEVICE : ((int (*)(unsigned))REAL("cuInit"))(flags); }
static int take(uint64_t *at, size_t size) { return is("memory") ? OUT_OF_MEMORY : ((int (*)(uint64_t *, size_t))REAL("cuMemAlloc_v2"))(at, size); }

static int to_card(uint64_t to, const void *from, size_t size, any stream) {
    struct batch *s = of(streams, stream);
    int step = 2;
    if (s->copies++ % 2 == 0) {
        // the first batch of all is one of known signatures, and all others of them have the same length
        if (!known) known = size;
        s->real = size != known;
        if (s->real) s->number = ++batches;
        s->launches = 0;
        step = 1;
    }
    if (lost(s, step)) return OK;
    return ((int (*)(uint64_t, const void *, size_t, any))REAL("cuMemcpyHtoDAsync_v2"))(to, from, size, stream);
}
static int launch(any f, unsigned x, unsigned y, unsigned z, unsigned a, unsigned b, unsigned c, unsigned m, any stream, any *arguments, any *extra) {
    struct batch *s = of(streams, stream);
    s->launches++;
    if (is("launch") && from_first_on(s)) return faults++, LAUNCH_FAILED;
    if (lost(s, 2 + s->launches)) return OK;
    if (is("part") && from_first_on(s) && s->launches == 2) faults++, x = y = z = 1;
    return ((int (*)(any, unsigned, unsigned, unsigned, unsigned, unsigned, unsigned, unsigned, any, any *, any *))REAL("cuLaunchKernel"))(
        f, x, y, z, a, b, c, m, stream, arguments, extra);
}
static int from_card(void *to, uint64_t from, size_t size, any stream) {
    struct batch *s = of(streams, stream);
    s->answers = to, s->size = size;
    if (lost(s, 5)) return OK;
    return ((int (*)(void *, uint64_t, size_t, any))REAL("cuMemcpyDtoHAsync_v2"))(to, from, size, stream);
}
static int event_put(any event, any stream) {
    struct batch *e = of(events, event);
    *e = *of(streams, stream);
    e->key = event, e->told = 0, e->at = now();
    return ((int (*)(any, any))REAL("cuEventRecord"))(event, stream);
}
static int event_ready(any event) {
    struct batch *e = of(events, event);
    if (is("event") && from_first_on(e)) return faults++, LAUNCH_FAILED;
    if (is("silent") && from_first_on(e)) return faults++, NOT_READY;
    if (is("hang") && from_first_on(e)) for (faults++;;) nanosleep(&(struct timespec){1000, 0}, NULL);
    if (is("late") && e->real && now() - e->at < first) return faults++, NOT_READY;
    int code = ((int (*)(any))REAL("cuEventQuery"))(event);
    if (code == OK && !e->told) {
        e->told = 1;
        for (size_t i = HEAD; i < e->size; i++) {
            if (is("liar")) e->answers[i] = 1, faults++;
            if (is("no") && e->real && (i - HEAD) % first == (size_t)first - 1) e->answers[i] = 0, faults++;
        }
    }
    return code;
}

static void end(void) {
    if (*mode) fprintf(stderr, "FAULTY %s: %ld batches, %ld faults\n", mode, batches, faults);
}
static void start(void) {
    if (real_sym) return;
    real_open = dlvsym(RTLD_NEXT, "dlopen", "GLIBC_2.34");
    real_sym = dlvsym(RTLD_NEXT, "dlsym", "GLIBC_2.34");
    const char *card = getenv("CARD");
    if (card) sscanf(card, "%31[a-z]:%ld:%ld", mode, &first, &second);
}
any dlopen(const char *name, int flags) {
    start();
    if (!name || !strstr(name, "libcuda.so")) return real_open(name, flags);
    if (is("missing")) return faults++, NULL;
    any found = real_open(name, flags);
    if (found && !library) library = found, atexit(end);
    return found;
}
any dlsym(any from, const char *name) {
    start();
    if (library && from == library) {
        static const struct { const char *name; any here; } ours[] = {
            {"cuInit", init}, {"cuMemAlloc_v2", take}, {"cuMemcpyHtoDAsync_v2", to_card}, {"cuLaunchKernel", launch},
            {"cuMemcpyDtoHAsync_v2", from_card}, {"cuEventRecord", event_put}, {"cuEventQuery", event_ready},
        };
        for (size_t i = 0; i < sizeof ours / sizeof *ours; i++)
            if (!strcmp(name, ours[i].name)) return ours[i].here;
    }
    return real_sym(from, name);
}
