; machine test: --call, banks, timer, interrupts, serial, picture
SECTION "vbl", ROM0[$40]
  jp VBL
SECTION "tim", ROM0[$50]
  jp TIM
SECTION "hdr", ROM0[$100]
  nop
  jp Start
  ds $150 - @, 0
SECTION "main", ROM0[$150]
Add16:: ; 8 cycles + ret 4
  ld a, [wIn]
  inc a
  ld [wOut], a
  ret
Loop::  ; b=0: 256*(1+3)-1 + 2 + 4
  ld b, 0
.l dec b
  jr nz, .l
  ret
Copy:: ; message bank 1 -> bank 3, uses a far call
  ld a, [wLen]
  ld c, a
  ld a, BANK(FarCopy)
  ld [$2000], a
  jp FarCopy
VBL: push af
  ld a, [wV]
  inc a
  ld [wV], a
  pop af
  reti
TIM: push af
  ld a, [wT]
  inc a
  ld [wT], a
  pop af
  reti
TimerTest:: ; TMA=$F0, 262144 Hz (16 T): 64 M cycles per interrupt; wait 6400+ cycles
  xor a
  ld [wT], a
  ldh [$0F], a
  ld a, $F0
  ldh [$06], a
  ldh [$05], a
  ld a, 5
  ldh [$07], a
  ld a, 4
  ldh [$FF], a
  ei
  ld hl, 1000
.w dec hl
  ld a, h
  or l
  jr nz, .w
  di
  ld a, [wT]
  ret
HaltTest:: ; waits for the timer with HALT, no IME
  di
  xor a
  ldh [$0F], a
  ldh [$05], a
  ld a, 4
  ldh [$FF], a
  ld a, 5
  ldh [$07], a
  halt
  nop
  ldh a, [$0F]
  ret
Start:
  di
  ld sp, $FFFE
  xor a
  ld [wV], a
.vb ldh a, [$44]
  cp 144
  jr nz, .vb
  xor a
  ldh [$40], a
  ldh a, [$4D]
  rlca
  jr c, .fast
  ld a, 1
  ldh [$4D], a
  stop
.fast
  ; tiles: 0 empty, 1 full, 2 stripes(colour 1), 3 checker (2)
  ld hl, $8000
  ld c, 16
  xor a
.t0 ld [hl+], a
  dec c
  jr nz, .t0
  ld c, 16
  ld a, $FF
.t1 ld [hl+], a
  dec c
  jr nz, .t1
  ld c, 8
.t2 ld a, $F0
  ld [hl+], a
  xor a
  ld [hl+], a
  dec c
  jr nz, .t2
  ld c, 4
.t3 xor a
  ld [hl+], a
  ld a, $AA
  ld [hl+], a
  xor a
  ld [hl+], a
  ld a, $55
  ld [hl+], a
  dec c
  jr nz, .t3
  ; map: tile = (x+y)&3, attributes = y & 7 in bank 1
  ld hl, $9800
  ld de, 0
.m ld a, d
  add e
  and 3
  ld [hl], a
  ld a, 1
  ldh [$4F], a
  ld a, d
  and 7
  ld [hl+], a
  xor a
  ldh [$4F], a
  inc e
  bit 5, e
  jr z, .m
  ld e, 0
  inc d
  bit 5, d
  jr z, .m
  ; window map $9C00: all tile 1 palette 7
  ld hl, $9C00
.wm ld a, 1
  ldh [$4F], a
  ld a, 7
  ld [hl], a
  xor a
  ldh [$4F], a
  ld a, 1
  ld [hl+], a
  ld a, h
  cp $A0
  jr nz, .wm
  ; palettes
  ld a, $80
  ldh [$68], a
  ldh [$6A], a
  ld hl, Pal
  ld c, 64
.p ld a, [hl+]
  ldh [$69], a
  ldh [$6B], a
  dec c
  jr nz, .p
  ; sprites through OAM DMA
  ld hl, wOam
  ld bc, 160
.o xor a
  ld [hl+], a
  dec c
  jr nz, .o
  ld hl, Spr
  ld de, wOam
  ld c, 12
.o2 ld a, [hl+]
  ld [de], a
  inc de
  dec c
  jr nz, .o2
  ld hl, DmaSrc
  ld de, hDma
  ld c, DmaEnd - DmaSrc
.o3 ld a, [hl+]
  ld [de], a
  inc de
  dec c
  jr nz, .o3
  call hDma
  ld a, 100
  ldh [$4A], a
  ld a, 87
  ldh [$4B], a
  ld a, 4
  ldh [$43], a
  xor a
  ldh [$42], a
  ld a, $F3
  ldh [$40], a
  xor a
  ldh [$0F], a
  ld a, 1
  ldh [$FF], a
  ei
  ; send 3 bytes, keep the answers
  ld b, 3
  ld hl, wSer
.s ld a, b
  ldh [$01], a
  ld a, $81
  ldh [$02], a
.sw ldh a, [$02]
  rlca
  jr c, .sw
  ldh a, [$01]
  ld [hl+], a
  dec b
  jr nz, .s
.main halt
  nop
  ld a, $20
  ldh [$00], a
  ldh a, [$00]
  ldh a, [$00]
  and 15
  ld [wDpad], a
  ld a, $10
  ldh [$00], a
  ldh a, [$00]
  ldh a, [$00]
  and 15
  ld [wBtn], a
  jr .main
DmaSrc:
LOAD "hd", HRAM
hDma: ld a, HIGH(wOam)
  ldh [$46], a
  ld a, 40
.w dec a
  jr nz, .w
  ret
ENDL
DmaEnd:
Spr: db 16+20, 8+10, 1, 0,  16+24, 8+14, 1, 1,  16+110, 8+100, 3, 2
Pal: FOR I, 8
  dw (I * 4), (31 - I * 4) | (I * 4) << 10, (I * 4) << 5 | 15, $7FFF
 ENDR
SECTION "far", ROMX[$4000], BANK[9]
FarCopy: ldh a, [$70]
  push af
  ld hl, $D000
.c ld a, 1
  ldh [$70], a
  ld b, [hl]
  ld a, 3
  ldh [$70], a
  ld [hl], b
  inc hl
  dec c
  jr nz, .c
  pop af
  ldh [$70], a
  ret
SECTION "ram", WRAM0[$C000]
wLen: dw
wIn: db
wOut: db
wV: db
wT: db
wDpad: db
wBtn: db
wSer: ds 3
SECTION "oam", WRAM0, ALIGN[8]
wOam: ds 160
