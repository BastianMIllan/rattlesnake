# Fang on several cores

> **Experimental.** The proof is about the machine code that Fang's compiler makes ([`fang/checker`](../../../fang/checker)). Nothing in this folder has a proof. It has tests.

[`fang/engine`](../../../fang/engine) is Fang on one core, with the checker that reads the code of Fang's compiler before it runs. This folder has what is new since then: the transactions of several blocks run at the same time on several cores, new programs are
compiled beside the replay, the certificates in the footers are checked together, and the hash of all accounts takes less work.

| | |
|---|---|
| [`engine.patch`](engine.patch) | the changes to the crates, on top of the patch in `fang/engine` |
| [`changes.txt`](changes.txt) | every file that it changes, with the number of lines added and removed, and which files are new |
| [`src/`](src) | the scheduler, `stream.rs`, and what connects it to the [replay program](../replay): `overlap.rs` hands it the blocks, `large.rs` hashes one large account on several threads, `footer.rs` shows the footers of the next blocks to the threads that look at them in advance, `later.rs` starts the threads that prepare programs. `sample.rs` is a profiler for measurements and does nothing unless `RSX_STREAM_SAMPLE` is set |
| `Cargo.toml.part`, `Cargo.lock`, `features.txt` | what the replay program needs when it is built with these crates |
| [`build.sh`](build.sh) | builds `bin/fang` |

`build.sh` puts four layers on each other: the published crates, [the patches of the first race](../../block-race/engines), [the patch of `fang/engine`](../../../fang/engine/engine.patch), and `engine.patch`. After it has run, the complete
sources are in `work/fang/rattlesnake`.

Beside the replay program itself, `bin/agave` consists of 626 crates, all of them as published. `bin/fang` has 615 of the same (compare [`replay/Cargo.lock`](../replay/Cargo.lock) with [`Cargo.lock`](Cargo.lock)). The other 11 are changed: `solana-accounts-db`, `solana-perf`,
`solana-program-runtime`, `solana-runtime`, `solana-runtime-transaction`, `solana-sbpf`, `solana-svm`, `solana-svm-log-collector`, `solana-svm-measure`, `solana-syscalls` and `solana-transaction-context`. Six are new: `account-hash`, `certificates`, `fang-link`, `rsflat`, `sig8` and `sigt`.

