# player.py PICTURES SEED: a random player: menu to a new game, then running, turning, shooting, doors, weapons, map, menu now and then.
import sys, random
n, r = int(sys.argv[1]), random.Random(int(sys.argv[2])); ev = []; tap = lambda t, k: ev.extend([(t, 1, k), (t + 3, 0, k)])
tap(40, 0x1b); tap(60, 0x0d); tap(80, 0x0d); tap(100, 0x0d); tap(120, 0x0d); free = {}; t = 160
while t < n - 60:
    k = r.choices([0xad, 0xac, 0xae, 0xaf, 0xa3, 0xa2, 0xb6, 0x31, 0x32, 0x33, 0x09, 0x1b], [40, 14, 14, 5, 22, 20, 6, 1, 3, 3, 1, 0.3])[0]; d = r.randint(2, 50) if k in (0xad, 0xa3, 0xb6) else r.randint(2, 14)
    if k in (0x1b, 0x09): tap(t, k); tap(t + 30, k); t += 40; continue   # menu and map: open, look, close
    if free.get(k, 0) <= t: ev += [(t, 1, k), (t + d, 0, k)]; free[k] = t + d + 1
    t += r.randint(1, 9)
for e in sorted(ev): print(e[0], e[1], '%02x' % e[2])
