; Pocket signer: Ed25519 (RFC 8032) for the SM83, Game Boy Color.
; ROM banks 16-109, WRAM banks 3 and 4. Entry points (bank 16): Sign, PublicKey, SetSeed, SetTestKey.
; Interrupts may run, as long as the handler keeps the ROM bank and SVBK.
INCLUDE "signram.inc"   ; the word wTick (address of a ROM0 routine, 0 = none) belongs to the ui

SECTION "signer", ROMX[$4000], BANK[16]
; A = L-independent entry list at fixed addresses
Sign::       jp SgSignMain        ; $4000
PublicKey::  jp SgPublicMain      ; $4003
SetSeed::    jp SgSetSeedMain     ; $4006  hl = 32 bytes seed (not in $4000-$7FFF, not in WRAMX)
SetTestKey:: jp SgTestKeyMain     ; $4009
ForgetKey::  jp SgForgetMain      ; $400C  the next call makes the key anew

MACRO enter3
    ldh a,[$FF70]
    and 7
    ld c,a
    ld a,3
    ldh [$FF70],a
    ld a,c
    ld [wOldBank],a
ENDM
MACRO leave
    ld a,3
    ldh [$FF70],a
    ld a,[wOldBank]
    ldh [$FF70],a
    ret
ENDM
MACRO svbk
    ld a,\1
    ldh [$FF70],a
ENDM
MACRO fmul               ; dst, x, y
    ld de,\1
    ld bc,\3
    ld hl,\2
    call SgFMul
ENDM
MACRO fmulk              ; dst, x : y as in the fmul before
    ld de,\1
    ld hl,\2
    call SgFMulK
ENDM
MACRO fadd
    ld bc,\1
    ld de,\2
    ld hl,\3
    call SgFAdd
ENDM
MACRO fsub
    ld bc,\1
    ld de,\2
    ld hl,\3
    call SgFSub
ENDM

SgSignMain:
    enter3
    call SgNeedKey
    ; r = SHA-512(prefix || M) mod L
    ld hl,wPrefix
    ld b,32
    ld c,1
    call SgHash
    call SgHashTo4
    svbk 4
    call SgRedcCore
    call SgFixB
    ld hl,SgConstR2
    call SgMulConst
    call SgRedcCore
    call SgFixB
    call SgSubL
    ld hl,vP+32
    ld de,vN
    call SgCopy32
    ld hl,vN
    call SgScalarBase
    ld hl,wSig
    call SgEncode
    ; k = SHA-512(R || A || M)
    svbk 3
    ld hl,wPub
    ld de,wSig+32
    call SgCopy32
    ld hl,wSig
    ld b,64
    ld c,1
    call SgHash
    call SgHashTo4
    ; S = k*a + r mod L
    svbk 4
    call SgRedcCore
    call SgFixB
    ld hl,vP+32
    call SgLoadA
    ld hl,wKeyA
    ld de,vTmp
    call SgCopy3to4
    ld hl,vTmp
    call SgPatchB
    call SgZeroP
    call SgMulCore
    call SgRedcCore
    call SgFixB
    call SgSubL
    ld hl,vP+32
    ld de,vN
    ld b,32
    or a
.add:
    ld a,[de]
    adc a,[hl]
    ld [hl+],a
    inc e
    dec b
    jr nz,.add
    call SgSubL
    ld hl,vP+32
    ld de,wSig+32
    call SgCopy4to3
    call SgWipe
    leave

SgPublicMain:
    enter3
    call SgNeedKey
    leave

SgTestKeyMain:
    enter3
    call SgTestSeed
    call SgNewKey
    leave

SgForgetMain:                     ; RAM can survive a short time without power: a key from before must not count
    enter3
    xor a
    ld [wHaveSeed],a
    ld [wHaveKey],a
    leave

SgSetSeedMain:
    push hl
    enter3
    pop hl
    ld de,wSeed
    call SgCopy32
    ld hl,wHaveSeed
    call SgMagic1
    call SgNewKey
    leave

