"""Our reader against Solana's own code. compare.py NAME...   (NAME.solana from the Rust program, NAME.ours from `reader machine`)

For every message: do both take it, or do both refuse it? And if both take it: does the screen show what Solana reads? That is the format,
the fee payer, the number of signatures, the blockhash, every account and what it may do, the lookup tables and the limits of a v1 message;
of an instruction that our table doesn't know the program, all accounts and all data; of one that it knows, that no account is missing."""
import collections, re, sys
from decimal import Decimal


def ours(name):
    d = open(name, "rb").read(); i = 0
    while i + 5 <= len(d):
        n = int.from_bytes(d[i + 1:i + 5], "little"); yield d[i], d[i + 5:i + 5 + n]; i += 5 + n


def expected(line):
    """The rows at the top and at the end, and what an instruction's accounts are called."""
    version, signers, blockhash, keys, calls, tables, limits = line.split("|")
    keys = [k.split(":") for k in keys.split(",")]; calls = [c.split("/") for c in calls.split(",")] if calls else []
    tables = [t.split("/") for t in tables.split(",")] if tables else []
    byte = lambda s: [int(s[k:k + 2], 16) for k in range(0, len(s), 2)]
    loaded = [(n + 1, e) for n, t in enumerate(tables) for e in byte(t[1])] + [(n + 1, e) for n, t in enumerate(tables) for e in byte(t[2])]
    account = lambda a: (5, keys[a][0]) if a < len(keys) else (6, "TABLE %d ENTRY %d" % loaded[a - len(keys)])      # 6 = a warning: the message has no address there
    top = [(1, version + " TRANSACTION"), (3, "FEE PAYER"), (5, keys[0][0])]
    end = [(1, "DETAILS"), (3, "SIGNATURES NEEDED"), (4, signers), (3, "BLOCKHASH OR NONCE"), (5, blockhash)]
    for n, (key, may) in enumerate(keys): end += [(3, "KEY %d %s" % (n, {"SW": "SIGN+WRITE", "S": "SIGN", "W": "WRITE", "": "READ"}[may])), (5, key)]
    for n, (key, w, r) in enumerate(tables):
        row = lambda s: (4, "".join("%d " % e for e in byte(s)))
        end += [(1, "LOOKUP TABLE %d" % (n + 1)), (5, key), (3, "WRITABLE ENTRIES"), row(w), (3, "READ-ONLY ENTRIES"), row(r)]
    limits = [int(v) for v in re.findall(r"\w+: Some\((\d+)\)", limits)]
    calls = [(keys[int(p)][0], [account(a) for a in byte(acc)], data) for p, acc, data in calls]
    return version, top, end + [(1, "END OF MESSAGE")], limits, calls


def same(line, text, count):
    version, top, end, limits, calls = expected(line)
    rows = [(p[0], p[1:].decode()) for p in re.findall(rb"[\x01-\x07][^\x01-\x07]*", text)]
    if rows[:3] != top or rows[-len(end):] != end: return False
    rows = rows[3:-len(end)]; at = [i for i, (style, _) in enumerate(rows) if style == 1] + [len(rows)]
    if [rows[i][1] for i in at[:-1]] != ["INSTRUCTION %d OF %d" % (n + 1, len(calls)) for n in range(len(calls))]: return False
    number = lambda s: Decimal(re.sub("[^0-9.]", "", s)) * (10**9 if s.endswith(" SOL") else 1)
    if [number(s) for style, s in rows[:at[0]] if style == 4] != limits: return False
    count["limits of v1 messages"] += len(limits)
    for n, (program, accounts, data) in enumerate(calls):
        part = rows[at[n] + 1:at[n + 1]]
        if any(style == 6 and "THIS DEVICE" in s for style, s in part):
            want = [(3, "PROGRAM"), (5, program)]
            for i, a in enumerate(accounts): want += [(3, "ACCOUNT %d" % (i + 1)), a]
            want += [(3, "DATA BYTES: %d" % (len(data) // 2))] + ([(7, data)] if data else [])
            if part[-len(want):] != want: return False
            count["instructions shown raw"] += 1
        else:
            if collections.Counter(accounts) - collections.Counter(row for row in part if row[0] in (5, 6)): return False
            count["instructions shown in words"] += 1
    return True


count = collections.Counter(); wrong = []
for name in sys.argv[1:]:
    lines, texts = open(name + ".solana").read().split("\n")[:-1], list(ours(name + ".ours")); assert len(lines) == len(texts)
    for n, (line, (status, text)) in enumerate(zip(lines, texts)):
        if line == "-" and status: what = "refused by both"
        elif line[0] == ">" and status == 9: what = "longer than 4,096 bytes, refused by us only"
        elif line == "+" and status: what = "bytes behind the end, refused by us only"
        elif line[0] not in "-+>" and not status: what = "taken by both, the screen says the same" if same(line, text, count) else "THE SCREEN SAYS SOMETHING ELSE"
        else: what = "ONLY ONE OF THEM TAKES IT"
        count[what] += 1
        if what.isupper(): wrong.append((name, n, what))
for what, n in sorted(count.items()): print("%9s  %s" % (f"{n:,}", what))
print("NOT THE SAME: %s" % wrong[:10] if wrong else "no difference"); sys.exit(1 if wrong else 0)
