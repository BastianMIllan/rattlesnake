# The replay program

One Rust program replays a window for every contestant. It uses the crates of Agave 4.5.1 as a library, so banks, programs, votes and hashes are Agave's own code, or, in the program `fang`, Agave's code with
[the patch of Fang](../engine). A contestant is two things: the crates that the program is built with, and an `Engine` ([`src/engine.rs`](src/engine.rs)), which decides how the transactions of a block are checked and
spread over the cores. The loop over the blocks, the checks on their parts, the footer, freezing, finality, housekeeping, the reader and the judge are the same source for all.

| file in `src/` | |
|---|---|
| `main.rs` | the options, the loop over the blocks, the clock, the result line. Start here |
| `window.rs`, `reader.rs` | opens a window; reads blocks from the disk, up to 64 ahead, and takes them apart |
| `start.rs` | the bank and the accounts before the first block. Not on the clock |
| `agave.rs` | Agave: its published unified scheduler with its own threads (`solana-unified-scheduler-pool`), and a pool for signatures and hashes beside it |
| `serial.rs` | one transaction after the other on one core |
| `fang.rs` | the connection to Fang; not compiled into `agave` |
| `house.rs` | what is left to do after a block, on two threads of its own: making blocks final; flushing, cleaning, shrinking account files, dropping old banks |
| `judge.rs` | compares the result of every transaction with the chain, on threads and cores of its own |
| `hugecode.rs` | moves the machine code of the program itself onto memory pages of 2 MB (`--huge-code`). Fang has a switch of its own for the same, `RS_HUGETEXT=2` |
| `plant.rs` | the [planted errors](#planted-errors) |
| `warm.rs`, `rehearse.rs` | for controls only: `--warm` compiles every program before the clock starts; `--rehearse` replays the same blocks once before the clock starts and keeps nothing but the compiled programs |
| `refuse.rs` | for a [test](#wrong-blocks) only: wrong versions of a block arrive before the right one |
| `clock.rs`, `show.rs`, `threads.rs` | time that no time service corrects; lines for humans; the processor time of every kind of thread |

## A block, step by step

| step | in Agave | here |
|---|---|---|
| shreds: signatures, proofs, erasure codes | turbine, block store | **not possible**: the archive holds no shreds. The clock starts with the bytes of the parts that the leader sent |
| take the bytes apart into markers and entries | `block_component_parser::parse` | the same function |
| a new bank from its parent; a scheduler for it | leader schedule, `Bank::new_from_parent`, `BankForks::insert` | the same functions; **the leader comes from the window**. A wrong one would give the fees to a wrong account, and the bank hash would differ |
| order of the parts, ticks, chain of hashes | `BlockComponentProcessor`, `verify_entries_cpu` | the same functions, called by `replay` in `main.rs`; the count of ticks is checked by `ticks` there |
| message hash, sanitising, address lookups, signatures | `validate_and_hash_transactions`, `UnverifiedSignatures::verify` | the same functions for Agave; Fang has its own signature code |
| age, duplicates, fee payer, loading, programs, execution, commit, cost limits | `solana-svm`, `solana-runtime`, the unified scheduler | the same functions for Agave; [`engine/`](../engine/README.md) says what Fang changes |
| footer: certificates, vote rewards, clock | `BlockComponentProcessor::on_marker` | the same function. Inside of it, Fang checks [certificates](../engine/README.md#certificates) and changes [vote accounts](../engine/README.md#vote-accounts-and-the-hash-of-all-accounts) in its own way |
| block id | from the shreds | **taken from the archive**, and checked against the next block |
| freeze, bank hash, comparison with the footer | `Bank::freeze_and_verify_bank_hash` | the same function. The [hashes of the accounts](../engine/README.md#vote-accounts-and-the-hash-of-all-accounts) that it adds up are made in Fang's own way for Fang |
| the block is final: root, status cache, old forks, program cache | `BankForks::set_root` | the same functions, on a thread of its own, after the block |
| flush, clean, shrink | `AccountsBackgroundService` | the same functions, called by `house.rs` by the clock of the chain, so that every contestant does this work at the same blocks |

## Is this the real Agave?

Our loop over the blocks is not Agave's, so we asked whether Agave would be faster with its own. We put the first 64 slots of the open hour into a [ledger folder](../ledger/README.md) and let Agave's own functions replay them, with the same crates and the same number of threads that run transactions:

| | time, if `agave` takes 100 |
|---|---:|
| `agave`, as it races here, every receipt compared | 100 |
| the same with bank hashes only | 98 |
| Agave's functions, called as in the replay stage of a validator | 111 |
| Agave's functions, called as in `agave-ledger-tool verify` | 112 |
| `agave-ledger-tool` 4.5.0 itself, the program from the release | 124 |

This is one undisturbed round, so the numbers are rough: over all runs Agave's own way took about a tenth longer (7 to 12 %, depending on which runs one counts), and the released tool about a fifth (15 to 24 %). All 48 runs gave the right bank hashes. Agave's way reads all packets of a block from a database
first, on the thread of the replay, and makes blocks final there, too; our program does both on threads of their own. So Agave does not lose by our loop.

Agave's crates are built here with link-time optimisation over all of them, as one unit (`profile.fat` in [`Cargo.toml`](Cargo.toml)). The threads of its scheduler have areas of their own in the allocator, which Agave's code offers as an option (`ArenaGroup` in [`src/agave.rs`](src/agave.rs)).

### Its settings

They are in the line `agave` of [`contestants.txt`](contestants.txt):

| | |
|---|---|
| `--threads=8` | threads of its scheduler, which run the transactions. 8 is what Agave itself would take on this PC, a quarter of its 32 hardware threads. With only the 16 of the race it would take 4. After the race we tried 4, 6, 8 and 12, with threads that spin ([controls](../results/README.md#controls)). |
| `--checks=4` | threads that check signatures and hash accounts beside it |
| `MALLOC_CONF=thp:always,dirty_decay_ms:-1,muzzy_decay_ms:-1` | the allocator, jemalloc as in Agave's validator. It asks for memory in pages of 2 MB, and it keeps what the program has freed, for the next use. Both are our choice, for every contestant in this program. Without the first Agave is slower, see below. Without the second, a block of 8 MB goes back to Linux as soon as it is freed: while a large program is uploaded in small pieces, each piece then costs new pages for the whole account. There is such an upload in the open hour |

We tried others on the first 64 slots of the open hour, in rounds with the chosen ones: with nothing compiled before the clock (5 rounds), as in the race, and with all programs compiled before it (3 rounds). The allocator had only `thp:always` then. With the other two words Agave needed 1.01 times the time on the same slots with nothing compiled before (4 rounds, 0.96 to 1.04), and 0.97 times with everything compiled before (3 rounds, 0.93 to 0.98).

| time against these settings, median of the rounds, and the smallest and the largest | nothing compiled before | all compiled before |
|---|---:|---:|
| 6 threads | | 1.00 (0.97 to 1.03) |
| 10 threads | | 1.00 (0.98 to 1.08) |
| 12 threads | 0.94 (0.91 to 1.03) | 1.13 (1.01 to 1.14) |
| 16 threads | 1.01 (0.92 to 1.16) | 1.06 (1.02 to 1.15) |
| 2 checking threads | 0.93 (0.90 to 1.07) | 1.00 (0.98 to 1.01) |
| 8 checking threads | 0.97 (0.85 to 1.03) | 1.09 (1.06 to 1.11) |
| 16 checking threads | | 1.15 (1.11 to 1.16) |
| the allocator without pages of 2 MB | 1.15 (1.08 to 1.24) | 1.32 (1.30 to 1.37) |
| the machine code of `agave` itself on pages of 2 MB (`--huge-code`) | | 1.04 (0.98 to 1.10) |
| the program compiled for x86-64-v3 | | 1.02 (1.01 to 1.02) |
| whole blocks handed over, not parts (`--whole-blocks`) | | 1.03 (0.97 to 1.06) |

Below 1.00 would be faster. None of these was clearly faster in both. Before the race we had not tried how its threads wait. With threads that spin for up to 200 microseconds before they sleep (6 threads that run transactions instead of 8), Agave needed 609.7 seconds for the raced hour, and 697.6 in the race: [below](#agave-with-threads-that-spin).

With the allocator as it races we tried the numbers of threads once more, with nothing compiled before (3 rounds): 6 threads 1.05 (0.99 to 1.08), 10 threads 0.97 (0.97 to 1.07), 12 threads 1.07 (1.04 to 1.07), 16 threads 1.04 (1.00 to 1.05).
Fang puts each of its threads on a processor of its own. With Agave's threads we tried that in three ways (everything compiled before, 3 rounds): 0.99 (0.98 to 1.01), 1.04 (0.98 to 1.08) and 1.00 (0.99 to 1.14). So they float, as Agave has them.

**One thing only Fang gets.** The machine code of the program `fang` itself lies on memory pages of 2 MB (`RS_HUGETEXT=2`); that is done before the clock. The same for Agave is `--huge-code`. It was no gain there (table above), so its line does not have it.

### Agave with threads that spin

[`spin.c`](spin.c) is loaded before the C library (`LD_PRELOAD`). Rust's threads, locks and channels sleep through the function `syscall`; this one looks for `SPIN_US` microseconds whether the value that the thread waits for has changed, before it asks the kernel. Nothing of Agave is changed. `setup.sh agave` builds it, and the line `agave-spin` in [`contestants.txt`](contestants.txt) uses it:

```sh
replay/race.py windows/SLOT agave-spin fang --rounds=3      # the ratios are to agave-spin then
```

It measures time with the counter of the processor, 4,200 ticks in a microsecond on our PC. For another one: `cc -O2 -shared -fPIC -DTICKS_PER_US=3000 -o bin/spin.so replay/spin.c -ldl`. [What it brought](../README.md#agave-with-the-best-setting-that-we-have-found)

## Run it

`bin/agave` and `bin/fang` are complete programs. Without arguments they print their options.

```sh
bin/agave windows/SLOT --slots=64 --show         # one replay, a line per second
replay/race.py windows/SLOT                      # the contestants in turn, five rounds, then the table
replay/race.py --help
```

[`contestants.txt`](contestants.txt) has the settings of the race. `race.py` gives every contestant the same processors, and says so if a setting of Fang names others: those in `contestants.txt` are the ones of our PC, where 2k and 2k+1 are one core. It starts one process per run, and writes one line per run with everything that the program said. It does not
stop other programs on your machine; how many processors they used meanwhile is in each line (`foreign`), and so is how often memory had to be made free first (`stalls`). Both cost time.

The race itself was run by longer scripts that are made for our PC ([`original/`](../original/README.md)): in the same order they start the same programs with the same options, and besides they stop our other programs while a clock is on, make pages of 2 MB free before a contestant starts,
and write down what else the PC did ([`machine`](../results/README.md#one-line)).

## Does the judge notice mistakes?

### Planted errors

```sh
replay/errors.py windows/SLOT agave fang
```

One run for each of 27 errors, on the first eight slots, and the program has to stop with the right complaint at the right place:

- eight in the receipt of one transaction: its error, fee, units, balance of the payer, log, inner instructions, return data, loaded addresses;
- eleven in the bytes of a block: a signature, a message, a hash of an entry, the number of hashes of an entry, two parts exchanged, the last tick changed, the last tick missing, the header, a certificate, the clock, the bank hash;
- seven that put a transaction into a block which nobody can charge. All hashes and signatures around it are right, and the block has to be refused: a transaction a second time in its block, a transaction whose nonce is used up, a transaction of the block before, a payer with one lamport, a payer that does not exist, a payer that belongs to another program, a lookup table that is gone;
- one in the state before the first block: one lamport more on one account.

`bin/agave windows/SLOT --audit` goes further: it changes every field of every receipt once and stops if one change is not noticed. That is slow, so use it with `--slots`.

**Does an engine look at the recorded results?** They lie in the memory of the same program, because the judge reads them there. Change a number in the file `receipts.bin` itself, for example the units of one transaction, and replay: an engine that took its results from there would agree with the wrong number. Agave and Fang do not: `units differs: the chain has 104191, here 104190`. We tried it with the units, the fee, the balance of the payer and the log of one transaction.

**What the 27 do not show.** None of them makes a block that is too expensive. Without its check of the limits for the cost of a block Fang still finds all 27. For that we lowered these limits (cost of the block, of one account, new account data) in three blocks to one less than the block had used: Agave and Fang refused it each time, for the same reason, and in twelve blocks they had counted the same costs.
And a mistake in the scheduler can need many blocks before it changes a result: a Fang that we built so that it does not compare the accounts that a transaction only reads was right in 2 of 3 runs over the first 64 slots of the open hour, and in 5 of 6 over the first 192. Over 1,000 slots it was wrong in each of three runs, and the replay stopped at the first difference. These tries have no rows here.

For the checker that reads Fang's machine code there is a test of the same kind, `RS_MISTAKE` ([`fang/engine`](../../../fang/engine/README.md#see-it-refuse-a-mistake)).

### A chain with holes

The first hour has no skipped slot. `madeup.py` makes a chain with skipped slots and empty blocks from a real one: it moves the slots, puts new hashes and footers on the blocks, and fills in the results of stock Agave on one core.
Whoever has the new slot of a block in the schedule of the epoch becomes its leader and earns its fees, so an engine that asks the schedule itself comes to the same hashes.
Then every contestant has to give the same.

```sh
replay/madeup.py windows/SLOT work/holes 64 '12:3,33:5,50:1' '33,51'      # 64 blocks; 3, 5 and 1 slots skipped before blocks 12, 33 and 50; blocks 33 and 51 without transactions
replay/race.py work/holes --rounds=1
```

This does not test certificates for vote rewards after a skipped slot, because they are signed for the slot that they came from.

### Two controls

Two questions that the race does not answer have a switch of their own. They are not in its programs; [`controls.patch`](controls.patch) adds them:

```sh
patch -p1 < replay/controls.patch                          # `patch -R -p1` takes it out again
BIN=$PWD/work/controls ./setup.sh agave fang
BIN=$PWD/work/controls replay/race.py windows/SLOT ONE_BY_ONE=1 --rounds=3 --slots=1000
BIN=$PWD/work/controls replay/race.py windows/SLOT STATE_CHECK=1 --rounds=1 --json | grep -o 'state: [^"]*'
```

- **`ONE_BY_ONE=1`**: a block is read only when the previous one is finished. How much does Fang gain by its work on the next blocks? [The answer](../results/README.md#controls)
- **`STATE_CHECK=1`**: does the store hold, at the end, what the last bank hash says? A bank hash is made from the accounts that a block writes. An account that gets lost after that, on its way into the store, is noticed when a later block uses it, and not before.
  So, after the clock has stopped, this takes the hash over all accounts of the chain that came with the snapshot, takes the accounts of the window out of it as they were at the start, puts in every account that is in the store now, and compares the result with the hash in the last bank. `STATE_CHECK=2` changes one bit before, and the answer has to be `WRONG`. We did this for Agave and for Fang over four short windows, the longest with 192 slots: `RIGHT` each time. Over the whole open hour we did it for Fang, with the settings of the race: `RIGHT`, too, with 839,559 accounts and 2.1 GB at the end. When Fang was made to lose one of 200 writes on their way into the store, every bank hash and every receipt was still right, and only this comparison noticed it.

### Wrong blocks

A replay also has to refuse blocks and go on. With `--refuse=SEED:N` another version of the same slot arrives before N of the blocks: other transactions, some left out, one with a wrong signature, or one bit changed in a certificate or in the bank hash, with up to three blocks built on it. The replay has to refuse it for the same
reason as Agave, throw its bank away, and get every hash and receipt of the right chain after it. This is not in the programs of the race; `FEATURES=refuse` builds it in:

```sh
FEATURES=refuse BIN=$PWD/work/tests ./setup.sh agave fang
work/tests/agave windows/SLOT --engine=serial --slots=64 --refuse=1:20       # `refused` in the result: slot, transactions, damage, blocks built on it, the complaint
BIN=$PWD/work/tests replay/race.py windows/SLOT fang --rounds=1 --slots=64 --refuse=1:20 --json      # Fang with its settings of the race: it has to give the same list
```

Agave runs one transaction after the other here (`--engine=serial`). In a race a wrong block ends the run, so our loop around Agave's threads has nothing that throws away what is still being checked of a refused block.
We did this with five seeds on the first 64 slots of the open hour: both refused all 100 wrong blocks, each time for the same reason, and were right after them. This test has only the kinds of damage that are named above. One other kind is not refused as it should be: a block with two footers ends Fang on several cores with an error of its own program ([known faults](../engine/README.md#known-faults)). (`refused` is `null` in the result of a program that was built without `FEATURES=refuse`.)
