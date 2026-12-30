; The reading machine on the Game Boy Color. Its program (main.code, refuse.code) comes out of Lean, see Reader/Program.lean.
; Entry points in bank 1: Read, ReadAt (de = first row). Format of the output: OUTPUT.md
; Meaning of every operation: Reader/Machine.lean (Op.run, Cond.eval, run). This file is tested against it, not proven.

DEF rd_RD_SVBK EQU $FF70
DEF rd_RD_ROMB EQU $2000

DEF rd_wN      EQU $C100          ; number registers, u16
DEF rd_wS      EQU $C120          ; pieces of the message: address u16, length u16
DEF rd_wInp    EQU $C120
DEF rd_wRow    EQU $C15C          ; rows begun so far
DEF rd_wCol    EQU $C15E
DEF rd_wStyle  EQU $C15F
DEF rd_wPtr    EQU $C160          ; where the next character goes in bank 2; high byte 0 = row is not in the window
DEF rd_ST_LEN  EQU $62            ; everything up to here is the state that a frame saves
DEF rd_wTop    EQU $C162          ; next free frame
DEF rd_wFrom   EQU $C164          ; first row of the window
DEF rd_wErr    EQU $C166
DEF rd_wOldBk  EQU $C167
DEF rd_wDst    EQU $C168
DEF rd_wDecs   EQU $C169
DEF rd_wNum    EQU $C170          ; 32 bytes, highest first
DEF rd_wDigEnd EQU $C1C0          ; digits stand below this place
DEF rd_F_BASE  EQU $D900          ; frames, 128 bytes each, bank 2
DEF rd_F_TYPE  EQU $62
DEF rd_F_PC    EQU $63
DEF rd_F_CNT   EQU $65
DEF rd_F_IDX   EQU $67
DEF rd_F_CUR   EQU $68
DEF rd_OUTP    EQU $D000
DEF rd_ROWS    EQU $D020
DEF rd_E_N     EQU $C11A          ; register e

SECTION "Reader digits", ROM0
; wNum (b bytes, highest first) as digits in the base of table bank a. Out: hl = first digit, c = number of digits
rd_RdDigits:
  ld [rd_RD_ROMB], a
  ld de, rd_wDigEnd
  push de
  ld a, LOW(rd_wNum)
  ld e, a
.skip                          ; e = first byte that is not 0, b = bytes from there
  ld d, HIGH(rd_wNum)
  ld a, [de]
  or a
  jr nz, .divide
  inc e
  dec b
  jr nz, .skip
  pop hl
  jr .done
.divide
  push de
  push bc
  ld h, $40
.byte
  ld a, [de]
  ld l, a
  ld c, a
  ld a, [hl]
  ld [de], a
  inc e
  ld h, $7A
  ld l, a
  ld a, c
  sub [hl]
  add $40
  ld h, a
  dec b
  jr nz, .byte
  ld a, h
  sub $40
  pop bc
  pop de
  pop hl
  dec l
  ld [hl], a
  push hl
  jr .skip
.done
  ld a, 1
  ld [rd_RD_ROMB], a
  ld a, LOW(rd_wDigEnd)
  sub l
  ld c, a
  ret

SECTION "Reader table 58", ROMX[$4000], BANK[2]
FOR R, 58
FOR V, 256
  DB (R * 256 + V) / 58
ENDR
ENDR
FOR V, 256
  DB LOW(V * 58)
ENDR
SECTION "Reader table 10", ROMX[$4000], BANK[3]
FOR R, 10
FOR V, 256
  DB LOW((R * 256 + V) / 10)
ENDR
ENDR
SECTION "Reader table 10 b", ROMX[$7A00], BANK[3]
FOR V, 256
  DB LOW(V * 10)
ENDR

SECTION "Reader", ROMX[$4000], BANK[1]
Read::
  ld de, 0
ReadAt::
  ldh a, [rd_RD_SVBK]
  ld c, a
  push de
  call rd_RdClear
  pop de
  ld a, c
  ld [rd_wOldBk], a
  ld a, e
  ld [rd_wFrom], a
  ld a, d
  ld [rd_wFrom + 1], a
  ld a, 1
  ldh [rd_RD_SVBK], a
  ld a, $D0
  ld [rd_wInp + 1], a
  ld a, [$C000]
  ld [rd_wInp + 2], a
  ld a, [$C001]
  ld [rd_wInp + 3], a
  ld hl, rd_RdMain
  call rd_RdRun                   ; comes back at the end of the program or at a refusal
  ld a, [rd_wErr]
  or a
  jr z, .finish
  ld b, a                      ; refused: new text
  push bc
  ld hl, rd_wN
  ld c, rd_ST_LEN
  xor a
