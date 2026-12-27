/* One picture = one call of the program. The whole game lives in the data of account 0, the level data in accounts 1, 2, ... (read only). */
#ifndef ABI_H
#define ABI_H
typedef unsigned char u8; typedef unsigned short u16; typedef unsigned int u32; typedef int i32; typedef long long i64; typedef unsigned long long u64;
#define INPUT 0x400000000ULL
#define RAM   0x400000060ULL              /* data of account 0; map.ld puts all changeable variables here */
struct header { u32 magic, pictures, screen, palette, sounds, sound_count, status, message, spare[8]; };  /* the first 64 bytes of account 0 */
/* magic 0x31475352 "RSG1"; pictures: calls so far; screen: 320x200 bytes; palette: 256x3 bytes RGB; sounds: ring of 64 struct sound, sound_count: how
   many so far; status 0 runs, 1 the game ended, 2 error with a text at message. screen, palette, sounds, message: offsets from RAM. */
struct sound { u16 lump; u8 volume, side; };                                  /* lump number in the level data, volume 0..127, side 0 left .. 255 right */
struct piece { const u8 *data; u64 len; };
/* Solana's own layout of the input: count, then per account 8 flag bytes, key 32, owner 32, lamports 8, length 8, data, 10240 spare, padding to 8, rent 8; then length and bytes of the instruction. */
static inline const u8 *walk(struct piece *acc, int max, int *n) {
    const u8 *p = (const u8 *)INPUT; u64 c = *(const u64 *)p; p += 8;
    for (u64 i = 0; i < c; i++) { u64 len = *(const u64 *)(p + 80); if ((int)i < max) { acc[i].data = p + 88; acc[i].len = len; } p += 88 + len + 10240; p = (const u8 *)(((u64)p + 7) & ~7ULL); p += 8; }
    *n = (int)c; return p;                                                     /* u64 length, then u32 tic, u32 keys, then keys pairs (u8 down, u8 key) */
}
#endif
