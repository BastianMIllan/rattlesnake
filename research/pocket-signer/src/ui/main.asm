; POCKET SIGNER, screens and main loop.
;   python3 ../tools/asm.py main.asm -o ui.gbc -s ui.sym        with the stubs of Read and Sign
;   ... -D REALREAD=1 -D REALSIGN=1 and the files of the reader and the signer: the real ones, see build.sh
INCLUDE "hw.inc"
INCLUDE "core.asm"
INCLUDE "stubs.asm"

DEF MAP EQU $D000       ; shadow of the screen in WRAM bank 5: tiles, 32 per row
DEF P_TEXT EQU $08      ; palette + tiles out of VRAM bank 1
DEF P_RED EQU $09
DEF P_BAR EQU $0A
DEF P_WARN EQU $0B
DEF P_DIM EQU $0C
DEF P_SEL EQU $0D

MACRO TEXT              ; x, y, palette, "text"
  ASSERT (\1) + STRLEN(\4) <= 20
  call PrintInline
  DW MAP+(\2)*32+(\1)
  DB \3, \4, 0
ENDM
MACRO AT                ; x, y -> de
  ld de, MAP+(\2)*32+(\1)
ENDM

SECTION "ui art", ROMX, BANK[9]
Title:    INCBIN "title.2bpp"
Font:     INCBIN "font.2bpp"
Small:    INCBIN "small.2bpp"
SmallEnd:

SECTION "ui demos", ROMX, BANK[10]
INCLUDE "demos.asm"

SECTION "ui code", ROMX[$4000], BANK[8]
Main:
  xor a
  ldh [rSVBK], a
  ld hl, $C000
  ld bc, $C100-$C000
  call Clear
  ld a, LOW(UiTick)       ; the hook of the signer
  ld [wTick], a
  ld a, HIGH(UiTick)
  ld [wTick+1], a
  ld a, BANK(ForgetKey) ; no key out of the time before power-on
  ld hl, ForgetKey
  call CallBank
  ldh a, [rLCDC]
  bit 7, a
  jr z, .off
.vb
  ldh a, [rLY]
  cp 144
  jr nz, .vb
.off
  xor a
  ldh [rLCDC], a
  ldh [rSCX], a
  ldh [rSCY], a
  ld a, 5
  ldh [rSVBK], a
  xor a                 ; tiles: title 0-255 in VRAM bank 0
  ldh [rVBK], a
  ld a, BANK(Title)
  ld hl, Title
  ld de, $8000
  ld bc, 4096
  call FarCopy
  ld a, 1               ; title 256-359, font 128-222 and small ones 223- in VRAM bank 1
  ldh [rVBK], a
  ld a, BANK(Title)
  ld de, $8000
  ld bc, 104*16
  call FarCopy
  ld a, BANK(Font)
  ld hl, Font
  ld de, $8000+128*16
  ld bc, SmallEnd-Font
  call FarCopy
  ld a, $80
  ldh [rBCPS], a
  ld hl, Palettes
  ld b, 64
.pal
  ld a, [hl+]
  ldh [rBCPD], a
  dec b
  jr nz, .pal
  call Cls
  ld a, $5A
  ldh [rSB], a
  ld a, $80
  ldh [rSC], a
  ld a, 1
  ld [wDirty], a
  ld a, %10010001
  ldh [rLCDC], a
  xor a
  ldh [rIF], a
  ld a, %00001001       ; vblank and serial
  ldh [rIE], a
  ei

; ---------------------------------------------------------------- title
ScreenTitle:
  ld bc, 0              ; tile number
  AT 0, 0
  ld l, 18
  call TitleRows
  TEXT 0, 17, P_BAR, "TEST KEY PRESS START"
  call Show
.wait
  call Frame
  ld a, [wNew]
  and K_START | K_A
  jr z, .wait