.wipe
  ld [hl+], a
  dec c
  jr nz, .wipe
  ld a, LOW(rd_F_BASE)
  ld [rd_wTop], a
  ld a, HIGH(rd_F_BASE)
  ld [rd_wTop + 1], a
  pop bc
  ld a, b
  ld [rd_E_N], a
  push bc
  ld hl, rd_RdRefuse
  call rd_RdRun
  pop bc
  ld a, b
  ld [rd_wErr], a
.finish
  ld a, 2
  ldh [rd_RD_SVBK], a
  ld a, [rd_wErr]
  ld [$C002], a
  ld hl, rd_OUTP
  ld [hl+], a
  ld a, [rd_wRow]
  ld c, a
  ld [hl+], a
  ld a, [rd_wRow + 1]
  ld b, a
  ld [hl+], a
  ld a, [rd_wFrom]
  ld e, a
  ld [hl+], a
  ld a, [rd_wFrom + 1]
  ld d, a
  ld [hl+], a
  ld a, c                      ; rows from here on, at most 64
  sub e
  ld c, a
  ld a, b
  sbc d
  ld b, a
  jr nc, .some
  ld bc, 0
.some
  ld a, b
  or a
  jr nz, .full
  ld a, c
  cp 64
  jr c, .count
.full
  ld a, 64
.count
  ld [hl], a
  ld a, [rd_wOldBk]
  ldh [rd_RD_SVBK], a
  ret

rd_RdClear:
  ld hl, $C100
  xor a
.l
  ld [hl+], a
  inc l
  dec l
  jr nz, .l
  ld a, LOW(rd_F_BASE)
  ld [rd_wTop], a
  ld a, HIGH(rd_F_BASE)
  ld [rd_wTop + 1], a
  ret

; ---------------------------------------------------------------- the machine: hl = place in the program
rd_RdRun:
  ld [rd_wSp], sp
rd_RdNext:
  ld a, [hl+]
  add a
  ld e, a
  ld d, HIGH(rd_RdTable)
  ld a, [de]
  ld c, a
  inc e
  ld a, [de]
  ld b, a
  push bc
  ret

DEF rd_wSp EQU $C16A

SECTION "Reader jumps", ROMX, BANK[1], ALIGN[8]
rd_RdTable:
  DW rd_oEnd, rd_oTake, rd_oTakeC, rd_oByte, rd_oCompact, rd_oWord, rd_oMovS, rd_oMovN, rd_oSetN, rd_oAddN, rd_oAddC, rd_oSubN, rd_oLen, rd_oNth32, rd_oNthB, rd_oTxt
  DW rd_oB58, rd_oHex, rd_oEsc, rd_oDec, rd_oDecR, rd_oDecN, rd_oFail, rd_cLtc, rd_cEqc, rd_cLe, rd_cAll, rd_cEmpty, rd_cPre, rd_cBit, rd_oJmp, rd_oScope, rd_oScopeEnd
  DW rd_oLook, rd_oLookEnd, rd_oLoop, rd_oLoopEnd, rd_oTry, rd_oTryEnd, rd_oCall, rd_oReturn
rd_RdAlphabet:
  DB "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"

SECTION "Reader ops", ROM0          ; bank 1 stays in its place while they run: the program of the reader lies there
rd_oEnd:
  xor a
  ld [rd_wErr], a
rd_RdLeave:
  ld a, [rd_wSp]
  ld l, a
  ld a, [rd_wSp + 1]
  ld h, a
  ld sp, hl
  ret

; ---- taking bytes
rd_oTake:
  ld a, [hl+]
  ld [rd_wDst], a
  ld a, [hl+]
  ld e, a
  ld d, HIGH(rd_wN)
  ld a, [hl+]
  push hl
  ld b, a
  ld a, [de]
  ld l, a
  inc e
  ld a, [de]
  ld h, a
.mul                           ; b is a power of two
  srl b
  jr z, .have
  add hl, hl
  jr nc, .mul
  jr rd_Short
.have
  ld e, l
  ld d, h
