# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""strip.py vm/src/lib.rt OUT.rs: the source of our VM as plain Rust.

It takes out what only Rattle's prover reads: the contracts (requires, ensures), the ghost lines, Rattle's attributes, and
`Drop` in derives, which Rust does by itself. In the end it checks that every line that is left is a line of the VM, in order."""
import re, sys
source = open(sys.argv[1], encoding="utf8").read()
gone = {}
def block(at):  # the place after the closing brace
    depth = 0
    while True:
        depth += {"{": 1, "}": -1}.get(source[at], 0)
        at += 1
        if depth == 0:
            return at
out, at = [], 0
while at < len(source):
    if source.startswith("//", at):
        end = source.find("\n", at)
        out.append(source[at:end]); at = end
        continue
    m = re.compile(r"\b(requires|ensures|decreases|invariant|ghost)\b\s*(\w+\s*)?(?=\{)").match(source, at)
    if m and not re.match(r"\w", source[at - 1]):
        at = block(m.end()); gone[m[1]] = gone.get(m[1], 0) + 1
        at += m[1] == "ghost" and source[at] == ";"
        continue
    out.append(source[at]); at += 1
text = "".join(out)
text = re.sub(r"#!\[(total|targets\([^)]*\))\]\n", "", text)
text = text.replace("#[derive(Drop)]\n", "")
text, gone["ghost field"] = re.subn(r"\n    ghost \w+: \{[^\n]*", "", text)
text = re.sub(r"[ \t]+\n", "\n", text)
text = re.sub(r"\n\n\n+", "\n\n", text)
rest = iter(line.rstrip() for line in source.splitlines())
new = [line for line in text.splitlines() if line and line not in rest]
assert not new, new[:3]
open(sys.argv[2], "w", encoding="utf8").write("#![allow(unused_labels, dead_code)]\n" + text)
print("taken out:", ", ".join(f"{n} {k}" for k, n in gone.items()))
