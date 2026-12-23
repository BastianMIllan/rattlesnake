# Emberdancer on the same blocks

[Emberdancer](https://github.com/emberian/emberdancer) is an execution and replay engine in C, built on Firedancer by the author of [trjitt](https://github.com/emberian/trjitt), whose compiler it uses.
It cannot run inside Agave's replay program like the engines of the race. So it replayed the same 128 blocks in its own block harness, in turns with Fang and Agave on the same core. This folder
has the program that drives it, the lines we added to its source, and the way to repeat the test.

## Result

128 blocks (slots 484198511 to 484198638), 28,868 transactions, 5 rounds in changing order, after the race. Medians, in brackets the 95 % interval over the rounds.

| | transactions | times as fast as Agave | without signature checks | inside programs |
|---|---:|---:|---:|---:|
| Agave 4.5.1 | 6,975 ms | 1 | 5,995 ms | 4,732 ms |
| Fang, compiler only, in Agave | 4,047 ms | 1.73 [1.59, 1.81] | 3,094 ms | 2,061 ms |
| Emberdancer, its token code off | 2,341 ms | 3.01 [1.49, 3.16] | 1,923 ms | 1,377 ms |
| **Emberdancer, its token code on, one table repaired** | **2,147 ms** | **3.24 [3.05, 3.36]** | 1,728 ms | 1,200 ms |
| **Fang** | **1,664 ms** | **4.12 [3.77, 4.75]** | 1,425 ms | 965 ms |

**Fang was 1.29 times as fast as Emberdancer [1.21, 1.42]**, and faster in every one of the 128 blocks. Without signature checks it was 1.21 times as fast [1.12, 1.35], inside programs 1.24 times
[1.10, 1.42]. Emberdancer was clearly faster than Fang's compiler alone, because Agave does the work around the programs there. With Agave's signature checks instead of its own, Fang was slower than
Emberdancer too: 0.89 times as fast [0.84, 0.95]. Emberdancer has signature checks of its own. They took about 420 ms, Fang's about 240 ms and Agave's about 980 ms. All contestants were
slower in this series than in the race: Agave by 5 %, Fang's compiler alone by 3 %, Fang by 10 %. One of the five runs with the token code off took 4,390 ms, the other four 2,184 to 2,510 ms. We do not know why, and no run
was left out.
Tables: [against Agave](../results/after-the-race/emberdancer.txt), [against Emberdancer](../results/after-the-race/emberdancer-as-base.txt).

Every bank hash matched the chain in every run. For both settings one extra run compared the error and the compute units of all 47,120 transactions of the window with the chain and found no difference.

## What the clocks cover

Both cover the signature checks, loading the accounts from memory, running the programs and storing the results. All programs were compiled before. They are not quite the same:

- Ours also covers reading the transactions, looking up their address tables, the check for transactions seen before, and the logs.
- Emberdancer's harness has its own block clock. It also covers ordering the transactions, hashing the changed accounts and closing the block, on the same core. By that clock it needed 2,872 ms.
- Emberdancer had replayed the same 192 blocks once before the clock started, in the same process, and its table of derived addresses was already filled. Fang and Agave did not get that.
- Emberdancer's clock includes saving the old state of changed accounts for the hash of the block: 79 to 102 ms per run over all 192 blocks, a little under 3 % of its time (`capture` in the lines).
- Emberdancer's harness checks signatures one by one (`fd_exec_wave.c`). Its validator collects up to eight and checks them together on a processor like ours (`fd_executor_txn_verify`). We ran the harness as it is, and did not
  measure the other way on these blocks.

## The repair

With `EMBERDANCER_TOKEN_FASTPATH=1`, the switch of its harness for what its README turns on with `token_cpi_fastpath = true`, Emberdancer runs the usual token instructions in its own C code instead of the program. First it makes sure that the program on the
chain is the one it knows. For that it hashes the whole program, and remembers the answer in a table with 16 places. In these blocks both token programs landed in the same place. They pushed each
other out, and whole programs were hashed again and again.

Our first series ran like that. Emberdancer needed 4,253 ms, 1.51 times as fast as Agave, which says little about its engine ([table](../results/after-the-race/signatures-and-emberdancer.txt)).
So we repeated it in two ways: with that code switched off, and with it on after a repair. The repair (`EMBERDANCER_TOKEN_MEMO_BY_KIND=1`) gives each of the two programs its own half of the table.
After that no program was hashed inside the clock any more, and it is the faster of the two. That is the row in bold.

## The lines we added

[`measure.patch`](measure.patch) adds 53 lines in five files of commit `c7b9e5a` and removes none: time stamps around the parts of a block, a restart so that one process can replay the window twice, a
counter for the hashed programs, and the repair. Nothing in it changes a result.

Two later commits of the same day, up to `88cb5a2`, are not in our build. They touch the kept paths, the `jit` tile, shared memory, tests and documentation. The table with 16 places is the same there.

Newer versions have both repairs: the table can no longer lose one token program to the other (`32deaa0`), and the harness checks signatures eight at a time (`8381a79`). Both came
after our series and are not measured here.

## Settings

Native code for every program (trjitt `07b430f`, policy `full`, a store filled beforehand), one worker, machine code on 2 MB pages, and for the row in bold
`EMBERDANCER_CONVEYOR=0`. We chose them on the 64 older blocks, where this had the lowest median time of six settings with the repaired table: 1,117 ms, and 1,122 ms without this switch, which is no clear
difference ([table](../results/before-the-freeze/emberdancer-settings.txt), 3 rounds).

## What this does not show

- **Its fastest mode is missing.** Emberdancer can compile whole paths through a transaction ("kept paths"). That needs functions that trjitt `07b430f` does not contain. Its author measured
  1.30 times on one core with it, on other blocks. If that held here, the two would be about level.
- **One core only.** Emberdancer can spread a block over several cores. We have not measured that for either of them.
- **No GPU.** Emberdancer can hand signature checks, the hashing of accounts and more to a GPU (`EMBERDANCER_GPU`, off by default). We built and ran it without that.
- Its harness is not its validator. For one core its author reports 48 µs per transaction for running the programs and their system calls. In our series Emberdancer needed about 42 µs for that (1,200 ms for
  28,868 transactions), on another machine and with other blocks.

## Run it

You need the blocks from [`../blocks`](../blocks/README.md), the trjitt library from `../setup.sh trjitt` (it needs Lean and about an hour), make, clang, and a kernel that allows an unprivileged `unshare`.
A run takes about 7 GB of memory. For the raced window the clone takes 0.6 GB on the disk, the converted blocks 1.1 GB and the compiled programs 1.2 GB. `linux_clang_zen4` is for our processor;
`config/machine` in the source of Emberdancer has others.

Outside this repository, because the clone has the same name as this folder:

```
RACE=/PATH/TO/rattlesnake/research/block-race
git clone https://github.com/emberian/emberdancer && cd emberdancer && EMBER=$PWD
git checkout c7b9e5ad5471ecbe67b4c509a66619052c3193ec && git apply "$RACE/emberdancer/measure.patch"
make -j"$(nproc)" MACHINE=linux_clang_zen4 libfd_exec_sol_compat.so
cp build/linux/clang/zen4/*/lib/libfd_exec_sol_compat.so "$RACE/emberdancer/"
cd "$RACE/emberdancer"
./convert.py ../blocks/SLOT data "$EMBER"    # our blocks in the format of its harness; some minutes without output
```

Then, in the same folder:

```
./run.sh data repaired judge=1              # fills the store of compiled programs, checks every transaction
./run.sh data repaired from=484198511       # its times, counted like the table; "off" instead of "repaired" is the other setting
```

`run.sh` runs one contestant alone. In our series the runs took turns with those of Fang and Agave.