rd_TakeDE:                        ; de = how many; pc is on the stack
  ld hl, rd_wInp + 2
  ld a, [hl+]
  sub e
  ld c, a
  ld a, [hl]
  sbc d
  jr c, rd_Short
  ld [hl-], a
  ld [hl], c
  ld hl, rd_wInp
  ld a, [hl]
  ld c, a
  add e
  ld [hl+], a
  ld a, [hl]
  ld b, a
  adc d
  ld [hl], a
  ld h, HIGH(rd_wS)
  ld a, [rd_wDst]
  ld l, a
  ld a, c
  ld [hl+], a
  ld a, b
  ld [hl+], a
  ld a, e
  ld [hl+], a
  ld [hl], d
  pop hl
  jp rd_RdNext
rd_Short:
  ld a, 1
  jp rd_RdFail

rd_oTakeC:
  ld a, [hl+]
  ld [rd_wDst], a
  ld a, [hl+]
  push hl
  ld e, a
  ld d, 0
  jr rd_TakeDE

rd_GetByte:                       ; a = next byte; keeps bc, de
  ld hl, rd_wInp + 2
  ld a, [hl+]
  or [hl]
  jr z, rd_Short
  ld a, [hl-]
  push de
  ld d, a
  ld e, [hl]
  dec de
  ld a, e
  ld [hl+], a
  ld [hl], d
  ld hl, rd_wInp
  ld a, [hl+]
  ld d, [hl]
  ld e, a
  inc de
  ld a, d
  ld [hl-], a
  ld [hl], e
  dec de
  ld a, [de]
  pop de
  ret

rd_oByte:
  ld a, [hl+]
  push hl
  ld e, a
  call rd_GetByte
  ld h, HIGH(rd_wN)
  ld l, e
  ld [hl+], a
  ld [hl], 0
  pop hl
  jp rd_RdNext

rd_oWord:
  ld a, [hl+]
  push hl
  ld e, a
  ld hl, rd_wInp + 2              ; both bytes must be there
  ld a, [hl+]
  sub 2
  ld a, [hl]
  sbc 0
  jr c, rd_Short
  call rd_GetByte
  ld c, a
  call rd_GetByte
  ld h, HIGH(rd_wN)
  ld l, e
  ld [hl], c
  inc l
  ld [hl], a
  pop hl
  jp rd_RdNext

rd_oCompact:
  ld a, [hl+]
  push hl
  ld e, a
  call rd_GetByte
  ld b, 0
  ld c, a
  bit 7, a
  jr z, .store
  call rd_GetByte                 ; second byte
  or a
  jr z, .long
  ld b, a
  res 7, c
  rrca                         ; bit 0 of the second byte is bit 7 of the value
  and $80
  or c
  ld c, a
  ld a, b
  srl b                        ; bits 1-6 are bits 8-13
  bit 7, a
  jr z, .store
  res 6, b
  call rd_GetByte                 ; third byte: 1, 2 or 3
  or a
  jr z, .long
  cp 4
  jr nc, .long
  rrca
  rrca
  or b
  ld b, a
.store
  ld h, HIGH(rd_wN)
  ld l, e
  ld [hl], c
  inc l
  ld [hl], b
  pop hl
  jp rd_RdNext
.long
  ld a, 2
  jp rd_RdFail

; ---- moving and counting
rd_oMovS:
  ld a, [hl+]
  ld e, a
  ld a, [hl+]
  push hl
  ld l, a
  ld h, HIGH(rd_wS)
  ld d, h
REPT 3
  ld a, [hl+]
  ld [de], a
  inc e
ENDR
  ld a, [hl]
  ld [de], a
  pop hl
  jp rd_RdNext
rd_oMovN:
  ld a, [hl+]
  ld e, a
  ld a, [hl+]
  push hl
  ld l, a
  ld h, HIGH(rd_wN)
  ld d, h
  ld a, [hl+]
  ld [de], a
  inc e
  ld a, [hl]
  ld [de], a
  pop hl
  jp rd_RdNext
rd_oSetN:
  ld a, [hl+]
  ld e, a
  ld d, HIGH(rd_wN)
  ld a, [hl+]
  ld [de], a
  inc e
  ld a, [hl+]
  ld [de], a
  jp rd_RdNext
rd_oAddN:
  ld a, [hl+]
  ld e, a
  ld a, [hl+]
  push hl
  ld l, a
  ld h, HIGH(rd_wN)
  ld d, h
  ld a, [de]
  add [hl]
  ld [de], a
  inc e
  inc l
  ld a, [de]
  adc [hl]
  ld [de], a
  pop hl
  jp rd_RdNext
