/* The unchanged doomgeneric on this PC, without a screen: prints "gametic hash" after every picture, to compare with the cart. native WAD PICTURES KEYS [doom arguments]; KEYS: "gametic down key" */
#include <stdio.h>
#include <stdlib.h>
#include <stdint.h>
#include <string.h>
#include "doomgeneric.h"
#include "doomstat.h"
struct color { uint32_t b:8, g:8, r:8, a:8; }; extern struct color colors[256]; extern unsigned char *I_VideoBuffer; extern int joybspeed; void doomgeneric_Tick();
static uint32_t ms; static struct { int t, d, k, done; } key[4000]; static int nkeys, live;
void DG_Init(void) {} void DG_SetWindowTitle(const char *t) {} void DG_SleepMs(uint32_t n) { ms += n; } uint32_t DG_GetTicksMs(void) { return ms; }
void DG_DrawFrame(void) { uint64_t h = 0xcbf29ce484222325ull; for (int i = 0; i < 64000; i++) h = (h ^ I_VideoBuffer[i]) * 0x100000001b3ull; for (int i = 0; i < 256; i++) { h = (h ^ colors[i].r) * 0x100000001b3ull; h = (h ^ colors[i].g) * 0x100000001b3ull; h = (h ^ colors[i].b) * 0x100000001b3ull; } { char *d = getenv("DUMP"); if (live && d) for (; d; d = strchr(d, 44) ? strchr(d, 44) + 1 : 0) if (atoi(d) == gametic) { char o[40]; sprintf(o, "n%05d.ppm", gametic); FILE *f = fopen(o, "wb"); fprintf(f, "P6 320 200 255\n"); for (int i = 0; i < 64000; i++) { struct color c = colors[I_VideoBuffer[i]]; fputc(c.r, f); fputc(c.g, f); fputc(c.b, f); } fclose(f); } }
    if (live) fprintf(stderr, "@%d %016llx\n", gametic, (unsigned long long)h); }
int DG_GetKey(int *down, unsigned char *k) { for (int i = 0; i < nkeys; i++) if (!key[i].done && key[i].t <= gametic) { key[i].done = 1; *down = key[i].d; *k = key[i].k; return 1; } return 0; }
static char seen[1 << 20]; static int cells, doors;
static void score(void) { if (gamestate != GS_LEVEL || demoplayback || !players[0].mo) return; int x = (players[0].mo->x >> 16) + 32768 >> 6, y = (players[0].mo->y >> 16) + 32768 >> 6; char *p = &seen[(y & 1023) << 10 | (x & 1023)]; if (!*p) { *p = 1; cells++; } }
int main(int c, char **v) {
    char *a[40] = {"doom", "-iwad", v[1]}; int n = 3; for (int i = 4; i < c; i++) a[n++] = v[i]; FILE *f = fopen(v[3], "r"); if (f) while (fscanf(f, "%d %d %x", &key[nkeys].t, &key[nkeys].d, &key[nkeys].k) == 3) nkeys++;
    joybspeed = 29; ms = 1000; doomgeneric_Create(n, a); live = 1; long base = (ms - 1000) * 35 / 1000 + 2; ms = 1000 + (base * 1000 + 34) / 35; doomgeneric_Tick(); doomgeneric_Tick();
    for (int i = 1; i < atoi(v[2]); i++) { ms = 1000 + ((base + i) * 1000 + 34) / 35; doomgeneric_Tick(); score(); }
    if (getenv("SCORE")) printf("score %d kills %d items %d secrets %d health %d cells %d map %d dead %d\n", players[0].killcount * 300 + players[0].itemcount * 25 + players[0].secretcount * 200 + cells * 12 + players[0].health * 3 + doors * 60 + (gamemap - 1) * 3000 - (players[0].health <= 0) * 5000, players[0].killcount, players[0].itemcount, players[0].secretcount, players[0].health, cells, gamemap, players[0].health <= 0);
    return 0;
}
#ifdef MAPPED   /* the same engine, but the level file lies in memory as a whole, as the engine's own -mmap option does it: what it reads behind the end of a lump is then the next lump, as in the cart */
#include "doomtype.h"
#include "w_file.h"
extern wad_file_class_t stdc_wad_file; static wad_file_t w;
static wad_file_t *op(char *p) { FILE *f = fopen(p, "rb"); if (!f) return 0; fseek(f, 0, 2); w.length = ftell(f); rewind(f); w.mapped = malloc(w.length); fread(w.mapped, 1, w.length, f); fclose(f); w.file_class = &stdc_wad_file; return &w; }
static void cl(wad_file_t *x) {} static size_t rd(wad_file_t *x, unsigned o, void *b, size_t n) { memcpy(b, w.mapped + o, n); return n; } wad_file_class_t stdc_wad_file = {op, cl, rd};
#endif