SgTestSeed:                       ; PUBLIC TEST KEY 00 01 .. 1f
    ld hl,wSeed
    xor a
.l: ld [hl+],a
    inc a
    cp 32
    jr nz,.l
    ld hl,wHaveSeed
SgMagic1:
    ld a,"S"
    ld [hl+],a
    ld a,"E"
    ld [hl+],a
    ld [hl+],a
    ld a,"D"
    ld [hl],a
    ret

SgNeedKey:
    ld hl,wHaveSeed
    ld a,[hl+]
    cp "S"
    jr nz,.test
    ld a,[hl+]
    cp "E"
    jr nz,.test
    ld a,[hl+]
    cp "E"
    jr nz,.test
    ld a,[hl]
    cp "D"
    jr z,.seeded
.test:
    call SgTestSeed
    jr SgNewKey
.seeded:
    ld hl,wHaveKey
    ld a,[hl+]
    cp "K"
    jr nz,SgNewKey
    ld a,[hl+]
    cp "E"
    jr nz,SgNewKey
    ld a,[hl+]
    cp "Y"
    jr nz,SgNewKey
    ld a,[hl]
    cp "1"
    ret z
SgNewKey:                         ; bank 3 mapped; seed -> scalar, prefix, public key
    xor a
    ld [wHaveKey],a
    ld hl,SgCodeImage
    ld de,vCode
    ld bc,SgCodeImageEnd-SgCodeImage
    svbk 4
.copy:
    ld a,[hl+]
    ld [de],a
    inc de
    dec bc
    ld a,b
    or c
    jr nz,.copy
    svbk 3
    ld hl,wSeed
    ld b,32
    ld c,0
    call SgHash
    ld hl,wHash+32
    ld de,wPrefix
    call SgCopy32
    ld hl,wHash
    ld a,[hl]
    and $f8
    ld [hl],a
    ld l,LOW(wHash+31)
    ld a,[hl]
    and $7f
    or $40
    ld [hl],a
    ld hl,wHash
    ld de,vN
    call SgCopy3to4
    svbk 4
    ld hl,vN
    call SgLoadA
    ld hl,SgConstR3
    call SgMulConstA
    call SgRedcCore
    call SgFixB
    call SgSubL
    ld hl,vP+32
    ld de,wKeyA
    call SgCopy4to3
    ld hl,vN
    call SgScalarBase
    ld hl,wPub
    call SgEncode
    call SgWipe
    ld hl,wHaveKey
    ld a,"K"
    ld [hl+],a
    ld a,"E"
    ld [hl+],a
    ld a,"Y"
    ld [hl+],a
    ld a,"1"
    ld [hl],a
    ret

SgWipe:                           ; clears what was secret; ends with bank 3 mapped
    svbk 4
    ld hl,vX
    ld b,0
    xor a
.a: ld [hl+],a                  ; $D000-$D2FF
    ld [hl+],a
    ld [hl+],a
    dec b
    jr nz,.a
    ld hl,vX                    ; operands of the unrolled rows
    call SgPatchB
    ld hl,vFG
    ld b,0
    xor a
.d: ld [hl+],a                  ; $DC00-$DEFF
    ld [hl+],a
    ld [hl+],a
    dec b
    jr nz,.d
    svbk 3
    ld hl,wS
    ld b,0
    xor a
.b: ld [hl+],a
    dec b
    jr nz,.b
    ld hl,wHash
    ld b,64
.c: ld [hl+],a
    dec b
    jr nz,.c
    ret

SgCopy32:
    ld b,32
.l: ld a,[hl+]
    ld [de],a
    inc de
    dec b
    jr nz,.l
    ret
SgCopy3to4:                       ; 32 bytes hl (bank 3) -> de (bank 4), bank 4 stays
    ld b,32
.l: svbk 3
    ld c,[hl]
    inc hl
    svbk 4
    ld a,c
    ld [de],a
    inc de
    dec b
    jr nz,.l
    ret
SgCopy4to3:                       ; 32 bytes hl (bank 4) -> de (bank 3), bank 4 stays
    ld b,32