rd_oAddC:
  ld a, [hl+]
  ld e, a
  ld d, HIGH(rd_wN)
  ld a, [de]
  add [hl]
  ld [de], a
  inc hl
  inc e
  ld a, [de]
  adc [hl]
  ld [de], a
  inc hl
  jp rd_RdNext
rd_oSubN:
  ld a, [hl+]
  ld e, a
  ld a, [hl+]
  push hl
  ld l, a
  ld h, HIGH(rd_wN)
  ld d, h
  ld a, [de]
  sub [hl]
  ld c, a
  inc e
  inc l
  ld a, [de]
  sbc [hl]
  jr nc, .ok
  xor a
  ld c, a
.ok
  ld [de], a
  dec e
  ld a, c
  ld [de], a
  pop hl
  jp rd_RdNext
rd_oLen:
  ld a, [hl+]
  ld e, a
  ld a, [hl+]
  push hl
  add 2
  ld l, a
  ld h, HIGH(rd_wS)
  ld d, h
  ld a, [hl+]
  ld [de], a
  inc e
  ld a, [hl]
  ld [de], a
  pop hl
  jp rd_RdNext

rd_LoadS:                         ; piece a: hl = address, bc = length; keeps de
  push de
  ld l, a
  ld h, HIGH(rd_wS)
  ld a, [hl+]
  ld e, a
  ld a, [hl+]
  ld d, a
  ld a, [hl+]
  ld b, [hl]
  ld c, a
  ld l, e
  ld h, d
  pop de
  ret
rd_LoadN:                         ; de = number a; keeps hl, bc
  push hl
  ld l, a
  ld h, HIGH(rd_wN)
  ld a, [hl+]
  ld d, [hl]
  ld e, a
  pop hl
  ret

rd_oNth32:
  ld a, [hl+]
  ld [rd_wDst], a
  ld a, [hl+]
  ld b, a
  ld a, [hl+]
  push hl
  call rd_LoadN
  ld a, d                      ; 32*n must fit: n < 2048
  cp 8
  ld a, b
  jr nc, .none
  call rd_LoadS                   ; hl address, bc length
  push hl
  ld l, e
  ld h, d
REPT 5
  add hl, hl
ENDR
  ld a, c                      ; what is left behind the offset
  sub l
  ld c, a
  ld a, b
  sbc h
  ld b, a
  jr c, .none1
  pop de
  add hl, de
  ld e, l
  ld d, h
  ld a, b
  or a
  jr nz, .full
  ld a, c
  cp 32
  jr c, .set
.full
  ld a, 32
.set
  ld c, a
  jr .store
.none1
  pop de
.none
  ld c, 0
.store
  ld h, HIGH(rd_wS)
  ld a, [rd_wDst]
  ld l, a
  ld a, e
  ld [hl+], a
  ld a, d
  ld [hl+], a
  ld a, c
  ld [hl+], a
  ld [hl], 0
  pop hl
  jp rd_RdNext

rd_oNthB:
  ld a, [hl+]
  ld [rd_wDst], a
  ld a, [hl+]
  ld b, a
  ld a, [hl+]
  push hl
  call rd_LoadN
  ld a, b
  call rd_LoadS
  ld a, e                      ; n < length ?
  sub c
  ld a, d
  sbc b
  ld a, 0
  jr nc, .store
  add hl, de
  ld a, [hl]
.store
  ld b, a
  ld a, [rd_wDst]
  ld l, a
  ld h, HIGH(rd_wN)
  ld [hl], b
  inc l
  ld [hl], 0
  pop hl
  jp rd_RdNext

; ---- text
rd_oTxt:
  ld a, [hl+]
  or a
  jp z, rd_RdNext
  ld b, a
.l
  ld a, [hl+]
  call rd_Emit
  dec b
  jr nz, .l
  jp rd_RdNext

rd_Emit:                          ; one byte of the text; keeps bc, de, hl
  push hl
  push de
  cp 32
  jr c, .style
  ld e, a
  ld a, [rd_wCol]
  cp 20
  jr nz, .put
  ld a, [rd_wStyle]
  or $80
  call rd_BeginRow
  xor a
.put
  inc a
  ld [rd_wCol], a
  ld a, [rd_wPtr + 1]
  or a
  jr z, .done
  ld h, a
  ld a, [rd_wPtr]
  ld l, a
  ld a, 2
  ldh [rd_RD_SVBK], a
  ld [hl], e
  ld a, 1
  ldh [rd_RD_SVBK], a
  inc l
  ld a, l
  ld [rd_wPtr], a
