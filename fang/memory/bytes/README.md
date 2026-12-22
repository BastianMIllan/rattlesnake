# Does Fang write these bytes?

[`scan.cpp`](scan.cpp) reads the machine code that Fang has written for a set of programs. It finds every check in it
and compares it, byte for byte, with the check in [`../specs/Code.antt`](../specs/Code.antt). It does the same with the
load or store right behind the check, and it looks for jumps into a check. This is a test, not a proof. And it does not
say whether a check has enough bytes for the loads and stores that come later: no theorem speaks of them.

You need a machine and blocks as [`research/block-race`](../../../research/block-race/README.md) describes them, and
`objdump` from binutils. In the main folder of this repository:

```sh
cd research/block-race
BUILD=0 ./setup.sh agave rattlesnake                                       # the sources
patch -p1 -d work/rattlesnake/patch < ../../fang/memory/engine.patch
./setup.sh agave rattlesnake                                               # the programs
mkdir /dev/shm/code
echo "code $(sed -n 's/^rattlesnake //p' race/contestants.txt) RS_DUMP=/dev/shm/code" >> race/contestants.txt
race/race.py blocks/SLOT code --check                                      # a replay that also writes the machine code
g++ -O2 -std=c++17 -pthread -o scan ../../fang/memory/bytes/scan.cpp
./scan /dev/shm/code/*.g2
```

Now `bin/rattlesnake` is Fang with the patch, and `setup.sh` does not notice this later. To go back to the raced engine,
delete `work/rattlesnake`, run `./setup.sh rattlesnake`, and then `git checkout race/contestants.txt`.

For the 16 blocks of the [main page](../README.md#what-it-covers), the last line of `race.py` has `right: 4710
transactions, 16 bank hashes` in it. The files with the machine code have 435 MB, and `scan` prints this in half a
minute:

```
programs                                                                      280
instructions                                                             60298672
memory checks                                                             2049881
  with the bytes of `check`                                               2049881
  with a load or store right behind it                                    1962145
  with a cold path that calls a routine and comes back                    2049881
checks of an address that is made from the program's r10                    63341

These have to be zero:
checks that begin with the other encoding of `mov` (89)                         0
checks with other bytes                                                         0
`rorx` instructions outside of any check                                        0
checks against the conditions in `IsCheck`                                      0
loads and stores against the conditions in `IsWithin` and `IsSource`            0
loads and stores with other bytes than `load_from` and `store_to`               0
jumps into a check, or past a check to its load or store                        0
places that objdump cannot read                                                 0

All checks have the bytes of the theorems.
```

Other blocks give other numbers, but the second list has to be all zeros. The raced engine, which does not have the
patch, wrote 897,225 of its 2,053,212 checks for these blocks with the other encoding of `mov r11, reg`.
