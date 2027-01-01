# 183 test chains for SIMD-0676

Two programs that build small Solana networks with an engine, block by block, and print what other validators would see of them: the hash of each block, the sum of all money, and whether a snapshot is accepted. Built once with each of the [three engines](../engines), they show where three readings of the same text come to a different result.

- [`src/bin/stakes.rs`](src/bin/stakes.rs): 53 chains for the ordinary cases. They were written from the [proposal](https://github.com/solana-foundation/solana-improvement-documents/blob/eeeeb966deb9169b19a81cb03368b981b8d1cb31/proposals/0676-on-chain-epoch-stakes.md) before the three engines were begun. For this folder the code was only put in order, and one wrong label was corrected.
- [`src/bin/open.rs`](src/bin/open.rs): 130 chains for unusual situations. They were written afterwards, most of them for places where the text says nothing or can be read in two ways.

[CHAINS.md](CHAINS.md) says in one line what each of them does.

## Results

In how many chains every block hash, all the money and every decision about a snapshot are the same:

| | the 53 ordinary ones | the 130 unusual ones |
|---|---:|---:|
| **built from the text alone** | | |
| claude-a and claude-b | 53 | 121 |
| claude-a and deepseek | 53 | 107 |
| claude-b and deepseek | 53 | 100 |
| all three | **53** | **99** |
| **the last versions** | | |
| claude-a and claude-b | 53 | 130 |
| claude-a and deepseek | 53 | 120 |
| claude-b and deepseek | 53 | 120 |
| all three | **53** | **120** |

Of the 31 chains that differ between the versions built from the text alone, 20 are about snapshots in which something is missing, wrong, or too much: whether to refuse them. In five, accounts of the owner are left over that the engine itself didn't publish: whether to close them. Three ask whether the admission ticket (SIMD-0357) has to be active, two are about an account that is marked as executable, and one about an account with too little money.

In the last versions ten chains differ. Five of them (o061, o063, o090, o100, o129) did so from the beginning. The other five (o071, o073, o088, o089, o115) were the same at first and differ since DeepSeek's round 5, in which it began to rebuild lost stakes. So 26 of the 31 differences are gone, and five new ones came. The ten come down to four questions:

- **An account that is there already and marked as executable** (o061, o063): does publishing clear the mark? The bank hashes differ.
- **Stakes that the manifest of a snapshot lacks and a published account has** (o088, o089, o090, o115, o129): rebuild them, or refuse the snapshot?
- **An old account that contradicts stakes which the manifest doesn't need any more** (o071, o073): whether an engine can notice it depends on how many epochs it writes into its manifests.
- **Agave's tool that makes a snapshot smaller** (o100): two engines changed the tool so that it keeps the published accounts, and the third refuses what the tool writes.

The tables, with one line for each chain that differs: [`results/first.txt`](results/first.txt) and [`results/final.txt`](results/final.txt). What `compare.py` printed is in `results/compare-first.txt` and `results/compare-final.txt`, with the reasons that the engines gave.

**The same isn't the same as right.** If all three engines make the same mistake, no comparison of this kind shows it. There's one second look: for the newest account at each boundary, the programs also work out themselves what the text asks for, byte for byte, from the stakes that the engine uses for consensus, and print whether the engine has exactly that. In these runs it always had, more than 600 times for each version. This is our own reading of the text, though.

**The last versions aren't independent.** After the first version we told each builder about situations in which its engine did something that didn't seem to fit the text, and many of them came from these chains. So only `first` says how far three builders get from the text alone. [`../engines`](../engines) has the details.

## Run them

```
../engines/build.sh all
for v in claude-a-first claude-b-first deepseek-first; do ./build.sh ../engines/work/$v/fang; done
./run.sh claude-a-first claude-b-first deepseek-first
./compare.py claude-a-first claude-b-first deepseek-first
```

`build.sh` takes any folder with the sources of an engine that changes Agave 4.5.1 in the same way (`rattlesnake/patch` and `replay/Cargo.toml`). It needs Rust 1.100.1, a C compiler, make, perl and python3, and up to 3 GB of disk. With 5 compiler jobs, the first engine took between 3 and 5 minutes and each one after it less than a minute. The 183 chains take about half a minute for each engine, and `compare.py` prints the table and the chains that differ. `ONLY="s003 o070" ./run.sh NAME` runs single ones.

Chains with a snapshot lock memory, and Linux often allows 64 MB for that. `run.sh` therefore runs only two of them at a time, and repeats one that says "Cannot allocate memory".

## What they don't show

- The chains are small: up to 18 validators, and about 2,000 in four of them. Epochs mostly have 32 slots. Ten chains have the 432,000 of mainnet, with few blocks in them.
- They work with a `Bank` of the engine in one process. There's no network, no votes, and no whole replay program.
- The feature's key is made up ([`feature-id.txt`](feature-id.txt)), because the proposal has none yet.
- Many chains begin with something that can't happen on mainnet, for example an account of the owner in the genesis file.
- Two of the three builders are the same model, so their agreement is worth less than that of two different ones.

## Controls

Two engines that both stop early look the same, although nothing was tested. So most chains of `open` print lines with `control`, which show that the chain got to the place that it's made for. In the results here none of them says NO. One chain without such a check at the right place had this fault: in the earlier form of o066 both forks made the same slot, every engine stopped there, and it counted as the same. It's repaired here, and all six versions agree in it.
