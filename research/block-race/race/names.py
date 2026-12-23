# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""The short labels in our raw result lines and the names used in the tables"""
NAMES = dict(
    STOCK='agave', NEXT='agave-next', LEAN='lean-svm-jit', TRJ='trjitt', ENG='rattlesnake-engine', ENG0='rattlesnake-engine-nofiles', OURS='rattlesnake', OURS0='rattlesnake-nofiles',
    # control series
    HOST='host-only', STOCKJ='agave-jemalloc', OURSJ='rattlesnake-jemalloc', STOCKW='agave-jemalloc-used', OURSW='rattlesnake-jemalloc-used',
    STOCKH='agave, 2 MB pages', OURSN='rattlesnake, 4 KB pages', LEANA='lean-svm-jit, authors adapter', LEAN2='lean-svm-jit, second pass', LEAN2d='lean-svm-jit, 2nd pass, deep', LEANE='lean-svm-jit, eager', TRJh='trjitt, abi host',
    OURSS='rattlesnake, sigs by agave', EMBER='emberdancer', EMBERO='emberdancer, token code off', OURST='rattlesnake, no account table',
    ENGP='rattlesnake-engine, nothing else', ENGPLAIN='rattlesnake-engine-plain', ENGPLAIN4='rattlesnake-engine-plain-4k', SAFE='rattlesnake-with-checker', UNCHECKED='rattlesnake-without-checker', ENGJ='rattlesnake-engine-jemalloc', OURSJ3='rattlesnake-jemalloc, sigs by agave, no account table',
    # emberdancer's settings on the 64 open blocks
    fix='emberdancer, repaired', off='emberdancer, token code off', fixp='repaired, prefetch', fixt='repaired, tiered code', fixl='repaired, accounts first', fixc='repaired, no conveyor', fixv='repaired, own vault code',
    STOCKF='agave, lto', STOCKFH='agave, lto, 2 MB pages', ENGF='rattlesnake-engine, lto', TRJF='trjitt, lto', OURSF='rattlesnake, lto',
    # Anza's branch parrot/perf, and lean-svm-jit with two limits for its machine code
    PAR='agave-parrot', PARF='agave-parrot, lto', OLDN='agave-parrot-jit', LEAN4M='lean-svm-jit, 4 MiB', LEAN64M='lean-svm-jit, 64 MiB')
def long(n):
    """a v at the end means: nothing recorded"""
    return NAMES.get(n) or (NAMES[n[:-1]] + ' (nothing recorded)' if n[:-1] in NAMES and n[-1] == 'v' else n)