.l: ld c,[hl]
    inc hl
    svbk 3
    ld a,c
    ld [de],a
    inc de
    svbk 4
    dec b
    jr nz,.l
    ret
SgHashTo4:                        ; the 64 bytes of the hash -> vP
    ld hl,wHash
    ld de,vP
    call SgCopy3to4
    ld hl,wHash+32
    ld de,vP+32
    jp SgCopy3to4

; ---- arithmetic modulo L ----
SgMulConst:                       ; P = P[32..63] * constant at hl
    push hl
    ld hl,vP+32
    call SgLoadA
    pop hl
SgMulConstA:
    call SgPatchB
    call SgZeroP
    jp SgMulCore
SgFixB:                           ; value = P[32..63] + b*2^256 < 2^256+L: takes L away if b=1
    ld a,b
    cpl
    inc a
    call SgMaskL
    ld de,vP+32
    ld hl,vTmp
    ld b,32
    or a
.l: ld a,[de]
    sbc a,[hl]
    ld [de],a
    inc e
    inc hl
    dec b
    jr nz,.l
    ret
SgMaskL:                          ; vTmp = L & a
    ld c,a
    ld hl,SgConstL
    ld de,vTmp
    ld b,32
.l: ld a,[hl+]
    and c
    ld [de],a
    inc e
    dec b
    jr nz,.l
    ret
SgSubL:                           ; P[32..63] below 2L -> below L
    ld de,SgConstL
    ld hl,vP+32
    ld b,32
    or a
.l: ld a,[de]
    ld c,a
    ld a,[hl]
    sbc a,c
    ld [hl+],a
    inc de
    dec b
    jr nz,.l
    sbc a,a                     ; $ff: was below L, put it back
    call SgMaskL
    ld de,vP+32
    ld hl,vTmp
    ld b,32
    or a
.p: ld a,[de]
    adc a,[hl]
    ld [de],a
    inc e
    inc hl
    dec b
    jr nz,.p
    ret

SgTick:
    ldh a,[$FF70]
    push af
    ld a,[wTick]
    ld l,a
    ld a,[wTick+1]
    ld h,a
    or l
    call nz,.go
    pop af
    ldh [$FF70],a
    ret
.go: jp hl

; ---- hl (bank 4) = scalar below 2^256; X,Y,Z = scalar * B ----
SgScalarBase:
    ld de,vK                    ; vK = scalar + 512*(1+1024+...): the windows are then digits + 512
    ld bc,SgConstC
    REPT 32
    ld a,[hl+]
    ld [de],a
    inc e
    ENDR
    xor a
    ld [de],a
    ld h,b
    ld l,c
    ld de,vK
    ld b,33
    or a
.add:
    ld a,[de]
    adc a,[hl]
    ld [de],a
    inc e
    inc hl
    dec b
    jr nz,.add
    ld a,25
    ld [vWin],a
    call SgPick                   ; first window: 0 + point needs one multiplication
    ld a,[vNeg]
    ld c,a
    fsub vE,vQp,vQm             ; SgPick has already swapped the two for a negative digit
    fadd vH,vQp,vQm
    fmul vT,vE,vH
    fadd vX,vE,vE
    fadd vY,vH,vH
    ld hl,vZ
    ld a,4
    ld [hl+],a
    xor a
    ld b,31
.z: ld [hl+],a
    dec b
    jr nz,.z
    ld a,24
.loop:
    ld [vWin],a
    call SgPick
    call SgMAdd
    call SgTick
    ld a,[vWin]
    sub 1
    jr nc,.loop
    ret

