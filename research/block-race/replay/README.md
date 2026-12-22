# The replay program

All contestants share this program. It uses Agave 4.5.1 as a library, builds the state before the first block and replays recorded blocks on one thread.
Every contestant compiles it against its own changed crates; `../engines/NAME/replay.patch` has the lines that differ. `../race/race.py` starts it.
[`../race/README.md`](../race/README.md) says what is inside the clock.

| file | what it does |
|---|---|
| `src/main.rs` | the main loop. `tight` is the timed part. After each block Agave computes the bank hash, and the program stops if it is not the one of the chain |
| `src/judge.rs` | the judge: compares each result with the recorded one, field by field. With `RS_AUDIT=1` it also changes one value after the other in every receipt and checks that it notices. `race.py --plant` plants a mistake in the blocks or in the accounts |
| `src/window.rs`, `src/car.rs` | read a window (`../blocks`). Every file must have the SHA-256 of the list, every byte of a block must be understood |
| `src/warm.rs` | compiles all programs that the blocks use, before the clock, with Agave's own loader |
| `src/prior.rs` | the transactions of the 300 blocks before the window, so that a repeated one is refused. `types.rs`, which it includes, is part of a file of Agave; `setup.sh` takes it from the published crate |
| `src/verified.rs`, `src/raw.rs`, `src/affinity.rs` | signature checks, the clock, the processor |
| `src/fastalloc.rs` | the memory allocator of all contestants of the race. The feature `jemalloc` takes Agave's instead |
| `src/hugetext.rs` | `RS_HUGETEXT=1`: the code of this program on 2 MB pages |
| `chain/` | two public files about the start of the present consensus of Solana, needed for every window. They are unchanged copies from the Old Faithful archive: [genesis certificate](https://files.old-faithful.net/1064/mainnet-genesis-cert.json), [rank map of epoch 1064](https://files.old-faithful.net/1064/mainnet-rank-map-1064.json) |
| `other-machine.patch` | the only change since the race: which processors may be used was fixed in the program, now `race.py` says it. `RACED=1 ./setup.sh` leaves it out |

**Not used in the race:** `pump.rs`, `router.rs`, `cpi_native.rs`, `bulk.rs`, `guard.rs`, `ranges.rs`, `marker.rs`, `positive.rs`, `bank_image.rs`, `measure.rs` and `stores.rs` are left from
older experiments, some of them with hand-written code for single programs. They do nothing unless `PUMP_ENGINE` or `SLOT_WORKER` is set or the program is built with `save_observer`. The race sets none
of these, and `race.py` passes only its own settings to a run. They are here because these are the raced files. "The lab" in a comment of `main.rs` is our earlier replay program.
