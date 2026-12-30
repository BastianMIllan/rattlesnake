; memory of the signer: WRAM banks 3 and 4, one word in WRAM0
IF !DEF(SIGNRAM_INC)
DEF SIGNRAM_INC EQU 1
DEF SHABANK EQU 17       ; 17 rounds, 18 message schedule
DEF MISCBANK EQU 19      ; small tables of the inversion
DEF STEPBANK EQU 110     ; 110-114 groups of 8 divsteps
DEF MULBANK EQU 24       ; 24-31 products of two bytes
DEF COMBBANK EQU 32      ; 32-109 multiples of the base point
; bank 3
DEF wSig    EQU $D000    ; 64 bytes, the signature
DEF wPub    EQU $D040    ; 32 bytes, the public key
DEF wSeed   EQU $D060    ; 32 bytes, the secret seed
DEF wHash   EQU $D080    ; 64 bytes, state and result of SHA-512
DEF wKeyA   EQU $D0C0    ; 32 bytes, secret scalar * 2^512 mod L
DEF wS      EQU $D100    ; working words of SHA-512
DEF wW      EQU $D180    ; 128 bytes, block and message schedule
DEF wPrefix EQU $D200    ; 32 bytes, secret prefix
DEF wHashIn EQU $D220    ; unused rest
DEF wKH     EQU $D240    ; page of the round constants
DEF wWO     EQU $D241
DEF wGrp    EQU $D242
DEF wRem    EQU $D243    ; u16, bytes of the message still to hash
DEF wMsgP   EQU $D245    ; u16
DEF wTotal  EQU $D247    ; u16
DEF wHaveSeed EQU $D250  ; "SEED" when wSeed was set by the caller
DEF wHaveKey  EQU $D254  ; "KEY1" when wPub, wKeyA and wPrefix belong to wSeed
DEF wOldBank  EQU $D258
; bank 4
DEF vX EQU $D000
DEF vY EQU $D020
DEF vZ EQU $D040
DEF vT EQU $D060
DEF vQp EQU $D080
DEF vQm EQU $D0A0
DEF vQt EQU $D0C0
DEF vD EQU $D0E0
DEF vA EQU $D100
DEF vB EQU $D120
DEF vC EQU $D140
DEF vE EQU $D160
DEF vF EQU $D180
DEF vG EQU $D1A0
DEF vH EQU $D1C0
DEF vI EQU $D1E0
DEF vP EQU $D200         ; 64 bytes product
DEF vMA EQU $D240        ; 32 bytes multiplier
DEF vK EQU $D260         ; 33 bytes scalar
DEF vN EQU $D290         ; 32 bytes nonce
DEF vTop EQU $D2B0
DEF vWin EQU $D2B1
DEF vNeg EQU $D2B2
DEF vMask EQU $D2B3
DEF vIdx EQU $D2B4       ; u16 table address
DEF vBank EQU $D2B6
DEF vCnt EQU $D2B7
DEF vTmp EQU $D2C0       ; 32 bytes
DEF vCode EQU $D300
DEF vFG  EQU $DC00       ; f, -f, g, -g, 34 bytes each
DEF vDE  EQU $DD00       ; d, -d, e, -e
DEF vOut EQU $DE00       ; four results of 34 bytes, 40 apart
DEF vT14 EQU $DEA0
DEF vZeta EQU $DEB0
ENDC
