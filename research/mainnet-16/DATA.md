# Evidence files

All transaction indices are zero-based within a slot. The join key is `(slot, index)`.
The three arms are C (Agave JIT), D (saved hybrid) and F (candidate hybrid). A
`run` is one process in one experiment. A `pair` number identifies a matched triple.
The same 4,710 transactions appear in every launch.

## Input and execution

| File | Contents |
|:--|:--|
| [blocks.json](data/blocks.json) | Parent anchor plus 16 child records. The archived block header gives the previous slot and block ID. The footer contains the expected bank hash at bytes `[6:38]`. Each child includes an archive block CID and SHA-256 of the serialized entries. |
| [entries.csv](data/entries.csv) | Counts, boundaries and terminal hash for each of the 4,541 entries in order. One hash per entry and one final tick per slot in this sample. |
| [messages.jsonl.gz](data/messages.jsonl.gz) | Transaction version, all signatures, message JSON digest, wire digest and selected metadata digest. Raw instructions, account data and log text are omitted. |
| [agave.jsonl.gz](data/agave.jsonl.gz) and [hybrid.jsonl.gz](data/hybrid.jsonl.gz) | Two distinct original receipt streams. All C launches produced one stream. All D and F launches produced the other. Only the six routing counters differ between the streams. |
| [bank.jsonl](data/bank.jsonl) | The common ordered bank log extracted from all 195 launches. Each line includes expected and actual hash, block ID, transaction count, signature count, cumulative failures and snapshot hash. |
| [launches.csv](data/launches.csv) | SHA-256 of the uncompressed receipt and bank streams for each launch, plus CPU, observer flag and the private archive manifest digest. Changed vote positions are recorded for observers only. |

Receipt `id` is SHA-256 of the concatenated signature bytes. The `signature` field
holds the first signature. `err` and `expected_cu` came from the archived metadata.
`status` and `cu` are runtime outputs. `committed` refers to processing by the bank,
so an included transaction can be committed and still have a failure status. `pre`
and `post` fingerprint the transaction accounts. `diff` is the harness comparison
record. The offline checker compares both receipt streams, without reconstructing
the original account bytes.

The `counts` vector holds regular-loader passes, secondary attempts, successful
Memo and token dispatch counts, then Memo and token step counts. PumpSwap and its
child requests are counted separately in the timing trace. Program counts are
invocations, not distinct transactions.

JSON digests use UTF-8, sorted object keys, compact separators and unescaped Unicode.
The metadata digest covers pre/post lamport balances, pre/post token balances, loaded
addresses and return data. A missing top-level field in that set becomes JSON null.
Log and inner-instruction digests are in the receipt streams. The bank log and receipt
stream digests include the final LF.

## Timing

| File | Contents |
|:--|:--|
| [runs.csv](timing/runs.csv) | All 180 timed launches, positions, process and phase durations in nanoseconds. `times_sha256` covers the original timing CSV without the experiment and run columns. |
| [slots.csv](timing/slots.csv) | 2,880 per-slot records, each with counts, block ID, bank hash and timings for the slot and three cohorts. |
| [transactions.csv.gz](timing/transactions.csv.gz) | 847,800 integer transaction timings plus routed PumpSwap call and child request counts. |
| [cohorts.csv](timing/cohorts.csv) | One fixed label per signed transaction. `pump` includes PumpSwap, `leaf` contains secondary worker calls only, `other` has no worker calls. A transaction with both belongs to `pump`. |
| [summary.csv](timing/summary.csv) | 1,260 paired summaries over five experiments, three comparisons, seven scopes and twelve metrics. |
| [provenance.csv](timing/provenance.csv) | Digests of the shared host, observer, workers and private experiment records. They identify artifacts without distributing the executables. |

`FC` compares F with C, `FD` compares F with D and `DC` compares D with C.
Each comparison uses the same CPU and matched triple. `earlier` and `later` group
the first arm by its position relative to the second. `first_triple` is launches
4–6, after observers 1–3. `following` is launches 7–39. A negative percentage
means less elapsed time for the first arm. Millisecond values in the summary are
paired differences.

The transaction cohorts partition `tx_ns`. `bind_ns` overlaps slot time and
`finish_ns` is inside `window_ns`. Do not add overlapping phase measurements.
The primary metric is `process_ns`.

## Audit limits

[verify.py](verify.py) checks the published input and receipt records and invokes
[verify_timing.py](timing/verify_timing.py). The integrity manifest normalizes CRLF to
LF for text files and uses the exact compressed bytes for gzip files. The program
never reads external files unless given an archive directory. Recomputing the stored
hashes does not prove that a particular machine produced these timings. Independent
execution requires the bank, historical state and worker implementations.
