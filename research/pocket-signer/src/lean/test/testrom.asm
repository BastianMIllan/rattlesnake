INCLUDE "../reader.asm"
SECTION "start", ROM0[$100]
  nop
  jp Start
SECTION "main", ROM0[$150]
Start:
  halt
  nop
  jr Start
