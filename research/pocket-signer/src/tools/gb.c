/* gb.c - headless Game Boy Color emulator for the pocket signer.   gcc -O2 -o gb gb.c
   CPU core: one tick() per machine cycle, the bus access happens in its cycle. With -DFLAT the same core is built
   against a flat 64 KiB memory with a log of every bus cycle (cputest.py compares that with a second model in Python). */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdint.h>
#include <strings.h>
typedef uint8_t u8; typedef uint16_t u16; typedef uint32_t u32; typedef uint64_t u64; typedef int64_t i64;
#define INF ((u64)1 << 62)

static union { struct { u8 f, a, c, b, e, d, l, h; }; struct { u16 af, bc, de, hl; }; } R;
static u16 PC, SP;
static u8 IME, ei_wait, halted, halt_bug, stopped, IE, IF, locked;
static u64 cyc, cycnext;

#ifdef FLAT
static u8 flat[65536]; static u32 blog[64]; static int nlog;
static inline void tick(void) { cyc++; blog[nlog++ & 63] = 0; }
static inline u8 rd(u16 a) { cyc++; blog[nlog++ & 63] = 1u << 24 | a << 8 | flat[a]; return flat[a]; }
static inline void wr(u16 a, u8 v) { cyc++; blog[nlog++ & 63] = 2u << 24 | a << 8 | v; flat[a] = v; }
static void do_stop(void) { stopped = 1; }
#else
static void events(void);
static u8 slow_r(u16 a); static void slow_w(u16 a, u8 v);
static u8 *rp[256], *wp[256];
static inline void tick(void) { if (++cyc >= cycnext) events(); }
static inline u8 busr(u16 a) { u8 *p = rp[a >> 8]; return p ? p[a & 255] : slow_r(a); }
static inline void busw(u16 a, u8 v) { u8 *p = wp[a >> 8]; if (p) p[a & 255] = v; else slow_w(a, v); }
static inline u8 rd(u16 a) { tick(); return busr(a); }
static inline void wr(u16 a, u8 v) { tick(); busw(a, v); }
static void do_stop(void);
#endif

/* ------------------------------------------------------------------ CPU */
#define A R.a
#define F R.f
#define HL R.hl
enum { fZ = 128, fN = 64, fH = 32, fC = 16 };
static inline u8 imm(void) { u8 v = rd(PC); PC++; return v; }
static inline u16 imm16(void) { u8 l = imm(); return l | imm() << 8; }
static inline void push(u16 v) { wr(--SP, v >> 8); wr(--SP, v & 255); }
static inline u16 pop(void) { u8 l = rd(SP); SP++; u8 h = rd(SP); SP++; return l | h << 8; }
static inline void add8(u8 v, int c) { int r = A + v + c; F = ((r & 255) ? 0 : fZ) | (((A ^ v ^ r) & 16) ? fH : 0) | (r > 255 ? fC : 0); A = r; }
static inline u8 sub8(u8 v, int c) { int r = A - v - c; F = fN | ((r & 255) ? 0 : fZ) | (((A ^ v ^ r) & 16) ? fH : 0) | (r < 0 ? fC : 0); return r; }
static inline u8 inc8(u8 v) { v++; F = (F & fC) | (v ? 0 : fZ) | ((v & 15) ? 0 : fH); return v; }
static inline u8 dec8(u8 v) { v--; F = (F & fC) | fN | (v ? 0 : fZ) | ((v & 15) == 15 ? fH : 0); return v; }
static inline void addhl(u16 v) { u32 r = HL + v; F = (F & fZ) | (((HL ^ v ^ r) & 0x1000) ? fH : 0) | (r > 0xFFFF ? fC : 0); HL = r; }
static inline u16 spe(u8 e) { u16 r = SP + (int8_t)e; F = (((SP & 15) + (e & 15)) > 15 ? fH : 0) | (((SP & 255) + e) > 255 ? fC : 0); return r; }
static inline void alu(int k, u8 v) {
  switch (k) {
    case 0: add8(v, 0); break;            case 1: add8(v, F >> 4 & 1); break;
    case 2: A = sub8(v, 0); break;        case 3: A = sub8(v, F >> 4 & 1); break;
    case 4: A &= v; F = (A ? 0 : fZ) | fH; break;
    case 5: A ^= v; F = A ? 0 : fZ; break; case 6: A |= v; F = A ? 0 : fZ; break;
    case 7: sub8(v, 0); break;
  }
}
static inline u8 rot(int k, u8 v) {
  int c = 0; u8 r = 0;
  switch (k) {
    case 0: c = v >> 7; r = v << 1 | c; break;                case 1: c = v & 1; r = v >> 1 | c << 7; break;
    case 2: c = v >> 7; r = v << 1 | (F >> 4 & 1); break;     case 3: c = v & 1; r = v >> 1 | (F & 16) << 3; break;
    case 4: c = v >> 7; r = v << 1; break;                    case 5: c = v & 1; r = (v & 128) | v >> 1; break;
    case 6: r = v << 4 | v >> 4; break;                       case 7: c = v & 1; r = v >> 1; break;
  }
  F = (r ? 0 : fZ) | c << 4; return r;
}
static inline u8 getr(int i) {
  switch (i) { case 0: return R.b; case 1: return R.c; case 2: return R.d; case 3: return R.e; case 4: return R.h; case 5: return R.l; case 6: return rd(HL); }
  return A;
}
static inline void setr(int i, u8 v) {
  switch (i) { case 0: R.b = v; break; case 1: R.c = v; break; case 2: R.d = v; break; case 3: R.e = v; break; case 4: R.h = v; break; case 5: R.l = v; break;
    case 6: wr(HL, v); break; default: A = v; }
}
static inline int cond(int op) { switch (op >> 3 & 3) { case 0: return !(F & fZ); case 1: return !!(F & fZ); case 2: return !(F & fC); } return !!(F & fC); }

static void cb(void) {
  u8 op = imm(); int r = op & 7, b = op >> 3 & 7; u8 v = getr(r);
  switch (op >> 6) {
    case 0: setr(r, rot(b, v)); break;
    case 1: F = (F & fC) | fH | ((v >> b & 1) ? 0 : fZ); break;
    case 2: setr(r, v & ~(1 << b)); break;
    case 3: setr(r, v | 1 << b); break;
  }
}
#define X4(n) case n: case n + 8: case n + 16: case n + 24
#define RR(op) (*(op >> 4 == 0 ? &R.bc : op >> 4 == 1 ? &R.de : op >> 4 == 2 ? &HL : &SP))