.done
  pop de
  pop hl
  ret
.style
  ld [rd_wStyle], a
  call rd_BeginRow
  pop de
  pop hl
  ret

rd_BeginRow:                      ; a = style; keeps bc, de
  push bc
  push de
  ld c, a
  xor a
  ld [rd_wCol], a
  ld hl, rd_wRow
  ld a, [hl+]
  ld d, [hl]
  ld e, a
  inc de
  ld a, d
  ld [hl-], a
  ld [hl], e
  dec de                       ; de = number of this row
  ld hl, rd_wFrom
  ld a, e
  sub [hl]
  ld e, a
  inc hl
  ld a, d
  sbc [hl]
  jr nz, .outside
  ld a, e
  cp 64
  jr nc, .outside
  ld l, a
  ld h, 0
REPT 5
  add hl, hl
ENDR
  ld de, rd_ROWS
  add hl, de
  ld a, 2
  ldh [rd_RD_SVBK], a
  ld a, c
  ld [hl+], a
  ld a, l
  ld [rd_wPtr], a
  ld a, h
  ld [rd_wPtr + 1], a
  ld a, " "
REPT 20
  ld [hl+], a
ENDR
  xor a
REPT 10
  ld [hl+], a
ENDR
  ld [hl], a
  ld a, 1
  ldh [rd_RD_SVBK], a
  pop de
  pop bc
  ret
.outside
  xor a
  ld [rd_wPtr + 1], a
  pop de
  pop bc
  ret

rd_oHex:
  ld a, [hl+]
  push hl
  call rd_LoadS
.l
  ld a, b
  or c
  jr z, .done
  ld a, [hl+]
  call rd_EmitHex
  dec bc
  jr .l
.done
  pop hl
  jp rd_RdNext
rd_EmitHex:                       ; keeps bc, de, hl
  push af
  swap a
  call .digit
  pop af
.digit
  and 15
  cp 10
  jr c, .low
  add 7
.low
  add "0"
  jp rd_Emit

rd_oEsc:
  ld a, [hl+]
  push hl
  call rd_LoadS
.l
  ld a, b
  or c
  jr z, .done
  ld a, [hl]
  cp 32
  jr c, .escape
  cp 127
  jr nc, .escape
  cp 92
  jr z, .escape
  call rd_Emit
  jr .next
.escape
  ld a, 92
  call rd_Emit
  ld a, [hl]
  call rd_EmitHex
.next
  inc hl
  dec bc
  jr .l
.done
  pop hl
  jp rd_RdNext

rd_oB58:
  ld a, [hl+]
  push hl
  call rd_LoadS
  ld a, c
  or a
  jr z, .done                  ; nothing in it, nothing to say
  ld a, [rd_wPtr + 1]             ; rows outside of the window: only count them
  or a
  jr nz, .work
  ld a, [rd_wCol]
  or a
  jr nz, .work
  ld a, c
  cp 32
  jr nz, .work
  ld a, [hl]                   ; first byte not 0: 43 or 44 characters, three rows
  or a
  jr z, .work
  push hl
  ld hl, rd_wRow                  ; this row is wRow-1; the last one of the address is wRow+1
  ld a, [hl+]
  ld d, [hl]
  ld e, a
  inc de
  ld hl, rd_wFrom                 ; de - from: below 0 = in front of the window; this row behind it = 66 and more
  ld a, e
  sub [hl]
  ld e, a
  inc hl
  ld a, d
  sbc [hl]
  ld d, a
  jr c, .count
  jr nz, .count
  ld a, e
  cp 66
  jr nc, .count
  pop hl
  jr .work
.count
  pop hl
  ld hl, rd_wRow
  ld a, [hl]
  add 2
  ld [hl+], a
  jr nc, .nc
  inc [hl]
.nc
  ld a, 4
  ld [rd_wCol], a
  jr .done
.work
  ld de, rd_wNum
  ld b, c
  push bc
.copy
  ld a, [hl+]
  ld [de], a
  inc e
  dec b
  jr nz, .copy
  pop bc
  ld hl, rd_wNum                  ; every zero byte in front is a 1
  ld b, c
.ones
  ld a, [hl+]
  or a
  jr nz, .number
  ld a, "1"
  call rd_Emit
  dec b
  jr nz, .ones
  jr .done
