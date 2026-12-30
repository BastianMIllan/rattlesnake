; stand-ins for Read, Sign and PublicKey until the real ones are there. The screen says that they are stubs.
IF !DEF(REALREAD)
SECTION "stub reader", ROMX[$4000], BANK[1]
Read:
  ld de, 0
ReadAt:                 ; rows: head, warning, then the message in hex, then the end
  ldh a, [rSVBK]
  push af
  ld a, [wCursor]
  cp 5
  ld a, 0
  jr nz, .status
  ld a, [wFromLink]
  or a
  ld a, 0
  jr nz, .status
  ld a, 4
.status
  ld [$C002], a
  ld b, a
  ld a, 2
  ldh [rSVBK], a
  ld a, b
  ld [$D000], a
  ld a, e
  ld [$D003], a
  ld a, d
  ld [$D004], a
  ld a, 64
  ld [$D005], a
  ld a, [$C000]         ; number of rows = 3 + (length+7)/8
  add 7
  ld l, a
  ld a, [$C001]
  adc 0
  ld h, a
REPT 3
  srl h
  rr l
ENDR
  ld bc, 3
  add hl, bc
  ld a, l
  ld [$D001], a
  ld a, h
  ld [$D002], a
  ld hl, $D020
  ld b, 64
.row                    ; de = number of the row, hl = place
  push bc
  push hl
  push de
  ld a, d
  or a
  jr nz, .data
  ld a, e
  cp 2
  jr nc, .data
  or a
  ld de, .t0
  jr z, .text
  ld de, .t1
.text
  ld c, 21
.tl
  ld a, [de]
  inc de
  ld [hl+], a
  dec c
  jr nz, .tl
  jr .next
.data
  ld a, [$D001]         ; last row?
  dec a
  cp e
  jr nz, .hex
  ld de, .t2
  jr .text
.hex
  ld a, 7
  ld [hl+], a
  push hl
  ld h, d
  ld l, e
  dec hl
  dec hl
  add hl, hl
  add hl, hl
  add hl, hl
  ld a, h
  add $D0
  ld d, a
  ld e, l
  pop hl
  ld c, 8
.hl
  ld a, 1
  ldh [rSVBK], a
  ld a, [de]
  ld b, a
  ld a, 2
  ldh [rSVBK], a
  inc de
  ld a, b
  swap a
  call .digit
  ld a, b
  call .digit
  dec c
  jr nz, .hl
  ld a, " "
REPT 4
  ld [hl+], a
ENDR
.next
  pop de
  pop hl
  pop bc
  inc de
  ld a, l
  add 32
  ld l, a
  jr nc, .nc
  inc h
.nc
  dec b
  jr nz, .row
  pop af
  ldh [rSVBK], a
  ret
.digit
  and $0F
  add "0"
  cp "9"+1
  jr c, .d
  add 39
.d
  ld [hl+], a
  ret
.t0
  DB 1, "STUB READER         "
.t1
  DB 6, "ONLY THE BYTES      "
.t2
  DB 1, "END OF MESSAGE      "

ENDC
IF !DEF(REALSIGN)
SECTION "stub signer", ROMX[$4000], BANK[16]
Sign:                   ; no signature: the bytes 01 02 03 ...
  ldh a, [rSVBK]
  push af
  ld b, 112
.t
  ld de, 5000
.d
  dec de
  ld a, d
  or e
  jr nz, .d
  push bc
  ld hl, wTick
  ld a, [hl+]
  ld h, [hl]
  ld l, a
  call .go
  pop bc
  dec b
  jr nz, .t
  ld a, 3
  ldh [rSVBK], a
  ld hl, $D000
  ld b, 64
  xor a
.f
  inc a
  ld [hl+], a
  dec b
  jr nz, .f
  pop af
  ldh [rSVBK], a
  ret
.go
  jp hl
ForgetKey:
  ret
PublicKey:
  ldh a, [rSVBK]
  push af
  ld a, 3
  ldh [rSVBK], a
  ld hl, .key
  ld de, $D040
  ld b, 32
.k
  ld a, [hl+]
  ld [de], a
  inc de
  dec b
  jr nz, .k
  pop af
  ldh [rSVBK], a
  ret
.key
  DB $03,$a1,$07,$bf,$f3,$ce,$10,$be,$1d,$70,$dd,$18,$e7,$4b,$c0,$99
  DB $67,$e4,$d6,$30,$9b,$a5,$0d,$5f,$1d,$dc,$86,$64,$12,$55,$31,$b8
ENDC
