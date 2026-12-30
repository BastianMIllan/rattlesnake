; machine tests; every routine is run with --call, expected values in machtest.py
SECTION "vbl", ROM0[$40]
  jp Irq0
SECTION "stat", ROM0[$48]
  jp Irq1
SECTION "tim", ROM0[$50]
  jp Irq2
SECTION "ser", ROM0[$58]
  jp Irq3
SECTION "joy", ROM0[$60]
  jp Irq4
SECTION "hdr", ROM0[$100]
  nop
  jp Scene
  ds $150 - @, 0
SECTION "m", ROM0[$150]
MACRO irq
Irq\1: ld [wA], a
  ld a, \1 + 1
  call Note
  ld a, [wA]
  reti
ENDM
  irq 0
  irq 1
  irq 2
  irq 3
  irq 4
Note: push hl ; append A to the list
  push af
  ld a, [wN]
  ld h, HIGH(wList)
  ld l, a
  inc a
  ld [wN], a
  pop af
  ld [hl], a
  pop hl
  ret
Clr: xor a
  ld [wN], a
  ldh [$0F], a
  ldh [$FF], a
  ldh [$07], a
  ret
EiDelay:: ; interrupt pending; ei / inc b / inc b : the interrupt comes after the first inc b. note B in handler through list
  call Clr
  ld a, 4
  ldh [$FF], a
  ldh [$0F], a
  ld a, 0
  ei
  inc a      ; still runs, wA = 1
  inc a      ; after the interrupt
  di
  ld b, a
  ld a, [wA]
  ld c, a
  ret
EiDi:: ; ei, di: no interrupt at all
  call Clr
  ld a, 4
  ldh [$FF], a
  ldh [$0F], a
  ei
  di
  nop
  nop
  ld a, [wN]
  ret
Prio:: ; all five at once: order 1 2 3 4 5
  call Clr
  ld a, $1F
  ldh [$FF], a
  ldh [$0F], a
  ei
  nop
  nop
  nop
  nop
  nop
  nop
  nop
  di
  ret
HaltBug:: ; IME=0, interrupt pending: the byte after HALT is read twice
  call Clr
  ld a, 4
  ldh [$FF], a
  ldh [$0F], a
  xor a
  halt
  inc a
  ret
HaltIme:: ; HALT with IME, woken by the timer (one overflow), returns to the next instruction
  call Clr
  ld a, 4
  ldh [$FF], a
  xor a
  ldh [$05], a
  ldh [$04], a
  ld a, 5
  ldh [$07], a
  ei
  nop
  halt
  nop
  di
  ld a, [wN]
  ret
MACRO timrate ; TAC value: cycles until TIMA went from 0 to 2, counted by a 7-cycle loop
  call Clr
  xor a
  ldh [$05], a
  ldh [$06], a
  ldh [$04], a
  ld a, \1
  ldh [$07], a
  ld de, 0
.a\@ inc de   ; 2
  ldh a, [$05]  ; 3
  cp 4          ; 2
  jr nz, .a\@   ; 3 -> 10 cycles per turn
  ret
ENDM
Rate0:: timrate 4
Rate1:: timrate 5
Rate2:: timrate 6
Rate3:: timrate 7
DivRate:: ldh [$04], a
  ld de, 0
.a inc de
  ldh a, [$04]
  cp 10
  jr nz, .a
  ret
TmaReload:: ; TMA=$FE at 16 T: overflow every 8 cycles... counted over 800 cycles with interrupts masked, IF polled
  call Clr
  ld a, $80
  ldh [$05], a
  ldh [$06], a
  xor a
  ldh [$04], a
  ld a, 5
  ldh [$07], a
  ld de, 0
  ld b, 4
.a inc de        ; 2
  ldh a, [$0F]   ; 3
  bit 2, a       ; 2
  jr z, .a       ; 3 = 10
  xor a
  ldh [$0F], a
  dec b
  jr nz, .a      ; +1+... 
  ret
MACRO frame ; machine cycles / 10 from LY=0 to LY=0
.w\@ ldh a, [$44]
  cp 100
  jr nz, .w\@
.v\@ ldh a, [$44]
  and a
  jr nz, .v\@
  ld de, 0
.x\@ inc de
  ldh a, [$44]
  cp 100
  jr nz, .x\@
.y\@ inc de  ;2
  ldh a, [$44] ;3
  nop
  and a ;1+1
  jr nz, .y\@ ;3
  ret
ENDM
FrameLen:: frame
LineLen:: ; cycles/10 of 100 lines
  ldh a, [$44]
  cp 10
  jr nz, LineLen
  ld de, 0
.a inc de
  ldh a, [$44]
  cp 110
  jr nz, .a
  ret
Modes:: ; count of polls in each mode over one frame: HL=mode0 BC=mode1.. only sequence check: note changes for 2 lines
  call Clr
.w ldh a, [$44]
  cp 5
  jr nz, .w
  ld b, $FF
.l ldh a, [$41]
  and 3
  cp b
  jr z, .s
  ld b, a
  call Note
.s ldh a, [$44]
  cp 7
  jr nz, .l
  ret
StatLyc:: ; STAT interrupt at LYC=50 with IF polling, LY noted
  call Clr
  ld a, 50
  ldh [$45], a
  ld a, $40
  ldh [$41], a
  xor a
  ldh [$0F], a