static inline void exec1(void) {
  u8 op = rd(PC); PC++; if (__builtin_expect(halt_bug, 0)) { PC--; halt_bug = 0; }
  u8 t; u16 w;
  switch (op) {
    case 0x00: break;
    case 0x01: R.bc = imm16(); break; case 0x11: R.de = imm16(); break; case 0x21: HL = imm16(); break; case 0x31: SP = imm16(); break;
    case 0x02: wr(R.bc, A); break; case 0x12: wr(R.de, A); break; case 0x22: wr(HL, A); HL++; break; case 0x32: wr(HL, A); HL--; break;
    case 0x0A: A = rd(R.bc); break; case 0x1A: A = rd(R.de); break; case 0x2A: A = rd(HL); HL++; break; case 0x3A: A = rd(HL); HL--; break;
    case 0x03: tick(); R.bc++; break; case 0x13: tick(); R.de++; break; case 0x23: tick(); HL++; break; case 0x33: tick(); SP++; break;
    case 0x0B: tick(); R.bc--; break; case 0x1B: tick(); R.de--; break; case 0x2B: tick(); HL--; break; case 0x3B: tick(); SP--; break;
    case 0x09: tick(); addhl(R.bc); break; case 0x19: tick(); addhl(R.de); break; case 0x29: tick(); addhl(HL); break; case 0x39: tick(); addhl(SP); break;
    case 0x04: R.b = inc8(R.b); break; case 0x0C: R.c = inc8(R.c); break; case 0x14: R.d = inc8(R.d); break; case 0x1C: R.e = inc8(R.e); break;
    case 0x24: R.h = inc8(R.h); break; case 0x2C: R.l = inc8(R.l); break; case 0x34: t = rd(HL); wr(HL, inc8(t)); break; case 0x3C: A = inc8(A); break;
    case 0x05: R.b = dec8(R.b); break; case 0x0D: R.c = dec8(R.c); break; case 0x15: R.d = dec8(R.d); break; case 0x1D: R.e = dec8(R.e); break;
    case 0x25: R.h = dec8(R.h); break; case 0x2D: R.l = dec8(R.l); break; case 0x35: t = rd(HL); wr(HL, dec8(t)); break; case 0x3D: A = dec8(A); break;
    case 0x06: R.b = imm(); break; case 0x0E: R.c = imm(); break; case 0x16: R.d = imm(); break; case 0x1E: R.e = imm(); break;
    case 0x26: R.h = imm(); break; case 0x2E: R.l = imm(); break; case 0x36: t = imm(); wr(HL, t); break; case 0x3E: A = imm(); break;
    case 0x07: A = rot(0, A); F &= fC; break; case 0x0F: A = rot(1, A); F &= fC; break;
    case 0x17: A = rot(2, A); F &= fC; break; case 0x1F: A = rot(3, A); F &= fC; break;
    case 0x08: w = imm16(); wr(w, SP & 255); wr(w + 1, SP >> 8); break;
    case 0x10: imm(); do_stop(); break;
    case 0x18: t = imm(); tick(); PC += (int8_t)t; break;
    X4(0x20): t = imm(); if (cond(op)) { tick(); PC += (int8_t)t; } break;
    case 0x27: {
      int adj = 0, c = F & fC;
      if ((F & fH) || (!(F & fN) && (A & 15) > 9)) adj |= 6;
      if (c || (!(F & fN) && A > 0x99)) { adj |= 0x60; c = fC; }
      A += (F & fN) ? -adj : adj; F = (F & fN) | (A ? 0 : fZ) | c; } break;
    case 0x2F: A = ~A; F |= fN | fH; break;
    case 0x37: F = (F & fZ) | fC; break;
    case 0x3F: F = (F & fZ) | (~F & fC); break;
    case 0x76:
      if (!IME && !ei_wait && (IE & IF & 31)) halt_bug = 1; else halted = 1;
      break;
#define LDROW(n, D) case n: D = R.b; break; case n + 1: D = R.c; break; case n + 2: D = R.d; break; case n + 3: D = R.e; break; \
    case n + 4: D = R.h; break; case n + 5: D = R.l; break; case n + 6: D = rd(HL); break; case n + 7: D = A; break;
    LDROW(0x40, R.b) LDROW(0x48, R.c) LDROW(0x50, R.d) LDROW(0x58, R.e) LDROW(0x60, R.h) LDROW(0x68, R.l) LDROW(0x78, A)
    case 0x70: wr(HL, R.b); break; case 0x71: wr(HL, R.c); break; case 0x72: wr(HL, R.d); break; case 0x73: wr(HL, R.e); break;
    case 0x74: wr(HL, R.h); break; case 0x75: wr(HL, R.l); break; case 0x77: wr(HL, A); break;
#define ALROW(n, k) case n: alu(k, R.b); break; case n + 1: alu(k, R.c); break; case n + 2: alu(k, R.d); break; case n + 3: alu(k, R.e); break; \
    case n + 4: alu(k, R.h); break; case n + 5: alu(k, R.l); break; case n + 6: alu(k, rd(HL)); break; case n + 7: alu(k, A); break; case n + 0x46: alu(k, imm()); break;
    ALROW(0x80, 0) ALROW(0x88, 1) ALROW(0x90, 2) ALROW(0x98, 3) ALROW(0xA0, 4) ALROW(0xA8, 5) ALROW(0xB0, 6) ALROW(0xB8, 7)
    X4(0xC0): tick(); if (cond(op)) { w = pop(); tick(); PC = w; } break;
    case 0xC9: w = pop(); tick(); PC = w; break;
    case 0xD9: w = pop(); tick(); PC = w; IME = 1; break;
    case 0xC1: R.bc = pop(); break; case 0xD1: R.de = pop(); break; case 0xE1: HL = pop(); break; case 0xF1: R.af = pop() & 0xFFF0; break;
    case 0xC5: tick(); push(R.bc); break; case 0xD5: tick(); push(R.de); break; case 0xE5: tick(); push(HL); break; case 0xF5: tick(); push(R.af); break;
    case 0xC3: w = imm16(); tick(); PC = w; break;
    X4(0xC2): w = imm16(); if (cond(op)) { tick(); PC = w; } break;
    case 0xE9: PC = HL; break;
    case 0xCD: w = imm16(); tick(); push(PC); PC = w; break;
    X4(0xC4): w = imm16(); if (cond(op)) { tick(); push(PC); PC = w; } break;
    X4(0xC7): X4(0xE7): tick(); push(PC); PC = op & 0x38; break;
    case 0xCB: cb(); break;
    case 0xE0: t = imm(); wr(0xFF00 | t, A); break; case 0xF0: t = imm(); A = rd(0xFF00 | t); break;
    case 0xE2: wr(0xFF00 | R.c, A); break; case 0xF2: A = rd(0xFF00 | R.c); break;
    case 0xEA: w = imm16(); wr(w, A); break; case 0xFA: w = imm16(); A = rd(w); break;
    case 0xE8: t = imm(); tick(); tick(); SP = spe(t); break;
    case 0xF8: t = imm(); tick(); HL = spe(t); break;
    case 0xF9: tick(); SP = HL; break;
    case 0xF3: IME = 0; ei_wait = 0; break;
    case 0xFB: if (!IME && !ei_wait) ei_wait = 2; break;
    default: locked = 1; PC--; break;
  }
}

static void interrupt(void) {
  halted = 0; IME = 0; tick(); tick(); wr(--SP, PC >> 8);
  u8 p = IE & IF & 31; /* the push of the high byte can hit IE */
  wr(--SP, PC & 255);
  int n = -1; for (int i = 0; i < 5; i++) if (p >> i & 1) { n = i; break; }
  tick();
  if (n < 0) PC = 0; else { IF &= ~(1 << n); PC = 0x40 + 8 * n; }
}

#ifdef FLAT
/* stdin: cases {u16 af,bc,de,hl,sp,pc; u8 ime; u8 n; n*{u16 addr; u8 v}}; stdout: {regs 6*u16, u8 ime(+2 if ei pending), u8 state, u8 cycles, cycles*{u32 log}} */
int main(void) {
  u16 r[6]; u8 h[2]; static char ob[1 << 20]; setvbuf(stdout, ob, _IOFBF, sizeof ob);
  while (fread(r, 2, 6, stdin) == 6 && fread(h, 1, 2, stdin) == 2) {
        for (int i = 0; i < h[1]; i++) { u8 q[3]; if (fread(q, 1, 3, stdin) != 3) return 1; flat[q[0] | q[1] << 8] = q[2]; }
    R.af = r[0]; R.bc = r[1]; R.de = r[2]; HL = r[3]; SP = r[4]; PC = r[5]; IME = h[0]; ei_wait = halted = stopped = locked = halt_bug = 0; IE = IF = 0;
    cyc = 0; nlog = 0; exec1();
    u16 o[6] = { R.af, R.bc, R.de, HL, SP, PC }; u8 e[3] = { IME | (ei_wait ? 2 : 0), halted | stopped << 1 | locked << 2, cyc };
    fwrite(o, 2, 6, stdout); fwrite(e, 1, 3, stdout); fwrite(blog, 4, cyc, stdout);
    (void)interrupt;
  }
  return 0;
}
#else