; ---------------------------------------------------------------- choose
ScreenMenu:
  call Cls
  TEXT 0, 0, P_BAR, " CHOOSE     TEST KEY"
  ld a, 12              ; the head of the snake out of the title
  ld b, 5
  AT 11, 1
  call Head
  TEXT 1, 1, P_TEXT, "SEND ONE"
  TEXT 1, 2, P_TEXT, "OVER THE"
  TEXT 1, 3, P_TEXT, "LINK PORT"
  AT 0, 4
  call Rule
  TEXT 1, 5, P_RED, "OR OPEN A DEMO:"
  TEXT 0, 17, P_BAR, " A OPEN     B TITLE "
  xor a
  ld [wFromLink], a
  ld [wRxDone], a
  ld [wRxState], a
  inc a
  ld [wLinkReady], a
.draw
  call MenuItems
.loop
  call LinkState
  call Show
  call Frame
  ld a, [wRxDone]
  or a
  jp nz, FromLink
  ld a, [wRxState]      ; while a frame comes in the buttons do nothing
  cp 4
  jr nc, .loop
  ld a, [wNew]
  bit 7, a
  jr nz, .down
  bit 6, a
  jr nz, .up
  bit 1, a
  jr nz, .title
  and K_A | K_START
  jr z, .loop
  jp OpenDemo
.title
  xor a
  ld [wLinkReady], a
  jp ScreenTitle
.down
  ld a, [wCursor]
  inc a
  cp DEMO_COUNT
  jr c, .set
  xor a
  jr .set
.up
  ld a, [wCursor]
  dec a
  bit 7, a
  jr z, .set
  ld a, DEMO_COUNT-1
.set
  ld [wCursor], a
  jr .draw

MenuItems:
  ld b, 0
.item
  push bc
  ld a, b               ; row 7+b
  add 7
  swap a
  add a                 ; *32, carry
  ld e, a
  ld a, 0
  adc HIGH(MAP)
  ld d, a
  ld a, [wCursor]
  cp b
  ld c, P_TEXT
  ld a, " "+96
  jr nz, .plain
  ld c, P_SEL
  ld a, T_SMALL+22
.plain
  call PutTile
  push bc
  push de
  ld c, b               ; name of demo b
  call DemoName
  pop de
  pop bc
  ld hl, wLine
  ld b, 19
.ch
  ld a, [hl+]
  or a
  jr nz, .some
  dec hl
  ld a, " "
.some
  add 96
  call PutTile
  dec b
  jr nz, .ch
  pop bc
  inc b
  ld a, b
  cp DEMO_COUNT
  jr nz, .item
  ret

LinkState:
  ld a, [wRxState]
  cp 6
  jr nc, .run
  TEXT 1, 15, P_DIM, "LINK: LISTENING   "
  ret
.run
  TEXT 1, 15, P_RED, "RECEIVING         "
  ld a, [wRxLeft]       ; may be one byte off while it runs, only for the eye
  ld l, a
  ld a, [wRxLeft+1]
  ld h, a
  AT 12, 15
  ld c, P_TEXT
  jp PrintNumber

FromLink:
  cp 1
  jr nz, .bad
  ld a, 1
  ld [wFromLink], a
  ld a, [wRxLen]
  ld [$C000], a
  ld a, [wRxLen+1]
  ld [$C001], a
  jp ReadIt
.bad
  push af
  call Cls
  TEXT 0, 0, P_WARN, " LINK ERROR TEST KEY"
  pop af
  cp 3
  jr z, .long
  TEXT 1, 4, P_TEXT, "THE CHECKSUM IS"
  TEXT 1, 5, P_TEXT, "WRONG. NOTHING WAS"
  TEXT 1, 6, P_TEXT, "TAKEN. SEND AGAIN."
  jr .wait
.long
  TEXT 1, 4, P_TEXT, "THE LENGTH MUST BE"
  TEXT 1, 5, P_TEXT, "1 TO 4096 BYTES."
.wait
  jp WaitBack

OpenDemo:
  xor a
  ld [wLinkReady], a
  ld a, 1
  ldh [rSVBK], a
  ld a, [wCursor]
  ld c, a
  call DemoLoad
  ld a, 5
  ldh [rSVBK], a

