"""More signatures of the signer in ref44.py: every second one is right except that z is too large.
Counts how many lie at the borders that the standard draws.

    python3 -I edge.py MLDSACLI SEED COUNT"""

import collections
import os
import random
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import ref44

program, seed, count = sys.argv[1], int(sys.argv[2]), int(sys.argv[3])
R = random.Random(seed * 7919)
cases = []
seen = collections.Counter()
hints = collections.Counter()
for i in range(count):
    if i % 10 == 0:
        pk, sk = ref44.keygen(R.randbytes(32))
    message, context = R.randbytes(R.randrange(0, 300)), R.randbytes(R.randrange(256))
    valid = i % 2 == 0
    signature = ref44.sign(sk, message, context, R.randbytes(32), not valid)
    assert ref44.verify(pk, message, context, signature) == valid
    cases.append(((pk, message, context, signature), valid))

    z = [[ref44.GAMMA1 - x for x in ref44.unpack(signature[32 + 576 * k : 608 + 576 * k], 18)] for k in range(4)]
    if ref44.norm(z) == ref44.GAMMA1 - ref44.BETA - 1:
        seen["valid, with the largest norm of z that is allowed"] += 1
    if ref44.norm(z) == ref44.GAMMA1 - ref44.BETA:
        seen["invalid, with the smallest norm of z that is refused"] += 1
    if valid:
        hints[signature[2336 + 83]] += 1

answers = ref44.proved(program, [case for case, _ in cases])
differences = sum(answer != valid for answer, (_, valid) in zip(answers, cases))
seen["valid, with 80 hints, the most that are allowed"] += hints[80]
for kind, number in sorted(seen.items()):
    print(f"{number:6} {kind}")
print(f"{len(cases)} cases, {sum(valid for _, valid in cases)} valid, {differences} differences")
sys.exit(differences != 0)
