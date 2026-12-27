# What this port changes in doomgeneric (GPL-2.0, commit e257a09)

`doom/` holds the core files of doomgeneric. All files not named here are unchanged. Every change is marked with "Port:" in the source or is a renamed declaration.
Date of the changes: 27 December 2026. The game was compared with the unchanged engine on a PC (`tools/native.sh`, `tools/same.py`): the pictures are the same.

New files: `platform.c` (screen, keys, clock, sound list, errors, entry point), `libc/` (small C library), `abi.h`, `map.ld`, `mkcart.sh`, `build.sh`, `tools/`.
Left out: SDL, X11, Allegro, Windows and sound drivers, network, checksums, `m_config.c` (settings file), `i_*.c`, `w_file*.c`; `platform.c` replaces what is needed.

| File | Change | Why |
|---|---|---|
| i_system.h, m_misc.c, m_misc.h | `I_Error`, `M_snprintf`, `M_StringJoin` take their arguments in an array; `M_StrToInt` reads decimal numbers only | the compiler cannot build functions with `...`; there is no sscanf |
| m_fixed.c, m_fixed.h | `FixedMul` inline, `FixedDiv` with an unsigned division | the machine has no signed division |
| d_main.c | the melt between two screens is one step per call; the first `TryRunTics` and `doomgeneric_Tick` of `D_DoomLoop` are gone | one call is one picture, no waiting loop |
| d_loop.c | the clock counts tics | the time comes from the instruction |
| m_argv.c | no response files | there are no files |
| w_wad.c, w_wad.h | a lump that lies in one account is used where it is, without a copy; only lumps over a border are copied | memory and speed |
| r_bsp.c, p_sight.c, p_enemy.c | `R_RenderBSPNode`, `P_CrossBSPNode`, `P_RecursiveSound` are loops with their own stack, same order | 64 calls deep is the limit |
| r_draw.c, r_draw.h, r_segs.c, r_things.c, r_plane.c | the drawing loops are unrolled, the state is in 64-bit locals, texture tables are looked up once per wall | speed |
| f_wipe.c, v_video.c, r_main.c | unrolled loops; `R_InitTextureMapping` searches from right to left; no mouse speed box | speed, no floats |
| r_bsp.c, r_defs.h, r_plane.c | higher limits: solid segs 32 to 162, draw segs 256 to 1024, visplanes 128 to 1024, openings four times | room for the bigger Freedoom levels |
| g_game.c | no frame rate as a float in the text of -timedemo; no size limit for savegames | no floats; big levels |

Settings: always run is on, music, mouse and joystick are off. Savegames stay in the memory of the game.