/* ------------------------------------------------------------------ machine */
static u8 *rom; static u32 nbank; static u8 wram[8][4096], vram[2][8192], sram[16][8192], oam[256], io[128], hram[128], sink[256];
static int rombank = 1, svbk = 1, vbk, srbank, sron, srbanks, dbl;
static u64 cb0, nb0; static int ms = 4; /* dots per machine cycle */
static u64 ppu_next = INF, tim_next = INF, ser_next = INF, dma_next = INF, frame_next = 70224, reload_at = INF, limit = INF;
static u64 divb, dlast; static u8 tima, tma, tac; static int stall;
static int line, mode, statline, winline, wintrig, lcd_skip; static u8 bgpal[64], obpal[64];
static u16 fb[144][160], shown[144][160];
static void white(void) { for (int y = 0; y < 144; y++) for (int x = 0; x < 160; x++) shown[y][x] = 0x7FFF; }
static int hdma_on, hdma_len; static u16 hdma_src, hdma_dst;
static u8 dma_page; static int dma_on;
static u8 btn; static u64 frame; static int quit;
static u8 *serin; static size_t serin_n, serin_p; static FILE *serout; static u8 sb_out; static u64 ser_sent;
static u64 nframes = 0;
static u64 now(void) { return nb0 + (cyc - cb0) * ms; }

/* symbols */
typedef struct { int bank; u16 addr; char *name; u64 cyc, cnt; } Sym;
static Sym *syms; static int nsyms;
static int symcmp(const void *a, const void *b) { const Sym *x = a, *y = b; return x->bank != y->bank ? x->bank - y->bank : (int)x->addr - y->addr; }
static void loadsym(const char *fn) {
  FILE *f = fopen(fn, "r"); if (!f) return; char l[512], n[400]; unsigned b, a;
  while (fgets(l, sizeof l, f)) if (l[0] != ';' && sscanf(l, "%x:%x %399s", &b, &a, n) == 3) {
    syms = realloc(syms, (nsyms + 1) * sizeof *syms); syms[nsyms++] = (Sym){ (int)b, (u16)a, strdup(n), 0, 0 }; }
  fclose(f); if (nsyms) qsort(syms, nsyms, sizeof *syms, symcmp);
}
static int bankof(u16 a) { return a < 0x4000 ? 0 : a < 0x8000 ? rombank : a < 0xA000 ? vbk : a < 0xC000 ? srbank : a < 0xD000 ? 0 : a < 0xE000 ? svbk : 0; }
static Sym *symat(int b, u16 a) {
  int lo = 0, hi = nsyms; while (lo < hi) { int m = (lo + hi) / 2; if (syms[m].bank < b || (syms[m].bank == b && syms[m].addr <= a)) lo = m + 1; else hi = m; }
  return lo && syms[lo - 1].bank == b && (a < 0x8000 ? (syms[lo - 1].addr >= 0x4000) == (a >= 0x4000) : syms[lo - 1].addr >> 12 == a >> 12) ? &syms[lo - 1] : 0;
}
static const char *where(u16 a) {
  static char s[4][300]; static int k; char *o = s[k++ & 3]; int b = bankof(a); Sym *y = symat(b, a);
  if (y) snprintf(o, 300, "%02x:%04x %s+%d", b, a, y->name, a - y->addr); else snprintf(o, 300, "%02x:%04x", b, a);
  return o;
}
enum { W_VRAM, W_OAM, W_PAL, W_DMA, W_LCDOFF, W_SRAM, W_N };
static const char *wname[] = { "VRAM access in mode 3 (lost on hardware)", "OAM access in mode 2/3 or DMA (lost)", "palette data access in mode 3 (lost)",
  "CPU uses the bus of the running OAM DMA", "LCD switched off outside of VBlank", "cartridge RAM access but there is none or it is off" };
static u64 wcount[W_N];
static void warnk(int k, u16 a) { if (wcount[k]++ < 3) fprintf(stderr, "HW-WARNING %s: $%04X at pc %s, line %d, frame %llu\n", wname[k], a, where(PC), line, (unsigned long long)frame); }

static void remap(void) {
  memset(rp, 0, sizeof rp); memset(wp, 0, sizeof wp);
  u8 *r1 = rom + (rombank % nbank) * 0x4000;
  for (int i = 0; i < 64; i++) { rp[i] = rom + i * 256; rp[64 + i] = r1 + i * 256; }
  if (sron && srbanks) for (int i = 0; i < 32; i++) rp[0xA0 + i] = wp[0xA0 + i] = sram[srbank % srbanks] + i * 256;
  for (int i = 0; i < 16; i++) { rp[0xC0 + i] = wp[0xC0 + i] = wram[0] + i * 256; rp[0xD0 + i] = wp[0xD0 + i] = wram[svbk] + i * 256; }
  for (int i = 0; i < 30; i++) { rp[0xE0 + i] = rp[0xC0 + i]; wp[0xE0 + i] = wp[0xC0 + i]; }
  if (dma_on) {
    int ext = dma_page < 0x80 || (dma_page >= 0xA0 && dma_page < 0xC0), wr_ = dma_page >= 0xC0;
    if (ext) for (int i = 0; i < 0xC0; i++) { if (i >= 0x80 && i < 0xA0) continue; rp[i] = wp[i] = 0; }
    if (wr_) for (int i = 0xC0; i < 0xFE; i++) rp[i] = wp[i] = 0;
  }
}
static void resched(void) {
  u64 n = now(), d = ppu_next < frame_next ? ppu_next : frame_next, c = d <= n ? cyc + 1 : cyc + (d - n + ms - 1) / ms;
  if (tim_next < c) c = tim_next;
  if (reload_at < c) c = reload_at;
  if (ser_next < c) c = ser_next;
  if (dma_next < c) c = dma_next;
  if (limit < c) c = limit;
  cycnext = c;
}
/* timer */
static const int tper[4] = { 1024, 16, 64, 256 };
static void tim_sched(void) {
  if (!(tac & 4)) { tim_next = INF; return; }
  int p = tper[tac & 3]; u64 d = cyc * 4 - divb; tim_next = ((d / p + 256 - tima) * p + divb) / 4;
}
static void tim_sync(void) {
  u64 d = cyc * 4 - divb;
  if (tac & 4) { int p = tper[tac & 3]; u64 n = tima + (d / p - dlast / p); if (n > 255) { n = 0; reload_at = cyc + 1; } tima = n; }
  dlast = d;
}
static void tim_bump(void) { if (++tima == 0) reload_at = cyc + 1; }

