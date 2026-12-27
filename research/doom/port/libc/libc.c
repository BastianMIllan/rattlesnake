/* The small C library of the DOOM cart. Written for this port. */
#include "libc.h"
#include "../abi.h"
typedef uint64_t __attribute__((may_alias)) w64;
void *memcpy(void *d, const void *s, size_t n) {
    u8 *a = d; const u8 *b = s;
    while (n >= 32) { u64 x = ((w64 *)b)[0], y = ((w64 *)b)[1]; ((w64 *)a)[0] = x; ((w64 *)a)[1] = y; x = ((w64 *)b)[2]; y = ((w64 *)b)[3]; ((w64 *)a)[2] = x; ((w64 *)a)[3] = y; a += 32; b += 32; n -= 32; }
    while (n >= 8) { *(w64 *)a = *(w64 *)b; a += 8; b += 8; n -= 8; }
    while (n) { *a++ = *b++; n--; } return d;
}
void *memmove(void *d, const void *s, size_t n) {
    u8 *a = d; const u8 *b = s; if (a <= b || a >= b + n) return memcpy(d, s, n);
    a += n; b += n; while (n >= 8) { a -= 8; b -= 8; n -= 8; *(w64 *)a = *(w64 *)b; } while (n) { *--a = *--b; n--; } return d;
}
void *memset(void *d, int c, size_t n) {
    u8 *a = d; u64 v = (c & 255) * 0x0101010101010101ULL;
    while (n >= 32) { ((w64 *)a)[0] = v; ((w64 *)a)[1] = v; ((w64 *)a)[2] = v; ((w64 *)a)[3] = v; a += 32; n -= 32; }
    while (n >= 8) { *(w64 *)a = v; a += 8; n -= 8; } while (n) { *a++ = (u8)c; n--; } return d;
}
int memcmp(const void *x, const void *y, size_t n) { const u8 *a = x, *b = y; for (; n; n--, a++, b++) if (*a != *b) return *a - *b; return 0; }
size_t strlen(const char *s) { const char *p = s; while (*p) p++; return p - s; }
int strncmp(const char *a, const char *b, size_t n) { for (; n; n--, a++, b++) { if (*a != *b) return (u8)*a - (u8)*b; if (!*a) return 0; } return 0; }
int strcmp(const char *a, const char *b) { return strncmp(a, b, ~0ULL); }
int strncasecmp(const char *a, const char *b, size_t n) { for (; n; n--, a++, b++) { u64 x = (u8)*a, y = (u8)*b; if (x != y && (x = tolower(x)) != (y = tolower(y))) return (int)x - (int)y; if (!x) return 0; } return 0; }
int strcasecmp(const char *a, const char *b) { return strncasecmp(a, b, ~0ULL); }
char *strcpy(char *d, const char *s) { char *r = d; while ((*d++ = *s++)) ; return r; }
char *strncpy(char *d, const char *s, size_t n) { char *r = d; while (n && *s) { *d++ = *s++; n--; } while (n) { *d++ = 0; n--; } return r; }
char *strcat(char *d, const char *s) { strcpy(d + strlen(d), s); return d; }
char *strchr(const char *s, int c) { for (;; s++) { if (*s == (char)c) return (char *)s; if (!*s) return 0; } }
char *strrchr(const char *s, int c) { const char *r = 0; for (;; s++) { if (*s == (char)c) r = s; if (!*s) return (char *)r; } }
char *strstr(const char *s, const char *f) { size_t n = strlen(f); for (;; s++) { if (!strncmp(s, f, n)) return (char *)s; if (!*s) return 0; } }
char *strdup(const char *s) { size_t n = strlen(s) + 1; char *r = malloc(n); if (r) memcpy(r, s, n); return r; }
int atoi(const char *s) { i64 v = 0; int m = 0; while (isspace(*s)) s++; if (*s == '-' || *s == '+') m = *s++ == '-'; while (isdigit(*s)) v = v * 10 + (*s++ - '0'); return (int)(m ? -v : v); }
i64 __divdi3(i64 a, i64 b) { u64 x = a < 0 ? -(u64)a : a, y = b < 0 ? -(u64)b : b, q = x / y; return (a ^ b) < 0 ? -(i64)q : (i64)q; }
i64 __moddi3(i64 a, i64 b) { u64 x = a < 0 ? -(u64)a : a, y = b < 0 ? -(u64)b : b, r = x % y; return a < 0 ? -(i64)r : (i64)r; }
char *getenv(const char *n) { return 0; }
int errno; int mkdir(const char *n, int m) { return 0; }
/* malloc: a list of blocks in a fixed arena; the game asks for little (the lump table, names, atexit entries). */
struct block { u64 size, used; }; static u8 arena[384 * 1024] __attribute__((aligned(16))); static u8 ready;
#define NEXT(b) ((struct block *)((u8 *)(b) + 16 + (b)->size))
#define END ((struct block *)(arena + sizeof arena))
void *malloc(size_t n) {
    n = (n + 15) & ~15ULL; if (!ready) { ready = 1; ((struct block *)arena)->size = sizeof arena - 16; }
    for (struct block *b = (struct block *)arena; b < END; b = NEXT(b)) {
        if (b->used) continue; while (NEXT(b) < END && !NEXT(b)->used) b->size += 16 + NEXT(b)->size;
        if (b->size < n) continue; if (b->size >= n + 32) { struct block *r = (struct block *)((u8 *)b + 16 + n); r->size = b->size - n - 16; r->used = 0; b->size = n; } b->used = 1; return b + 1; }
    return 0;
}
void free(void *p) { if (p) ((struct block *)p)[-1].used = 0; }
void *calloc(size_t a, size_t b) { void *p = malloc(a * b); if (p) memset(p, 0, a * b); return p; }
void *realloc(void *p, size_t n) { void *q = malloc(n); if (p && q) { u64 o = ((struct block *)p)[-1].size; memcpy(q, p, o < n ? o : n); free(p); } return q; }
/* printf family: flags 0 and -, width, precision, d i u x X c s p %, sizes l h z. */
int fmt(char *out, size_t max, const char *f, const uint64_t *w) {
    size_t n = 0; w++;
#define PUT(ch) do { if (n + 1 < max) out[n] = (ch); n++; } while (0)
    for (; *f; f++) {
        if (*f != '%') { PUT(*f); continue; }
        int left = 0, zero = 0, wide = 0, prec = -1, lng = 0; char b[24]; const char *s = b; int len = 0; f++;
        for (;; f++) { if (*f == '-') left = 1; else if (*f == '0') zero = 1; else break; }
        while (isdigit(*f)) wide = wide * 10 + *f++ - '0'; if (*f == '.') { prec = 0; f++; while (isdigit(*f)) prec = prec * 10 + *f++ - '0'; }
        while (*f == 'l' || *f == 'z' || *f == 'h') { if (*f != 'h') lng = 1; f++; }
        if (*f == '%') { PUT('%'); continue; } if (!*f) break; u64 v = *w++;
        if (*f == 'c') { b[0] = (char)v; len = 1; } else if (*f == 's') { s = v ? (const char *)v : "(null)"; while (s[len] && len != prec) len++; }
        else { u64 base = *f == 'x' || *f == 'X' || *f == 'p' ? 16 : *f == 'o' ? 8 : 10; int neg = 0; if (!lng && *f != 'p') v = *f == 'd' || *f == 'i' ? (u64)(i64)(int)v : (u32)v;
            if ((*f == 'd' || *f == 'i') && (i64)v < 0) { neg = 1; v = -v; } char *e = b + 24; do { *--e = (*f == 'X' ? "0123456789ABCDEF" : "0123456789abcdef")[v % base]; v /= base; } while (v);
            len = b + 24 - e; while (len < prec && len < 22) { *--e = '0'; len++; } if (zero && !left && prec < 0) while (len + neg < wide && len < 22) { *--e = '0'; len++; } if (neg) { *--e = '-'; len++; } s = e; }
        if (!left) for (int i = len; i < wide; i++) PUT(' '); for (int i = 0; i < len; i++) PUT(s[i]); if (left) for (int i = len; i < wide; i++) PUT(' ');
    }
    if (max) out[n < max ? n : max - 1] = 0; return (int)n;
}
/* Files. The level data is read out of the accounts, over the borders between the pieces; wad_at gives a direct pointer when a lump lies in one piece. */
#define SAVES 8
#define CHUNK 32768
struct file { char name[64]; u64 size, at; u8 there, *data[32]; }; static struct file files[SAVES], wad; static struct piece pieces[8]; static int npieces;
void *Z_Malloc(int, int, void *);                                              /* small files live in the zone memory of the game, in blocks of 32 KB */
static u64 copy(struct file *f, u8 *p, u64 n, int write) {
    u64 done = 0; while (done < n) { u64 c = f->at / CHUNK, o = f->at % CHUNK, k = CHUNK - o < n - done ? CHUNK - o : n - done; if (c >= 32) break;
        if (!f->data[c]) f->data[c] = Z_Malloc(CHUNK, 1, 0); if (write) memcpy(f->data[c] + o, p + done, k); else memcpy(p + done, f->data[c] + o, k); done += k; f->at += k; } return done;
}
FILE *stderr, *stdout;
void wad_open(void) { struct piece p[8]; int n; walk(p, 8, &n); npieces = n < 8 ? n : 8; wad.size = 0; for (int i = 1; i < npieces; i++) { pieces[i] = p[i]; wad.size += p[i].len; } }
const u8 *wad_at(u64 at, u64 n) { for (int i = 1; i < npieces; i++) { if (at < pieces[i].len) return at + n <= pieces[i].len ? pieces[i].data + at : 0; at -= pieces[i].len; } return 0; }
size_t wad_read(u64 at, void *to, u64 n) {
    u8 *d = to; u64 done = 0; for (int i = 1; i < npieces && done < n; i++) { u64 l = pieces[i].len; if (at >= l) { at -= l; continue; } u64 k = l - at < n - done ? l - at : n - done; memcpy(d + done, pieces[i].data + at, k); done += k; at = 0; } return done;
}
static struct file *find(const char *n) { for (int i = 0; i < SAVES; i++) if (files[i].there && !strcmp(files[i].name, n)) return &files[i]; return 0; }
FILE *fopen(const char *n, const char *mode) {
    size_t l = strlen(n); if (mode[0] == 'r' && l >= 13 && !strcmp(n + l - 13, "freedoom1.wad")) { wad.at = 0; return &wad; }
    if (l >= 64) return 0; struct file *f = find(n); if (mode[0] == 'r') { if (f) f->at = 0; return f; }
    if (!f) for (int i = 0; i < SAVES; i++) if (!files[i].there) { f = &files[i]; break; }
    if (!f) return 0; strcpy(f->name, n); f->there = 1; f->size = f->at = 0; return f;
}
int fclose(FILE *f) { return 0; }
size_t fread(void *p, size_t a, size_t b, FILE *f) { u64 n = a * b; if (f == &wad) { n = wad_read(f->at, p, n); f->at += n; return n / a; } if (f->at + n > f->size) n = f->size - f->at; return copy(f, p, n, 0) / a; }
size_t fwrite(const void *p, size_t a, size_t b, FILE *f) { u64 n = a * b; if (!f || f == &wad) return 0; n = copy(f, (u8 *)p, n, 1); if (f->at > f->size) f->size = f->at; return n / a; }
int fseek(FILE *f, long o, int w) { f->at = w == SEEK_SET ? (u64)o : w == SEEK_CUR ? f->at + o : f->size + o; return 0; }
long ftell(FILE *f) { return (long)f->at; }
int feof(FILE *f) { return f->at >= f->size; }
int remove(const char *n) { struct file *f = find(n); if (!f) return -1; f->there = 0; return 0; }
int rename(const char *a, const char *b) { struct file *f = find(a); if (!f || strlen(b) >= 64) return -1; strcpy(f->name, b); return 0; }
