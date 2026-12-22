# The scripts that ran the race

These are the scripts as they were used on 22 December 2026, for reading and not for running: they need our machine, our folders and a lock that we share among our jobs.
`../race/race.py` and `../race/table.py` do the same work on any machine.

Only private names were replaced: `/PROJECT`, `/OLD-PROJECT`, `/HOME`, `/CARGO` and `/dev/shm/PROJECT-` stand for folders, `HELPER-1` to `HELPER-4`, `PROJECT-FOLDER` and `PROJECT-FOLDER-2` for names of
programs and folders. With the names put back, the files have the SHA-256 of the list in `../FINGERPRINTS.txt` (`freeze_list.sh` made that list and is not in it).
In their comments "the lab" is our earlier replay program, and a "rival" is one of the other engines.

| file | what it does |
|---|---|
| `freeze_list.sh` | writes the list of fingerprints before the closed blocks are opened |
| `final2.sh` | everything after that: agave opens the blocks, every contestant is checked once, then the race and the two side series |
| `race.sh` | one series on open blocks |
| `gwin2.py` | the rounds: order, two runs side by side, the gate |
| `freeze.py` | stops the other processes of the project while a clock runs |
| `run.py` | one run and its verdict |
| `table.py` | the table |
| `arms.txt` | the contestants with their settings |

The series after the race ran with the same `gwin2.py`. Only the one with Emberdancer used a variant of it that can also start `../emberdancer/drive.py`.
