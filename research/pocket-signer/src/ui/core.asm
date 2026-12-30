; bank 0: start, interrupts, link port, progress hook, calls into other banks
SECTION "irq vblank", ROM0[$40]
  jp VBlank
SECTION "irq serial", ROM0[$58]
  jp Serial
SECTION "entry", ROM0[$100]
  nop
  jp Start

SECTION "ui state", WRAM0[$C003]
wRefused:   DS 1    ; copy of the reason for a refusal
wVblank:    DS 1    ; 1 after every picture
wDirty:     DS 1    ; 1: copy the shadow map to the screen
wHeld:      DS 1
wNew:       DS 1
wRepeat:    DS 1
wScratch:   DS 4
wCursor:    DS 1    ; menu
wFirst:       DS 2    ; first line on the screen
wCount:     DS 2    ; number of lines
wSeen:      DS 1    ; 1: the last line was on the screen
wArmed:     DS 1    ; 1: A was pressed newly after that
wHold:      DS 1    ; how long A is held
wSigner:    DS 1    ; 1: the TEST KEY is a signer of this message
wFromLink:  DS 1
wWarn:      DS 1    ; 1: a row with a warning was on the screen
wLinePal:   DS 1
wLinkReady: DS 1    ; 1: frames are taken
wRxState:   DS 1
wRxDone:    DS 1    ; 1 frame is complete, 2 checksum wrong, 3 length wrong
wRxIdle:    DS 1
wRxLen:     DS 2
wRxLeft:    DS 2
wRxPtr:     DS 2
wRxCrc:     DS 2
wMsgCrc:    DS 2    ; of the message, before it was read
wTxLeft:    DS 1
wTxPtr:     DS 2
wTicks:     DS 1    ; pixels of the progress bar
wStep:      DS 1    ; pixels for one call of the hook
wTx:        DS 104  ; answer frame
wLine:      DS 24
wUiEnd:
ASSERT wUiEnd <= $C0F0

SECTION "tick pointer", WRAM0[$C0FE]
wTick:: DS 2            ; the signer calls the routine that this points to

DEF STACK EQU $D000 ; the stack grows down from the end of WRAM bank 0

SECTION "ui core", ROM0[$150]
Start:
  di
  ld sp, STACK
  xor a
  ldh [rIF], a
  ldh [rIE], a
  ld [rROMB1], a
  ld a, 8
  ld [rROMB0], a
  ldh a, [rKEY1]        ; double speed
  bit 7, a
  jr nz, .fast
  ld a, $30
  ldh [rP1], a
  ld a, 1
  ldh [rKEY1], a
  stop
.fast
  jp Main

; a = bank, hl = address. Comes back with the ui bank and WRAM bank 5
CallBank:
  ld [rROMB0], a
  call .go
  ld a, 8
  ld [rROMB0], a
  ld a, 5
  ldh [rSVBK], a
  ret
.go
  jp hl

; a = ROM bank, hl = from, de = to, bc = length
FarCopy:
  ld [rROMB0], a
.loop
  ld a, [hl+]
  ld [de], a
  inc de
  dec bc
  ld a, b
  or c
  jr nz, .loop
  ld a, 8
  ld [rROMB0], a
  ret

; c = number of the demo: hl = its line in the table, ROM bank of the demos is on
DemoEntry:
  ld a, BANK(DemoTable)
  ld [rROMB0], a
  ld a, c
  add a
  add c
  add a
  ld hl, DemoTable
  add l
  ld l, a
  adc h
  sub l
  ld h, a
  ret
; name -> wLine, 0 at the end
DemoName:
  call DemoEntry
  ld de, 4
  add hl, de
  ld a, [hl+]
  ld h, [hl]
  ld l, a
  ld de, wLine
.l
  ld a, [hl+]
  ld [de], a
  inc de
  or a
  jr nz, .l
  ld a, 8
  ld [rROMB0], a
  ret
