# The format of a window (version 3)

A window is a folder with N consecutive slots behind the slot P, the *parent*. All numbers are little endian. `reread/` reads these files as this page describes them, with code of its own.

| file | content |
|---|---|
| `slots.idx` | one row of 384 bytes per slot: row 0 = the parent slot P, then P+1 ... P+N. Row i is slot P+i, always |
| `blocks.bin` | the blocks, each at a multiple of 8, zeros between them |
| `receipts.bin` | one record of 72 bytes per transaction, in the order of the ledger |
| `accounts.idx` | one row of 104 bytes per account that the hour can touch, sorted by address, no address twice |
| `accounts.bin` | the data of the accounts that are present, each at a multiple of 8, zeros between them, in the order of `accounts.idx` |
| `parent/` | the state of the bank of slot P apart from its accounts (below) |
| `window.json` | counts, sums, where everything comes from, SHA-256 of every other file |
| `SHA256SUMS` | only in a window that was closed after it was made: the sums of all files, also of `window.json` |

## slots.idx, 384 bytes
| at | type | field |
|---|---|---|
| 0 | u64 | slot |
| 8 | u64 | slot of the parent block. With skipped slots in between it is not slot-1 |
| 16 | u32 | flags: 1 = skipped, all other fields are 0; 2 = the block is packed, always set for a block; 4 = row 0 |
| 20 | u32 | number of components of the block |
| 24 | u64 | place in blocks.bin |
| 32 | u64 | length there (packed, without the zeros behind it) |
| 40 | u64 | number of its first transaction = record in receipts.bin |
| 48 | u32 | transactions. **Can be 0** |
| 52 | u32 | entries, the tick included |
| 56 | u32 | failed transactions (error length > 0) |
| 60 | u32 | signatures |
| 64 | u64 | compute units, sum of the records |
| 72 | u64 | block height (counts blocks, not slots) |
| 80 | i64 | block time in seconds = time of the footer in ns / 10^9 |
| 88 | u16 | place of the leader in the leader schedule list (`parent/ranks.json`) |
| 90 | u16 | rank of the leader in the published rank map |
| 92 | u32 | 0 |
| 96 | 32 | leader: identity |
| 128 | 32 | leader: vote account |
| 160 | 32 | block id |
| 192 | 32 | block id of the parent block (from the header) |
| 224 | 32 | bank hash (from the footer) |
| 256 | 32 | blockhash = hash of the last entry |
| 288 | u32, u32 | length of the header marker, length of the footer marker |
| 296 | u64 | length of the block unpacked |
| 304 | 80 | 0 |

Row 0 has only slot, parent slot, flags, height, time, leader and the hashes. Everything about its content (components, places, counts, units, lengths at 20 to 71 and 288 to 303) is 0.

## A block in blocks.bin
One zstd frame (level 3, content size in the frame, no checksum). Unpacked: `u32 n`, `u32 length[n]`, zeros up to a multiple of 8, then the n components one directly behind the other, each exactly
the bytes of a data set of the ledger, that is wincode of `solana_entry::block_component::BlockComponent`:
- an entry batch: `u64 count` (not 0), then the entries: `u64 num_hashes`, hash (32), `u64 number of transactions`, transactions;
- a marker: `u64 0`, then the `VersionedBlockMarker`.

Order: header, entry batches with the transactions, footer, last batch with one entry, the tick. n = entry batches + 3. A block without transactions has 3 components: header, footer, tick.
There is one tick per block and `num_hashes` is 1 in every entry. Transactions come in three formats: legacy, version 0 (with lookup tables), version 1 (first byte 0x81, limits in the message,
signatures behind it, up to 4,096 bytes).
The borders of the batches are those of the leader: the archive says at which entry a data set ended. It holds header and footer apart from the entries and does not say where they stood;
they are put where Agave demands them.