/* picture */
static void stat_update(void) {
  int en = io[0x41], lyc = (io[0x44] == io[0x45]);
  int l = (io[0x40] & 128) && ((mode == 0 && (en & 8)) || (mode == 1 && (en & 16)) || (mode == 2 && (en & 32)) || (lyc && (en & 64)));
  if (l && !statline) IF |= 2;
  statline = l;
}
static int render(void) { /* one line with the registers as they are at the start of mode 3; returns extra dots */
  u8 lcdc = io[0x40]; int y = line, extra = io[0x43] & 7; u16 *o = fb[y]; u8 col[160], pri[160];
  u16 pal[32], opal[32]; for (int i = 0; i < 32; i++) { pal[i] = (bgpal[2 * i] | bgpal[2 * i + 1] << 8) & 0x7FFF; opal[i] = (obpal[2 * i] | obpal[2 * i + 1] << 8) & 0x7FFF; }
  int wx = io[0x4B] - 7, win = (lcdc & 32) && wintrig && wx < 160, used = 0;
  for (int x = 0; x < 160;) {
    int inw = win && x >= wx, mx, my, map;
    if (inw) { mx = x - wx; my = winline; map = (lcdc & 64) ? 0x1C00 : 0x1800; used = 1; } else { mx = (x + io[0x43]) & 255; my = (y + io[0x42]) & 255; map = (lcdc & 8) ? 0x1C00 : 0x1800; }
    int m = map + (my >> 3 & 31) * 32 + (mx >> 3 & 31), t = vram[0][m], at = vram[1][m], ry = my & 7; if (at & 64) ry = 7 - ry;
    int ad = (lcdc & 16) ? t * 16 : 0x1000 + (int8_t)t * 16; u8 *p = vram[at >> 3 & 1] + ad + ry * 2;
    int b = mx & 7;
    do { int s = (at & 32) ? b : 7 - b, c = (p[0] >> s & 1) | (p[1] >> s & 1) << 1; col[x] = c; pri[x] = at & 128; o[x] = pal[(at & 7) * 4 + c]; x++; b++; }
    while (b < 8 && x < 160 && !(win && !inw && x == wx));
  }
  if (used) { winline++; extra += 6; }
  if (lcdc & 2) {
    int h = (lcdc & 4) ? 16 : 8, n = 0, l[10];
    for (int i = 0; i < 40 && n < 10; i++) { int sy = oam[i * 4] - 16; if (y >= sy && y < sy + h) l[n++] = i; }
    extra += 6 * n; u8 taken[160] = { 0 };
    int ord = io[0x6C] & 1; /* 1 = DMG order by x */
    if (ord) for (int i = 1; i < n; i++) for (int j = i; j > 0 && oam[l[j] * 4 + 1] < oam[l[j - 1] * 4 + 1]; j--) { int q = l[j]; l[j] = l[j - 1]; l[j - 1] = q; }
    for (int k = 0; k < n; k++) {
      u8 *s = oam + l[k] * 4; int sx = s[1] - 8, ry = y - (s[0] - 16), t = s[2], at = s[3]; if (at & 64) ry = h - 1 - ry; if (h == 16) t &= 254;
      u8 *p = vram[at >> 3 & 1] + t * 16 + ry * 2;
      for (int i = 0; i < 8; i++) { int x = sx + i; if (x < 0 || x > 159 || taken[x]) continue; int sh = (at & 32) ? i : 7 - i, c = (p[0] >> sh & 1) | (p[1] >> sh & 1) << 1;
        if (!c) continue; taken[x] = 1; if ((lcdc & 1) && col[x] && ((at & 128) || pri[x])) continue; o[x] = opal[(at & 7) * 4 + c]; }
    }
  }
  return extra;
}
static void hdma_block(void) {
  for (int i = 0; i < 16; i++) { u16 s = hdma_src + i; u8 v = s < 0x8000 || (s >= 0xA000 && s < 0xE000) ? busr(s) : 0xFF; vram[vbk][(hdma_dst + i) & 0x1FFF] = v; }
  hdma_src += 16; hdma_dst += 16; stall += dbl ? 16 : 8;
}
static int ph, m3x;
static void ppu_event(void) {
  switch (ph) {
    case 0: /* start of a line */
      if (line < 144) { mode = 2; if (line == io[0x4A]) wintrig = 1; ph = 1; ppu_next += 80; }
      else {
        if (line == 144) { mode = 1; IF |= 1; if (lcd_skip) lcd_skip = 0; else memcpy(shown, fb, sizeof fb); }
        if (line == 153) { ph = 4; ppu_next += 4; } else { ph = 3; ppu_next += 456; }
      }
      io[0x44] = line; break;
    case 1: mode = 3; m3x = render(); ph = 2; ppu_next += 172 + m3x; break;
    case 2: mode = 0; ph = 3; ppu_next += 456 - 80 - 172 - m3x; if (hdma_on && !halted) { hdma_block(); if (--hdma_len < 0) { hdma_on = 0; hdma_len = 0x7F; } } break;
    case 3: line++; if (line == 154) { line = 0; winline = 0; wintrig = 0; } ph = 0; ppu_event(); return;
    case 4: io[0x44] = 0; ph = 3; ppu_next += 452; break;
  }
  stat_update();
}
static void lcd_ctl(u8 v) {
  u8 o = io[0x40]; io[0x40] = v;
  if ((v & 128) && !(o & 128)) { line = 0; winline = 0; wintrig = 0; mode = 0; io[0x44] = 0; ph = 1; ppu_next = now() + 80; lcd_skip = 1; if (io[0x4A] == 0) wintrig = 1; }
  else if (!(v & 128) && (o & 128)) {
    if (mode != 1) warnk(W_LCDOFF, 0xFF40);
    ppu_next = INF; line = 0; mode = 0; io[0x44] = 0; white();
  }
  stat_update();
}

/* serial */
static void ser_start(void) {
  u8 sc = io[2]; sb_out = io[1];
  if (!(sc & 128)) { ser_next = INF; return; }
  if (sc & 1) ser_next = cyc + ((sc & 2) ? 32 : 1024);
  else ser_next = serin_p < serin_n ? cyc + 1024 : INF; /* the other side gives the clock; there is one only while --serial-in has bytes */
}

/* PNG with stored deflate blocks */
static u32 crct[256];
static u32 crc(u32 c, const u8 *p, size_t n) { if (!crct[1]) for (u32 i = 0; i < 256; i++) { u32 x = i; for (int k = 0; k < 8; k++) x = x & 1 ? 0xEDB88320 ^ x >> 1 : x >> 1; crct[i] = x; } while (n--) c = crct[(c ^ *p++) & 255] ^ c >> 8; return c; }
static void be(u8 *p, u32 v) { p[0] = v >> 24; p[1] = v >> 16; p[2] = v >> 8; p[3] = v; }
static void chunk(FILE *f, const char *t, const u8 *d, u32 n) { u8 b[8]; be(b, n); memcpy(b + 4, t, 4); fwrite(b, 1, 8, f); fwrite(d, 1, n, f); u32 c = crc(~0u, b + 4, 4); c = ~crc(c, d, n); be(b, c); fwrite(b, 1, 4, f); }
static int scale = 1;
static void png(const char *fn) {
  FILE *f = fopen(fn, "wb"); if (!f) { perror(fn); return; }
  int W = 160 * scale, H = 144 * scale; size_t raw = (size_t)H * (1 + W * 3), n = 0; u8 *r = malloc(raw), *z = malloc(raw + raw / 65535 * 5 + 16);
  for (int y = 0; y < H; y++) { r[n++] = 0; for (int x = 0; x < W; x++) { int c = shown[y / scale][x / scale]; for (int k = 0; k < 3; k++) { int v = c >> 5 * k & 31; r[n++] = v << 3 | v >> 2; } } }
  size_t o = 0; z[o++] = 0x78; z[o++] = 1; u32 s1 = 1, s2 = 0;
  for (size_t i = 0; i < raw; i++) { s1 = (s1 + r[i]) % 65521; s2 = (s2 + s1) % 65521; }
  for (size_t i = 0; i < raw;) { u32 k = raw - i > 65535 ? 65535 : raw - i; z[o++] = i + k == raw; z[o++] = k; z[o++] = k >> 8; z[o++] = ~k; z[o++] = ~k >> 8; memcpy(z + o, r + i, k); o += k; i += k; }
  be(z + o, s2 << 16 | s1); o += 4;
  u8 h[13]; be(h, W); be(h + 4, H); h[8] = 8; h[9] = 2; h[10] = h[11] = h[12] = 0;
  fwrite("\x89PNG\r\n\x1a\n", 1, 8, f); chunk(f, "IHDR", h, 13); chunk(f, "IDAT", z, o); chunk(f, "IEND", h, 0); fclose(f); free(r); free(z);
}