; ---------------------------------------------------------------- read
ReadIt:
  call Cls
  TEXT 0, 0, P_BAR, " READING    TEST KEY"
  TEXT 5, 8, P_TEXT, "ONE MOMENT"
  call Show
  call Frame
  call Frame
  call MessageCrc
  ld a, e
  ld [wMsgCrc], a
  ld a, d
  ld [wMsgCrc+1], a
  di
  ld a, 1
  ldh [rSVBK], a
  ld a, BANK(Read)
  ld hl, Read
  call CallBank
  call SettleIrq
  ld a, [$C002]
  or a
  jp nz, ScreenRefused
  call KeyIsSigner
  ld [wSigner], a
  call CountLines       ; -> wCount
  xor a
  ld [wFirst], a
  ld [wFirst+1], a
  ld [wSeen], a
  ld [wArmed], a
  ld [wHold], a
  ld [wWarn], a

; ---------------------------------------------------------------- pages
DEF PAGE_ROWS EQU 15
ScreenPages:
  call Cls
.draw
  xor a
  ld [wHold], a
  call EnsureWindow     ; the reader keeps 64 lines at a time
  ld a, [$C002]
  or a
  jp nz, ScreenRefused
  call DrawLines
.foot
  call DrawFoot
.loop
  call Show
  call Frame
  ld a, [wNew]
  bit 1, a
  jp nz, PersonRefuses
  ld a, [wSeen]
  or a
  jr z, .scroll
  ld a, [wSigner]
  or a
  jr z, .scroll
  ld a, [wNew]
  bit 0, a
  jr z, .nonew
  ld a, 1
  ld [wArmed], a
.nonew
  ld a, [wHeld]
  cp K_A                ; only A, nothing else with it
  jr nz, .notheld
  ld a, [wArmed]
  or a
  jr z, .scroll
  ld a, [wHold]
  inc a
  ld [wHold], a
  cp 120                ; two seconds
  jp z, SignIt
  call DrawMeter
  jr .loop
.notheld
  xor a
  ld [wArmed], a
  ld a, [wHold]
  or a
  jr z, .scroll
  xor a
  ld [wHold], a
  jr .foot
.scroll
  ld a, [wNew]
  ld b, 1
  bit 7, a
  jr nz, .down
  bit 6, a
  jr nz, .up
  ld b, PAGE_ROWS-1          ; one line stays, nothing is jumped over
  bit 4, a
  jr nz, .down
  bit 5, a
  jr nz, .up
  jr .loop
.down
  push bc
  call MaxTop           ; hl
  pop bc
  ld a, [wFirst]
  add b
  ld e, a
  ld a, [wFirst+1]
  adc 0
  ld d, a
  ld a, l               ; hl - de
  sub e
  ld a, h
  sbc d
  jr nc, .set
  ld d, h
  ld e, l
  jr .set
.up
  ld a, [wFirst]
  sub b
  ld e, a
  ld a, [wFirst+1]
  sbc 0
  ld d, a
  jr nc, .set
  ld de, 0
.set
  ld a, e
  ld [wFirst], a
  ld a, d
  ld [wFirst+1], a
  jp .draw

MaxTop:                 ; hl = wCount - PAGE_ROWS, at least 0
  ld a, [wCount]
  sub PAGE_ROWS
  ld l, a
  ld a, [wCount+1]
  sbc 0
  ld h, a
  ret nc
  ld hl, 0
  ret

DrawLines:
  ld a, [wFirst]
  ld c, a
  ld a, [wFirst+1]
  ld b, a
  AT 0, 1
  ld l, PAGE_ROWS
.line
  push hl
  push bc
  push de
  ld a, [wCount]        ; bc < count?
  ld e, a
  ld a, [wCount+1]
  ld d, a
  ld a, c
  sub e
  ld a, b
  sbc d
  jr c, .have
  call BlankLine
  jr .print
.have
  ld d, b
  ld e, c
  call GetLine
.print
  pop de
  ld a, [wLinePal]
  ld c, a
  ld hl, wLine
  ld b, 20
.ch
  ld a, [hl+]
  cp 32                 ; what isn't in the font shows as a full box
  jr c, .box
  cp 127
  jr c, .fine
.box
  ld a, T_SMALL+23-96
