; vI = 1/vZ modulo p. 592 divsteps in 74 groups of 8; tables and model in gentab.py. Always the same steps and cycles.
MACRO group_mac          ; number of the entry, page of the operands, place
    ld hl,vT14+3*\1
    ld b,\2
    ld de,\3
    call SgMac
ENDM
MACRO split              ; result, place of the value (its negative stands 34 behind)
    ld hl,\1+1
    ld bc,\2
    ld de,\2+34
    call SgSplit
ENDM
SgInvert:
    ld hl,vZ
    call SgFreeze
    ld hl,vZ
    ld de,vTmp
    call SgCopy32
    xor a
    ld [de],a
    split vTmp-1,vFG+68         ; g = Z
    ld hl,vTmp                  ; f = p
    ld a,$ed
    ld [hl+],a
    ld a,$ff
    ld b,30
.p: ld [hl+],a
    dec b
    jr nz,.p
    ld a,$7f
    ld [hl],a
    split vTmp-1,vFG
    ld hl,vTmp
    xor a
    ld b,32
.z: ld [hl+],a
    dec b
    jr nz,.z
    split vTmp-1,vDE            ; d = 0
    ld a,1
    ld [vTmp],a
    split vTmp-1,vDE+68         ; e = 1
    ld a,$ff
    ld [vZeta],a
    ld [vZeta+1],a
    ld a,74
.loop:
    ld [vCnt],a
    and 7
    call z,SgTick
    call SgStep
    ld hl,vOut
    ld b,20                     ; 80 bytes, the places of f and g
    xor a
.c: REPT 4
    ld [hl+],a
    ENDR
    dec b
    jr nz,.c
    group_mac 0,HIGH(vFG),vOut
    group_mac 1,HIGH(vFG),vOut
    group_mac 2,HIGH(vFG),vOut+40
    group_mac 3,HIGH(vFG),vOut+40
    ld hl,vT14
    ld de,vOut+80
    call SgLow
    group_mac 0,HIGH(vDE),vOut+80
    group_mac 1,HIGH(vDE),vOut+80
    ld hl,vT14+6
    ld de,vOut+120
    call SgLow
    group_mac 2,HIGH(vDE),vOut+120
    group_mac 3,HIGH(vDE),vOut+120
    split vOut,vFG
    split vOut+40,vFG+68
    split vOut+80,vDE
    split vOut+120,vDE+68
    ld a,[vCnt]
    dec a
    jp nz,.loop
    ; f = 1 or -1: d or -d, plus 128*p = 2^262-2432, is positive and below 2^263
    ld a,[vFG+33]
    and 34
    ld l,a
    ld h,HIGH(vDE)
    ld de,vP
    ld a,[hl+]
    add a,LOW(-2432)
    ld [de],a
    inc e
    ld a,[hl+]
    adc a,HIGH(-2432)
    ld [de],a
    inc e
    ld b,30
.f: ld a,[hl+]
    adc a,$ff
    ld [de],a
    inc e
    dec b
    jr nz,.f
    ld a,[hl]
    adc a,$3f
    ld [de],a
    inc e
    xor a
    ld b,31
.g: ld [de],a
    inc e
    dec b
    jr nz,.g
    ld de,vI
    jp SgReduce