typedef struct { u64 f; int b; int len; } Key; static Key *keys; static int nkeys;
typedef struct { u64 f; const char *fn; } Shot; static Shot shots[1024]; static int nshots; static const char *every_pre; static u64 every_n;
static void frame_event(void) {
  frame_next += 70224; frame++;
  for (int i = 0; i < nshots; i++) if (shots[i].f == frame) png(shots[i].fn);
  if (every_n && frame % every_n == 0) { char s[600]; snprintf(s, sizeof s, "%s%06llu.png", every_pre, (unsigned long long)frame); png(s); }
  if (nframes && frame >= nframes) { quit = 1; }
  u8 b = 0; for (int i = 0; i < nkeys; i++) if (frame >= keys[i].f && frame < keys[i].f + keys[i].len) b |= 1 << keys[i].b;
  u8 nw = b & ~btn; btn = b;
  if (((nw & 15) && !(io[0] & 16)) || ((nw & 0xF0) && !(io[0] & 32))) { IF |= 16; }
  if (nw) stopped = 0;
}
static void events(void) {
  for (int guard = 0; guard < 8; guard++) {
    u64 n = now(); int did = 0;
    if (cyc >= reload_at) { reload_at = INF; tima = tma; IF |= 4; tim_sched(); did = 1; }
    if (cyc >= tim_next) { tim_sync(); tim_sched(); did = 1; }
    if (cyc >= ser_next) { ser_next = INF; if (serout) fputc(sb_out, serout); ser_sent++; io[1] = serin_p < serin_n ? serin[serin_p++] : 0xFF; io[2] &= 127; IF |= 8; did = 1; }
    if (cyc >= dma_next) { dma_next = INF; dma_on = 0; remap(); did = 1; }
    if (n >= ppu_next) { ppu_event(); did = 1; }
    if (n >= frame_next) { frame_event(); did = 1; }
    if (cyc >= limit) { quit = 2; limit = INF; }
    if (!did) break;
  }
  resched();
}
static void do_stop(void) {
  if (io[0x4D] & 1) {
    u64 n = now(); io[0x4D] = 0; dbl ^= 1; cyc += 2050; nb0 = n + 2050 * (dbl ? 2 : 4); cb0 = cyc; ms = dbl ? 2 : 4; divb = cyc * 4; dlast = 0;
    tim_sched(); events();
  } else { stopped = 1; divb = cyc * 4; dlast = 0; }
}

static u8 slow_r(u16 a) {
  if (a < 0x8000 || (a >= 0xA000 && a < 0xFE00)) {
    if (dma_on) { warnk(W_DMA, a); return 0xFF; }
    warnk(W_SRAM, a); return 0xFF;
  }
  if (a < 0xA000) { if (mode == 3) { warnk(W_VRAM, a); return 0xFF; } if (dma_on && dma_page >= 0x80 && dma_page < 0xA0) { warnk(W_DMA, a); return 0xFF; } return vram[vbk][a & 0x1FFF]; }
  if (a < 0xFEA0) { if (mode >= 2 || dma_on) { warnk(W_OAM, a); return 0xFF; } return oam[a & 255]; }
  if (a < 0xFF00) return 0;
  if (a >= 0xFF80) return a == 0xFFFF ? IE : hram[a & 127];
  int r = a & 127;
  switch (r) {
    case 0x00: { u8 v = 15; if (!(io[0] & 16)) v &= ~(btn & 15); if (!(io[0] & 32)) v &= ~(btn >> 4); return 0xC0 | (io[0] & 0x30) | v; }
    case 0x01: return io[1]; case 0x02: return io[2] | 0x7C;
    case 0x04: return (cyc * 4 - divb) >> 8; case 0x05: tim_sync(); tim_sched(); resched(); return tima; case 0x06: return tma; case 0x07: return tac | 0xF8;
    case 0x0F: return IF | 0xE0;
    case 0x41: return 0x80 | (io[0x41] & 0x78) | ((io[0x40] & 128) && io[0x44] == io[0x45] ? 4 : 0) | mode;
    case 0x40: case 0x42: case 0x43: case 0x44: case 0x45: case 0x46: case 0x47: case 0x48: case 0x49: case 0x4A: case 0x4B: return io[r];
    case 0x4D: return dbl << 7 | 0x7E | (io[r] & 1); case 0x4F: return vbk | 0xFE;
    case 0x55: return hdma_on ? hdma_len & 127 : 0x80 | (hdma_len & 127);
    case 0x68: case 0x6A: return io[r] | 0x40;
    case 0x69: if (mode == 3) { warnk(W_PAL, a); return 0xFF; } return bgpal[io[0x68] & 63];
    case 0x6B: if (mode == 3) { warnk(W_PAL, a); return 0xFF; } return obpal[io[0x6A] & 63];
    case 0x6C: return io[r] | 0xFE; case 0x70: return io[0x70] | 0xF8; case 0x72: case 0x73: return io[r]; case 0x74: return io[r]; case 0x75: return io[r] | 0x8F;
    case 0x26: return io[r] | 0x70;
  }
  if (r >= 0x10 && r < 0x40) return io[r] | (r == 0x10 ? 0x80 : r == 0x11 || r == 0x16 ? 0x3F : 0);
  return 0xFF;
}
static void slow_w(u16 a, u8 v) {
  if (a < 0x8000) { /* MBC5; the write goes over the cartridge bus */
    if (a < 0x2000) sron = (v & 15) == 10; else if (a < 0x3000) rombank = (rombank & 256) | v; else if (a < 0x4000) rombank = (rombank & 255) | (v & 1) << 8;
    else if (a < 0x6000) srbank = v & 15;
    remap(); return;
  }
  if (a < 0xA000) { if (mode == 3) { warnk(W_VRAM, a); return; } vram[vbk][a & 0x1FFF] = v; return; }
  if (a < 0xFE00) { warnk(dma_on ? W_DMA : W_SRAM, a); return; }
  if (a < 0xFEA0) { if (mode >= 2 || dma_on) { warnk(W_OAM, a); return; } oam[a & 255] = v; return; }
  if (a < 0xFF00) return;
  if (a >= 0xFF80) { if (a == 0xFFFF) IE = v; else hram[a & 127] = v; return; }
  int r = a & 127;
  switch (r) {
    case 0x00: io[0] = v & 0x30; return;
    case 0x01: io[1] = v; return;
    case 0x02: io[2] = v & 0x83; ser_start(); resched(); return;
    case 0x04: case 0x07: { tim_sync(); u64 d = cyc * 4 - divb; int s0 = (tac & 4) && (d & (tper[tac & 3] / 2));
      if (r == 4) { divb = cyc * 4; dlast = 0; if (s0) tim_bump(); } else { tac = v & 7; int s1 = (tac & 4) && (d & (tper[tac & 3] / 2)); if (s0 && !s1) tim_bump(); }
      tim_sched(); resched(); return; }
    case 0x05: tim_sync(); tima = v; reload_at = INF; tim_sched(); resched(); return;
    case 0x06: tma = v; return;
    case 0x0F: IF = v & 31; return;
    case 0x40: lcd_ctl(v); resched(); return;
    case 0x41: io[r] = v & 0x78; stat_update(); return;
    case 0x44: return;
    case 0x45: io[r] = v; stat_update(); return;
    case 0x46: { io[r] = v; dma_on = 0; remap(); int p = v >= 0xE0 ? v - 0x20 : v;
      for (int i = 0; i < 160; i++) oam[i] = p >= 0x80 && p < 0xA0 ? vram[vbk][((p << 8) + i) & 0x1FFF] : rp[p] ? rp[p][i] : 0xFF;
      dma_page = p; dma_on = 1; dma_next = cyc + 161; remap(); resched(); return; }
    case 0x4D: io[r] = v & 1; return;
    case 0x4F: vbk = v & 1; return;
    case 0x51: hdma_src = (hdma_src & 0xFF) | v << 8; return; case 0x52: hdma_src = (hdma_src & 0xFF00) | (v & 0xF0); return;
    case 0x53: hdma_dst = (hdma_dst & 0xFF) | (v & 0x1F) << 8; return; case 0x54: hdma_dst = (hdma_dst & 0xFF00) | (v & 0xF0); return;
    case 0x55:
      if (hdma_on && !(v & 128)) { hdma_on = 0; return; }
      hdma_len = v & 127;
      if (v & 128) { hdma_on = 1; if (mode == 0) { hdma_block(); if (--hdma_len < 0) { hdma_on = 0; hdma_len = 0x7F; } } }
      else { if (mode == 3 || ((io[0x40] & 128) && mode != 1 && hdma_len > 3)) warnk(W_VRAM, a); for (int n = hdma_len + 1; n--;) hdma_block(); hdma_len = 0x7F; }
      return;
    case 0x68: case 0x6A: io[r] = v & 0xBF; return;
    case 0x69: case 0x6B: { u8 *s = &io[r - 1]; if (mode == 3) warnk(W_PAL, a); else (r == 0x69 ? bgpal : obpal)[*s & 63] = v; if (*s & 128) *s = 0x80 | ((*s + 1) & 63); return; }
    case 0x6C: io[r] = v & 1; return;
    case 0x70: io[0x70] = v & 7; svbk = (v & 7) ? v & 7 : 1; remap(); return;
  }
  io[r] = v;
}

