/* DOOM as a Solana program: everything between the game and the VM. One call = one picture = one doomgeneric_Tick().
   Copyright: this file belongs to the port of DOOM (GPL-2.0-or-later, like the engine). */
#include "abi.h"
#include "libc/libc.h"
#include "doom/doomtype.h"
#include "doom/doomstat.h"
#include "doom/doomkeys.h"
#include "doom/d_event.h"
#include "doom/d_loop.h"
#include "doom/i_sound.h"
#include "doom/i_system.h"
#include "doom/i_timer.h"
#include "doom/i_video.h"
#include "doom/m_argv.h"
#include "doom/m_controls.h"
#include "doom/tables.h"
#include "doom/w_file.h"
#include "doom/w_wad.h"
#include "doom/z_zone.h"

__attribute__((section(".header"), used)) struct header head = {0x31475352};
static byte picture[SCREENWIDTH * SCREENHEIGHT] __attribute__((aligned(8)));
static u8 colors[768]; static struct sound ring[64]; static char text[256]; static u8 awake;
byte *I_VideoBuffer = picture;
static u32 at(const void *p) { return (u32)((u64)p - RAM); }

/* ---- Time: only the tic number of the instruction. Waiting loops move the clock forward themselves. ---- */
static int clock_tics, slept, last_tic; int tics_passed;
int I_GetTime(void) { return clock_tics; }
int I_GetTimeMS(void) { return (int)(((u64)clock_tics * 1000 + 34) / 35); }
void I_Sleep(int ms) { slept += ms; while (slept >= 28) { slept -= 28; clock_tics++; } }
void I_WaitVBL(int count) { }
void I_InitTimer(void) { }

/* ---- Keys ---- */
static u8 queue[128][2]; static u32 q_in, q_out; static int shift;
static int typed(int k) { static const char from[] = "1234567890-=[];'`,./\\", to[] = "!@#$%^&*()_+{}:\"~<>?|"; if (!shift) return k; if (k >= 'a' && k <= 'z') return k - 32; for (int i = 0; from[i]; i++) if (from[i] == k) return to[i]; return k; }
void I_StartTic(void) {
    while (q_out != q_in) { u8 *k = queue[q_out++ & 127]; event_t e = {0}; if (k[1] == KEY_RSHIFT) shift = k[0]; e.type = k[0] ? ev_keydown : ev_keyup; e.data1 = k[1]; e.data2 = k[0] ? typed(k[1]) : 0; if (k[1]) D_PostEvent(&e); }
}
void I_StartFrame(void) { }
void I_InitInput(void) { }

/* ---- Picture ---- */
boolean screenvisible, screensaver_mode; int usegamma, usemouse; int mouse_threshold = 10; int vanilla_keyboard_mapping = 1;
void I_InitGraphics(void) { screenvisible = true; }
void I_ShutdownGraphics(void) { }
void I_UpdateNoBlit(void) { }
void I_FinishUpdate(void) { }                                                  /* the page reads the 320x200 bytes and the palette right out of the account */
void I_ReadScreen(byte *to) { memcpy(to, I_VideoBuffer, SCREENWIDTH * SCREENHEIGHT); }
void I_SetPalette(byte *p) { const byte *g = gammatable[usegamma]; for (int i = 0; i < 768; i++) colors[i] = g[p[i]]; }
int I_GetPaletteIndex(int r, int g, int b) {
    int best = 0, least = INT_MAX; for (int i = 0; i < 256; i++) { int x = r - colors[i * 3], y = g - colors[i * 3 + 1], z = b - colors[i * 3 + 2], d = x * x + y * y + z * z; if (d < least) { least = d; best = i; } } return best;
}
void I_SetWindowTitle(char *t) { } void I_GraphicsCheckCommandLine(void) { } void I_SetGrabMouseCallback(grabmouse_callback_t f) { } void I_EnableLoadingDisk(void) { }
void I_BindVideoVariables(void) { } void I_DisplayFPSDots(boolean on) { } void I_CheckIsScreensaver(void) { } void I_BeginRead(void) { } void I_EndRead(void) { } void I_Endoom(byte *d) { }
void I_InitJoystick(void) { } void I_BindJoystickVariables(void) { }

/* ---- Sound: every sound that starts goes into the ring; the page plays it. ---- */
int snd_sfxdevice = SNDDEVICE_SB, snd_musicdevice = SNDDEVICE_NONE, snd_samplerate = 11025, snd_cachesize, snd_maxslicetime_ms; char *snd_musiccmd = "";
static int busy_until[64];
void I_InitSound(boolean prefix) { } void I_ShutdownSound(void) { } void I_UpdateSound(void) { } void I_UpdateSoundParams(int c, int v, int s) { } void I_PrecacheSounds(sfxinfo_t *s, int n) { } void I_BindSoundVariables(void) { }
int I_GetSfxLumpNum(sfxinfo_t *s) { char name[12]; if (s->link) s = s->link; snprintf(name, sizeof name, "ds%s", s->name); return W_CheckNumForName(name); }
int I_StartSound(sfxinfo_t *s, int c, int volume, int side) {
    if (s->lumpnum < 0 || c < 0 || c >= 64) return -1; u8 h[8]; int size = W_LumpLength(s->lumpnum); if (size < 8) return -1; W_ReadLumpHead(s->lumpnum, h, 8);
    int rate = h[2] | h[3] << 8, n = h[4] | h[5] << 8 | h[6] << 16; if (rate < 1000) rate = 11025; busy_until[c] = clock_tics + (u32)(n * 35) / (u32)rate + 1;
    struct sound *r = &ring[head.sound_count++ & 63]; r->lump = (u16)s->lumpnum; r->volume = volume < 0 ? 0 : volume > 127 ? 127 : volume; r->side = side < 0 ? 0 : side > 255 ? 255 : side; return c;
}
void I_StopSound(int c) { if (c >= 0 && c < 64) busy_until[c] = 0; }
boolean I_SoundIsPlaying(int c) { return c >= 0 && c < 64 && busy_until[c] > clock_tics; }
void I_InitMusic(void) { } void I_ShutdownMusic(void) { } void I_SetMusicVolume(int v) { } void I_PauseSong(void) { } void I_ResumeSong(void) { } void *I_RegisterSong(void *d, int n) { return 0; }
void I_UnRegisterSong(void *h) { } void I_PlaySong(void *h, boolean l) { } void I_StopSong(void) { } boolean I_MusicIsPlaying(void) { return false; }

