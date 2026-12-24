# Replay it with Agave's own program

The race runs in a replay program that we wrote, and in our own format of the data. You need to trust neither: `agave-ledger-tool` from a release of Agave, the unchanged program, replays the same blocks from the same accounts.
It checks what a validator checks when it replays its ledger, among other things signatures, the chain of hashes, the certificates and the cost limits. After every block it compares the bank hash with the one that the leader wrote into the footer, and stops at the first that differs.

We did this with the first 128 slots of the raced hour, 484398597 to 484398724, and `agave-ledger-tool` 4.5.0: all 128 bank hashes are those of the chain.

## Do it yourself

You need `agave-ledger-tool` and `genesis.bin`:

- The program is in the [releases of Agave](https://github.com/anza-xyz/agave/releases), or you build it from the source. We used the one of release 4.5.0, `src:889c59a6`.
- `genesis.bin` is in `genesis.tar.bz2`, which `http://api.mainnet-beta.solana.com/genesis.tar.bz2` and other RPC nodes hand out. Its SHA-256, written in base 58, is the name of mainnet: `5eykt4UsFv8P8NJdTREpY1vzqKqZKvdpKuc147dw2N9d`.

`ledger` makes the folder from a [window](../data/README.md), with as many of its blocks as you like. It needs a C++ compiler and libclang (Ubuntu: `g++` and `libclang-dev`), because Agave keeps its blocks in RocksDB:

```sh
../setup.sh ledger
../bin/ledger ../windows/SLOT my-ledger --slots=128 --genesis=genesis.bin
ulimit -n 1000000
./verify.py agave-ledger-tool my-ledger
```

`verify.py` runs this, and then compares the list that the tool writes (`--record-slots`) with the bank hashes of the chain in `slots.idx`:

```sh
agave-ledger-tool --ledger my-ledger verify --use-snapshot-archives-at-startup always --limit-load-slot-count-from-snapshot 1000000 --abort-on-invalid-block --record-slots bank-hashes.json
```

With the accounts of the whole open hour and `--data-only`, a folder for 128 slots has 620 MB: 554 MB are the snapshot archive, 66 MB the packets. `ledger` needed 3.5 GB of memory to make it, `agave-ledger-tool` 4.1 GB to replay it. The packets of all 16,384 slots would take about 8.5 GB (estimated, we have not tried it).

## What `ledger` puts into the folder

A snapshot archive with the bank before the first block and the accounts of the window, written by Agave's own function for snapshots, and a block store with the blocks, cut into packets by Agave's own function. The archive has the same name as the public snapshot of that slot,
because the name is made from the hash of all accounts that the bank carries; do not mix the two up. Some things the window cannot give:

- **The snapshot has only the accounts that these blocks use.** So the sum of all lamports and the hash of all accounts cannot be right, and the tool would refuse to start. `--limit-load-slot-count-from-snapshot`, made for tests with a part of a snapshot, turns these two comparisons off;
  the number is higher than the number of slots in the snapshot, so nothing is left out. The bank hashes still depend on the accounts: the bank before the first block brings the hash of *all* accounts of mainnet along, and each block takes the old content of every account that it writes
  out of this hash and puts the new one in. If one byte of such an account were wrong, every bank hash from there on would be wrong. An account that is missing, or that is only read, is noticed if it changes what a transaction does.
- **The packets are not the original ones.** The archive has the blocks without them. They are signed with a key of ours, which the tool does not look at, and because their fingerprints differ, the id of each block is written into the block store by hand. The id is
  signed by the validators in the certificates that later blocks carry, and the tool checks these signatures. That the id belongs to the content of the block, nobody can check without the original packets. This holds for the race, too.
- **All blocks are marked as final**, as in the ledger of a validator that has seen what came after them.

With `--data-only` the packets for error correction are left out. Replay never reads them, and the folder is much smaller.

## Does it notice mistakes?

`ledger --plant=WHAT:SLOT:N` puts one error into the folder: one bit of a signature, a transaction, an entry, a header, a certificate, the clock or the bank hash in the footer; two parts of a block in the wrong order; or one lamport more on one account. `agave-ledger-tool` found each of them, at the right block: eight blocks, the error in the fourth one. The wrong account lies in the snapshot, and it showed in the first block that writes it.

## Not a contestant

Do not compare the time of this with the race. The tool unpacks a snapshot first, and it reads its blocks as packets from a database. On the first 64 slots of the open hour the replay in the released tool took about a fifth longer than our contestant `agave` (1.24 times as long in the one undisturbed round, 1.15 to 1.24 over all runs).

`rocksdb.patch` changes the published crate `rocksdb` (Apache-2.0). Agave uses a fork of it, and solana-ledger from crates.io does not compile without three small functions of that fork and without its way to hand over a batch of writes. Only `ledger` is built with it. The program from the release has the fork.
