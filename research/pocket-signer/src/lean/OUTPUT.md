# What the reader gives to the ui

Call `Read` (bank 1, no arguments). In: message in WRAM bank 1 at $D000, its length u16 LE at $C000. It works like this:
the reader turns EVERY message into a list of rows of 20 characters. The list can be long, so WRAM bank 2 holds a window of 64 rows of it.

| call | what |
|---|---|
| `Read` | reads the message, window starts at row 0 |
| `ReadAt` (bank 1), DE = first row | the same, window starts at row DE (runs the whole reader again, so call it only when you leave the window) |

Both change all registers, use $C100-$C1FF as scratch, and restore SVBK. They need ROM bank 1 to be mapped and leave it mapped.
$C002 = status: 0 = ok, else the refusal code. Also when it is refused there are rows to show (REFUSED + the reason): the ui can show rows always, and must not offer signing if status is not 0.

## WRAM bank 2
| address | content |
|---|---|
| $D000 | status, same as $C002 |
| $D001 | u16 LE number of all rows |
| $D003 | u16 LE number of the first row in the window |
| $D005 | u8 number of rows in the window (0..64) |
| $D020 + 32*k | row k of the window |
| $D900-$DFFF | private to the reader |

One row = 32 bytes: byte 0 = style, bytes 1..20 = 20 ASCII characters ($20-$7E, filled with spaces), bytes 21..31 = 0.

Style (bits 0-3; bit 7 set = this row continues the row above it, same style):
| style | meaning | example |
|---|---|---|
| 1 | section head | `INSTRUCTION 1 OF 3`, `DETAILS`, `END OF MESSAGE` |
| 2 | what it does | `SEND SOL` |
| 3 | label of the next value | `AMOUNT`, `FROM`, `TO` |
| 4 | value | `1.5 SOL` |
| 5 | address in base58 (2 or 3 rows) or `TABLE 1 ENTRY 23` | |
| 6 | warning | `UNKNOWN PROGRAM`, `REFUSED` |
| 7 | data in hex, 10 bytes a row | |

Example (row by row): 1 `LEGACY TRANSACTION`, 3 `FEE PAYER`, 5 address (3 rows), 1 `INSTRUCTION 1 OF 1`, 2 `SEND SOL`, 3 `AMOUNT`, 4 `1.5 SOL`,
3 `FROM`, 5 address, 3 `TO`, 5 address, 1 `DETAILS`, ... 1 `END OF MESSAGE`.

A good page break is a row of style 1. Every signer screen should come after `END OF MESSAGE` was reached.

## Refusal codes
1 ends in the middle of a field; 2 a length is not in its shortest form; 3 unknown version; 4 bytes behind the end; 5 impossible header;
6 program index wrong; 7 account index does not exist; 8 unknown bits in the v1 mask; 9 longer than 4096 bytes; 10 lookup table without entries; 11 more than 256 accounts.
