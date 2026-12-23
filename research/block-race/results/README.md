# Results

Every file ending in `.jsonl` has one line per run, as the run wrote it. `.txt` and `.json` with the same name are the tables that `../race/table.py` makes from it. Only folder names were
replaced in the lines; labels are the ones of the day (`../race/names.py` translates them). `RULES.md` also names times on 16 older blocks. Their lines are not in this folder.

## The race

| file | what it is |
|---|---|
| `main` | **the race**: 8 contestants, 10 rounds, 80 runs. `../race/table.py results/main.jsonl from=484198511` |
| `main-against-agave-next`, `main-against-lean-svm-jit`, `main-against-trjitt` | the same lines, compared with another contestant instead of `agave`: `../race/table.py results/main.jsonl from=484198511 base=trjitt` |
| `main-facts.txt` | time by part, every round, other ways to count: `../race/facts.py results/main.jsonl from=484198511`. The column "with compiling" is hard on trjitt: it ran with its preset `full`, which compiles longest. On 16 older blocks its preset `quick` was as fast (981 against 978 ms) and compiled in 4.9 instead of 8.4 s; these lines are not in this folder. The column flatters lean-svm-jit, which compiles much of its code between the blocks |
| `nothing-recorded` | the same with no logs and inner instructions kept, 5 rounds |
| `other-core` | the same on virtual processor 14 instead of 18, 3 rounds. Windows decides which physical core that is, so it is not a test of the larger cache that the rules had in mind |
| `checks.jsonl` | the first run of every contestant on these blocks, with every comparison switched on. The one of `agave` was the first replay of all, and its account files became the reference for the others. These lines come from `../original/run.py` and have other fields: `label` instead of `spec` (`f-OURS` is `OURS`), `tx_ms`, `txnosig_ms` and `vm_ms` for the clocks, and `ceil` with the counters of the engine |
| `accounts-484198446-192.json` | the SHA-256 of the files with the accounts that each of the 192 blocks changed, from that first run of `agave`. `race.py` compares every run with it |
| `final.txt` | what the race printed while it ran |

The lines hold all 192 blocks of a run. The race counts from slot 484198511; the 64 blocks before were open (`from=0` shows all).

## Before the freeze, on the 64 open blocks

| file in `before-the-freeze/` | what it is |
|---|---|
| `open-blocks` | the last series on open blocks with all contestants, 10 rounds. `host-only` is Agave's engine with our changes around it: 1.57 [1.52, 1.60]. trjitt ran with `TRJITT_ABI=elf` here, with `host` in the race |
| `jemalloc` | Agave's own allocator in `agave` and `rattlesnake`, next to the common one, 5 rounds |
| `jemalloc-in-both` | the same lines, compared with `agave-jemalloc` |
| `emberdancer-settings` | the settings of Emberdancer, 3 rounds, compared with `rattlesnake`. Made after the race on the open blocks |
| `settings-of-the-others` | which settings are best for lean-svm-jit and trjitt, 3 rounds. "Second pass" replays all blocks twice in one process and times the second time. The eager mode of lean-svm-jit, on our adapter, ended with a wrong bank hash in 3 of 3 runs. These lines do not show the reason, so they say nothing about the engine |

## After the race

On the same 128 blocks, if nothing else is said. The blocks were no longer unseen, but no code and no setting of the raced contestants was changed because of these series. They answer questions that came up afterwards.

