import glob, zlib, struct, sys
fs = sorted(glob.glob('0*.ppm')); w = [open(f, 'rb').read()[15:] for f in fs]; W = 320 * len(w)
raw = b''.join(b'\0' + b''.join(d[y * 960:y * 960 + 960] for d in w) for y in range(200)); c = lambda t, d: struct.pack('>I', len(d)) + t + d + struct.pack('>I', zlib.crc32(t + d))
open('all.png', 'wb').write(b'\x89PNG\r\n\x1a\n' + c(b'IHDR', struct.pack('>IIBBBBB', W, 200, 8, 2, 0, 0, 0)) + c(b'IDAT', zlib.compress(raw)) + c(b'IEND', b''))
