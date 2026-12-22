# The two learned files

The files are older than the name Fang: `rattlesnake` is Fang, and `rattlesnake-engine` is its compiler alone.

rattlesnake can read two small files with facts about programs that it has seen before. They change the order and the shape of the machine code, never
a result: every memory access is still checked, by a joined check or by its own, whatever the files say. The contestants with `-nofiles` in their name run without them and stand in the same table.

Both files were made from **16 blocks only**, slots 483398302 to 483398317. These blocks are not in the race. They lie 800,000 slots before the raced ones, 2.0 days by the clock of the chain.
They were finished at 03:48 on the day of the race. The raced blocks came onto our disk later: the first of the 128 at 05:47, the others from 07:08 on.

| file | content | size | SHA-256 |
|---|---|---|---|
| `kind.bin` (shipped as `kind.bin.xz`, unpacked by `race.py`) | which parts of a program run for which kind of instruction | 68.8 MB | `6e6b8dd56a84e948555d6be6e75e3d848c6793dc0cfc470820f6312f64a3b0ce` |
| `split8.txt` | 64 places in programs where one check for several memory accesses is not worth it | 1.5 kB | `8eaa66bd2a58fea026b2e66845d9cd9ba2de3434072a461ff2f1f6d16c5c127f` |

## kind.bin

For each of 282 programs (279 of them ran in these blocks): a 64-bit hash of the program, and for each of its basic blocks (5.7 million in all) how many of the 23,569
runs went through it (0 for most; 421,242 blocks ran at least once) and for which kinds of instruction it is usual. The kind of a run is the first byte of its instruction data, which is
where most programs keep the number of the instruction. "Usual" means: at least 34 % of the runs of this kind went through the block.

The compiler puts the blocks of one kind next to each other and moves everything else out of the way. At the entry of a program it also asks the processor to fetch the usual
code of this kind.

Format, little endian, one record after the other: key `u64`, number of blocks n `u32`, number of kinds m `u32` (at most 64, the most used ones), m times (kind `u32`, runs `u32`;
kind 256 = no data), n times runs `u32`, n times a set `u64` (bit j: usual for kind j).

## split8.txt

The compiler joins the checks of several memory accesses that hang on the same pointer. If the joined check fails, the accesses are checked one by one, which is slow but right.
At the 64 places in this file the joined check failed at least 8 times in the 16 blocks although every single access was allowed (they lie in different regions). There the checks are not joined.
One line per place: key of the program, number of the instruction.

## Making them again

```
race/learned/make.py blocks/SLOT out/
```

replays a window twice with rattlesnake (once with a trace of the basic blocks, once with counters) and writes both files.

After the race we ran it again on the same 16 blocks, with rattlesnake built from this folder. The content came out the same: equal counts and equal sets for all 279 programs that ran, and the same 64 places. The files
are not equal byte for byte. Programs and places stand in another order, and the raced `kind.bin`, which was made with an earlier version of the engine, names two more programs that never ran.
The snapshot before these 16 blocks is no longer on the public server, so nobody can repeat this today without our copy. A window of your own gives other files.

The files get old: a program that changes after them has another hash and is not found any more, and then runs with the guess from its text. In the race, two days later, rattlesnake was 4.38 times as fast as Agave with the files and 4.12 times without them.

The files are looked up with a plain 64-bit hash that is easy to forge. That is one of the reasons why this prototype must not run in a validator.