.fine
  add 96
  call PutTile
  dec b
  jr nz, .ch
  ld a, e
  add 12
  ld e, a
  jr nc, .nc
  inc d
.nc
  pop bc
  inc bc
  pop hl
  dec l
  jr nz, .line
  ; was the last line on the screen?
  call MaxTop
  ld a, [wFirst]
  cp l
  ret nz
  ld a, [wFirst+1]
  cp h
  ret nz
  ld a, 1
  ld [wSeen], a
  ret

BlankLine:
  ld hl, wLine
  ld b, 20
  ld a, " "
.l
  ld [hl+], a
  dec b
  jr nz, .l
  ld a, P_TEXT
  ld [wLinePal], a
  ret

DrawFoot:
  ld a, [wWarn]
  or a
  jr nz, .warn
  TEXT 0, 0, P_BAR, " READ ALL   TEST KEY"
  jr .head
.warn
  TEXT 0, 0, P_WARN, " WARNING    TEST KEY"
.head
  AT 0, 16
  call Rule
  ld a, [wFirst]
  ld hl, wFirst+1
  or [hl]
  jr z, .notup
  AT 9, 16
  ld c, P_TEXT
  ld a, T_SMALL+19
  call PutTile
.notup
  call MaxTop
  ld a, [wFirst]
  sub l
  ld a, [wFirst+1]
  sbc h
  jr nc, .notdown
  AT 10, 16
  ld c, P_TEXT
  ld a, T_SMALL+20
  call PutTile
.notdown
  ld a, [wSeen]
  or a
  jr nz, .end
  TEXT 0, 17, P_BAR, " MORE BELOW     B NO"
  ret
.end
  ld a, [wSigner]
  or a
  jr nz, .can
  TEXT 0, 17, P_WARN, "NOT A SIGNER: B BACK"
  ret
.can
  TEXT 0, 17, P_BAR, "HOLD A: SIGN    B NO"
  ret

DrawMeter:              ; wHold 1..119 -> 20 tiles
  AT 0, 16
  ld c, P_TEXT
  ld b, 20
  ld a, [wHold]
  ld h, a
.t
  ld a, h
  sub 6
  ld h, 0
  ld l, T_SMALL+24
  jr c, .put
  ld h, a
  ld l, T_SMALL+25
.put
  ld a, l
  call PutTile
  dec b
  jr nz, .t
  ret

; ---------------------------------------------------------------- refused
PersonRefuses:
  ld a, [wSigner]
  or a
  jr z, .notours
  ld a, 1               ; status 1: the person said no
  ld b, 0
  jr .answer
.notours
  ld a, 2               ; status 2, reason 255: this key is no signer of the message
  ld b, 255
.answer
  call NoSignature
  call Cls
  TEXT 0, 0, P_BAR, " REFUSED    TEST KEY"
  TEXT 1, 6, P_TEXT, "YOU SAID NO."
  TEXT 1, 8, P_TEXT, "NOTHING WAS SIGNED."
  jp WaitBack

ScreenRefused:          ; a = code of the reader
  ld [wRefused], a
  ld b, a
  ld a, 2
  call NoSignature
  call Cls
  TEXT 0, 0, P_WARN, " REFUSED    TEST KEY"
  TEXT 1, 3, P_TEXT, "THIS CAN'T BE"
  TEXT 1, 4, P_TEXT, "SIGNED."
  TEXT 1, 6, P_RED, "WHY:"
  ld a, [wRefused]
  call ReasonText       ; hl
  AT 1, 7
  ld c, P_TEXT
  call PrintRows
  TEXT 1, 15, P_DIM, "CODE"
  ld a, [wRefused]
  ld l, a
  ld h, 0
  AT 6, 15
  ld c, P_DIM
  call PrintNumber

WaitBack:
  TEXT 0, 17, P_BAR, "            B BACK  "
  call Show
.wait
  call Frame
  ld a, [wNew]
  and K_B | K_START | K_A
  jr z, .wait
  jp ScreenMenu

