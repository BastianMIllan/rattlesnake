# The hour: blocks, receipts, accounts

A window is a folder with consecutive slots of mainnet and everything that a replay of them needs: the blocks, the recorded result of every transaction, and the state of every
account that they can touch, as it was before the first block. [`FORMAT.md`](FORMAT.md) describes the files, byte by byte.

## The three windows

| | the race | the second hour | open during development |
|---|---:|---:|---:|
| snapshot at slot | 484398596 | 484598649 | 484198446 |
| slots | 484398597 to 484414980 | 484598650 to 484615033 | 484198447 to 484214830 |
| time of the blocks (UTC) | 22 December 2026, 00:22:02 to 01:21:17 | 22 December 2026, 12:23:40 to 13:22:55 | 21 December 2026, 12:19:57 to 13:19:07 |
| epoch | 1121 | 1121 | 1120 |
| blocks, skipped slots | 16,367, 17 | 16,380, 4 | 16,384, 0 |
| transactions | 7,770,941 | 5,432,340 | 4,630,946 |
| of them failed on the chain | 3,025,274 | 1,633,804 | 1,413,709 |
| signatures | 8,186,201 | 5,777,346 | 4,949,597 |
| compute units | 312,024,223,809 | 238,347,803,689 | 186,220,507,661 |
| bytes of the blocks, unpacked | 9.8 GB | 5.5 GB | 5.0 GB |
| accounts on the list: present, absent | 935,748, 1,318,343 | 1,000,123, 1,015,170 | 749,138, 1,125,420 |
| bytes of account data | 2.1 GB | 2.2 GB | 2.1 GB |
| programs of the upgradeable loader among them | 1,809 | 1,824 | 1,803 |
| size of the folder | 5.9 GB | 4.9 GB | 4.5 GB |

[`windows/`](windows) has their descriptions with the SHA-256 of every file. None of them contains the border of an epoch.

The window after slot 484198446 was open the whole time: mistakes and slow places were found with it, and its first 64 slots were used to tune the engines. The other two were collected in the same way and then locked. Their blocks
were not replayed, and nobody looked at their contents, before the engines, the settings and the [rules](../RULES.md) were frozen; the rules also say what was known about them. They name each window by one number, the SHA-256 of [the list](windows) of its files:

```sh
sha256sum data/windows/484398596.sha256 data/windows/484598649.sha256
e172f4854a787c2c40ddfd83c8576271976b669fcc3a991a170a8739df17e4ed
814f52a5515418bc557ceab044a0d10871a85cc01843e373838cf7d5217e359c
```

## Make a window yourself

```sh
./setup.sh data                                     # hourtool and reread, 1 GB in work/
data/hour.py SNAPSHOT 16384 windows/SLOT            # SNAPSHOT: a name like snapshot-SLOT-HASH.tar.zst from https://snapshots.vx.tools/v1/status
data/hour.py compare windows/SLOT data/windows/SLOT.sha256      # if it is one of ours
```

It needs Linux, Python 3.9 or newer with the package `cryptography`, and libzstd. If it stops, the same command goes on where it stopped. Nothing needs an account or a key. `192` instead of `16384` makes a small window, but the snapshot has to be read as a whole for that, too. For the first window this was:

