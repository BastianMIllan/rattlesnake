# Fang inside Agave's validator, in a private cluster on one PC

> **Experimental.** Fang is our prototype. Nothing on this page makes it fit for a public network: do not vote with it there.
> The [checker](../../fang) that reads its machine code before it runs has a proof. Fang itself, and everything on this page, is tested, not proved.

Until now we had shown Fang only in programs that replay recorded blocks. For this test we put its crates into the validator of Agave 4.5.1, the whole program with network, consensus, votes, block
production and snapshots. It ran for 3 hours and 15 minutes beside three unchanged validators with the same stake. All of it runs on one PC, in a network of its own that reaches nobody outside.

## Result

**63,790 slots that Fang's node and at least one unchanged node finished, and every bank hash the same.** Fang's node voted, replayed the blocks of the others, and made 16,210 blocks that the others replayed
and that became final. The unchanged `agave-ledger-tool` then replayed what Fang's node had in its ledger, 63,791 blocks, 16,232 of them its own, and came to the same hashes.

| | |
|---|---:|
| length | 3 h 15 min, 68,067 slots, 15 changes of epoch |
| slots that at least two nodes finished: bank hashes compared (Fang's node was one of them in 63,790) | 64,049 |
| **different** | **0** |
| blocks that one node refused and another one finished | 0 |
| snapshots of all accounts, made by two or more nodes for the same slot: hashes compared; different | 319; 0 |
| blocks of Fang's node that became final, of the slots that it had to lead | 16,210 of 16,856 |
| slots whose leader's block was skipped: Fang's node; the three unchanged ones, which we stopped on purpose | 3.8 %; 6.8, 7.5 and 6.0 % |
| transactions of the load: succeeded; failed on the chain; never on the chain | 4,708,988; 883,445; 12,611 |
| transactions that Fang's node replayed with its table of accounts; left to Agave's way | 4,180,990; 3,016 |
| instructions of on-chain programs that ran in machine code of Fang's compiler | 99.5 % |
| machine codes that the checker was asked about, in eight starts of the node; accepted; refused | 1,456; 1,456; 0 |
| asked at Fang's node and at an unchanged one for the same slot: results of transactions; trial runs; lists of 90 accounts | 5,224,592; 23,259; 22,259 |
| **different** | **0** |

Every block of this version of Agave carries the hash of its bank. So each node compares by itself: it refuses a block with another hash than its own, and it stops when the cluster finalizes such a block.
`compare.py` compares once more, from the logs of all nodes. It also looks for blocks that one node refused and another one finished.

The run was planned for four hours. It ended itself when the disk of the PC had only 30 GB free. Its length is by the wall clock. A slot is 200 ms here and took 172 ms on average; a part of that comes from the
clock of Linux on this PC (WSL), by which the nodes count their slots and which ran about 10 % fast.

**The load**: transfers, tokens of both token programs, nonces, lookup tables, new and closed accounts, transactions that fail, programs made at random that are deployed, called, upgraded and closed while the
cluster runs, and 42 recorded transactions of mainnet, signed with keys of the test, with the 46 programs that they call. Votes are not in it; with this consensus they are no transactions. Nor are transactions
that change stakes or vote accounts. Another 144,262 transactions reached no block because the node that they were sent to had just been stopped or was starting.

**What was done to the cluster meanwhile:**

- An unchanged node started anew every five minutes, with nothing but its old votes and a snapshot that Fang's node had made: 38 times. Fang's node did the same with a snapshot of an unchanged node: 3 times.
- Unchanged leaders were stopped for a moment in the middle of their blocks, 156 times, so that forks arise. In Fang's node 249 blocks got two or more children, and 78 finished blocks were dropped.
- Fang's node was made to stand still for 18 seconds 10 times. It was killed hard 4 times and came back. Its first process ran for 58 minutes.

**Shorter runs, for what the long one does not have:**

- Features. 47 features of Agave that had been off became active at one change of epoch, while the load ran: length of a slot, rent, address space of programs, system calls, loader and others. 1,481 slots, all equal.
  Fang's compiler knows only the environment that mainnet has now: before that change it took no program, after it nearly all.
- Receipts. In the same run one node with Fang and one without kept the history of transactions. `getBlock` said the same about all 83,965 transactions: errors, logs, balances, inner calls, computing units.
  In two of the 1,213 blocks the same rewards stood in another order; two unchanged nodes differ in the same way. A node that keeps this history does not use
  Fang's table of accounts, so this run says nothing about the table.
- Incremental snapshots. An unchanged node began with nothing but the full and the incremental snapshot of Fang's node, then Fang's node with those of an unchanged one. 2,152 slots, all equal.
- Fuller blocks. With 3,000 transactions a second and Fang in two of three nodes, half of the blocks had more than 621 signatures, the fullest 2,943; a block had about 490 transactions on average. 578 slots, all equal;
  whole turns of leaders of both kinds were skipped, the PC was too small for that.
- A quiet cluster. Of three nodes that nobody disturbed for 11 minutes, Fang's lost 1 of its 1,220 slots, the unchanged ones 11 of 1,349 and 6 of 1,340.
- Everything twice. Every part of Fang that can do so also did its work in Agave's way and stopped at the first difference: 476,992 values of the table of accounts and 10,122 vote accounts, in 1,341 slots
  with 16 forks. All equal.
- Stakes that change. In 280 seconds with 25 short epochs, 4,641 transactions on stake accounts and 3,668 on vote accounts went through, and each of two nodes with Fang and two unchanged ones began once with
  nothing but a snapshot of the other kind of node. 1,506 slots, all equal.
- A leader that cheats. In six runs one unchanged node was turned into a test leader. It sent two versions of a block, wrong bank hashes, transactions twice, wrong and old certificates, and its last block so late
  that the next leader had to change the parent of its own block. 4,725 slots, 232 of them with such blocks. Fang's nodes refused the same kinds of blocks as the unchanged node, for the same reasons, and all nodes
  that finished the same version of a block had the same hash. This test leader, and the load of the run before, are not in this folder.

**The controls.** A Fang with a planted mistake has to be noticed. With one update of its table of accounts left out, its node had another hash than the others at slot 54, refused the block and stopped itself;
the others went on. With one byte changed in each of 26 machine codes, the checker refused 25, Agave's compiler took over, and all hashes stayed right. The one that it accepted does the same as before: the byte
belongs to the constant of a division, and the next instruction of the program throws the quotient away. Six more mistakes, planted one at a time, were noticed, too. Four of them gave another hash. The other two,
a processed transaction that the node does not remember and a certificate with a wrong signature that passes, left all hashes equal: they showed only in blocks that one node refused and another one finished.
The first version of `compare.py` did not look for such blocks and missed these two. Now it does, and it has gone over every run on this page again.

## What is on, what is off

| part of Fang | in the validator | why |
|---|---|---|
| compiler for on-chain programs, with the proved checker | on | depends only on the bytes of a program and on its environment |
| programs kept by their content, made ready by two helper threads | on | an upgraded program, or the same address on another fork, has other bytes and is another entry |
| calls between programs, system calls, derived addresses | on | work inside of one transaction; an address that is remembered depends only on its seeds |
| account hashes, 16 at once; hash trees of large accounts are kept | on | the same function of the same accounts; what is kept is compared with the new bytes |
| certificates of a block checked in groups | on, without the thread that works ahead | an answer counts only for the same bytes and the same list of validators. The group is weighted with random numbers of 128 bits that are drawn when the certificates are there; what does not pass is checked again by Agave's code. There is no next block to work ahead for |
| vote accounts: only what has changed is written and hashed again | on, without the rewards worked out ahead | used only if a bank holds the very object that was stored last, else Agave's way; the part that works ahead knows one line of blocks only |
| table of the accounts of a block | on in replay only | a leader writes transactions into the block between execution and commit, that stays Agave's way. The table goes to the first child of a block, other children begin with an empty one. It steps aside for a node that keeps the history of transactions, for Geyser plugins and for account indexes |
| several blocks at once, everything read ahead | off | belongs to our replay program. It needs one chain of blocks that lie ready; a validator has forks and gets one block at a time |
| signatures checked eight at a time | off, so Agave's own code checks the signatures of all transactions | nothing in Agave hands over more than one transaction at this place |
| large memory pages for the program's own code | off | for this the running program moves its own code. We did that in the races, not here |

## What had to change

[`validator.patch`](validator.patch) has every line. **Against the public engine**: a new function `Bank::replay_transactions`, called where Agave replays a block, so that a leader never uses the table of
accounts (`runtime/src/bank.rs`, `runtime/src/transaction_execution.rs`); it also hands on one error that the short way of our replay program kept to itself, an error that Agave expects in a leader only. And one
path to a crate that had only compiled together with the tests (`svm/src/flat/wave.rs`). **Against Agave**: ten crates and `solana-sbpf` are Fang's, the new crate `fang/start` sets everything up in the first line of
`main`, and the ledger tool loses its debugger for programs. Seven packages are new in `Cargo.lock`, all of them ours; no version of another package changed.

## What this does not show

- **Speed.** All nodes share the same processors, so there are no times of blocks here. In Agave's own replay stage, alone on the PC, Fang's crates with the switches of this page were 1.36 times as fast as
  Agave's crates over 64 blocks of mainnet from the hour that we developed Fang on (median of five rounds in turns, 8 threads, nothing compiled before). Most of what the [one-hour race](../one-hour) shows comes from the replay program around the
  crates, and a validator does not have that. With as little load as here it hardly matters: over 11 minutes a node with Fang used 7 and 9 % less processor time than two equally old unchanged ones (one run).
- **Mainnet.** Here are fewer than 500 transactions a second, four nodes, a small state, one PC, no real network between the nodes, and nobody who attacks. The PC
  has a Ryzen 9 7950X3D. On a processor without AVX-512 Fang hashes accounts in another way, and that has not run in a validator.
- **Harmful programs.** The programs of the load are real ones and random ones, none was written to do harm. In Agave's validator a panic in any thread ends the process; so a program on which Fang's compiler
  panics would stop every node with Fang. No run on this page had such a panic.
- **Weeks.** The memory of Fang's node, once it was warm, went up and down between 2.8 and 3.9 GB, in the process that ran for 58 minutes as in the later ones. Equally old unchanged nodes go up and down in the
  same way, 0.3 to 0.4 GB lower. What happens after days we have not seen. One thing we know: Fang keeps about 1.6 MB for each thread that has run programs, and does not give it back when the thread ends.
  Agave ends such threads from time to time. How much that adds up to in a node we have not measured.
- **Every way of running a node.** With the history of transactions, with an account index and with the Geyser interface switched on it ran for minutes, with a real Geyser plugin never.
- **The change to Alpenglow.** The cluster has this consensus from its first slot, as a new test cluster of Agave 4.5.1 does. The change on a running chain was not tried.

## Repeat it

You need Linux on x86-64 with AVX2 and BMI2, about 16 GB of free memory, 40 GB of disk, and what Agave and Rattle need to be built.

All results on this page were made with the checker of commit `5407868`. Whoever wants the same programs has to build them from commit `94b49cf`, the first one with this folder, which still has that checker. Here `setup.sh` takes the checker in
[`fang/checker`](../../fang/checker), a later version. Its theorem asks for one thing that this engine does not do ([what is not proved](../../fang/engine/README.md#what-is-not-proved)).

    ./setup.sh                                  # builds Agave, Agave with Fang and the load, and fetches the programs for the genesis
    ./run.sh first 600                          # 10 minutes: 3 unchanged nodes and one with Fang; every table compares itself with Agave's way
    VARS=BROKEN ./run.sh broken 150             # the control: here a hash has to be different
    python3 make-steps.py 14400 --block=300 --part=12 > steps.txt; STEPS=$PWD/steps.txt VARS=STAY_ON SNAPSHOTS=200 RATE=450 LOAD=--burst=200 ./run.sh long 14400     # the long run

    GENESIS="$(python3 pending.py work/agave work) --primordial-accounts-file $PWD/work/pending.yaml --slots-per-epoch 432" ./run.sh features 340     # features that become active

`run.sh` makes the keys and the genesis, starts the nodes, the load and the disturbances, lets the unchanged ledger tool replay the ledger of Fang's node, and calls `compare.py`; the result is in
`work/run/NAME/result.json`. `cluster.sh` starts and stops single nodes, `verify.sh` replays one ledger, `blocks.py` compares what two nodes say through RPC, `snapshots.py` compares the hashes of the snapshots, `report.py` adds up
what Fang says about itself. The nodes run in a network namespace that has only a loopback device, and the keys are made for the run. The recorded transactions of mainnet and their accounts (112 MB) are not in
this folder; without them the load has 16 kinds of transactions instead of 17. [`results/`](results) has the numbers of these runs, but for the ones with changing stakes, with the test leader and with the six other mistakes. Three of the runs in that folder (`comparisons`,
`control-table` and `control-checker`) used a program from a slightly earlier state of the sources, which differs in comments, messages and functions for tests; the others used what `setup.sh` makes. The program that measured Agave's replay stage alone is
not in this folder.