; message -> $D000 (WRAM bank 1 is on already), length -> $C000
DemoLoad:
  call DemoEntry
  ld a, [hl+]
  ld e, a
  ld a, [hl+]
  ld d, a
  ld a, [hl+]
  ld [$C000], a
  ld c, a
  ld a, [hl]
  ld [$C001], a
  ld b, a
  ld h, d
  ld l, e
  ld de, $D000
  ld a, BANK(DemoTable)
  jp FarCopy

VBlank:
  push af
  ld a, [wDirty]
  or a
  jr z, .clean
  push bc
  xor a
  ld [wDirty], a
  ldh a, [rSVBK]
  ld b, a
  ldh a, [rVBK]
  ld c, a
  ld a, 5
  ldh [rSVBK], a
  xor a
  ldh [rVBK], a
  ldh [rHDMA2], a
  ldh [rHDMA4], a
  ld a, $D0
  ldh [rHDMA1], a
  ld a, $18
  ldh [rHDMA3], a
  ld a, 35
  ldh [rHDMA5], a       ; 576 tile numbers
  ld a, 1
  ldh [rVBK], a
  ld a, $D2
  ldh [rHDMA1], a
  ld a, $40
  ldh [rHDMA2], a
  ld a, $18
  ldh [rHDMA3], a
  xor a
  ldh [rHDMA4], a
  ld a, 35
  ldh [rHDMA5], a       ; 576 attributes
  ld a, c
  ldh [rVBK], a
  ld a, b
  ldh [rSVBK], a
  pop bc
.clean
  ld a, 1
  ld [wVblank], a
  ld a, [wRxIdle]
  inc a
  jr z, .full
  ld [wRxIdle], a
.full
  cp 120                ; a frame that stops for two seconds is dropped
  jr c, .out
  xor a
  ld [wRxState], a
.out
  pop af
  reti

; de = CRC-16/CCITT, a = byte. Changes a, bc
CrcByte:
  xor d
  ld c, a
  swap a
  and $0F
  xor c
  ld c, a
  swap a
  ld b, a
  and $F0
  xor e
  ld d, a
  ld a, c
  srl a
  srl a
  srl a
  xor d
  ld d, a
  ld a, b
  and $F0
  add a
  xor c
  ld e, a
  ret

; one byte went over the link port. The host gives the clock.
Serial:
  push af
  push bc
  ldh a, [rSB]
  ld b, a
  ld a, [wTxLeft]
  or a
  jr z, .idle
  dec a
  ld [wTxLeft], a
  jr z, .idle           ; that was the last byte of the answer
  push hl
  ld hl, wTxPtr
  ld a, [hl+]
  ld h, [hl]
  ld l, a
  ld a, [hl+]
  ldh [rSB], a
  ld a, l
  ld [wTxPtr], a
  ld a, h
  ld [wTxPtr+1], a
  pop hl
  jr .again
.idle
  ld a, [wLinkReady]
  or a
  ld a, $5A
  jr z, .busy
  ld a, $A5
.busy
  ldh [rSB], a
.again
  ld a, $80
  ldh [rSC], a
  ld a, [wLinkReady]
  or a
  call nz, RxByte
  pop bc
  pop af
  reti

RxByte:                 ; b = byte
  xor a
  ld [wRxIdle], a
  ld a, [wRxState]
  cp 4
  jr nc, .inside
  push hl
  ld hl, .magic
  add l
  ld l, a
  adc h
  sub l
  ld h, a
  ld a, [hl]
  pop hl
  cp b
  jr nz, .no
  ld a, [wRxState]
  inc a
  ld [wRxState], a
  cp 4
  ret nz
  ld a, $FF
  ld [wRxCrc], a
  ld [wRxCrc+1], a
  ret
.no
  ld a, b
  cp "R"
  ld a, 0
  jr nz, .z
  inc a
.z
  ld [wRxState], a
  ret
.magic
  DB "RTX1"