.a ldh a, [$0F]
  bit 1, a
  jr z, .a
  ldh a, [$44]
  ld b, a
  xor a
  ldh [$41], a
  ret
VblIrq:: call Clr
.a ldh a, [$0F]
  rra
  jr nc, .a
  ldh a, [$44]
  ret
Gdma:: ; LCD off: 256 bytes from $C100+ to VRAM $8100
  ld hl, wList
.f ld a, l
  xor $5A
  ld [hl+], a
  ld a, l
  and a
  jr nz, .f
  ld a, HIGH(wList)
  ldh [$51], a
  xor a
  ldh [$52], a
  ldh [$54], a
  ld a, 1
  ldh [$53], a
  ld a, $0F
  ldh [$55], a
  ldh a, [$55]
  ret
Hdma:: ; LCD on: 4 blocks, one per line; DE = LY difference
  ld a, HIGH(wList)
  ldh [$51], a
  xor a
  ldh [$52], a
  ldh [$54], a
  ld a, 2
  ldh [$53], a
.w ldh a, [$44]
  cp 20
  jr nz, .w
.w2 ldh a, [$41]
  and 3
  cp 2
  jr nz, .w2
  ld a, $83
  ldh [$55], a
.a ldh a, [$55]
  inc a
  jr nz, .a
  ldh a, [$44]
  ret
Speed:: ; start in normal speed: switch, KEY1 before and after
  ldh a, [$4D]
  ld b, a
  ld a, 1
  ldh [$4D], a
  stop
  ldh a, [$4D]
  ret
SerTime:: ; internal clock, normal rate: 1024 cycles; DE*10
  ld a, $55
  ldh [$01], a
  ld a, $81
  ldh [$02], a
  ld de, 0
.a inc de
  ldh a, [$02]
  bit 7, a
  jr nz, .a
  ldh a, [$01]
  ret
SerSlave:: ; external clock: 3 bytes from the other side (--serial-in), we send $A0 $A1 $A2
  ld hl, wList
  ld b, $A0
.n ld a, b
  ldh [$01], a
  ld a, $80
  ldh [$02], a
.a ldh a, [$02]
  rlca
  jr c, .a
  ldh a, [$01]
  ld [hl+], a
  inc b
  ld a, b
  cp $A3
  jr nz, .n
  ret
JoyIrq:: ; waits for the joypad flag, reads both halves
  call Clr
  ld a, $20
  ldh [$00], a
.a ldh a, [$0F]
  bit 4, a
  jr z, .a
  ldh a, [$00]
  ld b, a
  ld a, $10
  ldh [$00], a
  ldh a, [$00]
  ld c, a
  ret
MbcBig:: ; bank 300 of 512 through both registers, SVBK 0 = 1, echo RAM
  ld a, LOW(300)
  ld [$2000], a
  ld a, HIGH(300)
  ld [$3000], a
  ld a, [$4000]
  ld b, a
  xor a
  ld [$3000], a
  ld a, 5
  ld [$2000], a
  ld a, [$4000]
  ld c, a
  xor a
  ldh [$70], a
  ld a, $77
  ld [$D123], a
  ld a, 1
  ldh [$70], a
  ld a, [$D123]
  ld d, a
  ld a, $66
  ld [$C234], a
  ld a, [$E234]
  ld e, a
  ret
; ---- one random picture: data is patched into the ROM by the test
Scene:: di
  ld sp, $FFFE
.v ldh a, [$44]
  cp 144
  jr nz, .v
  xor a
  ldh [$40], a
  ld a, 1
  ld [$2000], a
  xor a
  call Vcopy
  ld a, 2
  ld [$2000], a
  ld a, 1
  call Vcopy
  xor a
  ldh [$4F], a
  ld hl, sOam
  ld de, $FE00
  ld c, 160
.o ld a, [hl+]
  ld [de], a
  inc e
  dec c
  jr nz, .o
  ld a, $80
  ldh [$68], a
  ldh [$6A], a
  ld c, 64
.p ld a, [hl+]
  ldh [$69], a
  dec c
  jr nz, .p
  ld c, 64
.q ld a, [hl+]
  ldh [$6B], a
  dec c
  jr nz, .q
  ld a, [hl+]
  ldh [$42], a
  ld a, [hl+]
  ldh [$43], a
  ld a, [hl+]
  ldh [$4A], a
  ld a, [hl+]
  ldh [$4B], a
  ld a, [hl+]
  ldh [$40], a
.e jr .e
Vcopy: ldh [$4F], a
  ld hl, $4000
  ld de, $8000
.c ld a, [hl+]
  ld [de], a
  inc de
  ld a, d
  cp $A0
  jr nz, .c
  ret
SECTION "sdata", ROM0[$3000]
sOam:: ds 160 + 128 + 5
FOR I, 1, 301, 299
SECTION "bk{d:I}", ROMX[$4000], BANK[I]
 db I & 255
ENDR
SECTION "b5", ROMX[$4000], BANK[5]
 db 5
SECTION "w", WRAM0[$C000]
wA: db
wN: db
SECTION "l", WRAM0[$C100]
wList: ds 256
