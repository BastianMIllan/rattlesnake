#!/usr/bin/env python3
# Would the proof notice a mistake? This puts one at a time into a copy of the program and lets AnTT check the proof against it. Every wrong program has to be refused; the program without a mistake has to be accepted.
# It needs deps/ like proof/check.sh (README.md says how to get it): python3 mistakes.py
# The changed programs are written to a temporary folder. Nothing in this folder changes.
import concurrent.futures, os, re, struct, subprocess, sys, tempfile
HERE = os.path.dirname(os.path.abspath(__file__)); DEPS = os.path.abspath(os.environ.get('DEPS', HERE + '/deps')); ANTT = os.environ.get('ANTT', DEPS + '/rattle-src/antt/target/release/antt')
sys.path.insert(0, HERE + '/proof'); sys.dont_write_bytecode = True
from compare import instructions
# what is wrong, the text in the source, what stands there instead
TRADE = [  # buying and selling: program/trade.py, against proof/trade, which is about the instructions in the file
    ('sale: the coins aren\'t written into the books, so the next one could sell them again', 'a.st(r1, Y, r5); a.ld(r4, r1, X)', 'a.st(r1, Y, r6); a.ld(r4, r1, X)'),
    ('sale: the seller\'s least is ignored', "a.ld(r2, r2, 1); a.jlt(r3, r2, err(E_LEAST))\n        for at", "a.ld(r2, r2, 1); a.jlt(r3, 0, err(E_LEAST))\n        for at"),
    ('sale: the last quarter of the vault\'s address isn\'t compared', 'a.ld(r4, r1, VAULT + i)', 'a.ld(r4, r1, (VAULT if i < 24 else A1 + KEY) + i)'),
    ('sale: the pool\'s own fee leaves the books', 'a.sub(r3, r6); a.sub(r4, r3); a.st(r1, X, r4)', 'a.sub(r4, r3); a.sub(r3, r6); a.st(r1, X, r4)'),
    ('sale: the receiver gets the SOL and the pool doesn\'t pay it', 'a.sub(r6, r3); a.st(r1, A0 + LAMPORTS, r6)', 'a.sub(r6, 0); a.st(r1, A0 + LAMPORTS, r6)'),
    ('sale: the receiver gets the project\'s fee and not the price', 'a.add(r6, r3); a.st(b, at + LAMPORTS, r6)', 'a.add(r6, r7); a.st(b, at + LAMPORTS, r6)'),
    ('sale: it goes through although nothing is paid out', 'a.jslt(r3, 1, err(E_ZERO))', 'a.jslt(r3, 0, err(E_ZERO))'),
    ('both: the fees are rounded down', 'a.add(d, 9999)', 'a.add(d, 0)'),
    ('both: one digit is wrong in the long division for large numbers', 'a.rsh(m, 39)', 'a.rsh(m, 38)'),
    ('purchase: the coins go out and stay in the books', 'a.sub(r5, r3); a.st(r1, Y, r5)', 'a.sub(r5, 0); a.st(r1, Y, r5)'),
    ('purchase: the pool\'s deposit counts as paid', 'a.ld(r4, r1, DEPOSIT); a.sub(r3, r4)', 'a.ld(r4, r1, DEPOSIT); a.sub(r3, 0)'),
    ('purchase: the creator\'s waiting fees count as paid', 'a.ld(r6, r1, FC); a.sub(r3, r6)', 'a.ld(r6, r1, FC); a.sub(r3, 0)'),
    ('purchase: the buyer\'s least is ignored', "a.ld(r2, r2, 1); a.jlt(r3, r2, err(E_LEAST))\n        a.add(r4, r0)", "a.ld(r2, r2, 1); a.jlt(r3, 0, err(E_LEAST))\n        a.add(r4, r0)"),
    ('purchase: the call asks for another number of coins', 'a.st(r10, n + 1, r3)', 'a.st(r10, n + 1, r5)'),
    ('purchase: a Token-2022 coin goes to the classic token program', "struct.pack('<QQQQQ', ATOKEN22,", "struct.pack('<QQQQQ', ATOKEN,"),
    ('purchase: the receiver of the coins has to sign and not the authority', 'meta(INPUT + c2 + KEY, 1, 0) + meta(AAUTH, 0, 1)', 'meta(INPUT + c2 + KEY, 1, 1) + meta(AAUTH, 0, 0)'),
]
REST = [  # the rest: program/src/Swap.antt, against proof/theorem, which is about the program as it is written
    ('open: the vault may have any owner', 'req (keq (kFld 1 32) (kKey 3)) E_VAULT', 'req (keq (kKey 3) (kKey 3)) E_VAULT'),
    ('open: the vault may have a delegate', 'no (dat 1 4 (lit 72)) E_VAULT', 'no (lit 0) E_VAULT'),
    ('open: the vault may be another pool\'s', 'no (dat 1 4 (lit 129)) E_VAULT', 'no (lit 0) E_VAULT'),
    ('open: the coin may have somebody who can print it', 'no (dat 2 4 (lit 0)) E_MINT', 'no (lit 0) E_MINT'),
    ('open: the coin may have somebody who can freeze it', 'no (dat 2 4 (lit 46)) E_MINT', 'no (lit 0) E_MINT'),
    ('open: shares may be given out before', 'no (dat 6 8 (lit 36)) E_SHARE', 'no (lit 0) E_SHARE'),
    ('open: the shares can be frozen', 'no (dat 6 4 (lit 46)) E_SHARE', 'no (lit 0) E_SHARE'),
    ('open: the right to print shares stays with the creator', 'dv 1 (lit 0), dv 1 (lit 1), dk (kKey 3) ] []', 'dv 1 (lit 0), dv 1 (lit 1), dk (kKey 5) ] []'),
    ('open: no share is locked', 'set 6 (vsub (loc 18) (lit LOCKED))', 'set 6 (vsub (loc 18) (lit 0))'),
    ('add: more shares are printed than the books count', 'dv 1 (lit 7), dv 8 (loc 5) ] [ sFld 0 192 10 ]', 'dv 1 (lit 7), dv 8 (loc 8) ] [ sFld 0 192 10 ]'),
    ('add: what a share costs is rounded down', '(set 8 (vadd (loc 8) (lit 1)))', '(set 8 (vadd (loc 8) (lit 0)))'),
    ('remove: the holder doesn\'t have to sign', 'req (signer 10) E_SIGN', 'req (lit 1) E_SIGN'),
    ('remove: it doesn\'t matter whose shares they are', 'req (keq (kFld 6 32) (kKey 10)) E_SIGN', 'req (keq (kKey 10) (kKey 10)) E_SIGN'),
    ('remove: the shares aren\'t burned', 'dv 1 (lit 8), dv 8 (loc 5) ] []', 'dv 1 (lit 8), dv 8 (lit 0) ] []'),
    ('fees: the creator\'s fee goes to anybody', 'req (keq (kKey 1) (kFld 0 128)) E_AUTH', 'req (keq (kKey 1) (kKey 1)) E_AUTH'),
    ('fees: a fee stays in the books and can be taken again', 'wfld 0 8 (loc 0) (lit 0)', 'wfld 0 8 (loc 0) (loc 1)'),
]