.inside
  cp 7
  jp nc, .check
  push de
  push bc
  ld a, [wRxCrc]
  ld e, a
  ld a, [wRxCrc+1]
  ld d, a
  ld a, b
  call CrcByte
  ld a, e
  ld [wRxCrc], a
  ld a, d
  ld [wRxCrc+1], a
  pop bc
  pop de
  ld a, [wRxState]
  cp 5
  jr z, .lenhi
  jr nc, .data
  ld a, b
  ld [wRxLen], a
  ld [wRxLeft], a
  ld a, 5
  ld [wRxState], a
  ret
.lenhi
  ld a, b
  ld [wRxLen+1], a
  ld [wRxLeft+1], a
  cp $10
  jr c, .fits
  jr nz, .long
  ld a, [wRxLen]
  or a
  jr z, .good
.long
  ld a, 3
  jr .finish
.fits
  ld a, [wRxLen]
  or b
  jr z, .long           ; length 0
.good
  xor a
  ld [wRxPtr], a
  ld a, $D0
  ld [wRxPtr+1], a
  ld a, 6
  ld [wRxState], a
  ret
.data
  push hl
  ld hl, wRxPtr
  ld a, [hl+]
  ld h, [hl]
  ld l, a
  ldh a, [rSVBK]
  push af
  ld a, 1
  ldh [rSVBK], a
  ld [hl], b
  pop af
  ldh [rSVBK], a
  inc hl
  ld a, l
  ld [wRxPtr], a
  ld a, h
  ld [wRxPtr+1], a
  ld hl, wRxLeft
  ld a, [hl]
  sub 1
  ld [hl+], a
  ld a, [hl]
  sbc 0
  ld [hl-], a
  or [hl]
  pop hl
  ret nz
  ld a, 7
  ld [wRxState], a
  ret
.check
  jr nz, .second
  ld a, [wRxCrc]
  cp b
  ld a, 8
  jr z, .low
  inc a                 ; 9: the low byte was wrong already
.low
  ld [wRxState], a
  ret
.second
  cp 8
  ld a, 2
  jr nz, .finish
  ld a, [wRxCrc+1]
  cp b
  ld a, 2
  jr nz, .finish
  dec a
.finish
  ld [wRxDone], a
  xor a
  ld [wRxState], a
  ld [wLinkReady], a    ; nothing more is taken until the main loop says so
  ret

; hook that the signer calls on its way. Keeps all registers, works with interrupts off
DEF BAR_ROW EQU 14
DEF BAR_X EQU 1
DEF BAR_TILES EQU 18
UiTick:
  push af
  push bc
  push de
  push hl
  ld a, [wStep]
  ld b, a
  ld a, [wTicks]
  add b
  cp (BAR_TILES-2)*8+1
  jr c, .ok
  ld a, (BAR_TILES-2)*8
.ok
  ld [wTicks], a
  call DrawSnake
  pop hl
  pop de
  pop bc
  pop af
  ret

DEF T_SMALL EQU 223     ; first small tile (VRAM bank 1)
; a = pixels. Writes straight to the screen map: body up to there, then the two tiles of the head
DrawSnake:
  ld c, a
  srl a
  srl a
  srl a
  ld e, a               ; whole tiles
  ld d, 0
  ld hl, $9800+BAR_ROW*32+BAR_X
  add hl, de
  or a
  jr z, .head           ; nothing behind the head yet
  dec hl
  ld b, T_SMALL+1       ; body
  dec a
  jr nz, .body
  ld b, T_SMALL+2       ; rattle
.body
  call .put
.head
  ld a, c
  and 7
  add a
  add T_SMALL+3
  ld b, a
  call .put
  inc b
.put
  ldh a, [rVBK]
  push af
  xor a
  ldh [rVBK], a
.wait
  ldh a, [rSTAT]
  and 2
  jr nz, .wait
  ld a, b
  ld [hl+], a
  pop af
  ldh [rVBK], a
  ret