.number
  ld b, c
  ld a, 2
  call rd_RdDigits
.digits
  ld a, [hl+]
  add LOW(rd_RdAlphabet)
  ld e, a
  ld d, HIGH(rd_RdAlphabet)
  ld a, [de]
  call rd_Emit
  dec c
  jr nz, .digits
.done
  pop hl
  jp rd_RdNext

rd_oDecN:
  ld a, [hl+]
  push hl
  call rd_LoadN
  ld hl, rd_wNum
  ld a, d
  ld [hl+], a
  ld [hl], e
  xor a
  ld [rd_wDecs], a
  ld b, 2
  jr rd_SayNumber
rd_oDecR:
  ld a, [hl+]
  ld b, a
  ld a, [hl+]
  push hl
  call rd_LoadN
  ld a, e
  jr rd_LoadNum
rd_oDec:
  ld a, [hl+]
  ld b, a
  ld a, [hl+]
  push hl
rd_LoadNum:                       ; piece b (1 to 32 bytes, lowest first), a decimals
  ld [rd_wDecs], a
  ld a, b
  call rd_LoadS
  ld b, c
  ld de, rd_wNum
  ld a, c
  add e
  ld e, a
.copy
  dec e
  ld a, [hl+]
  ld [de], a
  dec c
  jr nz, .copy
rd_SayNumber:                     ; pc on the stack
  ld a, 3
  call rd_RdDigits                ; hl digits, c = how many
  ld a, [rd_wDecs]
  ld b, a                      ; b decimals
  ld a, c
  sub b
  jr z, .small
  jr c, .small
  ld e, a                      ; e digits in front of the point
.int
  ld a, [hl+]
  add "0"
  call rd_Emit
  dec e
  jr nz, .int
  jr .fraction                 ; b digits behind it
.small
  ld a, "0"
  call rd_Emit
  ld a, c
  or a
  jr z, .done                  ; the number is 0
  ld a, "."
  call rd_Emit
  ld a, b                      ; zeros behind the point
  sub c
  jr z, .nozeros
  ld e, a
.zeros
  ld a, "0"
  call rd_Emit
  dec e
  jr nz, .zeros
.nozeros
  ld b, c
  call rd_Trim
  jr .digits
.fraction
  ld a, b
  or a
  jr z, .done
  call rd_Trim
  jr z, .done
  ld a, "."
  call rd_Emit
.digits
  ld a, [hl+]
  add "0"
  call rd_Emit
  dec b
  jr nz, .digits
.done
  pop hl
  jp rd_RdNext
rd_Trim:                          ; b digits at hl: b = how many are left without the zeros at the end; z = none
  push hl
  ld a, l
  add b
  ld l, a
.l
  dec l
  ld a, [hl]
  or a
  jr nz, .end
  dec b
  jr nz, .l
.end
  pop hl
  ld a, b
  or a
  ret

; ---- decisions: hl stands on the length of the first branch afterwards
rd_Yes:
  inc hl
  inc hl
  jp rd_RdNext
rd_No:
rd_oJmp:
  ld a, [hl+]
  ld e, a
  ld a, [hl+]
  ld d, a
  add hl, de
  jp rd_RdNext
rd_cLtc:                          ; number < constant
  ld a, [hl+]
  ld e, a
  ld d, HIGH(rd_wN)
  ld a, [de]
  sub [hl]
  inc hl
  inc e
  ld a, [de]
  sbc [hl]
  inc hl
  jr c, rd_Yes
  jr rd_No
rd_cEqc:
  ld a, [hl+]
  ld e, a
  ld d, HIGH(rd_wN)
  ld a, [de]
  xor [hl]
  ld b, a
  inc hl
  inc e
  ld a, [de]
  xor [hl]
  inc hl
  or b
  jr z, rd_Yes
  jr rd_No
rd_cLe:                           ; first <= second: not (second < first)
  ld a, [hl+]
  ld c, a
  ld a, [hl+]
  ld e, a
  ld d, HIGH(rd_wN)
  ld b, d
  push hl
  ld h, b
  ld l, c
  ld a, [de]
  sub [hl]
  inc e
  inc l
  ld a, [de]
  sbc [hl]
  pop hl
  jr nc, rd_Yes
  jr rd_No
rd_cAll:
  ld a, [hl+]
  ld b, a
  ld a, [hl+]
  push hl
  call rd_LoadN
  ld a, d
  or a
  jr nz, .yes                  ; 256 or more: every byte is below
  ld a, b
  call rd_LoadS
