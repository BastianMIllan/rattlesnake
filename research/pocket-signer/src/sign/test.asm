; test ROM around the signer
SECTION "start", ROM0[$100]
    nop
    jp Start
SECTION "main", ROM0[$150]
Start:
    jr Start
TestTick:: ret
SECTION "tick pointer", WRAM0[$C0FE]
wTick: DS 2
INCLUDE "sign.asm"