def text(name): return open(HERE + '/' + name, encoding='utf8').read()
def write(name, t): os.makedirs(os.path.dirname(name), exist_ok=True); open(name, 'w', encoding='utf8').write(t)
def check(folder, part, old, new):  # AnTT's answer for the program with this one change
    for d in ('program', 'proof/theorem', 'proof/compiled', 'proof/trade'):
        for name in os.listdir(f'{HERE}/{d}/src'): write(f'{folder}/{d}/src/{name}', text(f'{d}/src/{name}'))
        write(f'{folder}/{d}/antt-project.json', re.sub(r'"(\.\./)+deps/', f'"{DEPS}/', text(f'{d}/antt-project.json')))
    source = text('program/trade.py' if part == 'trade' else 'program/src/Swap.antt'); assert old == new or source.count(old) == 1, old
    if part == 'theorem': write(folder + '/program/src/Swap.antt', source.replace(old, new))
    else:  # the file again, with the compiler's part as it is, and the proof gets the bytes and the instructions of that file
        write(folder + '/program/trade.py', source.replace(old, new)); write(folder + '/program/build.py', text('program/build.py')); write(folder + '/program/config.json', text('program/config.json'))
        f = open(HERE + '/swap.so', 'rb').read(); at, start = struct.unpack_from('<Q', f, 128)[0], (struct.unpack_from('<Q', f, 24)[0] - (1 << 32)) // 8; code = f[at:at + 8 * start]
        head = bytearray(120); head[:4] = b'\x7fELF'; struct.pack_into('<Q', head, 72, 120); struct.pack_into('<Q', head, 96, len(code)); open(folder + '/compiled.so', 'wb').write(head + code)
        subprocess.run([sys.executable, folder + '/program/build.py', 'join', folder + '/compiled.so', folder + '/swap'], check=True, stdout=subprocess.DEVNULL); f = open(folder + '/swap.so', 'rb').read(); at = struct.unpack_from('<Q', f, 128)[0]
        for name, word, says in (('File', 'file', map(str, f[:at])), ('Code', 'codeL', instructions(f[at + 8 * start:]))): write(f'{folder}/proof/trade/src/{name}.antt', re.sub(rf'(?m)^{word} = \[.*\]$', lambda _: f'{word} = [ {", ".join(says)} ]', text(f'proof/trade/src/{name}.antt')))
    r = subprocess.run([ANTT, 'check', '-j', '4', '.'], cwd=f'{folder}/proof/{part}', env={**os.environ, 'ANTT_CACHE_DIR': folder + '/cache'}, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    return r.returncode == 0, r.stdout

if __name__ == '__main__':
    if not os.access(ANTT, os.X_OK): sys.exit('antt isn\'t built: README.md says how')
    wrong = 0; cases = [('trade', 'no mistake in buying and selling', '', '')] + [('trade', *m) for m in TRADE] + [('theorem', 'no mistake in the rest', '', '')] + [('theorem', *m) for m in REST]
    with tempfile.TemporaryDirectory() as tmp, concurrent.futures.ThreadPoolExecutor(int(os.environ.get('JOBS', '4'))) as pool:
        runs = [pool.submit(check, f'{tmp}/{i}', part, old, new) for i, (part, _, old, new) in enumerate(cases)]
        for i, ((_, what, old, new), run) in enumerate(zip(cases, runs)):
            accepted, out = run.result(); bad = accepted != (old == new); wrong += bad
            if os.environ.get('SHOW') or bad: print(out[-3000:])
            print('accepted' if accepted else 'refused ', 'NOT RIGHT ' if bad else '', what, flush=True)
    print('NOT RIGHT' if wrong else f'the program is accepted, and all {len(TRADE) + len(REST)} mistakes are refused'); sys.exit(wrong > 0)