; ---------------------------------------------------------------- sign
SignIt:
  call Cls
  TEXT 0, 0, P_BAR, " SIGNING    TEST KEY"
  ld bc, 5*20           ; the snake out of the title
  AT 0, 1
  ld l, 12
  call TitleRows
  TEXT 0, 16, P_TEXT, "LEAVE IT SWITCHED ON"
  AT BAR_X, BAR_ROW
  ld c, P_TEXT
  ld b, BAR_TILES
.track
  ld a, T_SMALL
  call PutTile
  dec b
  jr nz, .track
  call Show
  call Frame
  call Frame
  call MessageCrc       ; still the message that was shown?
  ld a, [wMsgCrc]
  cp e
  jp nz, Changed
  ld a, [wMsgCrc+1]
  cp d
  jp nz, Changed
  ld a, [wStep]         ; 0 after power-on: the first time the signer also makes its key and calls twice as often
  or a
  ld a, 1
  jr z, .first
  inc a
.first
  ld [wStep], a
  xor a
  ld [wTicks], a
  di
  call DrawSnake
  ld a, 1
  ldh [rSVBK], a
  ld a, BANK(Sign)
  ld hl, Sign
  call CallBank
  ld a, 1
  ldh [rSVBK], a
  ld a, BANK(PublicKey)
  ld hl, PublicKey
  call CallBank
  call SettleIrq
  ld a, 3               ; signature and public key out of bank 3
  ldh [rSVBK], a
  ld hl, $D000
  ld de, wTx+38
  ld b, 64
  call CopyB
  ld hl, $D040
  ld de, wTx+6
  ld b, 32
  call CopyB
  ld a, 5
  ldh [rSVBK], a
  ld hl, wTx+6          ; is it the TEST KEY that the screen promised?
  ld de, TestPublicKey
  ld b, 32
  call Same
  jp nz, WrongKey
  xor a
  ld b, 0
  call SendAnswer
  ld a, [wTicks]        ; the snake goes the rest of its way
.rest
  cp (BAR_TILES-2)*8
  jr nc, .there
  add 4
  cp (BAR_TILES-2)*8
  jr c, .draw
  ld a, (BAR_TILES-2)*8
.draw
  push af
  di                    ; no interrupt between the look at the screen mode and the write
  call DrawSnake
  ei
  call Frame
  pop af
  jr .rest
.there
  di
  call DrawSnake
  ei
  ld b, 15
.pause
  push bc
  call Frame
  pop bc
  dec b
  jr nz, .pause

ScreenDone:
  call Cls
  TEXT 0, 0, P_BAR, " SIGNED     TEST KEY"
  AT 11, 1
  call Head
  TEXT 1, 2, P_TEXT, "SIGNED."
  AT 0, 4
  call Rule
  TEXT 1, 5, P_RED, "SIGNATURE"
  ld hl, wTx+38
  ld b, 64
  AT 1, 6
  call PrintBase58
  TEXT 1, 12, P_RED, "PUBLIC KEY"
  ld hl, wTx+6
  ld b, 32
  AT 1, 13
  call PrintBase58
  TEXT 0, 17, P_BAR, "            B BACK  "
.wait
  ld a, [wTxLeft]
  or a
  jr z, .sent
  TEXT 1, 16, P_DIM, "LINK: HOST CAN READ"
  jr .shown
.sent
  TEXT 1, 16, P_TEXT, "LINK: SENT         "
.shown
  call Show
  call Frame
  ld a, [wNew]
  and K_B | K_START
  jr z, .wait
  jp ScreenMenu

Changed:
  call Cls
  TEXT 0, 0, P_WARN, " STOPPED    TEST KEY"
  TEXT 1, 5, P_TEXT, "THE MESSAGE ISN'T"
  TEXT 1, 6, P_TEXT, "THE ONE THAT WAS"
  TEXT 1, 7, P_TEXT, "SHOWN. NOT SIGNED."
  ld a, 2
  ld b, 254
  call NoSignature
  jp WaitBack