/* ------------------------------------------------------------------ driver */
static u16 minsp = 0xFFFF; static int slow; static u64 trace_n; static u64 *prof; static u8 bpset[8192]; static int nwatch; static u16 trap = 0xFEED;
typedef struct { int bank; u16 addr; const char *name; u64 n, first, last; } Watch; static Watch watch[32];
static void hexregs(FILE *f) { fprintf(f, "A=%02X F=%c%c%c%c BC=%04X DE=%04X HL=%04X SP=%04X PC=%s", A, F & 128 ? 'Z' : '-', F & 64 ? 'N' : '-', F & 32 ? 'H' : '-', F & 16 ? 'C' : '-', R.bc, R.de, HL, SP, where(PC)); }
static void run(void) {
  while (!quit) {
    if (__builtin_expect(stall, 0)) { while (stall) { stall--; tick(); } }
    if (__builtin_expect(ei_wait, 0) && --ei_wait == 0) IME = 1;
    if (__builtin_expect(IE & IF & 31, 0)) { if (IME) { interrupt(); continue; } halted = 0; }
    if (__builtin_expect(halted | stopped, 0)) {
      if (cycnext >= INF / 2 || (!IE && halted && !nframes)) { fprintf(stderr, "HALT for ever at %s\n", where(PC)); quit = 4; return; }
      if (cycnext > cyc + 1) cyc = cycnext - 1;
      tick(); continue; }
    if (__builtin_expect(PC == trap, 0)) return;
    if (slow) {
      if (nwatch && (bpset[PC >> 3] >> (PC & 7) & 1)) for (int i = 0; i < nwatch; i++) if (watch[i].addr == PC && (watch[i].bank < 0 || watch[i].bank == bankof(PC))) { if (!watch[i].n++) watch[i].first = cyc; watch[i].last = cyc; }
      if (trace_n) { trace_n--; fprintf(stderr, "%10llu ", (unsigned long long)cyc); hexregs(stderr); fprintf(stderr, "  [%02X %02X %02X]\n", busr(PC), busr(PC + 1), busr(PC + 2)); }
      if (SP < minsp) minsp = SP;
      if (prof) { u32 o = PC < 0x4000 ? PC : PC < 0x8000 ? (rombank % nbank) * 0x4000 + PC - 0x4000 : nbank * 0x4000 + PC - 0x8000 + (PC >= 0xD000 && PC < 0xE000 ? 0x3000 + svbk * 0x1000 : 0); u64 c = cyc; exec1(); prof[o] += cyc - c; goto chk; }
    }
    exec1();
  chk:
    if (__builtin_expect(locked, 0)) { fprintf(stderr, "CPU LOCKED: illegal opcode $%02X at %s\n", busr(PC), where(PC)); quit = 5; }
  }
}
static u8 *slurp(const char *fn, size_t *n) {
  FILE *f = fopen(fn, "rb"); if (!f) { perror(fn); exit(2); } fseek(f, 0, 2); *n = ftell(f); rewind(f); u8 *p = malloc(*n + 1); if (fread(p, 1, *n, f) != *n) exit(2); fclose(f); return p; }
/* "D000", "$D000", "3/D000" (bank/address), "wName" or "wName+16" */
static void place(const char *s, int *bank, u16 *addr) {
  char t[300]; snprintf(t, sizeof t, "%s", s); *bank = -1; int plus = 0; char *q = strchr(t, '+'); if (q) { plus = strtol(q + 1, 0, 0); *q = 0; }
  for (int i = 0; i < nsyms; i++) if (!strcmp(syms[i].name, t)) { *bank = syms[i].bank; *addr = syms[i].addr + plus; return; }
  char *p = t, *sl = strchr(t, '/'); if (sl) { *bank = strtol(t, 0, 0); p = sl + 1; } if (*p == '$') p++; char *e; long v = strtol(p, &e, 16);
  if (*e || !*p) { fprintf(stderr, "unknown address or label '%s' (labels come from the .sym file next to the ROM or --sym)\n", s); exit(2); }
  *addr = v + plus;
}
static u8 *cell(int b, u16 a) {
  if (a >= 0x8000 && a < 0xA000) return &vram[b < 0 ? vbk : b & 1][a & 0x1FFF];
  if (a >= 0xA000 && a < 0xC000) return &sram[b < 0 ? srbank : b & 15][a & 0x1FFF];
  if (a >= 0xC000 && a < 0xD000) return &wram[0][a & 0xFFF];
  if (a >= 0xD000 && a < 0xE000) return &wram[b < 0 ? svbk : b ? b & 7 : 1][a & 0xFFF];
  if (a >= 0xFE00 && a < 0xFF00) return &oam[a & 255];
  if (a >= 0xFF80 && a < 0xFFFF) return &hram[a & 127];
  if (a < 0x4000) return rom + a;
  if (a < 0x8000) return rom + (b < 0 ? rombank : b) % nbank * 0x4000 + a - 0x4000;
  return sink;
}
static char *lastcolon(char *s) { char *p = strrchr(s, ':'); if (!p) { fprintf(stderr, "bad argument %s\n", s); exit(2); } *p = 0; return p + 1; }
static int profcmp(const void *a, const void *b) { const Sym *x = a, *y = b; return x->cyc < y->cyc ? 1 : x->cyc > y->cyc ? -1 : 0; }

static const char *help =
"gb rom.gbc [options]\n"
"  --frames N            run N frames (70224 dots each, 59.7 per second); default 60 without --call\n"
"  --keys F:BUTTON:N,... press BUTTON (A B START SELECT UP DOWN LEFT RIGHT) from frame F for N frames\n"
"  --png F:file.png      picture at frame F (or 'end'); --png-every N:prefix ; --scale N\n"
"  --serial-in file      bytes the other side of the link cable sends; --serial-out file = bytes we send\n"
"  --poke ADDR:file      write a file into memory before the start (also --pokeb ADDR:HEXBYTES)\n"
"  --peek ADDR:LEN:file  write memory to a file at the end ('-' = print hex)\n"
"  --call ADDR:BANK      run one subroutine until it returns and print its machine cycles; several calls run one after the other\n"
"                        ADDR can be a label: --call Sign   (bank from the .sym file)\n"
"  --reg a=1,hl=D000     registers for the first --call (hex)\n"
"  --watch LABEL         count how often this address runs, with first and last cycle\n"
"  --prof N              after the run: the N labels that cost the most cycles\n"
"  --cycles --trace N --sym file --limit CYCLES --ram zero|SEED --lcd (LCD on in --call) --single (--call in normal speed) --quiet\n"
"ADDR = hex, BANK/hex (3/D000) or label or label+N. RAM starts with pseudo-random bytes like on hardware; --ram zero for zeros.\n"
"exit code: 0 ok, 3 cycle limit, 4 HALT for ever, 5 illegal opcode, 2 bad arguments\n";

