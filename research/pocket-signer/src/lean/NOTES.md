# The transaction reader: what is proven and what is only tested

Lean 4.36.0, core only, no Mathlib. Check everything: `lake build Reader.Check` in this folder. It prints the theorems and their
axioms (only propext, Classical.choice, Quot.sound; no sorry, no native_decide).

| step | file | state |
|---|---|---|
| the message type, `encode`, `parse`, the text `showMsg` | Spec.lean, Show.lean, Table.lean | definitions: a person has to read them |
| `parse b = ok m` exactly when m is well formed and `encode m = b` (`parse_iff`); one meaning per byte string (`one_meaning`); every well-formed message is read back (`parse_encode`); an answer for every byte string (`parse_total`) | ParseProof.lean | PROVEN |
| a refusal never has status 0 (`parse_nz`) | Status.lean | PROVEN |
| a printed amount, read as a decimal number, is the amount, for every number and every count of decimals (`dec_value`); different amounts look different (`dec_inj`) | Amount.lean | PROVEN |
| the program of the small reading machine gives the same status and text as the specification, for every byte string and every table (`device_eq_spec`; with our table `reader_correct`, `accepted_iff`, `accepted_text`) | RunProof*.lean, Final.lean | PROVEN |
| program -> bytes (`code`, written by the Lean program `reader code FOLDER` into main.code, subs.code, refuse.code) | Machine.lean, Main.lean | a Lean function that is run; no theorem that the bytes decode to the program |
| the SM83 interpreter that runs these bytes | reader.asm | written by hand, ONLY TESTED |
| cutting the text into rows of 20, the window of 64 rows | reader.asm, `rows` in Show.lean | ONLY TESTED |
| assembler, emulator, the ui, the signer, the Game Boy itself | other folders | not part of any proof here |

So the proof is about the program that the cartridge interprets, not about the interpreter and not about the whole device.
The machine in Lean counts with natural numbers of any size, the cartridge with 16 bits. For messages up to 4096 bytes that is argued, not proven.
Nothing is proven about base58 and hex beyond "the machine prints what the specification says".
There is no theorem that the text determines the message (../../check/everybyte.py tests it, one changed byte at a time), or that the names in the table fit what the programs on the chain do.

Tests: test/compare.py FILE WINDOWS (cartridge code in the emulator against the compiled Lean specification). ../../test.sh all runs it.
Test files: damage.py makes damaged and hand-built messages, known.py messages with known instructions. ../../check/messages has 3,000 real ones from recorded blocks.
If Program.lean or Table.lean changes: `../../build.sh` does everything again; then compare again.

## Limits
- up to 4096 bytes. The 1232-byte network limit of legacy and v0 is not checked.
- the rules are written after Agave's source. ../../check/solana compares the reader with Agave's own parser.
- entries of lookup tables are shown as TABLE n ENTRY k: the address is not in the message.
- known: Compute Budget, System, Token, Token-2022 (the calls it shares with Token), Associated Token, Memo, Stake. Everything else, also
  most Token-2022 extension calls, appears as UNKNOWN PROGRAM or UNKNOWN CALL with all accounts and all data bytes in hex.
- token amounts are shown with decimals only where the message itself contains them (the checked calls), otherwise as raw units.
- stake calls name only the first accounts, the others are OTHER ACCOUNT.
- ReadAt runs the whole reader again for a new window. The slowest message in the tests took 5.53 million cycles, 2.6 s.
