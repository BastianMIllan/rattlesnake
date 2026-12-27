# mutate.py CART N SEED: N copies of a cart with one byte of the code changed, each run for 3 pictures in all three engines: the programs that crash have to crash in the same way.
import sys, os, random, shutil, subprocess, collections
cart, n, seed = sys.argv[1], int(sys.argv[2]), int(sys.argv[3]); here = os.path.dirname(os.path.abspath(__file__)); tmp = here + '/out/mutant'; r = random.Random(seed); c = collections.Counter(); ends = collections.Counter()
exe = here + '/target/release/check'; text = open(cart + '/text.bin', 'rb').read(); os.makedirs(tmp, exist_ok=True)
for f in ('rodata.bin', 'ram.bin', 'cart.json'): shutil.copy(cart + '/' + f, tmp)
for i in range(n):
    b = bytearray(text); at = r.randrange(len(b)); b[at] ^= 1 << r.randrange(8); open(tmp + '/text.bin', 'wb').write(b)
    s = subprocess.run([exe, 'so', tmp], capture_output=True, text=True).stdout
    if 'accepted' not in s: c['refused by Solana'] += 1; continue
    try: o = subprocess.run([exe, 'run', tmp, '3', '-'] + sys.argv[4:], capture_output=True, text=True, timeout=5); t = o.stdout
    except subprocess.TimeoutExpired: c['endless'] += 1; continue
    if 'DIFFERENT' in t or o.returncode: c['DIFFERENT'] += 1; print(at, t.splitlines()[-1][:300], o.stderr[:200])
    elif 'ended early' in t: c['ended early, the same way'] += 1; w = t.split('way: ')[1].split(' at')[0]; ends[' '.join(w.split()[:1]) if w[0] in 'ls' else w] += 1
    else: c['ran through, the same'] += 1
print(dict(c), dict(ends))