WrongKey:
  call Cls
  TEXT 0, 0, P_WARN, " STOPPED    TEST KEY"
  TEXT 1, 5, P_TEXT, "THE SIGNER GAVE A"
  TEXT 1, 6, P_TEXT, "WRONG PUBLIC KEY."
  TEXT 1, 7, P_TEXT, "SIGNATURE DROPPED."
  ld a, 2
  ld b, 253
  call NoSignature
  jp WaitBack

; ---------------------------------------------------------------- answer over the link port
NoSignature:            ; a = status, b = reason
  push af
  push bc
  ld hl, wTx+38
  ld bc, 64
  call Clear
  ld hl, TestPublicKey
  ld de, wTx+6
  ld b, 32
  call CopyB
  pop bc
  pop af
SendAnswer:             ; a = status, b = reason, the rest is in wTx already
  ld [wTx+4], a
  ld a, b
  ld [wTx+5], a
  ld hl, .magic
  ld de, wTx
  ld b, 4
  call CopyB
  ld hl, wTx+4
  ld de, $FFFF
  ld a, 98
.crc
  push af
  ld a, [hl+]
  call CrcByte
  pop af
  dec a
  jr nz, .crc
  ld a, e
  ld [hl+], a
  ld [hl], d
  di                    ; the byte that lies in the port goes first, then the answer
  ld a, LOW(wTx)
  ld [wTxPtr], a
  ld a, HIGH(wTx)
  ld [wTxPtr+1], a
  ld a, 105
  ld [wTxLeft], a
  ei
  ret
.magic
  DB "RSG1"

; ---------------------------------------------------------------- helpers
SettleIrq:              ; after a long time with interrupts off: port ready again, then on
  ldh a, [rSC]
  bit 7, a
  jr nz, .armed
  ld a, $5A
  ldh [rSB], a
  ld a, $80
  ldh [rSC], a
.armed
  xor a
  ldh [rIF], a
  ei
  ret

MessageCrc:             ; de = CRC over the message
  ld a, 1
  ldh [rSVBK], a
  ld hl, $D000
  ld de, $FFFF
  ld a, [$C000]
  ld c, a
  ld a, [$C001]
  ld b, a
.l
  push bc
  ld a, [hl+]
  call CrcByte
  pop bc
  dec bc
  ld a, b
  or c
  jr nz, .l
  ld a, 5
  ldh [rSVBK], a
  ret

KeyIsSigner:            ; a = 1: the TEST KEY is one of the first keys, the signers. Only after the reader said 0
  ld a, 1
  ldh [rSVBK], a
  ld hl, $D000
  ld a, [hl]
  cp $81
  jr nz, .old
  ld a, [$D001]
  ld c, a
  ld hl, $D02A          ; 1 + 3 + 4 + 32 + 2
  jr .keys
.old
  bit 7, a
  jr z, .legacy
  inc hl
.legacy
  ld a, [hl+]
  ld c, a
  inc hl
  inc hl
.count
  ld a, [hl+]           ; number of keys, compact
  bit 7, a
  jr nz, .count
.keys
  ld a, c
  or a
  jr z, .none
.key
  push hl
  ld de, TestPublicKey
  ld b, 32
  call Same
  pop hl
  jr z, .yes
  ld de, 32
  add hl, de
  dec c
  jr nz, .key
.none
  ld a, 5
  ldh [rSVBK], a
  xor a
  ret
.yes
  ld a, 5
  ldh [rSVBK], a
  ld a, 1
  ret

Same:                   ; hl, de, b bytes: z if equal
  ld a, [de]
  cp [hl]
  ret nz
  inc de
  inc hl
  dec b
  jr nz, Same
  ret

CopyB:
  ld a, [hl+]
  ld [de], a
  inc de
  dec b
  jr nz, CopyB
  ret

Clear:                  ; hl, bc
  xor a
  ld [hl+], a
  dec bc
  ld a, b
  or c
  jr nz, Clear
  ret

Show:
  ld a, 1
  ld [wDirty], a
  ret

Frame:                  ; waits for the next picture, then reads the buttons
  xor a
  ld [wVblank], a