.l
  ld a, b
  or c
  jr z, .yes
  ld a, [hl+]
  cp e
  jr nc, .no
  dec bc
  jr .l
.yes
  pop hl
  jr rd_Yes
.no
  pop hl
  jr rd_No
rd_cEmpty:
  ld a, [hl+]
  add 2
  ld e, a
  ld d, HIGH(rd_wS)
  ld a, [de]
  ld b, a
  inc e
  ld a, [de]
  or b
  jr z, rd_Yes
  jr rd_No
rd_cPre:                          ; does the piece begin with these bytes
  ld a, [hl+]
  push hl
  call rd_LoadS                   ; hl address, bc length
  ld e, l
  ld d, h
  pop hl
  ld a, [hl+]                  ; number of bytes
  inc b
  dec b
  jr nz, .long
  cp c
  jr z, .long
  jr nc, .miss                 ; the piece is too short
.long
  or a
  jp z, rd_Yes
  ld b, a
.l
  ld a, [de]
  cp [hl]
  jr nz, .skip
  inc de
  inc hl
  dec b
  jr nz, .l
  jp rd_Yes
.miss
  ld b, a
.skip
  ld c, b
  ld b, 0
  add hl, bc
  jp rd_No
rd_cBit:
  ld a, [hl+]
  ld e, a
  ld d, HIGH(rd_wN)
  ld a, [de]
  and [hl]
  inc hl
  jp nz, rd_Yes
  jp rd_No

; ---- frames
rd_PushFrame:                     ; a = type (0 scope, 1 orelse), hl = place kept in it. Leaves bank 2, de on the counter
  ld b, a
  push hl
  ld hl, rd_wTop
  ld a, [hl+]
  ld e, a
  ld d, [hl]
  add $80
  ld c, a
  ld a, d
  adc 0
  ld [hl-], a
  ld [hl], c
  ld a, 2
  ldh [rd_RD_SVBK], a
  ld hl, rd_wN
REPT rd_ST_LEN
  ld a, [hl+]
  ld [de], a
  inc e
ENDR
  ld a, b
  ld [de], a
  inc e
  pop hl
  ld a, l
  ld [de], a
  inc e
  ld a, h
  ld [de], a
  inc e
  ret
rd_TopFrame:                      ; de = last frame, bank 2; keeps hl
  ld a, 2
  ldh [rd_RD_SVBK], a
  ld a, [rd_wTop]
  sub $80
  ld e, a
  ld a, [rd_wTop + 1]
  sbc 0
  ld d, a
  ret
rd_DropFrame:                     ; keeps hl; bank 1
  ld a, [rd_wTop]
  sub $80
  ld [rd_wTop], a
  ld a, [rd_wTop + 1]
  sbc 0
  ld [rd_wTop + 1], a
  ld a, 1
  ldh [rd_RD_SVBK], a
  ret
MACRO copyback                 ; state bytes \1 up to \2
  ld hl, rd_wN + \1
  ld a, e
  and $80
  or \1
  ld e, a
REPT (\2) - (\1)
  ld a, [de]
  ld [hl+], a
  inc e
ENDR
ENDM
rd_Keep:                          ; everything but tot, inp, pay and the text comes back
  copyback $00, $14
  copyback $16, $1C
  copyback $28, $5C
  ret

rd_oScope:
  xor a
  call rd_PushFrame
  ld a, 1
  ldh [rd_RD_SVBK], a
  jp rd_RdNext
rd_oScopeEnd:
  push hl
  call rd_TopFrame
  call rd_Keep
  pop hl
  call rd_DropFrame
  jp rd_RdNext
rd_oLook:
  xor a
  call rd_PushFrame
  ld a, 1
  ldh [rd_RD_SVBK], a
  jp rd_RdNext
rd_oLookEnd:
  push hl
  call rd_TopFrame
  copyback $00, $1C
  copyback $20, $5C
  pop hl
  call rd_DropFrame
  jp rd_RdNext

rd_oCall:
  ld a, [hl+]
  push af
  xor a
  call rd_PushFrame               ; hl = where it goes on afterwards
  ld a, 1
  ldh [rd_RD_SVBK], a
  pop af
  add a
  ld c, a
  ld b, 0
  ld hl, rd_RdSubs
  add hl, bc
  ld a, [hl+]
  ld b, [hl]
  ld c, a
  ld hl, rd_RdSubs
  add hl, bc
  jp rd_RdNext
