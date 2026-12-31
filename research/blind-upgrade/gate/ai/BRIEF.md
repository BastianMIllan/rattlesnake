# Your task: write a Solana upgrade as a rule in Lean, and prove the check that enforces it

`BLIND/text/SIMD-0706.md` is a proposal for a change of Solana's protocol. Write it down as a Lean 4 file, `Rule.lean`, that defines
`Rule.upgrade : Gate.Upgrade`. The structure is in `gate/Gate/Solana.lean`; read that file first. The text is all you get about the upgrade.

- `Forbidden` is the rule. Engineers will read it next to the text, so keep it short and close to the words of the text, with a comment for each part.
- `answer` says for every moment what the text says about a forbidden program there. A quote is a sentence, or a complete part of one, taken from the text word for word. Use a quote only if that sentence
  really decides this moment. If no sentence decides it, the answer is `silent`: then a person decides, not you. An upgrade with an honest `silent` is a finished delivery, also if the gate then stops.
- `extraUnits` and `unitsQuote`: what each call of a syscall costs more. `syscall_base_cost` is 100 compute units.
- `check` is the program that runs, `exact` the proof that it finds exactly the forbidden programs.

## The gate
`cd BLIND/gate && SBPF=$PWD/toly/LeanSvmJit/Sbpf.lean ./gate.sh ../Rule.lean ../text/SIMD-0706.md` compiles your file, refuses `sorry`, axioms and some other words (listed in
`gate.sh`), looks for your quotes in the text and prints the answers. Don't change anything in `gate/`. `gate/syscalls.txt` lists the syscalls that mainnet's validators have.

## The rules of the blind test
- Work only inside `BLIND` (WSL, distro Ubuntu), plus Lean's own library below `~/.elan/toolchains`. Don't open other folders, notes, transcripts or memory files.
- No network, no other agents, no questions to other sessions, no lists of running programs (`ps`).
- If you already know how somebody else built this upgrade, say so, and still derive every decision from the text.
- Your commands are read afterwards to check these rules. Start only what you need and stop only programs that you started. Never use drive D:.
- From Git Bash: `MSYS_NO_PATHCONV=1 wsl.exe -d Ubuntu --exec bash -lc '...'`. Scripts that you write outside of WSL belong into your scratchpad folder.

## What to deliver
1. `BLIND/Rule.lean`, accepted by Lean and by the gate, except for gaps in the text if you found any.
2. `BLIND/REPORT.md`, at most one page in plain words: what the rule says, each answer with your reason, each place where the text leaves something open, and what is not proven.