.wait
  halt
  nop
  ld a, [wVblank]
  or a
  jr z, .wait
  ld a, $20             ; the lines need a few microseconds after the change, so only the last look counts
  ldh [rP1], a
  REPT 8
  ldh a, [rP1]
  ENDR
  cpl
  and $0F
  swap a
  ld b, a
  ld a, $10
  ldh [rP1], a
  REPT 12
  ldh a, [rP1]
  ENDR
  cpl
  and $0F
  or b
  ld b, a               ; bit 0 A, 1 B, 2 select, 3 start, 4 right, 5 left, 6 up, 7 down
  ld a, $30
  ldh [rP1], a
  ld a, [wHeld]
  cpl
  and b
  ld c, a               ; new ones
  ld a, b
  ld [wHeld], a
  and $F0
  jr z, .norepeat
  ld a, c
  or a
  jr nz, .norepeat
  ld a, [wRepeat]
  inc a
  ld [wRepeat], a
  cp 20
  jr c, .set
  ld a, 17
  ld [wRepeat], a
  ld a, b
  and $F0
  ld c, a
  jr .set
.norepeat
  xor a
  ld [wRepeat], a
.set
  ld a, c
  ld [wNew], a
  ret

Cls:
  AT 0, 0
  ld bc, 576
.l
  push bc
  ld c, P_TEXT
  ld a, " "+96
  call PutTile
  pop bc
  dec bc
  ld a, b
  or c
  jr nz, .l
  ret

PutTile:                ; a = tile, c = attribute, de = place, which moves on
  ld [de], a
  push hl
  ld hl, 576
  add hl, de
  ld [hl], c
  pop hl
  inc de
  ret

PutTitleTile:           ; bc = number in the title picture
  push bc
  ld a, b
  or a
  ld a, c
  ld c, 6
  jr z, .low
  ld c, $0E
.low
  call PutTile
  pop bc
  ret

TitleRows:              ; l rows of the title from tile bc on, at de
  ld h, 20
.col
  call PutTitleTile
  inc bc
  dec h
  jr nz, .col
  ld a, e
  add 12
  ld e, a
  jr nc, .nc
  inc d
.nc
  dec l
  jr nz, TitleRows
  ret

Head:                   ; the head of the snake, 8 x 3 tiles, at de
  ld bc, 5*20+4
  ld l, 3
.row
  ld h, 8
.col
  call PutTitleTile
  inc bc
  dec h
  jr nz, .col
  ld a, c
  add 12
  ld c, a
  jr nc, .n1
  inc b
.n1
  ld a, e
  add 24
  ld e, a
  jr nc, .n2
  inc d
.n2
  dec l
  jr nz, .row
  ret

Rule:
  ld b, 20
  ld c, P_TEXT
.l
  ld a, T_SMALL+21
  call PutTile
  dec b
  jr nz, .l
  ret

PrintInline:
  pop hl
  ld a, [hl+]
  ld e, a
  ld a, [hl+]
  ld d, a
  ld a, [hl+]
  ld c, a
.l
  ld a, [hl+]
  or a
  jr z, .end
  add 96
  call PutTile
  jr .l
.end
  jp hl

PrintRows:              ; hl = text, 10 starts a new row, 0 ends; de = place, c = palette
  push de
.l
  ld a, [hl+]
  or a
  jr z, .end
  cp 10
  jr z, .new
  add 96
  call PutTile
  jr .l
.new
  pop de
  ld a, e
  add 32
  ld e, a
  jr nc, PrintRows
  inc d
  jr PrintRows
.end
  pop de
  ret

PrintNumber:            ; hl, at de, palette c
  ld a, e
  ld [wScratch], a
  ld a, d
  ld [wScratch+1], a
  ld b, 0               ; 1 after the first digit
  ld de, -10000
  call .digit
  ld de, -1000
  call .digit
  ld de, -100
  call .digit
  ld de, -10
  call .digit
  ld a, l
  jr .put
.digit
  ld a, -1
.sub
  inc a
  add hl, de
  jr c, .sub
  push af               ; one too much: back
  ld a, l
  sub e
  ld l, a
  ld a, h
  sbc d
  ld h, a
  pop af
  or a
  jr nz, .put
  bit 0, b
  ret z