The checker in the raced program is the one whose source and proof are in this repository at commit `5407868`. We compiled it again from the folders `vm/src`, `fang/checker/src` and `fang/engine/src` of that commit,
and linked it with what Rust had made for the race: the result was the raced program, byte for byte. Whoever wants this program has to build it from that commit. Here `build.sh` takes the checker in [`fang/checker`](../../../fang/checker), a later version.
Its theorem asks for one thing that this engine does not do ([what is not proved](../../../fang/engine/README.md#what-is-not-proved)).

The raced program was built in our own source tree. We compared that tree with what `build.sh` puts together here, file by file and without comments. The code is the same but for two things that are left out here: output for debugging in two files of the compiler, and an older scheduler that is not compiled into the program.

## How it keeps the order

The result of a block has to be the one of running its transactions one after the other. Agave gets there with locks: a transaction starts when
every earlier one that writes an account which it uses, or uses an account which it writes, is done. Fang also starts transactions before their turn, and then checks.

1. Every content of an account has a version. Equal versions mean equal contents.
2. A transaction may run early, on the newest results of the transactions before it, whether they are committed or not. Before it reads an account, the run notes its version.
3. At its turn, when every earlier transaction that writes an account which it uses, or uses one which it writes, is committed, the noted versions are compared with the committed ones. If all are equal, the run has seen exactly what it has to see, and its result is committed.
   Otherwise it is thrown away and the transaction runs again.
4. The same holds for transactions of the next blocks. They also see things that belong to a block and not to an account: the clock, recent blockhashes, fees, features, rent. These are computed ahead from the end of the block before,
   and compared with the real bank when it is there. If one of them differs, everything that was done ahead is thrown away.

The main thread opens, closes and freezes the blocks, and between that it works like the other threads. Some transactions never run early, for example those that name a loader. The comment at the top of [`src/stream.rs`](src/stream.rs) has the complete list with the reasons, and that is the file to read with distrust.

## Programs that are seen for the first time

A run starts with no program compiled. Compiling and checking a large program takes longer than a block, so no transaction waits for our compiler. A program starts in Agave's interpreter as soon as it is loaded and verified. Two helper threads look into the next
blocks, load and verify the programs that are named there, and make better code for those that pay for it: first with Agave's compiler, then with ours. In the raced hour 830 to 836 of 1,527 to 1,544 programs got it, depending on the round, and it ran 98.8 % of all instructions that on-chain programs executed; the code of Agave's compiler ran 0.9 %, the interpreter 0.3 %. Which of the three runs a program makes no difference to the result, and it changes only between
two runs. Our code is used only after the checker has accepted it and its pages are closed for writing. The helper threads run on the same processors as everything else, on the clock.

Verified programs are kept by their content: the environment that they run in, their length and the BLAKE3 hash of their bytes, not their address. After an upgrade the bytes are others, so the old code cannot be found. They may take 3 GB, then those that nobody
has asked for the longest go first. A program that is running keeps its code until the run is over.

This saves work that Agave does more than once. Its own cache keeps 921 compiled programs: whenever it has loaded one and has more, it throws out others, and if one of them is called again, it is read, verified and compiled again. In the raced hour that happened about 6,600 times. Reading, verifying and compiling programs took Agave 18 seconds of processor time in all, on the threads that run the transactions.
Fang has the same cache, but finds a program that was thrown out by its content, together with its code. This part of its advantage has nothing to do with how fast the code is.

The interpreter and the code of Agave's compiler find their memory with a changed function here: it remembers the memory regions that were used last, until a region changes. `RS_LATER_ROWS=0` turns that off.

## Certificates

The footer of a block holds BLS signatures of the validators. A thread of its own checks those of the next blocks before these blocks have their turn, up to 64 in one equation, each with a random factor of 128 bits that is drawn after the certificates are known. If the
equation holds, all of them are right. If not, the group is halved until the right ones are found. A wrong certificate gets through with a probability below 2<sup>-125</sup>: at most 2<sup>-128</sup> in each of the equations that it shares with others, and these are six at most.

Fang takes over only the answer "right", and only for the same bytes and the same list of validators. Everything else goes to Agave's code, which finds the error. If the answer is not there in time, the replay checks the certificate itself and does not wait. Only the list of the validators' keys, which is made once per epoch, may keep it waiting: a few hundredths of a second in the first block.
The arithmetic of the curve comes from the crate `blst`, as in Agave.

## Vote accounts and the hash of all accounts

Every block ends with a hash of all accounts. It is a sum: each account that the block has written counts with minus as it was before the block and with plus as it is now, and each of these summands is a BLAKE3 hash with 2,048 bytes of output.
The footer alone changes the accounts of nearly all validators, so this is a good part of the work of a block. Fang makes the same sum with less work:

- The crate `account-hash` in the patch takes 16 accounts through BLAKE3 at the same time, with the vectors of AVX-512. On a processor without them Agave's code makes the hashes.
- An account that is the same after the block as before it needs no hash.
- Of accounts from 16 KiB on, the hashes of all their parts are kept. The next version is compared with the last one byte by byte, and only the parts that differ are hashed. At most 256 MiB are held.
- A footer changes five numbers in a vote account of the usual layout, which has a root and one vote. They are written into a copy of the old bytes, and the hash starts from what is known of the parts that stay the same. All other vote accounts go Agave's way.
  The next versions of the sysvars `SlotHistory` and `SlotHashes` are made by changing bytes, too.
- The rewards in a footer follow from the footer itself, the stakes, the leader and the vote accounts before it. Fang can compute them ahead on a thread of its own (64 in `RSX_VOTES`) and compares everything that they were computed from with the bank when the footer has its turn.
  The race does not use this. Every core has work there, and the first 64 slots of the open hour took 0.96 times the time without it (0.94 to 1.00) when nothing was compiled before, and 0.87 times (0.81 to 0.98) when everything was; five rounds each.

What is kept of an account belongs to one version of it. The engine holds that version, so nobody can write into it, and uses what it knows only for that very object or for the parts that are the same byte by byte. With 4 added to `RSX_VOTES`, everything is also computed with
Agave's functions, and the program stops at the first difference.

## Switches

Every part can be switched off by an environment variable or an option, so that a test can say which part is at fault. The words of the race are in the line `fang` of [`replay/contestants.txt`](../replay/contestants.txt).
Those that the engine on one core already had are explained [with the first race](../../block-race/race/README.md#the-settings-in-contestantstxt) and [with the checker](../../../fang/engine/README.md#switches). New here:

| | |
|---|---|
| `--engine=overlap --threads=8` | the transactions of several blocks at once, on 8 threads. The main thread is one of them |
| `RSX_STREAM_CPUS=2,4,6,8,10,12,14/0` | the processors of these threads, that of the main thread after the slash |
| `RS_LATER=2`, `RS_LATER_CPUS=1-15,1-15` | two threads prepare programs beside the replay; where each of them may run |
| `RSX_FOOTER=3` | the certificates of several footers are checked together (1), on a thread of their own (2) |
| `RSX_VOTES=59` | a sum of five parts, all [explained above](#vote-accounts-and-the-hash-of-all-accounts): in the vote accounts that a footer changes, only the numbers that differ are written (1); the hashes of these accounts start from what is known (2); the thread that brings an account hashes it, Agave's pool of threads is not used (8); accounts of similar length are hashed together, and the parts of long ones are kept (16); the two sysvars by changed bytes (32) |
| `RSX_STREAM=524289` | the scheduler, as without this word (1); no long account is hashed in pieces by several threads, because its parts are kept (524288) |
| `RSX_SYSC=62` | 32 is new: all threads share one memory of derived program addresses |

Eight threads run transactions, as many as with Agave. More of them have to share cores that already have work. On the first 64 slots of the open hour, compared with 8 threads and with everything compiled before (3 rounds), 9 threads needed 0.99 times the time (0.96 to 1.04), 10 threads 0.98 (0.96 to 1.20) and 12 threads 0.98 (0.87 to 1.13).
With nothing compiled before they were a little faster, 0.96, 0.92 and 0.91 times (2 rounds). We expected an hour to be like the first of these two cases, so that one decided (for trjitt it was not, [others](../others/README.md#result)); and where the difference is below 3 %, the smaller number races.

Some switches are for tests only: random delays (`RSX_STREAM=2`, `RS_LATER_DELAY`), chance decides who runs a program (`RS_LATER_MIX`), everything a second time in the usual way (`RSX_STREAM=4`, `RSX_VOTES=4`). A program that is built with the feature
`mistakes` can also make mistakes on purpose, one kind at a time (`RSX_STREAM`, `RSX_VOTES_MISTAKE`), so that a test can show that it notices them. The program of the race is built without it. For these tests:

```sh
FEATURES=mistakes BIN=$PWD/work/tests ./setup.sh fang
work/tests/fang windows/SLOT --made-up-votes=400 --seeds=20      # random footers over made-up vote accounts, computed in both ways and compared
```

## What it does not do

- **It follows one chain.** The next blocks are children of the present one. Two children of one block, a block that comes too late, and blocks of one's own are not handled. Whoever throws a bank away has to bring its transactions to rest first, as Agave asks for at `BankForks::clear_bank`: here transactions of later blocks may run on it, too. The replay of one chain never throws one away.
- **Transactions run while the next bank is made.** When Agave replays one chain, none does. A thread that has just loaded a program holds the program cache, and for a program that was changed a few blocks ago it then asks the bank forks. So nobody may lock the forks for writing and then wait for the cache; and while a thread reads the forks and waits for the cache, nobody may wait to write them. Otherwise all stand still. `House::insert` and `finality` in [`replay/src/house.rs`](../replay/src/house.rs) show an order that works.
- **It lives from blocks that lie ready.** Transactions of up to three later blocks run early, programs are prepared for the blocks after them, and certificates are checked in advance. With `RSX_STREAM_AHEAD=0` no transaction starts before the bank of its block is there.
- **Room is limited, and full means slow, not wrong.** The table of accounts that the threads share cannot grow while they work. When the next block might not fit, or when it holds 1 GiB of account data, no more blocks start early until the present one is done, and a new table begins.
  A block with 131,070 transactions or more, or one with observers between execution and commit, runs one transaction after the other in Agave's way. Our machine code has 2 GiB of address space, its tables another 2 GiB. A program that finds no room there keeps the code of Agave's compiler. When one of the two is more than seven eighths full, a quarter of the programs with our code that nobody uses at that moment are thrown out; they get code again when it pays again.
- **Only the release build works**, the one that `build.sh` makes. With debug assertions the program stops while it loads some programs: our copy of solana-sbpf shortens a buffer there with a function that is meant for growing and says so in debug builds. In a release build that is the same.
- **Across the border of an epoch** no block starts early. None of our hours has such a border, so this was only tested with made-up blocks.
- **Single blocks can take longer than with Agave.** In the raced hour that was so in 4 or 5 of 16,367 blocks per round (the worst 189 ms against 45 ms), in the second hour in 47 of 16,380 (the worst 288 ms against 16 ms). Most of that time is lost in the first 20 seconds of a run: about every two seconds one block takes up to 0.4 seconds longer, with Agave, too. We suppose that Linux gives free memory back to Windows then; we have not tested it. In the second hour the rest is waiting: Fang finishes blocks faster than the one thread of Agave's housekeeping can write and clean their accounts, and then the replay has to wait for it, 2.0 seconds in all.
- **Protection is missing**, as in the [first race](../../block-race/README.md#what-it-does-not-show): Agave hides constants and inserts random no-ops in the compiled code. Fang does neither.

## Known faults

All of them are still in the code of this folder, because it is the code that raced. The engine in [`fang/library`](../../../fang/library) has none of them.

- **A block with two footers ends the program.** Agave refuses such a block (`MultipleBlockFooters`). Fang on several cores stops with an error of its own program instead ("blocks and banks are not in the same order", `src/stream.rs`). The [replay program](../replay/src/main.rs) hands the transactions to the engine at every footer, and only then lets Agave's rules look at this footer; at the second one the engine takes the next block of its line. We found it after the race, with blocks that we had damaged in more than 50 ways; all others Fang refuses as Agave does, in the same block and for the same reason. Nothing wrong is accepted that way, no block of the three hours has two footers, and no time or hash on these pages changes. The repair is to start the engine at the first footer only.
- **A counter in the scheduler (src/stream.rs, `release`).** A transaction can run early, before the ones in front of it are finished. If its input has changed when its turn comes, that early run is given up, and a transaction that changes a program waits until no given-up run is going on any more. The raced program counts such a run one instruction after it has been given up. If the run ends exactly in between, the counter is one too low for some nanoseconds, and a transaction that changes a program could begin while another given-up run still reads it. What a given-up run finds is never used, so we see no way from here to a wrong result; what we cannot rule out is that such a run never ends or ends the program. It was found by reading, after the race had begun, and we have never seen it happen. The repair is to count first.
- **Two places in the compiler** were found shortly before the race, when its programs had been tested already. No result can be wrong by them, so they stayed. A run with 613 or more memory regions after the first three would end the process; a transaction names at most 256 accounts and has at most two regions for each, so no block gets there. And the checker refuses a program that stores to a fixed address which begins in the first 32 KB of the heap and ends after them. That one runs in the code of Agave's compiler.

## What the proof asks of the threads

The theorem of the checker speaks of a thread that runs alone: while the machine code of a program runs, nobody else changes this code, its tables or the memory of the program ([what nobody proves](../../../fang/checker/README.md#what-nobody-proves)). Here eight threads run programs at the same time, and two more prepare new ones. Rust keeps them apart, and that has tests, not a proof:

- **Code and tables.** Before the first run their pages lose the right to be written, for all threads (`sbpf-ceil/src/prof.rs`). A run holds its program until it is over, so nobody can throw it out meanwhile, and a piece of this memory is opened for writing again only when no program is left in it.
- **Stack, heap and the tables of a run.** Every thread has its own and uses them again for its next run (`sbpf-ceil/src/jit/g2.rs`; for stack and heap it is Agave's own pool, `solana-program-runtime/src/vm.rs`).
- **The bytes of an account.** A program may write into them directly only if nobody else holds them. Otherwise its first store makes a copy, and the run goes on with the copy. This is Agave's own rule (`create_memory_region_of_account`), and it matters more here, because several runs may look at the same version of an account.

Two tests aim at this. The chains of made-up blocks below ran on 1 to 16 threads with random delays. And with `RS_SAME=1` the program compares at its end all code and tables that the checker has seen with what they were then, and looks for pages that can still be written: with the program that raced there was nothing to find over the first 192 slots of the open hour, neither in the 100 programs that the checker had accepted when nothing was compiled before the clock, nor in the 569 when everything was. One place is known where threads can meet in an order that we did not intend: the counter in the [list above](#known-faults).

## Tests

These ran on the crates that raced. The programs that make them are not in this folder. What you can repeat are the windows, the comparison with the chain, the [planted errors](../replay/README.md#planted-errors) and the [wrong blocks](../replay/README.md#wrong-blocks).

| what | compared with | result |
|---|---|---|
| the open hour, all 16,384 blocks, with the settings of the race | every bank hash and every receipt of the chain | 4,630,946 receipts and every bank hash right |
| chains of made-up blocks: skipped slots, side blocks, wrong ends, upgrades, nonces, votes; 1 to 16 threads with random delays, in 24 of the runs with rubbish in all new memory | the same chains with everything of Fang switched off: every account that is written, every receipt, every bank hash | 80 runs, 502,592 transactions, 0 different |
| made-up programs; recorded programs with made-up input; programs that attack the engine; damaged machine code; every instruction with the values at its edges | solana-sbpf 0.27.0 as published, its interpreter and its compiler | 9.0 million comparisons, 0 different |
| signatures, system calls, calls between programs | the published crates | 14.3 million comparisons, 0 different |
| made-up banks: fees, upgrades, nonces, votes, stakes, forks | the same banks in Agave | 600 banks, 2.0 million comparisons, 0 different |
| made-up footers: good and damaged certificates, other keys and stakes, two forks | verdict and bank hash of Agave | 15,193 checks of a footer, 0 different |
| recorded and made-up blocks, damaged in more than 50 ways, also two such blocks in a row | the block that Agave refuses, and its reason | the same, but for one kind: [two footers](#known-faults) |
| damaged certificates | signers and errors of the published crates | 71,139 footers, 0 different |
| the crates in Agave's own replay path, with Agave's scheduler instead of ours (an earlier state of the engine) | the first 16 blocks of the open hour from a [ledger folder](../ledger), in the loop of `agave-ledger-tool` and in that of the replay stage | every bank hash right; seven planted errors stopped it with Agave's words |
| made-up windows in which programs are new, on two and three threads, so that threads often wait for each other | does a run ever stand still? | 750 runs, none did, and all were right. With one of two locks taken too early, 2 of 20 did |
| one mistake in the machine code of every program, put in between the compiler and the checker ([`RS_MISTAKE`](../../../fang/engine/README.md#see-it-refuse-a-mistake)): a byte, the target of a call, a number in a table; the raced program, first 64 slots, 6 runs | does the checker refuse it, and is everything still right? | 515 of 522 refused. No refused code ran, and every bank hash and receipt was right. The other 7 are harmless: one spoils a guess that is checked after it, with six as much of the heap is cleared as before, or more |
| 45 different mistakes planted in these parts of the engine | does a test notice them? | each of them |
| 9 mistakes planted in the scheduler | do the chains notice them? | 8 of 9 |

The program that raced cannot read its whole store again at the end. So we built it once more from the same source, with the [switches for the controls](../replay/README.md#two-controls), and it replayed the whole open hour with the settings of the race: the hash over all accounts of the chain, made again with the 839,559 accounts that lay in its store at the end, was the one of the last bank.

Not in the 9.0 million: one of solana-sbpf's own tests, `test_max_call_depth_zero`, fails with this compiler without the checker. With a limit of 0 calls it lets one succeed; the chain allows 64.

The ninth of the mistakes in the scheduler switches off a second look at the addresses from lookup tables, before a result that was computed early is used. As far as we understand Agave's rules for these tables, that look can never find anything. We left it in.

## What nobody has proved

Everything here. If the scheduler accepted a result that it should have thrown away, the checker of the machine code would not notice, because the code itself would be right. What would notice it is the comparison with the chain: the bank hash after every
block and the receipt of every transaction, in every hour that we replayed. That is a test on real blocks. It is not a proof for all blocks.
