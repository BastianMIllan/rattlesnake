# asm.py and gb: what is tested, what is not

`test/all.sh` runs everything. Numbers of 30 Dec 2026:
- assembler: 5136 instructions written from their opcode number, all bytes right; 61 lines of syntax (macros, FOR, IF, strings, expressions) byte for byte.
- CPU: 1,876,184 single instructions against a second model in Python (cputest.py, other style, same author): registers, flags, IME, and every bus
  cycle (kind, address, value). All opcodes; add adc sub sbc and xor or cp with every A x operand x carry; DAA with every A x flags; SP+e8 with every low byte x e8.
- machine: 25 checks with values from the documentation (EI delay, HALT bug, interrupt order, timer rates, frame length, LCD modes, GDMA, HDMA, speed switch, serial, joypad, MBC5).
- picture: 200 random scenes (97 with window) of 160x144 pixels against a second renderer in Python, no pixel different.
Never compared with real hardware or with the public test ROMs. SameBoy 1.0.5 shows the same 67 screens of this cartridge, dot by dot, over all six demos.

## Where real hardware can differ
- PPU: a line is drawn at once from the registers at the start of mode 3. Changes of SCX, palettes, LCDC inside a line do not show. The length of mode 3 is estimated
  (172 + SCX&7 + 6 per sprite + 6 for the window; hardware: 172-289). WX 0-6 and 166 have quirks that are missing.
- VRAM, OAM and palettes are refused in the modes where hardware refuses them, but the edges can be off by a few cycles: keep big writes in VBlank or with the LCD off.
- Colours are the raw 15 bits. The screens of the Game Boy Color and the Chromatic mix them differently.
- The values at the start (registers, DIV, LY, palettes) are approximate, RAM is pseudo-random. VRAM starts as zeros here; do not rely on it.
- STOP without a speed switch is only roughly there; the speed switch takes 2050 cycles. EI directly before HALT with an interrupt already waiting returns behind the HALT (hardware: to it).
- OAM DMA copies at its start and blocks its bus for 161 cycles; a CPU access there reads $FF and gives a HW-WARNING (hardware: the byte that is on the bus).
- Serial: whole bytes, not bits. With the clock from outside a byte arrives 1024 cycles after the ROM asks; a real sender does not wait, so the ROM must be ready in time.
- Joypad: no bouncing. No sound at all. No infrared, RTC, rumble. Cartridge RAM only if the header asks for it, never saved to a file.
