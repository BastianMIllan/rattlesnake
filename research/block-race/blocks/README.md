# The blocks

A window is a run of consecutive mainnet blocks with everything a replay needs: the blocks with their recorded receipts, the state of every account they use
just before the first one, and the vote accounts and leaders of the epoch.

| file | what it is |
|---|---|
| `fetch.sh` | gets a window from public servers, without an account or a key |
| `collect.py`, `carlib.py`, `features.json` | the program behind it, as we used it for the raced window ([one check was changed on the way](#how-a-window-is-checked)); only the addresses of the snapshot server's lists are new, because the server moved them on 22 December 2026. `collect.py --help` explains each step. It can also use a paid service; `fetch.sh` never does. Its text mentions a self-test on files that are not here |
| `raced-window.json` | the description of the raced window: every block with its bank hash, leader and number of transactions, and the SHA-256 of all files |
| `raced-window.sha256` | the same 1,174 files (and the description itself) as a list for `sha256sum -c` |

## The raced window

| | |
|---|---|
| snapshot | slot 484198446, `snapshot-484198446-3iQZKt6MHT2EkF8EVxLrXMWuec9h1mfPpu1bJgQ5MKYB.tar.zst`, 126.7 GB |
| blocks | 192: slots 484198447 to 484198638, 21 December 2026, epoch 1120, no skipped slot |
| open part | the first 64 blocks: harness and settings were tested on them |
| closed part | the last 128 blocks, slots 484198511 to 484198638: replayed for the first time in the race |
| transactions | 47,120 (12,558 of them failed on the chain, and have to fail in the same way), 28,868 of them in the closed part |

A run starts at the snapshot, so it replays the 64 open blocks first. Only the clocks of the 128 closed blocks count.

## Can I get the same blocks?

Only for a few days. On 22 December 2026 the snapshot was still there, and `blocks/fetch.sh snapshot-484198446-3iQZKt6MHT2EkF8EVxLrXMWuec9h1mfPpu1bJgQ5MKYB.tar.zst` read it. The blocks stay in the public archive, but a snapshot of all accounts is deleted after a few days, and without it nobody can
build the state before the first block. A replay does not need all of it: the raced window, with only the accounts that its blocks use, is 1.3 GB, or 242 MB packed.
The packed file (`raced-window.tar.xz`, 242,042,032 bytes, SHA-256 `6d851581bfb19149227bc0f4de76990d50b5348d7c75aeec9e45b80ed91cd27d`) is too large for this repository.
Open an issue if you want it. `RACED_URL=file:///PATH/TO/raced-window.tar.xz blocks/fetch.sh raced` compares it with this SHA-256, unpacks it and compares every file with the list.

Everybody can fetch a new window, though, and repeat the race on blocks that did not exist when the programs were frozen:

```
blocks/fetch.sh            # which snapshots can be used now
blocks/fetch.sh newest     # 192 blocks behind the newest one
```

This reads one whole snapshot, about 130 GB, once from the public server and keeps only the accounts it needs. It took us about 80 minutes for the raced window.
The public servers are `snapshots.vx.tools` (the snapshot), `files.old-faithful.net` (the blocks) and `api.mainnet-beta.solana.com` (the receipts a second time). They belong to others, so please fetch a window once and keep it.
`fetch.sh` cannot take a window with a skipped slot or the end of an epoch in it. If it stops for that reason, take another FILE or a smaller COUNT. A complete run for the window of the race took 1 h 46 min on 22 December 2026 and gave exactly the files of the race ([what we tested](../README.md#run-it-yourself)).

## How a window is checked

- The receipts come from two independent public sources, the block archive and an RPC service. They must be equal for every transaction.
- The blocks must form a chain: every block names the one before it, and the block hashes follow from each other.
- The state is right if the replay with Agave gives, after every block, the bank hash that the leader wrote into the block. A bank hash changes with every account that a block writes, so one wrong
  lamport in such an account shows. The checking run also compares the balances of all accounts that a transaction names. Wrong data in an account that is only read shows only if a result changes
  ([an example](../race/README.md#does-the-judge-notice-mistakes)).
- The last step of the collector stopped at first for the raced window: one of its checks did not know the case that an address table is made inside the window. We added three lines for this case to `collect.py` and
  ran this step again, three minutes before the freeze. The downloads were not touched.
