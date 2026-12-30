; between the reader's window of rows (lean/OUTPUT.md) and the screen
CountLines:             ; -> wCount.
  ld a, 2
  ldh [rSVBK], a
  ld a, [$D001]
  ld [wCount], a
  ld a, [$D002]
  ld [wCount+1], a
  ld a, 5
  ldh [rSVBK], a
  ret

; makes sure that the rows wFirst .. wFirst+PAGE_ROWS-1 lie in the window
EnsureWindow:
  ld a, 2
  ldh [rSVBK], a
  ld a, [$D003]
  ld e, a
  ld a, [$D004]
  ld d, a               ; de = first row of the window
  ld a, 5
  ldh [rSVBK], a
  ld a, [wFirst]          ; hl = wFirst - first
  sub e
  ld l, a
  ld a, [wFirst+1]
  sbc d
  ld h, a
  jr c, .before
  or a
  jr nz, .after
  ld a, l
  cp 64-PAGE_ROWS+1
  ret c
.after                  ; new window starts here
  ld a, [wFirst]
  ld e, a
  ld a, [wFirst+1]
  ld d, a
  jr .read
.before                 ; new window ends with this page
  ld a, [wFirst]
  sub 64-PAGE_ROWS
  ld e, a
  ld a, [wFirst+1]
  sbc 0
  ld d, a
  jr nc, .read
  ld de, 0
.read
  push de
  TEXT 0, 17, P_BAR, " ONE MOMENT         "
  call Show
  call Frame
  call Frame
  pop de
  di
  ld a, 1
  ldh [rSVBK], a
  ld a, BANK(ReadAt)
  ld hl, ReadAt
  call CallBank
  jp SettleIrq

; de = row -> wLine (20 characters), wLinePal
GetLine:
  ld a, 2
  ldh [rSVBK], a
  ld a, [$D003]
  ld l, a
  ld a, e
  sub l
  and 63                ; EnsureWindow took care of the rest
  ld l, a
  ld h, 0
REPT 5
  add hl, hl
ENDR
  ld a, l
  and $E0
  ld l, a
  ld a, e
  push hl
  ld hl, $D003
  sub [hl]
  pop hl
  and $38
  rrca
  rrca
  rrca
  ld h, a
.low
  ld de, $D020
  add hl, de
  ld a, [hl+]
  push hl
  and $0F
  cp 8
  jr c, .known
  xor a
.known
  cp 6
  jr nz, .calm
  push af
  ld a, 1
  ld [wWarn], a
  pop af
.calm
  ld hl, .palettes
  add l
  ld l, a
  adc h
  sub l
  ld h, a
  ld a, [hl]
  ld [wLinePal], a
  pop hl
  ld de, wLine
  ld b, 20
  call CopyB
  ld a, 5
  ldh [rSVBK], a
  ret
.palettes               ; style 0..7: ?, head, what it does, label, value, address, warning, hex
  DB P_TEXT, P_BAR, P_SEL, P_RED, P_TEXT, P_TEXT, P_WARN, P_DIM

ReasonText:             ; a = code -> hl = text in rows of at most 18
  cp 12
  jr c, .in
  xor a
.in
  add a
  ld hl, .table
  add l
  ld l, a
  adc h
  sub l
  ld h, a
  ld a, [hl+]
  ld h, [hl]
  ld l, a
  ret
.table
  DW .r0, .r1, .r2, .r3, .r4, .r5, .r6, .r7, .r8, .r9, .r10, .r11
.r0
  DB "THE READER GAVE A\nREASON THAT THIS\nSCREEN DOESN'T\nKNOW.", 0
.r1
  DB "IT STOPS IN THE\nMIDDLE. A PART OF\nIT IS MISSING.", 0
.r2
  DB "A LENGTH IS\nWRITTEN IN A WAY\nTHAT IS WRONG.", 0
.r3
  DB "ITS VERSION IS NOT\nKNOWN HERE.", 0
.r4
  DB "MORE BYTES STAND\nBEHIND ITS END.", 0
.r5
  DB "THE NUMBERS OF\nSIGNERS AND KEYS\nCAN'T BE TRUE.", 0
.r6
  DB "IT CALLS A PROGRAM\nTHAT IS NOT IN ITS\nLIST.", 0
.r7
  DB "IT USES AN ACCOUNT\nTHAT IS NOT IN ITS\nLIST.", 0
.r8
  DB "IT USES SETTINGS\nTHAT ARE NOT KNOWN\nHERE.", 0
.r9
  DB "IT IS LONGER THAN\n4096 BYTES.", 0
.r10
  DB "A LOOKUP TABLE IS\nNAMED BUT NOT\nUSED.", 0
.r11
  DB "IT HAS MORE THAN\n256 ACCOUNTS.", 0