SgMAdd:                           ; X,Y,Z,T += Qp,Qm,Qt (sign of Qt in vNeg)
    fsub vA,vY,vX
    fmul vA,vA,vQm
    fadd vB,vY,vX
    fmul vB,vB,vQp
    fmul vC,vT,vQt
    fadd vD,vZ,vZ
    fsub vE,vB,vA
    fadd vH,vB,vA
    ld a,[vNeg]                 ; F = D-C, G = D+C; the two places change for a negative digit
    xor LOW(vF)
    ld c,a
    ld b,HIGH(vF)
    ld de,vD
    ld hl,vC
    call SgFSub
    ld a,[vNeg]
    xor LOW(vG)
    ld c,a
    ld b,HIGH(vG)
    ld de,vD
    ld hl,vC
    call SgFAdd
    fmul vX,vF,vE
    ld a,[vWin]                 ; T is not used after the last addition
    or a
    jr z,.not
    fmulk vT,vH
.not:
    fmul vY,vH,vG
    fmulk vZ,vF
    ret

SgPick:                           ; digit of window vWin -> Qp, Qm, Qt, vNeg
    ld a,[vWin]                 ; bit 10*w = byte w + w/4, shift 2*(w&3)
    ld b,a
    srl a
    srl a
    add a,b
    add a,LOW(vK)
    ld l,a
    ld h,HIGH(vK)
    ld a,[hl+]
    ld e,a
    ld d,[hl]
    ld a,b
    and 3
    jr z,.none                  ; the window number is public
.sh:
    srl d
    rr e
    srl d
    rr e
    dec a
    jr nz,.sh
.none:                          ; de = digit+512 (10 bits)
    ld a,d
    and 2
    dec a
    dec a                       ; 0: digit >= 0, $fe: negative
    sra a                       ; 0 or $ff
    ld b,a
    and $20
    ld [vNeg],a
    ld a,e
    xor b
    ld e,a
    ld a,d
    xor b
    and 1
    ld d,a                      ; negative: |digit|-1, else |digit|
    ld a,b
    inc a                       ; 1 for digits >= 0
    ld c,a
    ld a,e
    sub c
    ld e,a
    ld a,d
    sbc a,0
    ld d,a                      ; $ff: digit 0
    sbc a,a                     ; carry: digit 0
    cpl
    ld [vMask],a
    ; address $4000 + 32*index
    ld a,e
    swap a
    rlca                        ; e = abcdefgh -> fgh..... in the high bits
    ld b,a
    and $e0
    ld l,a
    ld a,b
    and $1f
    ld b,a
    ld a,d
    and 1
    swap a
    rlca
    or b
    or $40
    ld h,a
    ld a,l
    ld [vIdx],a
    ld a,h
    ld [vIdx+1],a
    ld a,[vWin]
    ld b,a
    add a,a
    add a,b
    add a,COMBBANK
    ld [vBank],a
    ld a,[vMask]
    ld c,a
    ld a,[vNeg]
    xor LOW(vQp)
    ld e,a
    ld d,HIGH(vQp)
    ld a,[vBank]
    call SgCopyRow
    ld a,[vMask]
    ld c,a
    ld a,[vNeg]
    xor LOW(vQm)
    ld e,a
    call .next
    call .next2
    ld a,[vMask]                ; digit 0: y+x = y-x = 1
    cpl
    and 1
    ld c,a
    ld a,[vQp]
    or c
    ld [vQp],a
    ld a,[vQm]
    or c
    ld [vQm],a
    ret
.next2:
    ld a,[vMask]
    ld c,a
    ld de,vQt
.next:
    ld d,HIGH(vQp)
    ld a,[vIdx]
    ld l,a
    ld a,[vIdx+1]
    ld h,a
    ld a,[vBank]
    inc a
    ld [vBank],a
    jp SgCopyRow

SgFMul:                           ; [de] = [hl] * [bc]
    push de
    push hl
    ld h,b
    ld l,c
    call SgPatchB
    pop hl
    jr SgFMulGo
SgFMulK:                          ; the same with the second factor of the last SgFMul
    push de
SgFMulGo:
    call SgLoadA
    call SgZeroP
    ld hl,vP
    call SgMulCore
    pop de
    jp SgReduce

INCLUDE "invert.inc"

