ENTRY(entrypoint)
PHDRS { ro PT_LOAD FLAGS(4); code PT_LOAD FLAGS(1); ram PT_LOAD FLAGS(6); }
SECTIONS { .rodata 0x0 : { QUAD(0) QUAD(0) *(.rodata .rodata.*) } :ro  .text 0x100000000 : { *(.text.entrypoint) *(.text .text.*) } :code
  .data 0x400000060 : { KEEP(*(.header)) *(.data .data.*) } :ram  .bss : { *(.bss .bss.* COMMON) } :ram  _end = .; /DISCARD/ : { *(.comment) *(.note*) } }
