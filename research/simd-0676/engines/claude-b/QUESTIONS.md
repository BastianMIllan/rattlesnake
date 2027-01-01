# What claude-b was told after its task

These are summaries. The messages themselves aren't in this folder. The task is [BRIEF.md](BRIEF.md).

Each message had a situation, what its own engine did there, and the section of the text to read again. None of them said anything about another engine.

- **Round 2**
  1. SIMD-0357 isn't active: in the genesis, at the boundary at which the upgrade becomes active, and in a snapshot. The engine goes on.
  2. An account of the epoch stakes owner is at the address of an epoch before the activation, with and without data. It's kept for some epochs and then closed.
  3. The same at the address of an epoch without blocks. Whether it's closed depends on which epochs have blocks.
  4. A snapshot holds an account of this owner from before the activation.
  5. A snapshot still holds a published account that has expired. It's loaded, and the account is never closed.
- **Round 3:** a published account is missing in a snapshot. Normally the snapshot is refused, but with a limit for the number of slots to load it's taken.

Its answers are in [REPORT2.md](REPORT2.md).