## receipts.bin, 72 bytes
| at | type | field |
|---|---|---|
| 0 | u8 | length of the error, 0 = success |
| 1 | 15 | the error, bincode of `TransactionError`, zeros behind it |
| 16 | u64 | fee |
| 24 | u64 | balance of the payer afterwards |
| 32 | u32 | compute units |
| 36 | u32 | flags: 1 = the log was cut (10,000 bytes); 2 = the archive has no log at all; 4 = the archive has no inner instructions at all |
| 40 | 8 | logs |
| 48 | 8 | inner instructions |
| 56 | 8 | return data |
| 64 | 8 | loaded addresses |

Flags 2 and 4 come together and mean: the fee was taken but the transaction did not run (Agave: `FeesOnly`; it records None there, not an empty list). Units are 0 then; an engine must say
"none" too. The digest is that of an empty list.

The last four are the first 8 bytes of SHA-256 over:
- logs: for every line that is left after the cut: `u32 length`, bytes. The cut is that of Agave: a line that would bring the sum of the bytes to 10,000 or more is left out and "Log truncated" stands once in its place;
- inner instructions: for every outer instruction whose list is not empty: `u32 index, u32 count`, then for each: `u32 program index, u32 n, accounts, u32 n, data, u32 stack height`;
- return data: one byte 0 if there is none, else one byte 1, program (32), `u32 n`, data;
- loaded addresses: `u32 n`, the writable ones, `u32 n`, the readonly ones, each in the order of the lookups.

## accounts.idx, 104 bytes
| at | type | field |
|---|---|---|
| 0 | 32 | address |
| 32 | 32 | owner |
| 64 | u64 | lamports |
| 72 | u64 | rent epoch |
| 80 | u64 | place in accounts.bin (also set, to the running place, when the data is empty) |
| 88 | u32 | data length |
| 92 | u8 | executable |
| 93 | u8 | 1 = present at the end of slot P; 0 = looked for in the whole snapshot and not there, all fields 32 to 93 are 0 |
| 94 | u16 | why it is on the list, bits: 1 named by a transaction (directly or by a lookup), 2 lookup table, 4 ProgramData, 8 sysvar, loader, builtin or other fixed account, 16 feature, 32 vote account of the epoch, 64 credited at the end of a block, 128 mint that only a receipt names |
| 96 | u64 | slot of the account file of the snapshot that held it |

One list for everything: features, vote accounts, sysvars, genesis certificate and reward state are ordinary rows. The ProgramData of every program on the list is there too; of a program that was closed
before, it is there as absent (the window behind 484198446 has one, and it is called). Not on the list are only ProgramData addresses of accounts that are no programs.
An address that is asked for and is not on the list means that the engine does something that the chain did not do (or that the list is wrong): stop, do not take it for absent.

## parent/
| file | content |
|---|---|
| `parent.json` | fields of the bank of slot P: slot, parent slot, hashes, block id, height, capitalization, accounts data length, archive with size and etag |
| `hashes.json` | blockhash queue, 301 rows `{hash, fee}`, oldest first; the last one is the blockhash of row 0 |
| `roots.bin` | the 300 newest roots, u64, newest first (P itself) |
| `schedule-E.bin` | leader schedule of the epoch: u16 per 4 slots, index into `ranks.json` |
| `ranks.json` | validators of the epoch: rank, vote account, identity, stake, collector |
| `mainnet-rank-map-E.json` | the published rank map with the BLS keys; the order differs from `ranks.json` where stakes are equal |
| `status_cache` | the file of the snapshot |
| `bank-header.bin` | the bank file of the snapshot |
| `metadata-only/*.tar.zst` | version, bank file and status cache as a snapshot archive without accounts, for Agave's own reader |

## Reading it
- `bin/reread check DIR` reads a whole window without replaying it.
- `data/receipt.py SLOT INDEX --dir=DIR` prints the full receipt of a transaction, read again from the block archive; `receipt.py SLOT` lists a block; `receipt.py --check SLOT ...` compares a
  block with the window.
