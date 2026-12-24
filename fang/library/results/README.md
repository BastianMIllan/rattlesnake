# Results

Every run behind the section [Times](../README.md#times), one line per run, in the order in which they ran.
All but the rehearsals are over the [raced hour](../../../research/one-hour), and all are from 24 December
2026.

| File | What | Runs |
|---|---|---:|
| `hour.jsonl` | The program that this folder builds, beside the engine that raced and Agave 4.5.1 with the best setting that we have found. The numbers of the page | 9 |
| `earlier.jsonl` | The same with another build of the same sources, about an hour before. Rounds 0 and 1 are the try that was broken off | 15 |
| `cost.jsonl` | That other build, and the same engine without the proved functions | 6 |
| `rehearsals.jsonl` | Short runs over the first 192 slots of another hour, in front of each series, to test the tools. They decide nothing | 12 |
| `tables.txt` | What `tables.py` makes of the first three, by both clocks | |
| `programs.txt` | SHA-256 of the programs | |

Every run was right. No run of `hour` and `cost` was disturbed. In `earlier` four were, all in the
try that was broken off, and one was in the rehearsals.

[`RULES.md`](RULES.md) has the rules, and [the hour](../../../research/one-hour/results/README.md#one-line)
says what the fields of a line mean. `spin.so` is made from
[`spin.c`](../../../research/one-hour/replay/spin.c). The names of other programs on the PC are left out.

```sh
fang/library/results/tables.py                # prints tables.txt
```

The program that you build has another SHA-256, because the paths of its sources stand in it. The build in
`earlier` was made in another folder. It is another file, with the same amount of machine code, to the
byte.
