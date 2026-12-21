<img src="../../.github/banners/mainnet-replay.png" width="100%" alt="Mainnet Replay">

# Replay evidence · 16 consecutive Solana mainnet slots

**The replay matched 4,710 transaction outcomes and all 16 archived bank hashes.
Agave JIT took less time in all 60 paired comparisons against our five candidates.**

We ran the same sequence of signed mainnet transactions offline in a shared bank harness.
All three configurations used a sparse reconstruction of the parent state. The hybrid
sent selected program calls to Rattlesnake. Agave handled the rest.

| Mainnet window | Recorded workload |
|:--|--:|
| Slots [483398302](https://explorer.solana.com/block/483398302) through [483398317](https://explorer.solana.com/block/483398317) | 16 consecutive slots |
| Ordered transactions | 4,710 |
| Successful / expected failures | 3,219 / 1,491 |
| Legacy / v0 / v1 transactions | 786 / 1,198 / 2,726 |
| Signatures / proof-of-history links | 4,947 / 4,541 |
| Timed launches / additional observers | 180 / 15 |

**Scope.** This is evidence from experiments C212–C216. The [J3 synthetic benchmark](../../jit/README.md)
is a separate experiment. This release lets you check the replay records, transaction
identities and timing calculations. The private hybrid engine, executable images, bank
harness and parent accounts are outside this release. Independent reruns of execution
and full parent-state restoration remain open.

## Results

Each row compares 12 matched triples. **C** uses the ordinary Agave JIT loader.
**D** is our saved C171 hybrid. **F** is the candidate, changing only the worker for
PumpSwap. The three time columns show median milliseconds for the full 16-slot run.
The percentages are medians of the 12 individual paired changes. Positive means slower.

| Candidate | C (ms) | D (ms) | F (ms) | F vs C | F vs D | F wins vs C |
|:--|--:|--:|--:|--:|--:|--:|
| C212 · Reuse the last region lookup | 5,756.147 | 6,239.130 | 6,215.717 | +8.06% | +0.85% | 0/12 |
| C213 · Link native blocks at program entry | 5,532.115 | 6,028.587 | 6,038.983 | +9.05% | −0.24% | 0/12 |
| C214 · Fuse a move and an addition | 5,812.430 | 6,363.038 | 6,319.626 | +9.11% | −0.62% | 0/12 |
| C215 · Move the fusion check into the move handler | 5,720.612 | 6,237.338 | 6,328.613 | +7.84% | +0.31% | 0/12 |
| C216 · Combine region reuse and native entry blocks | 5,543.061 | 5,979.738 | 6,037.826 | +8.99% | +0.44% | 0/12 |

C215 had the smallest gap to Agave in its own run but lost 10 of 12 pairs to the saved
build. C214 reduced time by 0.62% against that build and won 7 of 12 pairs. We retained
C171. Different sessions had different control times, so ranking candidates by raw
milliseconds across sessions would be misleading.

### Where the time went

Shared setup and evidence collection account for much of the process time. The gap
widens when we restrict the timer to transaction processing. These measurements cover
whole transactions, including other programs and nested calls.

| Candidate vs Agave | Launch through exit | All transaction processing | 608 transactions containing PumpSwap |
|:--|--:|--:|--:|
| C212 | +8.06% | +31.92% | +112.61% |
| C213 | +9.05% | +34.43% | +118.16% |
| C214 | +9.11% | +33.85% | +114.91% |
| C215 | +7.84% | +33.90% | +107.94% |
| C216 | +8.99% | +33.12% | +115.24% |

The other groups contain 482 transactions with secondary worker calls and 3,620 without
a worker call. Of 23,577 calls counted by the instrumented loaders, the hybrid routed
1,188 PumpSwap, 878 token and 40 Memo calls to workers. The remaining 21,471 went to
Agave. This makes the worker share **8.93% by call count**. It says nothing about its
share of execution time. Child requests are recorded separately.

**Review question.** How would you isolate the cost of crossing the worker boundary
from guest execution while retaining the same account permissions, compute meter and
rollback behavior? If you spot a problem in the comparison, please
[open an issue](https://github.com/BastianMIllan/rattlesnake/issues) with the experiment,
pair, slot and transaction index where applicable.

## Audit the published records

Run this from the root of the `research/j3` branch with Python 3.9+. The default check
is offline and uses only the standard library.

```sh
python3 research/mainnet-16/verify.py
```

1. Check file digests and join every launch to its receipt and frozen-bank record.
2. Rebuild the 4,541 proof-of-history links using the ordered signatures and entry
   boundaries. Check the terminal tick and the blockhash chain for every slot.
3. Compare each paired receipt field except the six loader counters, which are checked
   separately. Check expected failure status and compute charges. Compare recorded
   frozen bank hashes with the bank hashes in the archived footers.
4. Verify the execution order, CPU placement and 847,800 transaction timing rows.
   Rebuild the raw timing file digests, 2,880 per-slot measurements and 1,260 timing
   summaries. Add `--splits` to print process-time results by CPU, order and first vs
   subsequent triples.

The verifier checks the consistency of the published evidence. The stored SHA-256
values identify files. They do not attest to the machine's performance. The default
check uses signature records for PoH. Cryptographic signature validation needs the
original signed messages, as described below.

### Cross-check with your own archive

Save a complete `getBlock` result for each slot as `483398302.json` through
`483398317.json` in one directory. Both a JSON-RPC envelope and its `result` object
work. Here is the request shape for the first slot.

```json
{
  "jsonrpc": "2.0", "id": 1, "method": "getBlock",
  "params": [483398302, {
    "commitment": "finalized", "encoding": "json", "transactionDetails": "full",
    "maxSupportedTransactionVersion": 1, "rewards": false
  }]
}
```

```sh
python3 research/mainnet-16/verify.py --blocks /path/to/blocks
```

This additionally compares parent and block hashes, order, signed messages, error
details, fees, compute charges, logs, inner instructions, balance metadata, loaded
addresses and return data. JSON comparisons use the recorded schema, including how
optional fields are represented. A provider that omits metadata or returns a different
schema may fail this check. Inspect the failing slot and index before drawing conclusions.

For an independent signature check, use `"encoding": "base64"` in the same requests.
With the Python `cryptography` package available, run

```sh
python3 research/mainnet-16/verify.py --blocks /path/to/base64-blocks --ed25519
```

This checks each transaction's wire digest, extracts signer keys from the signed
message and verifies all 4,947 Ed25519 signatures. The parser supports the layouts in
this specific corpus. Neither command contacts an RPC provider. We tested the JSON
check against our original saved responses and the signature check against transaction
bytes taken from the archived entries, wrapped in the same response schema.

A Solana RPC blockhash, a block ID and a bank hash are different values. `getBlock`
alone cannot authenticate the footer bank hash. The bank comparison here is between
two archived records. Independently deriving that hash requires executing the block
against the appropriate state.

## How we ran the experiment

- **Input.** We combined finalized RPC transaction metadata with ordered ledger entries
  and block markers from the Old Faithful archive. The parent is slot 483398301.
  The window had already been used in development. Sixty comparisons reuse the same
  16 blocks on one machine. They give no estimate for unseen blocks.
- **State.** The bank used snapshot metadata, a pinned parent accounts lattice hash,
  selected accounts and program images, and reconstructed sysvars and status history.
  It did not scan a complete restored AccountsDB. The harness processed transactions
  one at a time in ledger order, without the validator scheduler.
- **Reference.** The same Rust host used Agave 4.5.1 and solana-sbpf 0.27.0 with JIT.
  C uses the ordinary loader inside that diagnostic host. D and F use hybrid routing.
  These results measure this harness, with no network ingestion, consensus, vote
  production or validator throughput measurement.
- **Placement.** AMD Ryzen 9 7950X3D under Ubuntu on WSL2. Each process had the same
  six permitted logical CPUs (14, 16, 18, 20, 22, 24) for setup. Each process prefills
  the same set of 284 programs. The timed slot thread and workers were pinned to 18
  or 24. Each of the six C/D/F orders ran once per placement. There was no forced
  OS cache flush.
- **Clocks.** The main timer includes process launch, archive and signature checks,
  initialization, prefill, program execution, communication, checked output and
  shutdown. The transaction timer starts before per-transaction verification and ends
  after execution, commit and batch release. It excludes the surrounding receipt
  comparisons. Some phase clocks overlap. We calculate `100 × (F / C − 1)` per
  matched pair before taking the median. Comparing the two medians yields a different
  statistic.
- **Observers.** Three extra launches per experiment collected detailed traces and
  were excluded from timing. The private observer checks matched 18,947 signed writes
  in order and 39,763 records by account within stage. Unsigned vote-account writes
  at the footer differed in order. We expose the changed-position count per observer.
  The public files do not include those full traces or let you repeat that check.
- **Acquisition caveat.** The system wall clock moved backward by about 5.51 seconds
  between two archive reads for the last pair of slots. The original chronology check
  failed. A separate offline review validated the recorded content and preserved the
  exception. We use those slots as known inputs only.

See the [data dictionary](DATA.md) for the raw records, units and expected scope.