SgEncode:                         ; 32 bytes of the point X,Y,Z -> hl in bank 3
    push hl
    call SgInvert                 ; vI = 1/Z
    fmul vX,vX,vI
    fmulk vY,vY
    ld hl,vX
    call SgFreeze
    ld hl,vY
    call SgFreeze
    ld a,[vX]
    rrca
    and $80
    ld hl,vY+31
    or [hl]
    ld [hl],a
    pop de
    ld hl,vY
    jp SgCopy4to3

SgFreeze:                         ; the number below p for 32 bytes at hl
    push hl
    ld a,l
    add a,31
    ld l,a
    ld a,[hl]
    ld b,a
    and $7f
    ld [hl],a
    ld a,b
    rlca
    and 1
    ld b,a                      ; bit 255 * 19
    swap a
    add a,b
    add a,b
    add a,b
    pop hl
    push hl
    call SgAddSmall
    pop hl                      ; now below 2^255+19
    push hl
    ld de,vTmp
    ld b,32
.c: ld a,[hl+]
    ld [de],a
    inc e
    dec b
    jr nz,.c
    ld hl,vTmp
    ld a,19
    call SgAddSmall
    ld a,[vTmp+31]
    ld b,a
    and $7f
    ld [vTmp+31],a
    ld a,b
    rlca
    sbc a,a
    ld c,a                      ; $ff: was p or more, take the other
    pop hl
    ld de,vTmp
    ld b,32
.s: ld a,[de]
    xor [hl]
    and c
    xor [hl]
    ld [hl+],a
    inc e
    dec b
    jr nz,.s
    ret
SgAddSmall:                       ; [hl] += a
    add a,[hl]
    ld [hl+],a
    ld b,31
.l: ld a,[hl]
    adc a,0
    ld [hl+],a
    dec b
    jr nz,.l
    ret

; ---- SHA-512 of b bytes at hl (32 or 64, bank 3) and, if c=1, the message; result in wHash ----
SgHash:
    ld a,b
    ld [wTotal],a
    xor a
    ld [wTotal+1],a
    ld [wRem],a
    ld [wRem+1],a
    ld a,c
    or a
    jr z,.nomsg
    ld a,[$C000]
    ld [wRem],a
    add a,b
    ld [wTotal],a
    ld a,[$C001]
    ld [wRem+1],a
    adc a,0
    ld [wTotal+1],a
.nomsg:
    ld de,wW
.pre:
    ld a,[hl+]
    ld [de],a
    inc e
    dec b
    jr nz,.pre
    push de
    xor a
    ld [wMsgP],a
    ld a,$d0
    ld [wMsgP+1],a
    ld hl,SgShaIV
    ld de,wHash
    ld b,64
.iv:
    ld a,[hl+]
    ld [de],a
    inc e
    dec b
    jr nz,.iv
    pop de
.fill:                          ; de = place in the block, e=0: full
    ld a,e
    cpl
    inc a
    ld b,a                      ; room 1..128
    ld a,[wRem+1]
    or a
    jr nz,.room
    ld a,[wRem]
    cp b
    jr nc,.room
    ld b,a                      ; the rest is shorter
.room:
    ld a,b
    or a
    jr z,.pad                   ; nothing left and room in the block
    ld a,[wRem]
    sub b
    ld [wRem],a
    ld a,[wRem+1]
    sbc a,0
    ld [wRem+1],a
    ld a,[wMsgP]
    ld l,a
    ld a,[wMsgP+1]
    ld h,a
.copy:
    svbk 1
    ld c,[hl]
    inc hl
    svbk 3
    ld a,c
    ld [de],a
    inc e
    dec b
    jr nz,.copy
    ld a,l
    ld [wMsgP],a
    ld a,h
    ld [wMsgP+1],a
    ld a,e
    or a
    jr nz,.pad
    call SgShaBlock
    call SgTick
    ld de,wW
    jr .fill
.pad:
    ld a,$80
    ld [de],a
    inc e
    jr z,.over
    ld a,e
    cp $f1
    jr c,.zero
    xor a                       ; no room for the length
.z1:
    ld [de],a
    inc e
    jr nz,.z1
.over:
    call SgShaBlock
    ld de,wW
.zero:
    xor a