| file in `after-the-race/` | what it is |
|---|---|
| `pages` | does it matter that only rattlesnake's own code lies on 2 MB pages? 4 rounds, on a busy machine. Also lean-svm-jit with the adapter of its authors: 1.22 [1.15, 1.26] |
| `lto`, `lto-and-2mb-pages` | agave, trjitt and rattlesnake built with full link-time optimisation and one codegen unit, 5 rounds; compared with Agave built like that, and with the same on 2 MB pages |
| `jemalloc-in-both` | the same series, compared with `agave-jemalloc`: the allocator that Agave ships with in both, built like the programs of the race |
| `lto-and-jemalloc.jsonl` | the lines behind these three tables |
| `emberdancer`, `emberdancer-as-base` | **Emberdancer** ([`../emberdancer`](../emberdancer/README.md)) in two settings, in turns with `agave`, `rattlesnake`, and `rattlesnake` with Agave's signature checks (`RSX_SIG8=0`); 5 rounds. `tx` is its time for the work that our clock covers, `own` is its own block clock, which also covers the hashing of accounts on the same core |
| `emberdancer-checks.jsonl` | one extra run for each of the two settings, which compared the error and the compute units of every transaction. The third line is a run of the 64 open blocks without the repair: 7,522 hashed programs in the timed pass (`proghash`) |
| `signatures-and-emberdancer` | the first series with Emberdancer, 5 rounds. **Its row for Emberdancer says little about that engine**: with the setting we used, it hashed whole programs again and again. The page about Emberdancer explains it. The counter `proghash` came after this series, so these lines do not have it. The row with Agave's signature checks is sound |
| `account-table` | rattlesnake without its account table (`RSX_FLAT=0`), 5 rounds. In the lines it had the label `OURSN`, like another control before it; here it is `OURST` |
| `together`, `together-jemalloc` | three things at once: jemalloc in both, Agave's signature checks in both, no account table (`RSX_SIG8=0`, `RSX_FLAT=0`). In the same series the compiler alone with jemalloc in both, and the compiler alone with the buffer for call frames of the interpreter (`RS_SETUP=0`). The tables call it "nothing else", but it still clears only the used part of stack and heap; see `compiler-alone`. 5 rounds; the second table compares with Agave with jemalloc |
| `compiler-alone` | the compiler alone and nothing changed around it (`rattlesnake-engine-plain`): the buffer for call frames of the interpreter is there, and all of stack and heap is cleared. Then the same with the compiled programs on 4 KB pages like Agave's (`rattlesnake-engine-plain-4k`). 5 rounds, in turns with `agave`, `trjitt` and the compiler as it raced |
| `with-checker` | a newer version of rattlesnake with the proved [checker](../../../fang) in front of all machine code (`rattlesnake-with-checker`), and the same program with the checker turned off (`rattlesnake-without-checker`). 5 rounds, in turns with `agave` and `rattlesnake` as it raced. Their numbers are 5 to 9, because the lines were first written behind the five rounds of `parrot`; no round was left out. Compiling and checking come before the clock, in the column "compile" of the table. With the checker the 2 MB pages with machine code are also closed for writing (`RS_HUGETEXT=2`). This version is in [`fang/engine`](../../../fang/engine) |
| `jemalloc-used` | the control that the rules announce for the time after the race; not the 128 blocks but the 64 open ones, 5 rounds: jemalloc in both, with 1.5 GB of memory touched before the clock and settings that make it keep this memory, like in a program that has been running for a while. Compared with `agave-jemalloc-used`: 4.19 [4.14, 4.31]. There were about 1,000 page faults inside the clock (Agave 1,124, Fang 958) instead of about 75,000 (74,774 and 76,164) in `before-the-freeze/jemalloc`. The rules name about 95,000 there, which is the field `faults` of the lines; these are `clock_faults` |
| `old-loop.jsonl` | three checks, no times: an older loop of the replay program that also compares every account that a transaction takes from an address table, on all 192 blocks, with programs built from this folder ([why](../race/README.md#does-the-judge-notice-mistakes)). All comparisons were right. The first run (`rc` -9) had finished them when our own memory watch stopped it, so we ran it again |
| `parrot`, `parrot-and-its-jit` | Anza's experimental branch `parrot/perf` of solana-sbpf ([what it is](../engines/README.md#the-branch-parrotperf)), two separate series of 5 rounds. The first has its compiler parrot, `agave-next`, `rattlesnake-engine` and `rattlesnake`; the second has parrot again, the normal JIT of the branch, and `agave` and parrot built with full link-time optimisation |
| `parrot-both-series` | `agave` and `agave-parrot` from both series, 10 rounds: `../race/table.py results/after-the-race/parrot.jsonl results/after-the-race/parrot-and-its-jit.jsonl only=agave,agave-parrot from=484198511` |
| `lean-code-limit`, `lean-code-limit-against-4` | why lean-svm-jit has slow blocks ([explanation](../engines/README.md#the-other-projects)); not the 128 blocks but the 64 open ones, 4 rounds on a busy machine. Two builds that differ in one number, the room for machine code per program: 4 MiB as in the race, and 64 MiB. Both count a little more than the raced program, replay the blocks twice and time the second pass (`RS_TWICE=1`, without `RS_WARM`); `agave` replays them once. These lines come from `../original/run.py`; here they have the field names of the others |
| `repeat` | `agave` and `rattlesnake`, built from a copy of this folder and run by `race.py`, 4 rounds on a busier machine. Lines of `race.py` have no `arg`; the settings are in `../race/contestants.txt` |

## One line

| field | meaning |
|---|---|
| `spec`, `round`, `arg` | contestant, round, settings |
| `match` | the run ended well, every receipt and bank hash is right, and the account files equal the reference |
| `judge` | what was compared: transactions, how many of them failed on the chain too, bank hashes, differences (`mismatches`), logs cut at Agave's limit of 10,000 bytes (`logs_cut`), and with `audit` also balances. `decimals_not_checked`: decimals of tokens that our block data do not have |
| `tx`, `nosig`, `vm` | milliseconds on the three clocks over all 192 blocks |
| `slots` | the same for every block, with the number of transactions `n` and the compute `units`. `faults`: page faults, `kernel`: time in the kernel, `off`: time in which the thread did not run, `others`: time in which Agave hashed accounts on other cores |
| `prefill`, `proc`, `rss` | compiling and preparing before the first block (ms), the whole process (ms), peak memory (MB) |
| `ghz`, `rate` | measured speed of the time stamp counter; how fast the normal Linux clock ran against it |
| `load`, `foreign` | load of the machine at the start; processors that worked for somebody else during the run |
| `audited` | an extra run with the same program and settings had passed every comparison before this one. In the race it says `false` for `agave` only because its extra run was the first of all and became the reference; in the controls it says `false` where there was no such run yet |
| `gate` | processes of our project that were stopped while the clock ran, how long that took, and how long the run held the machine |
| `counters` | only in `lean-code-limit`, counted inside the clock: `deopts`, blocks left because a joined check failed; `adhoc`, single blocks run outside the compiled unit; `batches` of compiling. `programs`: the 16 programs with the most batches, each with its hash, its bytes of machine code and the same three numbers |
| `window` | `c3` is the raced window, all 192 blocks. `race.py` names it after its snapshot, `484198446` (`old-loop`, `repeat`). In `before-the-freeze/`, `jemalloc-used` and `lean-code-limit` this second name stands for the first 64 blocks alone |