| step | what it does | read from the network | time |
|---|---|---:|---:|
| `index`, `head`, `parent` | the place of every block in the archive; bank, status cache and leader schedule from the beginning of the snapshot; the bank hash is computed from them again | less than 0.1 GB | 1 minute |
| `blocks`, `assemble` | the blocks in pieces of 32 slots, each checked and made small at once | 11.2 GB | 8 minutes |
| `want`, `snapshot`, `accounts` | one pass over the whole snapshot. It is never stored: only the accounts of the list are kept | 127 GB | about 85 minutes |
| `window`, `check`, `sums` | the description, the [second reader](#the-second-reader), the SHA-256 of all files | - | 2 minutes |

It needs about 14 GB of room on the disk while it runs, and the finished window has 4.5 GB; `hour.py` says at the start how much it will be. The program that searches the snapshot needs about 2.5 GB of memory. These servers belong to others, who offer them for free, so please make a window once and keep it. A window has to lie in one epoch, and
the archive of that epoch has to reach its end.

## Can I get the same hour?

**Yes, as a download.** The window of the race lies at the [release `one-hour`](https://github.com/BastianMIllan/rattlesnake/releases/tag/one-hour) of this repository, in two files with together 2.4 GB:

```sh
data/download.sh                    # -> windows/484398596; needs curl, xz, and 9 GB of disk while it unpacks
```

It checks every part, unpacks them, and compares every file of the window with [our list](windows). After a stop the same command goes on.

These are public data of the chain: the blocks and receipts come from the archive of [Old Faithful](https://docs.old-faithful.net), the accounts and the bank before the first block from the public snapshot of slot 484398596. That snapshot stays on its server for some days only.
As long as it is there you can make the same window from the beginning. Every file comes out with the SHA-256 of our list, but for two that depend on the version of zstd; `compare` leaves these out:

```sh
data/hour.py snapshot-484398596-BTiyQTaVTsKD8SjjUq9gpfiTdwSsbio85efgtemFMjHw.tar.zst 16384 windows/484398596      # the raced hour
data/hour.py compare windows/484398596 data/windows/484398596.sha256
```

Or take another hour, after a newer snapshot: the tools, the checks and the programs are the same, only the blocks are others.

The blocks and receipts stay public in any case: Old Faithful keeps the whole history of the chain. The archive of an epoch is one file (344 GB for epoch 1120), and its index says where every
slot lies, so `hour.py` reads only what belongs to the window.

A wrong account that a block writes would show in the bank hash of that block; the next section says what else is checked, and what is not. `bin/reread check` and the replay with stock Agave need nothing but the window.

## Why the data are right

Nothing here has to be believed. Each part is checked by something that does not come from us.

- **Every object of the block archive** is stored under the SHA-256 of its content, and `hourtool` computes it again. The hashes of the entries form a chain from the first block to the last. Every signature is
  checked. Every block names the block before it.
- **The bank before the first block**: `parenthash.py` computes its bank hash again from the fields in the snapshot. One of them is the lattice hash of all accounts of the chain, whose checksum is in the name of the snapshot.
- **The accounts**: the archive records the balance of every account that a transaction names, before and after it. The balance before the first use in the window must be the one in the snapshot
  (1,851,529 accounts in the first window, no difference).
- **The replay with stock Agave** is the last word. After every block it must give the bank hash that the leader wrote into the block's footer. Every validator makes the same comparison and refuses the block if it differs.
  The bank hash covers the hash of all accounts, so a wrong lamport or a wrong byte in any account that a block writes shows in the same block.
- What this does not cover: an account that is only read, and whose wrong content would change neither a result nor a log. It would then not matter for the replay either.

An account of the snapshot that no transaction names, no lookup resolves and no part of the bank asks for is not in the window. For the replay program it does not exist.

## The second reader

`bin/reread check windows/SLOT` reads a finished window again. It is a second program: it reads the files as `FORMAT.md` describes them and shares no line with `hourtool`, no crate of Agave and none of the Solana SDK. (The same people wrote both, so
an error of thought could stand in both. What covers that is the replay with stock Agave.) `hour.py` runs it at the end, and `reread pieces` besides, which compares the accounts with the pieces of the snapshot once more. It checks what can be checked without replaying: every signature, every hash of an entry, every fee, the slot and block that a certificate names, the leaders against the schedule, the lookups against the tables, the balances of the payers from
transaction to transaction, every place and every length. For the first hour that took about a minute.

```sh
bin/reread cut windows/484198446 work/small 12      # a small window: the first 12 blocks and their accounts
bin/reread selftest work/small work/planted         # plants 36 errors into copies of it, one each, and says whether they were found
```

The small window is for `selftest` only. It has no `window.json`. Without that file the replay does not start, and `reread check` only with `sums=0`. To replay 12 slots, take the whole window and `--slots=12`.

`data/receipt.py SLOT INDEX --dir=windows/SLOT` prints the full receipt of one transaction, read again from the archive by a third way. That is the tool for finding out what a difference is.

## Files

| file | |
|---|---|
| `hour.py` | the whole way, step by step; calls the others |
| `download.sh` | the raced hour as a finished window, from the release of this repository |
| `fetch.py`, `snap.py` | blocks and snapshot, in ranges on several connections |
| `hourtool/` | makes the files of a window from the pieces, with every check that a single piece allows |
| `fixed.py` | the accounts that a bank uses although no transaction names them |
| `rankmap.py`, `parenthash.py`, `parts.py`, `finish.py`, `common.py` | small steps |
| `reread/` | the second reader |
| `receipt.py` | one receipt, or one block, from the archive |
| `windows/` | what our windows are: counts, sources and SHA-256 sums |

`hour.py` also uses `collect.py` and `carlib.py` of the [first race](../../block-race/blocks).