int main(int argc, char **argv) {
  if (argc < 2) { fputs(help, stdout); return 2; }
  const char *romfn = argv[1], *symfn = 0; char *calls[64], *pokes[64], *peeks[64], *regs = 0; int pokeb[64]; int nc = 0, np = 0, nk = 0, showcyc = 0, lcd = 0, profn = 0, quiet = 0, single = 0; long seed = 1; int zero = 0; const char *endpng[16]; int nend = 0; const char *watchs[32]; int nw = 0; u64 lim = 0; char *kstr = 0; const char *sinf = 0;
  for (int i = 2; i < argc; i++) {
    const char *o = argv[i];
#define ARG (i + 1 < argc ? argv[++i] : (fprintf(stderr, "%s needs a value\n", o), exit(2), (char *)0))
    if (!strcmp(o, "--frames")) nframes = strtoull(ARG, 0, 0);
    else if (!strcmp(o, "--keys")) kstr = strdup(ARG);
    else if (!strcmp(o, "--png")) { char *a = ARG, *p = strchr(a, ':'); if (!p) { fputs("--png F:file\n", stderr); return 2; } if (!strncmp(a, "end:", 4)) { if (nend < 16) endpng[nend++] = p + 1; } else if (nshots < 1024) shots[nshots++] = (Shot){ strtoull(a, 0, 0), p + 1 }; }
    else if (!strcmp(o, "--png-every")) { char *a = ARG, *p = strchr(a, ':'); if (!p) return 2; every_n = strtoull(a, 0, 0); every_pre = p + 1; }
    else if (!strcmp(o, "--scale")) { scale = atoi(ARG); if (scale < 1 || scale > 16) scale = 1; }
    else if (!strcmp(o, "--serial-in")) sinf = ARG;
    else if (!strcmp(o, "--serial-out")) { char *a = ARG; serout = fopen(a, "wb"); if (!serout) { perror(a); return 2; } }
    else if (!strcmp(o, "--poke") && np < 64) { pokeb[np] = 0; pokes[np++] = strdup(ARG); }
    else if (!strcmp(o, "--pokeb") && np < 64) { pokeb[np] = 1; pokes[np++] = strdup(ARG); }
    else if (!strcmp(o, "--peek") && nk < 64) peeks[nk++] = strdup(ARG);
    else if (!strcmp(o, "--call") && nc < 64) calls[nc++] = strdup(ARG);
    else if (!strcmp(o, "--reg")) regs = strdup(ARG);
    else if (!strcmp(o, "--watch") && nw < 32) watchs[nw++] = ARG;
    else if (!strcmp(o, "--prof")) profn = atoi(ARG);
    else if (!strcmp(o, "--trace")) { trace_n = strtoull(ARG, 0, 0); slow = 1; }
    else if (!strcmp(o, "--sym")) symfn = ARG;
    else if (!strcmp(o, "--limit")) lim = strtoull(ARG, 0, 0);
    else if (!strcmp(o, "--ram")) { char *a = ARG; if (!strcmp(a, "zero")) zero = 1; else seed = atol(a); }
    else if (!strcmp(o, "--lcd")) lcd = 1; else if (!strcmp(o, "--single")) single = 1; else if (!strcmp(o, "--cycles")) showcyc = 1; else if (!strcmp(o, "--quiet")) quiet = 1;
    else { fprintf(stderr, "unknown option %s\n%s", o, help); return 2; }
  }
  size_t n; u8 *raw = slurp(romfn, &n); nbank = 2; while (nbank * 0x4000 < n) nbank *= 2;
  rom = malloc(nbank * 0x4000); memset(rom, 0xFF, nbank * 0x4000); memcpy(rom, raw, n); free(raw);
  if (n < 0x150) { fputs("ROM too short\n", stderr); return 2; }
  { u8 x = 0; for (int i = 0x134; i < 0x14D; i++) x = x - rom[i] - 1; if (x != rom[0x14D]) fputs("HW-WARNING header checksum is wrong, hardware would not start this ROM\n", stderr); }
  if (rom[0x147] < 0x19 || rom[0x147] > 0x1E) fprintf(stderr, "HW-WARNING cartridge type $%02X is not MBC5, but MBC5 is emulated\n", rom[0x147]);
  if (!(rom[0x143] & 128)) fputs("HW-WARNING header does not ask for Game Boy Color mode, but it is emulated\n", stderr);
  { static const int k[] = { 0, 0, 1, 4, 16, 8 }; srbanks = rom[0x149] < 6 ? k[rom[0x149]] : 0; }
  if (symfn) loadsym(symfn); else { char s[1000]; snprintf(s, 990, "%s", romfn); char *d = strrchr(s, '.'); if (d && !strchr(d, '/')) *d = 0; strcat(s, ".sym"); loadsym(s); }
  if (!zero) { u64 s = (u64)seed * 0x9E3779B97F4A7C15ull + 1; u8 *b[] = { wram[0], vram[0], sram[0], hram, oam, obpal }; size_t z[] = { sizeof wram, sizeof vram, sizeof sram, sizeof hram, sizeof oam, 64 };
    for (int k = 0; k < 6; k++) for (size_t i = 0; i < z[k]; i++) { s ^= s << 13; s ^= s >> 7; s ^= s << 17; b[k][i] = s >> 32; } }
  memset(bgpal, 0xFF, 64); white();
  memset(vram, 0, sizeof vram);
  if (sinf) serin = slurp(sinf, &serin_n);
  if (kstr) for (char *t = strtok(kstr, ","); t; t = strtok(0, ",")) {
    static const char *nm[] = { "RIGHT", "LEFT", "UP", "DOWN", "A", "B", "SELECT", "START" }; char bn[16]; unsigned long long f; int len = 4;
    if (sscanf(t, "%llu:%15[A-Za-z]:%d", &f, bn, &len) < 2) { fprintf(stderr, "bad key %s\n", t); return 2; }
    int b = -1; for (int i = 0; i < 8; i++) if (!strcasecmp(bn, nm[i])) b = i;
    if (b < 0) { fprintf(stderr, "bad button %s\n", bn); return 2; }
    keys = realloc(keys, (nkeys + 1) * sizeof *keys); keys[nkeys++] = (Key){ f, b, len }; }
  io[0] = 0x30; io[0x40] = 0x91; io[0x47] = 0xFC; io[2] = 0; io[0x26] = 0x81; io[0x6C] = 0;
  remap();
  for (int i = 0; i < nw; i++) { int b; u16 a; place(watchs[i], &b, &a); watch[nwatch++] = (Watch){ a < 0x4000 || a >= 0x8000 ? (a >= 0xD000 && a < 0xE000 ? b : 0) : b, a, watchs[i], 0, 0, 0 }; bpset[a >> 3] |= 1 << (a & 7); slow = 1; }
  if (profn) { prof = calloc(nbank * 0x4000 + 0x10000, 8); slow = 1; }
  for (int i = 0; i < np; i++) {
    char *v = lastcolon(pokes[i]); int b; u16 a; place(pokes[i], &b, &a); size_t m; u8 *d;
    if (pokeb[i]) { m = strlen(v) / 2; d = malloc(m + 1); for (size_t j = 0; j < m; j++) { unsigned x; if (sscanf(v + 2 * j, "%2x", &x) != 1) { fputs("bad hex\n", stderr); return 2; } d[j] = x; } } else d = slurp(v, &m);
    if (a >= 0xD000 && a < 0xE000 && b < 0) b = 1;
    for (size_t j = 0; j < m; j++) { u32 q = a + j; if (q > 0xFFFF || (a < 0xE000 && q >= 0xE000)) { fprintf(stderr, "--poke %s: file of %zu bytes does not fit\n", pokes[i], m); return 2; } *cell(b, q) = d[j]; }
    free(d);
  }
  int rc = 0;
  if (nc) {
    IE = IF = 0; IME = 0; io[0x40] = lcd ? 0x91 : 0x11; dbl = !single; ms = dbl ? 2 : 4; if (lcd) { ppu_next = 0; ph = 0; line = 0; } frame_next = 70224; slow = 1;
    if (!lim) lim = 10000000000ull;
    for (int i = 0; i < nc && !quit; i++) {
      char *c = calls[i], *p = strrchr(c, ':'); int b = -1, bk; u16 a; if (p) { *p = 0; b = strtol(p + 1, 0, 0); } place(c, &bk, &a); if (b < 0) b = bk; if (a < 0x4000) b = b < 0 ? 1 : b ? b : 1;
      if (a >= 0x4000 && a < 0x8000 && b < 0) { fprintf(stderr, "--call %s needs a bank\n", c); return 2; }
      if (a < 0x8000) { rombank = b; remap(); if ((u32)b >= nbank) { fprintf(stderr, "bank %d is not in the ROM (%u banks)\n", b, nbank); return 2; } }
      if (i == 0 && regs) for (char *t = strtok(regs, ","); t; t = strtok(0, ",")) { char *e = strchr(t, '='); if (!e) return 2; *e = 0; unsigned v = strtoul(e + 1 + (e[1] == '$'), 0, 16);
        struct { const char *n; void *p; int w; } T[] = { { "a", &A, 1 }, { "f", &F, 1 }, { "b", &R.b, 1 }, { "c", &R.c, 1 }, { "d", &R.d, 1 }, { "e", &R.e, 1 }, { "h", &R.h, 1 }, { "l", &R.l, 1 }, { "bc", &R.bc, 2 }, { "de", &R.de, 2 }, { "hl", &R.hl, 2 }, { "af", &R.af, 2 } }; int ok = 0;
        for (unsigned k = 0; k < 12; k++) if (!strcasecmp(T[k].n, t)) { if (T[k].w == 1) *(u8 *)T[k].p = v; else *(u16 *)T[k].p = v; ok = 1; } if (!ok) { fprintf(stderr, "bad register %s\n", t); return 2; } F &= 0xF0; }
      SP = 0xFFFE; SP -= 2; hram[0x7D] = trap >> 8; hram[0x7C] = trap & 255; minsp = 0xFFFE; PC = a; int sv = svbk; u64 c0 = cyc; if (lim) limit = cyc + lim; resched();
      run(); u64 used = cyc - c0;
      if (quit == 0 && SP != 0xFFFE) { fprintf(stderr, "WARNING: returned with SP=$%04X instead of $FFFE\n", SP); }
      if (quit) { fprintf(stderr, "--call %s did NOT return (%s) after %llu cycles: ", c, quit == 1 ? "frame limit" : quit == 2 ? "cycle limit" : quit == 4 ? "HALT" : "locked", (unsigned long long)used); hexregs(stderr); fputc('\n', stderr); rc = quit == 1 || quit == 2 ? 3 : quit; }
      else if (!quiet) { printf("call %s (%02x:%04x): %llu machine cycles, %.4f s at double speed, stack used %d bytes%s\n", c, a < 0x4000 ? 0 : b, a, (unsigned long long)used, used / 2097152.0, 0xFFFE - 2 - minsp, svbk != sv ? ", SVBK CHANGED" : ""); printf("  "); hexregs(stdout); printf("\n"); }
    }
  } else {
    if (!nframes) nframes = 60; if (lim) limit = lim;
    A = 0x11; F = 0x80; R.bc = 0; R.de = 0xFF56; HL = 0x000D; SP = 0xFFFE; PC = 0x100; line = 144; ph = 3; mode = 1; io[0x44] = 144; ppu_next = 400; divb = (u64)0 - 0x1EA0; dlast = 0x1EA0; io[0x45] = 0; IF = 1; lcd_skip = 0; resched();
    run(); if (quit > 1) rc = quit == 2 ? 3 : quit;
  }
  if (nend) for (int i = 0; i < nend; i++) png(endpng[i]);
  for (int i = 0; i < nk; i++) {
    char *fn = lastcolon(peeks[i]), *ls = lastcolon(peeks[i]); long len = strtol(ls, 0, 0); int b; u16 a; place(peeks[i], &b, &a); if (a >= 0xD000 && a < 0xE000 && b < 0) b = 1;
    if (len < 0 || a + len > 0x10000) { fprintf(stderr, "--peek %s: bad length\n", peeks[i]); return 2; }
    if (!strcmp(fn, "-")) { printf("%s:", peeks[i]); for (long j = 0; j < len; j++) printf("%s%02x", j % 32 ? "" : "\n  ", *cell(b, a + j)); printf("\n"); }
    else { FILE *f = fopen(fn, "wb"); if (!f) { perror(fn); return 2; } for (long j = 0; j < len; j++) fputc(*cell(b, a + j), f); fclose(f); }
  }
  for (int i = 0; i < nwatch; i++) printf("watch %s: %llu times, first at cycle %llu, last at %llu\n", watch[i].name, (unsigned long long)watch[i].n, (unsigned long long)watch[i].first, (unsigned long long)watch[i].last);
  if (showcyc || (!nc && !quiet)) { printf("total %llu machine cycles, %llu frames, %s speed, ", (unsigned long long)cyc, (unsigned long long)frame, dbl ? "double" : "normal"); hexregs(stdout); if (ser_sent) printf(", serial bytes %llu", (unsigned long long)ser_sent); printf("\n"); }
  if (prof) {
    u64 tot = 0, other = 0; for (u32 b = 0; b < nbank; b++) for (int o = 0; o < 0x4000; o++) { u64 c = prof[b * 0x4000 + o]; if (!c) continue; tot += c; Sym *y = symat(b, b ? 0x4000 + o : o); if (y) y->cyc += c; else other += c; }
    u64 ram = 0; for (int o = 0; o < 0x10000; o++) { u64 c = prof[nbank * 0x4000 + o]; if (!c) continue; int wb = o >= 0x8000 ? (o - 0x8000) >> 12 : 0; u16 a = wb ? 0xD000 + (o & 0xFFF) : 0x8000 + o; Sym *y = symat(wb, a); tot += c; if (y) y->cyc += c; else ram += c; }
    qsort(syms, nsyms, sizeof *syms, profcmp); printf("cycles by label (own code only):\n");
    for (int i = 0; i < profn && i < nsyms && syms[i].cyc; i++) printf("  %5.1f%% %12llu  %02x:%04x %s\n", 100.0 * syms[i].cyc / tot, (unsigned long long)syms[i].cyc, syms[i].bank, syms[i].addr, syms[i].name);
    if (other + ram) printf("  without label: ROM %llu, RAM %llu\n", (unsigned long long)other, (unsigned long long)ram); }
  for (int i = 0; i < W_N; i++) if (wcount[i]) fprintf(stderr, "HW-WARNING total: %llu x %s\n", (unsigned long long)wcount[i], wname[i]);
  if (serout) fclose(serout);
  return rc;
}
#endif
