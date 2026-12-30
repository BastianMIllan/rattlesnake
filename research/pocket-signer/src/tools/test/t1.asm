; syntax test: every line carries its expected bytes behind ;=
DEF FOO EQU $12
DEF BAR = 3
DEF NAME EQUS "ld a, b"
rLCDC EQU $FF40
MACRO twice
  \1
  \1
ENDM
MACRO lots ; a, b, c
  REPT _NARG
    db \1
    SHIFT
  ENDR
ENDM
MACRO jmp
  jr nz, .x\@
  nop
.x\@
ENDM
SECTION "hdr", ROM0[$100]
  nop
  jp Start
  ds $150 - @, 0
SECTION "main", ROM0[$150]
Start:: ;=
  ld a, FOO ;=3E 12
  ld a,[hl+] ;=2A
  ld [hli], a ;=22
  ld a, [hl-] ;=3A
  ldh [rLCDC], a ;=E0 40
  ldh a, [rLCDC] ;=F0 40
  ldh [c], a ;=E2
  ld a, [$C000] ;=FA 00 C0
  ld [$C000], sp ;=08 00 C0
  ld hl, sp-2 ;=F8 FE
  ld hl, sp + 5 ;=F8 05
  add sp, -4 ;=E8 FC
  ld sp, hl ;=F9
  ld bc, $1234 ;=01 34 12
  ld [hl], b ;=70
  ld [hl], 7 ;=36 07
  add hl, de ;=19
  adc a, c ;=89
  adc c ;=89
  sub 5 ;=D6 05
  cp [hl] ;=BE
  and a ;=A7
  bit 7, h ;=CB 7C
  set BAR, [hl] ;=CB DE
  res 0, a ;=CB 87
  swap a ;=CB 37
  srl b ;=CB 38
  rr c ;=CB 19
.loop
  dec b ;=05
  jr nz, .loop ;=20 FD
  jr .fwd ;=18 03
  jp c, .fwd ;=DA 88 01
.fwd:
  call z, Start ;=CC 50 01
  rst $38 ;=FF
  reti ;=D9
  push af ;=F5
  pop hl ;=E1
  jp hl ;=E9
  stop ;=10 00
  NAME ;=78
  twice inc a ;=3C 3C
  lots 1, 2+3, "AB" ;=01 05 41 42
  db "x;y", 'z', 1 ; comment ;=78 3B 79 7A 01
  db 1 + 2 & 3, 1 << 2 + 1, -7 / 2, -7 % 3, 5 % 3, %101, &17, 2 ** 3 ;=03 05 FC 02 02 05 0F 08
  dw $1234, Start, .end - .loop ;=34 12 50 01 4F 00
  dl $12345678 ;=78 56 34 12
  db HIGH(Start), LOW(Start), BANK(Far), BANK(Start) ;=01 50 05 00
  jmp ;=20 01 00
  db {d:FOO}, STRLEN("abc"), "{02x:FOO}" ;=12 03 31 32
  ds 3, $EE ;=EE EE EE
  dw `01230123 ;=55 33
  FOR I, 0, 6, 2
    db I
  ENDR ;=00 02 04
  IF BAR == 2
    db 9
  ELIF BAR == 3
    db 8
    IF 0
      db 1
    ELSE
      db 7
    ENDC
  ELSE
    db 10
  ENDC ;=08 07
: jr :- ;=18 FE
  jr :+ ;=18 01
  nop ;=00
: ;=
  ld a, [wBuf + 2] ;=FA 02 C1
  ld a, wHi - wBuf ;=3E 04
.end:
SECTION "far", ROMX[$4000], BANK[5]
Far: ld hl, .x
  ret
.x
SECTION "float", ROMX
Flo: dw Flo2 - Flo, Flo2
Flo2: ret
SECTION "ram", WRAM0[$C100]
wBuf: ds 4
wHi: db
wW: dw
SECTION "w1", WRAMX, BANK[3]
wSig: ds 64
SECTION "code", ROM0
RamSrc:
LOAD "ramcode", HRAM
hCode: ld a, 1
 jr hCode
.e
ENDL
RamEnd:
 db RamEnd - RamSrc
 dw hCode
SECTION "atfix", ROM0[$1000]
 db 1, LOW(@), LOW(@)
 dw @, Later, @
 ld hl, @
 jr @
 jp @ + 3
SECTION "atflo", ROMX
Pre: dw @, Later - @, @
 ld hl, @
 jr @ - 3
 ld a, [@ + 1]
SECTION "lat", ROM0[$1100]
Later: db LOW(@), HIGH(@)
