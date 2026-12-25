# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""Gives pqfinal files whose right answers are known, and compares.

    python3 -I tests/check.py work/pqfinal [RANDOM_FILES] [SEED]

TEST DATA. This script makes every key, from public seeds, and signs every vote. No validator signed anything here, and the blocks are
invented. Only the addresses and stakes in stakes-1124.txt are real: mainnet's public getVoteAccounts in epoch 1124.

Every file gets three answers, and they have to be the same:
- the known one: the script has made each vote, so it knows which ones count;
- that of model.py, which reads the file's bytes, with the signature check of ../quantum-signatures/compare/python/ref44.py;
- that of pqfinal.
The votes are signed by rattle-mldsa's Python reference, work/rattle-mldsa/tools/mldsa_ref.py, which build.sh fetches. The named files
are then in work/cases."""

import collections, functools, hashlib, multiprocessing, os, random, struct, subprocess, sys

sys.dont_write_bytecode = True
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, HERE + "/../work/rattle-mldsa/tools", HERE + "/../../quantum-signatures/compare/python"]
import mldsa_ref, model, ref44  # noqa: E402

SLOTS = 432_000                         # in an epoch
SLOT = 485_794_610                      # in epoch 1124
CONTEXT = b"ALPENGLOW_PQF"
NOWHERE = 0xFFFFFFFF                    # a place that no record has

Account = collections.namedtuple("Account", "address stake key")
Vote = collections.namedtuple("Vote", "place key message context flip", defaults=(CONTEXT, None))
# shown: for each epoch the next record and the blocks, each with slot, id and votes
File = collections.namedtuple("File", "epoch start shown")


def sha(*parts):
    return hashlib.sha256(b"".join(parts)).digest()


def key(address, label=b"ML-DSA-44"):
    """A key is named by its seed."""
    return sha(b"rattlesnake demo test key", label, address)


def message(slot, block):
    return struct.pack("<Q", slot) + block


BLOCK, OTHER = sha(b"rattlesnake test block"), sha(b"rattlesnake other test block")

# ---- Keys, signatures and files

public, signed = {}, {}


@functools.lru_cache(maxsize=None)
def pair(seed):
    pk, sk = mldsa_ref.keygen_internal(mldsa_ref.PARAMS[44], seed)
    return bytes(pk), list(sk)


def public_key(seed):
    return pair(seed)[0]


def sign(job):
    seed, text, context = job
    formatted = mldsa_ref.format_message(list(context), list(text))
    return bytes(mldsa_ref.sign_internal(mldsa_ref.PARAMS[44], pair(seed)[1], formatted, [0] * 32))


def signature(vote):
    s = bytearray(signed[vote.key, vote.message, vote.context])
    if vote.flip is not None:
        s[vote.flip // 8] ^= 1 << vote.flip % 8
    return bytes(s)


def packed_record(record):
    return struct.pack("<I", len(record)) + b"".join(a.address + struct.pack("<Q", a.stake) + public[a.key] for a in record)


def packed(file):
    out = [b"PQFINAL1", struct.pack("<Q", file.epoch), packed_record(file.start), struct.pack("<I", len(file.shown))]
    for after, blocks in file.shown:
        out += [packed_record(after), struct.pack("<I", len(blocks))]
        for slot, block, votes in blocks:
            out += [struct.pack("<Q", slot), block, struct.pack("<I", len(votes))]
            out += [struct.pack("<I", v.place) + signature(v) for v in votes]
    return b"".join(out)


# ---- The known answer

def tallies(now, after, slot, block, votes):
    """For both records: the stake of the accounts that count, and all stake."""
    good = {now[v.place].address for v in votes if v.place < len(now) and v.flip is None
            and (now[v.place].key, message(slot, block), CONTEXT) == (v.key, v.message, v.context)}
    good &= {a.address for a in after}
    return [(sum(a.stake for a in r if a.address in good), sum(a.stake for a in r)) for r in (now, after)]


def known(file):
    """The final blocks, and how many of them have exactly 60% in one of the two records."""
    out, exact, now = [], 0, file.start
    for epoch, (after, blocks) in enumerate(file.shown, file.epoch):
        here = []
        for slot, block, votes in blocks:
            both = tallies(now, after, slot, block, votes)
            fine = all(len({a.address for a in r}) == len(r) for r in (now, after)) and all(every > 0 for _, every in both)
            if fine and slot // SLOTS == epoch and all(5 * part >= 3 * every for part, every in both):
                here.append((slot, block))
                exact += any(5 * part == 3 * every for part, every in both)
        out += here
        now = after
        if not here:
            break
    return out, exact


def lines(blocks):
    return "".join(f"final {slot} {block.hex()}\n" for slot, block in blocks)


# ---- The named files

def votes_of(record, who, slot, block):
    return [Vote(place, a.key, message(slot, block)) for place, a in enumerate(record) if a.address in who]


def with_real_stakes(slot, block, other):
    """690 accounts with the stakes of epoch 1124, the same ones in both records. Name, file, number of final blocks."""
    def b58(text):
        n = 0
        for c in text:
            n = n * 58 + "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz".index(c)
        return n.to_bytes(32, "big")

    rows = [line.split() for line in open(HERE + "/stakes-1124.txt")]
    record = sorted(Account(b58(a), int(stake), key(b58(a))) for a, stake in rows)
    every = sum(a.stake for a in record)
    largest, have = set(), 0                                     # the largest accounts, until they have 60%
    for a in sorted(record, key=lambda a: (-a.stake, a.address)):
        if 5 * have < 3 * every:
            largest.add(a.address)
            have += a.stake
    few, have = set(), 0                                         # accounts in the order of a hash, below 20% together
    for a in sorted(record, key=lambda a: sha(b"rattlesnake demo attacker", a.address)):
        if 5 * (have + a.stake) < every:
            few.add(a.address)
            have += a.stake
    everyone = {a.address for a in record}
    broken = {a.address for a in sorted(record, key=lambda a: (a.stake, a.address))[:10]}
    sixty, full = votes_of(record, largest, slot, block), votes_of(record, everyone, slot, block)
    fifth = votes_of(record, few, slot, other)
    copied = sorted(fifth + [v for v in full if record[v.place].address not in few])
    file = lambda *blocks: File(slot // SLOTS, record, [(record, list(blocks))])
    return [
        ("stakes-60-percent", file((slot, block, sixty)), 1),
        ("stakes-every-vote", file((slot, block, full)), 1),
        ("stakes-ten-votes-broken", file((slot, block, [v._replace(flip=8000) if record[v.place].address in broken else v for v in full])), 1),
        ("stakes-below-20-percent", file((slot, other, fifth)), 0),
        ("stakes-votes-for-another-block", file((slot, other, copied)), 0),
        ("stakes-two-blocks-in-one-slot", file((slot, block, sixty), (slot, other, fifth)), 1),
    ]


def made_up(slot, block):
    """Five or six accounts with invented stakes, at the limits of the rule."""
    names = [sha(b"rattlesnake demo made-up account", bytes([i])) for i in range(6)]
    million = 1_000_000

    def record(*stakes, changed=(), new_key=()):
        stakes = [s * million for s in stakes]
        for i, more in changed:
            stakes[i] += more
        return sorted(Account(names[i], s, key(names[i], b"ML-DSA-44 second key") if i in new_key else key(names[i]))
                      for i, s in enumerate(stakes))

    def votes(now, who, at=slot):
        place = {a.address: i for i, a in enumerate(now)}
        return [Vote(place.get(names[i], NOWHERE), key(names[i]), message(at, block)) for i in who]

    def one(now, after, votes):
        return File(slot // SLOTS, now, [(after, [(slot, block, votes)])])

    three = (0, 1, 2)
    a, b = record(1200, 1000, 800, 1100, 900), record(500, 1300, 1200, 700, 1300)      # the three have exactly 60% in both
    a_less, b_less = (record(*s, changed=[(0, -1), (3, 1)]) for s in ((1200, 1000, 800, 1100, 900), (500, 1300, 1200, 700, 1300)))
    six = record(1000, 1000, 500, 1000, 500, 1000)

    def second(**change):
        """The votes of the three, with something wrong in the second one."""
        v = votes(a, three)
        return [v[0], v[1]._replace(**change), v[2]]

    later, epoch = slot + SLOTS, slot // SLOTS
    first, wrong_first = (slot, block, votes(a, three)), (slot, block, votes(a_less, three))
    then, again = (later, block, votes(b, three, later)), (slot, block, votes(b, three))
    return [
        ("exactly-60-percent", one(a, b, votes(a, three)), 1),
        ("one-lamport-less-in-this-epoch", one(a_less, b, votes(a_less, three)), 0),
        ("one-lamport-less-in-the-next-epoch", one(a, b_less, votes(a, three)), 0),
        ("signer-leaves", one(six, a, votes(six, (0, 1, 2, 5))), 0),
        ("signer-joins", one(a, six, votes(a, (0, 1, 2, 5))), 0),
        ("broken-signature", one(a, b, second(flip=8000)), 0),
        ("signed-the-next-slot", one(a, b, second(message=message(slot + 1, block))), 0),
        ("slot-in-the-wrong-byte-order", one(a, b, second(message=struct.pack(">Q", slot) + block)), 0),
        ("context-of-the-registration", one(a, b, second(context=b"ALPENGLOW_PQ_POP")), 0),
        ("signed-with-the-next-key", one(a, record(500, 1300, 1200, 700, 1300, new_key=[1]), second(key=key(names[1], b"ML-DSA-44 second key"))), 0),
        ("one-vote-twice", one(a, a, votes(a, (0, 0, 1))), 0),
    ], [
        ("two-epochs", File(epoch, a, [(b, [first]), (b, [then])]), 2),
        ("two-epochs-no-proof-in-the-first", File(epoch, a_less, [(b, [wrong_first]), (b, [then])]), 0),
        ("two-epochs-no-proof-in-the-second", File(epoch, a, [(b, [first]), (b_less, [then])]), 1),
        ("two-epochs-in-the-wrong-order", File(epoch, a, [(b, [(later, block, votes(a, three, later))]), (b, [again])]), 0),
        ("one-epoch-twice", File(epoch, a, [(b, [first]), (b, [again])]), 1),
        ("no-epoch", File(epoch, a, []), 0),
    ]


# ---- Random files: one to three epochs, blocks at the borders of the epochs, and much that is wrong

def random_files(count, seed):
    pick = random.Random(seed)
    names = [sha(b"rattlesnake random account", bytes([i])) for i in range(7)]
    addresses = names + [bytes([7]) * 32, bytes(32)]
    first = 5 * SLOTS
    blocks = [(slot, sha(b"rattlesnake random block", bytes([i]))) for i, slot in enumerate(
        [first, first, first + SLOTS - 1, first + SLOTS - 1, first + SLOTS, first + SLOTS, first + 2 * SLOTS - 1, first + 2 * SLOTS,
         first + 2 * SLOTS + 77, first - 1])]

    def record():
        big = pick.choice([5, 10, 10**9, 2**64 // 7, 2**64 - 1])
        out = [Account(a, pick.choice([1, 2, big, big // 5, pick.randint(0, big)]), key(pick.choice([a, a, pick.choice(names)]) if a in names else pick.choice(names)))
               for a in pick.sample(addresses, pick.randint(2, 7))]
        if pick.random() < 0.06:                                 # an address twice
            out.append(pick.choice(out))
        if pick.random() < 0.04:                                 # no stake
            out = [a._replace(stake=0) for a in out]
        return sorted(out) if pick.random() < 0.5 else out

    def next_record(now):
        out = list(now) if pick.random() < 0.7 else record()
        for i, a in enumerate(out):
            if pick.random() < 0.2:
                out[i] = a = a._replace(key=key(pick.choice(names)))
            if pick.random() < 0.3:
                out[i] = a._replace(stake=pick.randint(0, 100))
        if pick.random() < 0.3 and len(out) > 2:
            out.pop(pick.randrange(len(out)))
        if pick.random() < 0.5:
            pick.shuffle(out)
        return out

    def random_votes(now, at):
        out, often = [], pick.choice([0.5, 0.75, 1, 1])
        for place, a in enumerate(now):
            right = Vote(place, a.key, message(*blocks[at]))
            if pick.random() < often:
                out += [right] * (2 if pick.random() < 0.15 else 1)
            elif pick.random() < 0.7:
                out.append(pick.choice([
                    right._replace(message=message(*blocks[pick.choice([i for i in range(len(blocks)) if i != at])])),
                    right._replace(key=key(pick.choice(names))),
                    right._replace(flip=pick.randrange(2420 * 8)),
                    right._replace(flip=2400 * 8 + 3),
                    right._replace(place=pick.choice([len(now), len(now) + 1, NOWHERE])),
                    right._replace(place=(place + 1) % len(now)),
                ]))
        pick.shuffle(out)
        return out

    def to_the_limit(record, good):
        """One account that counts gets the stake that is needed for 60%, or one lamport more or less."""
        inside = [i for i, a in enumerate(record) if a.address in good]
        rest = sum(a.stake for a in record if a.address not in good)
        if inside and rest:
            need = (3 * rest + 1) // 2 - sum(record[i].stake for i in inside[1:]) + pick.choice([-1, 0, 0, 1])
            if 0 <= need < 2**64:
                record[inside[0]] = record[inside[0]]._replace(stake=need)

    for _ in range(count):
        records = [record()]
        shown = []
        for epoch in range(5, 5 + pick.randint(1, 3)):
            records.append(next_record(records[-1]))
            here = [i for i, (slot, _) in enumerate(blocks) if slot // SLOTS == epoch]
            places = [pick.choice(here if pick.random() < 0.9 else range(len(blocks))) for _ in range(pick.choice([1, 1, 2, 3]))]
            shown.append([(*blocks[at], random_votes(records[-2], at)) for at in places])
        for i, proofs in enumerate(shown):
            if pick.random() < 0.5:
                slot, block, votes = pick.choice(proofs)
                now, after = records[i], records[i + 1]
                good = {now[v.place].address for v in votes if v.place < len(now) and v.flip is None
                        and (now[v.place].key, message(slot, block)) == (v.key, v.message)} & {a.address for a in after}
                to_the_limit(now, good)
                to_the_limit(after, good)
        yield File(5, records[0], list(zip(records[1:], shown, strict=True)))


# ---- Run and compare

@functools.lru_cache(maxsize=None)
def verify(pk, text, sig, context):
    return bool(ref44.verify(pk, text, context, sig))


def pqfinal(data):
    p = subprocess.run([PROGRAM], input=data, capture_output=True)
    return p.returncode, p.stdout.decode()


def check(i):
    data = packed(FILES[i])
    want = 0, lines(known(FILES[i])[0])
    if i < len(NAMES):
        open(f"{HERE}/../work/cases/{NAMES[i]}.bin", "wb").write(data)
    return want == model.run(data, verify) == pqfinal(data)


def main():
    global PROGRAM, FILES, NAMES
    PROGRAM = os.path.abspath(sys.argv[1])
    count = int(sys.argv[2]) if len(sys.argv) > 2 else 3000
    seed = int(sys.argv[3]) if len(sys.argv) > 3 else 772
    os.makedirs(HERE + "/../work/cases", exist_ok=True)
    print("TEST DATA: made-up keys, votes and blocks; no validator signed anything")
    limits, epochs = made_up(SLOT, BLOCK)
    named = with_real_stakes(SLOT, BLOCK, OTHER) + limits + epochs
    NAMES = [name for name, _, _ in named]
    FILES = [file for _, file, _ in named] + list(random_files(count, seed))
    every_vote = [v for f in FILES for _, blocks in f.shown for _, _, votes in blocks for v in votes]
    keys = sorted({a.key for f in FILES for r in (f.start, *(after for after, _ in f.shown)) for a in r} | {v.key for v in every_vote})
    jobs = sorted({(v.key, v.message, v.context) for v in every_vote})
    fork, cores = multiprocessing.get_context("fork"), len(os.sched_getaffinity(0))
    with fork.Pool(cores) as pool:
        public.update(zip(keys, pool.map(public_key, keys, 8), strict=True))
        signed.update(zip(jobs, pool.map(sign, jobs, 8), strict=True))
    print(f"{len(keys)} test keys, {len(jobs)} signatures")
    with fork.Pool(cores) as pool:                               # with the keys and the signatures
        same = pool.map(check, range(len(FILES)), 1)
    wrong = same.count(False)
    for (name, file, final), fine in zip(named, same, strict=False):
        assert len(known(file)[0]) == final, name
        votes = sum(len(v) for _, blocks in file.shown for _, _, v in blocks)
        print(f"{name}: {votes} votes, {final} final, {'as expected' if fine else 'WRONG'}")

    # The two clients of proof/example/proofs/Example.antt, and files with a wrong form
    b, d = (863999, bytes([1]) * 32), (864000, bytes([3]) * 32)
    for name, final in {"example-one": [b, d], "example-two": [b]}.items():
        data = open(f"{HERE}/{name}.bin", "rb").read()
        fine = (0, lines(final)) == model.run(data, verify) == pqfinal(data)
        wrong += not fine
        print(f"{name}: {len(final)} final, {'as expected' if fine else 'WRONG'}")
    data = packed(limits[0][1])
    for name, bad in {
        "one byte missing": data[:-1], "one byte too many": data + b"\0", "another first word": b"PQFINAL2" + data[8:], "nothing": b"",
        "only the first word": data[:8], "a huge number of accounts": data[:16] + b"\xff" * 4 + data[20:],
    }.items():
        fine = (2, "") == model.run(bad, verify) == pqfinal(bad)
        wrong += not fine
        print(f"no valid file, {name}: exit status 2, {'as expected' if fine else 'WRONG'}")

    answers = [known(f) for f in FILES[len(named):]]
    shown = sum(len(blocks) for f in FILES[len(named):] for _, blocks in f.shown)
    print(f"{count} random files (seed {seed}): {shown} blocks shown, {sum(len(a) for a, _ in answers)} final, "
          f"{sum(e for _, e in answers)} of them with exactly 60% in one of the records; {same[len(named):].count(False)} different answers")
    print("all as expected" if not wrong else f"{wrong} WRONG")
    sys.exit(wrong != 0)


if __name__ == "__main__":
    main()