.put
  ld b, 1
  push hl
  ld hl, wScratch
  ld e, [hl]
  inc hl
  ld d, [hl]
  add "0"+96
  call PutTile
  ld a, d
  ld [hl-], a
  ld [hl], e
  pop hl
  ret

; hl = bytes (big number, highest byte first), b = 32 or 64, de = place. Rows of 18 characters
; Work area: WRAM bank 5 $D800 the number, $D900 the characters, last one first
PrintBase58:
  push de
  ld de, $D800
  ld c, b
.copy
  ld a, [hl+]
  ld [de], a
  inc de
  dec c
  jr nz, .copy
  ld de, $D900
.char
  ld hl, $D800          ; number := number / 58, remainder in a
  ld c, b
  push bc
  push de
  xor a
  ld e, a               ; remainder
  ld d, a               ; or of the quotient
.byte
  ld b, [hl]
  push hl
  ld l, 8
.bit
  sla b
  rl e
  ld a, e
  sub 58
  jr c, .small
  ld e, a
  inc b
.small
  dec l
  jr nz, .bit
  pop hl
  ld a, b
  ld [hl+], a
  or d
  ld d, a
  dec c
  jr nz, .byte
  ld a, d               ; 0: nothing is left
  ld c, e
  pop de
  push af
  ld a, c
  ld hl, Base58
  add l
  ld l, a
  adc h
  sub l
  ld h, a
  ld a, [hl]
  ld [de], a
  inc de
  pop af
  pop bc
  or a
  jr nz, .char
  call LeadingOnes
  ld h, d
  ld l, e
  pop de
.row
  push de
  ld b, 18
  ld c, P_TEXT
.out
  dec hl
  bit 0, h              ; below $D900: ready
  jr z, .ready
  ld a, [hl]
  add 96
  call PutTile
  dec b
  jr nz, .out
  pop de
  ld a, e
  add 32
  ld e, a
  jr nc, .row
  inc d
  jr .row
.ready
  pop de
  ret

LeadingOnes:            ; every zero byte in front is one "1". The number itself is gone by now, it came out of wTx
  ld hl, wTx+38
  bit 6, b
  jr nz, .l
  ld hl, wTx+6
.l
  ld a, [hl+]
  or a
  ret nz
  ld a, "1"
  ld [de], a
  inc de
  dec b
  jr nz, .l
  ret

Base58:
  DB "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"
TestPublicKey:          ; of the seed 00 01 02 .. 1f
  DB $03,$a1,$07,$bf,$f3,$ce,$10,$be,$1d,$70,$dd,$18,$e7,$4b,$c0,$99
  DB $67,$e4,$d6,$30,$9b,$a5,$0d,$5f,$1d,$dc,$86,$64,$12,$55,$31,$b8

MACRO RGB
  DW (\1) | ((\2) << 5) | ((\3) << 10)
ENDM
Palettes:
  RGB 1, 0, 1           ; 0 text
  RGB 13, 2, 3
  RGB 24, 5, 5
  RGB 30, 28, 25
  RGB 1, 0, 1           ; 1 red text
  RGB 1, 0, 1
  RGB 1, 0, 1
  RGB 27, 8, 7
  RGB 13, 2, 3          ; 2 bar
  RGB 13, 2, 3
  RGB 24, 5, 5
  RGB 30, 28, 25
  RGB 30, 28, 25        ; 3 warning bar
  RGB 24, 5, 5
  RGB 13, 2, 3
  RGB 13, 2, 3
  RGB 1, 0, 1           ; 4 quiet text
  RGB 1, 0, 1
  RGB 1, 0, 1
  RGB 19, 13, 12
  RGB 24, 5, 5          ; 5 chosen
  RGB 24, 5, 5
  RGB 13, 2, 3
  RGB 31, 30, 28
  RGB 1, 0, 1           ; 6 title
  RGB 13, 2, 3
  RGB 24, 5, 5
  RGB 30, 28, 25
  RGB 1, 0, 1           ; 7
  RGB 13, 2, 3
  RGB 24, 5, 5
  RGB 30, 28, 25

INCLUDE "lines.asm"