rd_oReturn:
  call rd_TopFrame
  copyback $00, $1C
  copyback $20, $5C
  ld a, e
  and $80
  or rd_F_PC
  ld e, a
  ld a, [de]
  ld l, a
  inc e
  ld a, [de]
  ld h, a
  call rd_DropFrame
  jp rd_RdNext

rd_oLoop:
  ld a, [hl+]
  ld e, a
  ld d, HIGH(rd_wN)
  ld a, [de]
  ld c, a
  inc e
  ld a, [de]
  ld b, a
  or c
  ld a, [hl+]                  ; register that counts
  jp z, rd_No
  inc hl
  inc hl
  push af
  push bc
  xor a
  call rd_PushFrame
  pop bc
  ld a, c
  ld [de], a
  inc e
  ld a, b
  ld [de], a
  inc e
  pop af
  ld [de], a
  inc e
  ld b, a
  xor a
  ld [de], a
  inc e
  ld [de], a
  ld c, b
  ld b, HIGH(rd_wN)
  ld [bc], a
  inc c
  ld [bc], a
  ld a, 1
  ldh [rd_RD_SVBK], a
  jp rd_RdNext
rd_oLoopEnd:
  push hl
  call rd_TopFrame
  call rd_Keep
  ld a, e
  and $80
  or rd_F_CNT
  ld l, a
  ld h, d
  ld a, [hl]                   ; one turn less
  sub 1
  ld [hl+], a
  ld c, a
  ld a, [hl]
  sbc 0
  ld [hl+], a
  or c
  jr z, .end
  ld a, [hl+]
  ld e, a
  ld d, HIGH(rd_wN)
  ld a, [hl]
  add 1
  ld [hl+], a
  ld [de], a
  inc e
  ld a, [hl]
  adc 0
  ld [hl], a
  ld [de], a
  ld a, l
  and $80
  or rd_F_PC
  ld l, a
  ld a, [hl+]
  ld h, [hl]
  ld l, a
  pop de
  ld a, 1
  ldh [rd_RD_SVBK], a
  jp rd_RdNext
.end
  pop hl
  call rd_DropFrame
  jp rd_RdNext

rd_oTry:
  ld a, [hl+]
  ld e, a
  ld a, [hl+]
  ld d, a
  push hl
  add hl, de                   ; the second branch
  ld a, 1
  call rd_PushFrame
  ld a, 1
  ldh [rd_RD_SVBK], a
  pop hl
  jp rd_RdNext
rd_oTryEnd:
  call rd_DropFrame
  jp rd_No

rd_oFail:
  ld a, [hl]
rd_RdFail:                        ; a = code
  ld [rd_wErr], a
  ld a, [rd_wSp]
  ld l, a
  ld a, [rd_wSp + 1]
  ld h, a
  ld sp, hl
.search
  ld a, [rd_wTop]
  cp LOW(rd_F_BASE)
  jr nz, .frame
  ld a, [rd_wTop + 1]
  cp HIGH(rd_F_BASE)
  jr nz, .frame
  ld a, 1                      ; nobody catches it: refused
  ldh [rd_RD_SVBK], a
  ret
.frame
  call rd_TopFrame
  push de
  call rd_DropFrame
  pop de
  ld a, 2
  ldh [rd_RD_SVBK], a
  ld a, e
  or rd_F_TYPE
  ld e, a
  ld a, [de]
  or a
  jr z, .search
  copyback $00, rd_ST_LEN
  inc e
  ld a, [de]
  ld c, a
  inc e
  ld a, [de]
  ld b, a
  ld a, [rd_wPtr + 1]             ; the row may hold characters of the attempt: blank them
  or a
  jr z, .clean
  ld h, a
  ld a, [rd_wPtr]
  ld l, a
  ld a, [rd_wCol]
  ld e, a
  ld a, 20
  sub e
  jr z, .clean
  ld e, a
  ld a, " "
.blank
  ld [hl+], a
  dec e
  jr nz, .blank
.clean
  ld a, 1
  ldh [rd_RD_SVBK], a
  ld l, c
  ld h, b
  jp rd_RdNext

SECTION "Reader program", ROMX, BANK[1]
rd_RdMain:
  INCBIN "main.code"
rd_RdSubs:
  INCBIN "subs.code"
rd_RdRefuse:
  INCBIN "refuse.code"
