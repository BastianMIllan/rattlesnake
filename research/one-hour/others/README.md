# The other engines

These are Agave 4.5.1 with another engine for on-chain programs. Everything else is the same as in the contestant `agave`: the replay program, the scheduler with its threads, the signatures, the accounts. So their rows say what the engine
alone changes, and nothing about a complete validator with it.

## Result

| one run each | seconds for the hour | times as fast as Agave as it raced (its median) | processor time, if Agave takes 1 | per block | most memory |
|---|---:|---:|---:|---:|---:|
| Agave with the compiler of Fang | 515.6 | 1.35 | 0.79 | 31.50 ms | 10.8 GB |
| Agave with lean-svm-jit `ec0f91e` in lazy mode, with a repair of ours for fault 1 of [this report](https://github.com/aeyakovenko/lean-svm-jit/issues/16) | 526.7 | 1.32 | 0.81 | 32.18 ms | 11.2 GB |
| Agave with trjitt `7316c4f` (`tiered`) | 536.4 | 1.30 | 1.09 | 32.77 ms | 11.2 GB |
| Agave with trjitt (`tiered`) | 546.9 | 1.27 | 1.11 | 33.41 ms | 11.6 GB |
| Agave with solana-sbpf 0.32.0 | 600.9 | 1.16 | 0.89 | 36.72 ms | 11.2 GB |
| Agave with trjitt `7316c4f` (`lazy`) | 639.0 | 1.09 | 0.93 | 39.04 ms | 10.9 GB |
| Agave with trjitt (`lazy`) | 642.3 | 1.08 | 0.94 | 39.24 ms | 11.4 GB |
| Agave with trjitt `7316c4f` (`quick`) | 704.6 | 0.99 | 0.98 | 43.05 ms | 11.1 GB |

The processor time is that of all threads while the clock ran, also of those on which a library compiles beside the replay. The judge is in it, too; its work is the same for all.

"Agave with the compiler of Fang" has the compiler, its proved checker, and a few lines in Agave's runtime that confirm to the compiler what memory calls cost. It has nothing else of Fang. In its run the checker was asked 9,323 times about the machine code of a program and accepted it 9,323 times; 113 times Agave's compiler made the code, and 0 times the interpreter ran a program. A program that Agave's cache had thrown out is compiled and checked again when it comes back, and counts again. Before that run each of them replayed the whole open hour once, the same program with the same settings, without a clock: every bank hash and every receipt was right.

Of lean-svm-jit the row is here, the setup is not; the [report to its author](https://github.com/aeyakovenko/lean-svm-jit/issues/16) offers it. It ran behind an adapter of ours to `solana-sbpf`. The repair is 36 added lines, written before the four lines that the report proposes. With the four lines alone every bank hash and every receipt of the same blocks was right, too; that run was not timed and has no row here. The row in the table came later than the others, in the evening of 23 December 2026 (UTC-6), when the report was public ([`RULES.md`](../RULES.md#added)). Everything else in the table can be built and started with what is in this folder.

For trjitt our tries on 64 slots before the race ([settings](#settings)) had put `lazy` in the first place. That was wrong for an hour: here `tiered` was the faster mode with both versions, so `tiered` is its result, and `lazy` stands beside it. `quick` compiles whole programs when they are loaded, so it pays for that inside of this hour; with everything compiled before it is trjitt's best mode, 1.23 times as fast as Agave on 64 slots ([below](#settings)). With nothing compiled before, the compiler of Fang was only half as fast as Agave on these 64 slots, because it and its checker start slowly; over an hour that counts less. In the five runs with trjitt 9,471 to 9,697 programs were compiled, none of them by Agave's compiler; trjitt refused none.

**With the better setting of the threads.** Agave and all engines of this table ran with the settings of the race. After it we found [a better one](../README.md#agave-with-the-best-setting-that-we-have-found) for the threads of Agave. These engines have the same threads, and they gain about as much from it as Agave itself, or more. On the first 64 slots of the open hour, with every program compiled before the clock, trjitt `quick` was 1.35 times as fast as Agave with the same setting, Fang's compiler with its checker 1.35, trjitt `tiered` (with four background threads, which is not its best setting) 1.17, solana-sbpf 0.32.0 1.14 and trjitt `lazy` 1.11 (5 rounds). The first two are level. Over the whole hour this was not measured. So please do not hold a time of the table above against the time of Agave with that setting. [The table of their modes](#settings) has more.

## What they are

[The first race](../../block-race/engines/README.md#the-other-projects) says who makes these engines, which commits we took, and under which licences. `build.sh` starts from the crates of that race and applies one patch more:

| program | what is replaced in Agave | changed since the first race, in `NAME/engine.patch` |
|---|---|---|
| `agave-next` | solana-sbpf 0.32.0 from crates.io, unchanged, in place of 0.27.0; five crates of Agave, as far as its new interface needs it | the clocks of that race are out |
| `trjitt` | trjitt as the compiler of solana-sbpf 0.27.0, in the crate for Agave 4.5 that its own repository has. Newer than in the first race: commit `73c23df` | the library and its worker threads start before the clock, as they would when a validator starts; a program that trjitt refuses is compiled by Agave's compiler; the process ends as soon as the replay is over; the other changes are a line of counters at the end of a run and two switches for tests |
| `trjitt-newest` | the same at commit `7316c4f` of 23 December, the newest one when we raced, and solana-program-runtime with the patch from its own repository. With that, Agave clears only the part of the stack and the heap that a program wrote, if trjitt says how much that is; of its modes only `quick` and `full` say it | nearly the same changes as in `trjitt`. Added after the freeze, before anything of it ran on the closed hours |
| `fang-compiler` | solana-sbpf 0.27.0 with the compiler of [Fang](../engine/README.md) and the proved checker, both as in the race, and one place in solana-program-runtime. Nothing else of Fang | new. The place in the runtime tells the compiler that memory calls cost what Agave charges; without this word its own routines for them must not run, and nearly every program would be interpreted |

```sh
../setup.sh others                    # all but trjitt-newest. fang-compiler needs Bazel and Rattle, as `../setup.sh fang` does
./build.sh trjitt-newest              # one by its name
```

trjitt is a library that Lean compiles in about an hour. `./build.sh trjitt` does that with the version of Lean and the command that its author names, or takes a finished one from `TRJITT_LIB=FILE`, and puts it beside `bin/trjitt`. For `trjitt-newest` it is `TRJITT_NEWEST_LIB=FILE`. A file out of a finished package of trjitt needs its folder `runtime` beside it, in `bin/`, too.

Ours was made by [`trjitt/library.sh`](trjitt/library.sh) with Lean 4.36.0, where the author uses 4.37.0-rc2. The definitions are the author's, without a change. The proofs in 4 of the 200 modules do not go through with the older version, so that script leaves all proofs out, and we did not check them again. The later commit changes none of these modules, so this holds for both libraries.
That the library computes the right thing here is what the receipts and bank hashes of every run say.

## Settings

The settings are in [`replay/contestants.txt`](../replay/contestants.txt). These engines have several modes. After the race we measured them with the programs of the race, each beside Agave in the same rounds. The table has those whose setup is here, so not lean-svm-jit:

| times as fast as Agave, on the first 64 slots of the open hour | nothing compiled before | everything compiled before | everything compiled before, both with threads that spin |
|---|---:|---:|---:|
| `agave-next` with the first compiler of solana-sbpf 0.32.0 | 1.03 (0.99 to 1.14), 5 rounds | 1.11 (1.08 to 1.14), 5 rounds | 1.14 (1.04 to 1.18), 5 rounds |
| `agave-next` with the new one, from ready-made pieces (`NEXT_PARROT=1`) | 1.13 (1.07 to 1.14), 5 rounds | 0.98 (0.98 to 1.02), 5 rounds |  |
| `trjitt`, piece by piece, once (`lazy`) | 0.82 (0.79 to 0.84), 5 rounds | 1.05 (1.03 to 1.06), 5 rounds |  |
| `trjitt`, in steps (`tiered`) | 0.75 (0.74 to 0.76), 5 rounds | 1.00 (0.97 to 1.02), 5 rounds |  |
| `trjitt-newest` (`lazy`) | 0.85 (0.83 to 0.88), 5 rounds | 1.05 (1.04 to 1.12), 5 rounds | 1.11 (0.98 to 1.21), 5 rounds |
| `trjitt-newest-tiered` | 0.75 (0.73 to 0.78), 5 rounds | 1.09 (1.08 to 1.17), 5 rounds | 1.17 (1.15 to 1.19), 5 rounds |
| `trjitt-newest-quick`: whole programs, when they are loaded | 0.15 (0.15 to 0.15), 1 round | 1.23 (1.20 to 1.26), 5 rounds | 1.35 (1.29 to 1.42), 5 rounds |
| `trjitt`, `tiered`, and every program has gone through its steps before the clock |  | 1.07 (1.05 to 1.08), 3 rounds |  |
| `fang-compiler`, with its checker | 0.50 (0.48 to 0.51), 5 rounds | 1.26 (1.21 to 1.27), 5 rounds | 1.35 (1.30 to 1.47), 5 rounds |
| `fang-compiler` without it (`RS_CHECKED=0`) | 1.28 (1.22 to 1.29), 5 rounds | 1.29 (1.27 to 1.39), 5 rounds |  |

`quick` compiles whole programs when they are loaded. With nothing compiled before it needed about 13 seconds for these 64 slots, and there is only one round of it. The row "every program has gone through its steps" is from the earlier series.

`tiered` with everything compiled before: `trjitt-newest-tiered` has a series of its own there, with the two background threads that the library starts by itself, as over the hour. An earlier version of this page had it with four (`TRJITT_BG_THREADS=4`), and that is slower: 1.00 (0.95 to 1.05), and 1.03 (1.00 to 1.07) in the same rounds as the number that stands here now. The two rows of the older `trjitt` with `tiered` ran with four, and so did `tiered` in the last column. With two they were not measured; they are probably too low as well.

The last column has [the better setting for Agave](../README.md#agave-with-the-best-setting-that-we-have-found): 6 threads for transactions and 4 for signatures, which look for work for up to 200 microseconds before they sleep. Agave beside them had it, too, and was 1.16 times (1.07 to 1.22) as fast as without it. The library was a variant of [`spin.c`](../replay/spin.c) whose threads begin to spin when the clock starts. The rows of this column are in [`results/controls/`](../results/README.md#controls), `engines-with-spin`; those of lean-svm-jit are left out there, too.

Which mode runs was decided before the race, by an earlier series with fewer rounds, in which the modes had the same order. The column "everything compiled before" decided, as with the settings of Agave itself: we expected an hour to be like that; for trjitt it was not ([result](#result)).

- `agave-next`: the first compiler of solana-sbpf. The new one saves time while programs are compiled, and its code is a little slower.
- `trjitt`: `TRJITT_OPT_PRESET=lazy`, a piece of a program is compiled when it is reached for the first time. For the replay of blocks its author names this mode and `tiered`. That one compiles programs again in the background, quickly from their 2nd call on, and with everything that trjitt can do from their 64th; two threads of its library, which is its default, do that beside the replay, on the same processors. Their queue holds 256 programs and drops what does not fit until the next call: at the end of the first 192 slots of the open hour 355 programs were still waiting or being compiled. So over an hour it could do better than these 64 slots show, and it has a run of its own, `trjitt-tiered`.
- `trjitt-newest`, `trjitt-newest-tiered`, `trjitt-newest-quick`: one run for each of the three modes that its author named for blocks when we raced: `lazy` compiles a piece of a program when it is reached, `tiered` does the same and makes better code in the background, `quick` compiles a whole program when it is loaded, and only with it Agave clears no more than what was written. In [a later description](https://github.com/emberian/trjitt/blob/main/docs/running-block-race.md) they name `lazy`, `compact` and `tiered` for programs that are compiled while the clock runs, and `quick` and `full` for programs that were compiled before.
- `fang-compiler`: with the checker, as in Fang. Here it reads a program on the thread that waits for it; in Fang two threads do that ahead. With nothing compiled before, the checker is more than half of this row's time, as the two rows show. So the row says what the checker costs in this place, not how fast the code is.

## What to keep in mind

- **This race starts cold.** No program is compiled before the clock. A validator has most programs compiled when a block comes, so an engine that compiles slowly and then runs fast looks worse here than it would there. [The table above](#settings) has them with everything compiled before, over 64 slots. Not all of them stay, though: Agave keeps about 900 compiled programs, and one that had to go is compiled again when it comes back. In the rehearsal over the open hour that was so 4,877 of 7,767 times.
- **An engine must not fail.** In Agave 4.5.1 a program whose compiler returns an error cannot be loaded at all. The adapters hand such a program to Agave's own compiler instead.
- trjitt comes with proofs of its own about the code that it makes. We did not check these proofs, and nothing here says anything about them.
- If you maintain one of these projects and know a better setting or adapter: the race can be repeated, and we would like to correct it.
