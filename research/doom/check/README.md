# The comparison

```
The same cart in our VM (host/) and in Solana's own engine (crate solana-sbpf 0.32.0, unchanged, from ~/.cargo/registry).

BUILD    cargo build --release --offline < /dev/null
         cd web && cargo +1.93.0 build --release --offline --target wasm32-unknown-unknown < /dev/null
RUN      (from research/doom; X="prlimit --core=1:1 check/target/release/check")
  $X so carts/NAME                                             writes carts/NAME/game.so; again after every change of the cart
  $X run carts/room 1000 port/room.keys                        our VM, Solana's JIT and Solana's interpreter, picture by picture
  $X run carts/doom 10000 check/keys/doom-10000.keys freedoom1.wad [--interp N] [--no-jit] [--alone]
         --interp N: the interpreter runs only the first N pictures. --alone: one engine after the other, for clean speeds.
  $X flip carts/room 300 port/room.keys [--runs N] [--seed S]  flips one bit of one register once in Solana's interpreter; --control: without the flip
  python3 check/mutate.py carts/room 150 1                     150 copies with one changed bit in the code; crashes have to be the same crashes
  check/snap.sh doom 10000 check/keys/doom-10000.keys           the same on a copy of the cart (check/out), while somebody may be rebuilding it
  node check/web/test.mjs carts/room 300 port/room.keys [WAD]  page.wasm against web.wasm (Solana's interpreter), digest after every picture
  python3 check/keys/player.py PICTURES SEED > FILE            a random DOOM player as key script

COMPARED after every picture: how it ended (return value, or kind, address and place of a fault; without the level file DOOM doesn't end: always give the WAD), the number of instructions, every byte of account 0
(header, data, the 10240 spare bytes) and of the stack (64 x 4096). The first difference stops the run (exit code 1). The stack is zeroed before each picture.

GAME.SO  64 bytes ELF header, 2 program headers, rodata.bin, text.bin; no section headers. What the strict loader for v3 asks for: machine 247 (EM_BPF; 263 is
refused), e_flags 3, program headers at 64, read-only data (flags R, address 0) directly behind them, then the code (flags X, address 0x1_0000_0000),
file size = memory size, both a multiple of 8, entry inside the code. game.elf, as lld writes it, loads too (tested with room and doom): the loader ignores its
third header, the changeable data, and the section headers behind. game.so leaves both out.
The start content of account 0 (ram.bin) is not in the file: whoever makes the account has to write it there.

SETTINGS as Agave 4.5.1 (solana-syscalls create_program_runtime_environment, and reject_broken_elfs and v3 only as for a deployment); on top of that
reject_unregistered_static_syscalls. Agave 4.5.1 itself pins solana-sbpf 0.27.0, not 0.32.0. No syscall is registered. An empty heap region is mapped at
0x3_0000_0000, because Solana's engine wants one; every access there faults in both.

WEB      web/sbpf is solana-sbpf 0.32.0, changed so that it takes its memory from the browser and works with 32-bit addresses.
```