.z2:
    ld [de],a
    inc e
    jr nz,.z2
    ld a,[wTotal]               ; length in bits, below 65536
    ld l,a
    ld a,[wTotal+1]
    ld h,a
    add hl,hl
    add hl,hl
    add hl,hl
    ld a,h
    ld [wW+126],a
    ld a,l
    ld [wW+127],a
    call SgShaBlock
    jp SgTick

INCLUDE "field.inc"
INCLUDE "const.inc"
SgCodeImage:
LOAD "signer code in RAM", WRAMX[$D300], BANK[4]
INCLUDE "wram.inc"
ENDL
SgCodeImageEnd:
ASSERT SgCodeImageEnd-SgCodeImage <= vFG-vCode

SECTION "t38", ROMX, BANK[16], ALIGN[8]
SgT38:
FOR V,256
    db LOW(V*38)
ENDR
FOR V,256
    db HIGH(V*38)
ENDR

; The same bytes at the same place in banks 16, 17 and 18: so the code goes on when the bank changes
MACRO shadriver
    ld a,SHABANK
    ld [$2000],a
    call SgShaStart
    call SgRounds16
    ld a,4
.l\@:
    ld [wGrp],a
    ld a,SHABANK+1
    ld [$2000],a
    call SgSched16
    ld a,SHABANK
    ld [$2000],a
    call SgRounds16
    ld a,[wGrp]
    dec a
    jr nz,.l\@
    call SgShaEnd
    ld a,BANK(Sign)
    ld [$2000],a
    ret
ENDM
SECTION "sha driver 16", ROMX[$7FC0], BANK[16]
SgShaBlock:
    shadriver
SECTION "sha driver 17", ROMX[$7FC0], BANK[17]
SgShaBlock17:
    shadriver
SECTION "sha driver 18", ROMX[$7FC0], BANK[18]
SgShaBlock18:
    shadriver

SECTION "sha rounds", ROMX[$4000], BANK[17]
SgShaStart:
    ld a,HIGH(SgShaK)
    ld [wKH],a
    ld hl,wHash
    ld de,wS+8
    ld b,64
.l: ld a,[hl+]
    ld [de],a
    inc e
    dec b
    jr nz,.l
    ld hl,wHash+8               ; b xor c for the first round
    ld de,wHash+16
    ld b,8
.x: ld a,[de]
    xor [hl]
    inc l
    inc e
    push hl
    ld h,HIGH(wS)
    push af
    ld a,l
    add a,LOW(wS+$68)-LOW(wHash+9)
    ld l,a
    pop af
    ld [hl],a
    pop hl
    dec b
    jr nz,.x
    ret
SgShaEnd:                         ; state += working words
    ld hl,wHash+63
    ld de,wS+71
    ld c,8
.w: ld b,8
    or a
.b: ld a,[de]
    adc a,[hl]
    ld [hl-],a
    dec de
    dec b
    jr nz,.b
    dec c
    jr nz,.w
    ret
SgRounds16:
    ld a,LOW(wW)
    ld [wWO],a
    call SgRounds8
    ld hl,wKH
    inc [hl]
    ld a,LOW(wW)+64
    ld [wWO],a
    call SgRounds8
    ld hl,wKH
    inc [hl]
    ret
INCLUDE "sha.inc"
INCLUDE "shak.inc"

SECTION "sha schedule", ROMX[$4000], BANK[18]
INCLUDE "shasched.inc"

SECTION "inversion tables", ROMX[$4000], BANK[MISCBANK]
INCBIN "misc.bin"
FOR N,5
SECTION "divsteps {d:N}", ROMX[$4000], BANK[STEPBANK+N]
INCBIN "step.bin",N*$4000,$4000
ENDR
FOR N,8
SECTION "products {d:N}", ROMX[$4000], BANK[MULBANK+N]
INCBIN "mul.bin",N*$4000,$4000
ENDR
FOR N,78
SECTION "multiples {d:N}", ROMX[$4000], BANK[COMBBANK+N]
INCBIN "comb.bin",N*$4000,$4000
ENDR