/* ---- System ---- */
#ifndef ZONE_BYTES
#define ZONE_BYTES (8 * 1024 * 1024)
#endif
static byte zone[ZONE_BYTES] __attribute__((aligned(16)));
byte *I_ZoneBase(int *size) { *size = sizeof zone; return zone; }
void I_AtExit(atexit_func_t f, boolean e) { } void I_Tactile(int a, int b, int c) { } void I_PrintBanner(char *m) { } void I_PrintDivider(void) { } void I_PrintStartupBanner(char *g) { } boolean I_ConsoleStdout(void) { return false; }
void I_Quit(void) { head.status = 1; }
static __attribute__((noreturn)) void stop(void) { for (;;) { u64 one = 1, zero = 0; __asm__ volatile("" : "+r"(one), "+r"(zero)); one = one / zero; __asm__ volatile("" : : "r"(one)); } }   /* the empty asm hides the values, or the compiler removes the division */
void i_error(const char *f, const uint64_t *w) { fmt(text, sizeof text, f, w); head.status = 2; head.message = at(text); stop(); }
void exit(int c) { static const uint64_t none[1]; i_error("exit", none); __builtin_unreachable(); }
boolean I_GetMemoryValue(unsigned o, void *v, int size) {                     /* what DOS had at address 0, as in the original */
    static const u8 dos[10] = {0x57, 0x92, 0x19, 0, 0xf4, 6, 0x70, 0, 0x16, 0}; if (o + size > 10) return false; memcpy(v, dos + o, size); return true;
}

/* ---- The level file ---- */
void wad_open(void); size_t wad_read(u64, void *, u64); static wad_file_t the_wad;
wad_file_t *W_OpenFile(char *path) { FILE *f = fopen(path, "rb"); if (!f) return 0; fseek(f, 0, SEEK_END); the_wad.length = ftell(f); return &the_wad; }
void W_CloseFile(wad_file_t *w) { }
size_t W_Read(wad_file_t *w, unsigned at, void *to, size_t n) { return wad_read(at, to, n); }

/* ---- Things that this port leaves out: network, checksums, statistics, the settings file ---- */
boolean net_client_connected, drone; char *configdir = "";
void M_LoadDefaults(void) { } void M_SaveDefaults(void) { } void M_SaveDefaultsAlternate(char *a, char *b) { } void M_SetConfigDir(char *d) { } void M_BindVariable(char *n, void *v) { } boolean M_SetVariable(char *n, char *v) { return false; }
int M_GetIntVariable(char *n) { return 0; } const char *M_GetStrVariable(char *n) { return ""; } void M_SetConfigFilenames(char *a, char *b) { } char *M_GetSaveGameDir(char *n) { return ""; }
boolean W_ParseCommandLine(void) { return false; }
void StatCopy(void *s) { } void StatDump(void) { } void W_Checksum(byte *d) { memset(d, 0, 20); }

/* ---- The entry point ---- */
extern int joybspeed, wipe_running; void D_DoomMain(void); void doomgeneric_Tick(void);
__attribute__((section(".text.entrypoint"))) u64 entrypoint(const u8 *input) {
    struct piece acc[8]; int n; const u8 *ix = walk(acc, 8, &n); u32 tic = *(const u32 *)(ix + 8), keys = *(const u32 *)(ix + 12);
    if (head.status) return 0;
    for (u32 i = 0; i < keys; i++) { if (q_in - q_out < 128) { queue[q_in & 127][0] = ix[16 + 2 * i]; queue[q_in & 127][1] = ix[17 + 2 * i]; q_in++; } }
    if (!awake) {
        static char *args[] = {"doom", "-iwad", "freedoom1.wad",
#ifdef WARP
            "-warp", WARP,
#endif
#ifdef EXTRA
            EXTRA,
#endif
            0};
        awake = 1; head.screen = at(picture); head.palette = at(colors); head.sounds = at(ring); wad_open(); joybspeed = 29;   /* 29: always run */
        myargc = sizeof args / sizeof *args - 1; myargv = args; D_DoomMain(); tics_passed = 1;
    } else { tics_passed = (int)(tic - last_tic); if (tics_passed < 0) tics_passed = 1; if (tics_passed > 4) tics_passed = 4; }   /* a page that slept does not make the game jump */
    last_tic = tic; head.pictures++; head.spare[0] = gametic; head.spare[1] = wipe_running; if (tics_passed == 0) return 0;          /* the same tic again: the same picture */
    if (!wipe_running) clock_tics += tics_passed; slept = 0; doomgeneric_Tick(); head.spare[0] = gametic; head.spare[1] = wipe_running; return 0;
}
