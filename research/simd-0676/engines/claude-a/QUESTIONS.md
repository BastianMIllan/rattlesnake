# What claude-a was told after its task

These are summaries. The messages themselves aren't in this folder. The task is [BRIEF.md](BRIEF.md).

**Before its first version was finished,** on 31 December 2026 at 21:27, it was told to hand in. A minute later it was told that there is no deadline. Neither message said anything about the upgrade. Its last change to a code file was from before 21:00 then, and it handed in at 21:50.

**After that** each message had a situation, what its own engine did there, and the section of the text to read again. None of them said anything about another engine.

- **Round 2**
  1. The genesis has an account of the epoch stakes owner at the address of an epoch without blocks, and there are no blocks either when this epoch expires. The account is never closed.
  2. A snapshot still holds a published account that has expired. It's loaded, and the account is never closed.
- **Round 3:** a published account is missing in a snapshot. Normally the snapshot is refused, but with a limit for the number of slots to load it's taken.
- **Round 4:** the genesis has an account of the owner at the address of an epoch, with exactly the bytes that will be published there and with 5 lamports. After the publication it still has 5 lamports.

Its answers are in [REPORT2.md](REPORT2.md), one part for each round.
