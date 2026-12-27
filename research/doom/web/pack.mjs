// node pack.mjs NAME WAD : takes carts/NAME, the level file and the built vm.wasm into public/. Every file is gzip in a .bin, unpacked in the worker, so any static host will do.
import fs from 'node:fs'; import zlib from 'node:zlib'; import crypto from 'node:crypto'; import path from 'node:path'; import { fileURLToPath } from 'node:url';
const HERE = path.dirname(fileURLToPath(import.meta.url)), B = path.join(HERE, '..'), [name, wad] = process.argv.slice(2), PUB = path.join(HERE, 'public'), PIECE = 10485760;
if (!/^\w+$/.test(name || '')) throw new Error('node pack.mjs NAME [WAD]');
const out = path.join(PUB, 'carts', name), cart = JSON.parse(fs.readFileSync(`${process.env.CARTS || B + '/carts'}/${name}/cart.json`, 'utf8')), files = []; fs.rmSync(out, { recursive: true, force: true }); fs.mkdirSync(out, { recursive: true });
const add = (as, kind, at, raw) => { const gz = zlib.gzipSync(raw, { level: 9 }); fs.writeFileSync(path.join(out, as), gz); files.push({ file: as, kind, at, bytes: raw.length, packed: gz.length, v: crypto.createHash('sha256').update(gz).digest('hex').slice(0, 12) }); };
for (const k of ['text', 'rodata', 'ram']) add(k + '.bin', k, 0, fs.readFileSync(`${process.env.CARTS || B + '/carts'}/${name}/${k}.bin`));
if (wad) { const w = fs.readFileSync(wad); for (let i = 0; i * PIECE < w.length; i++) add(`level${i + 1}.bin`, 'wad', i * PIECE, w.subarray(i * PIECE, (i + 1) * PIECE)); }
fs.writeFileSync(path.join(out, 'cart.json'), JSON.stringify({ name, ram_len: cart.ram_len, text_sha256: cart.text_sha256, files }, null, 1));
fs.copyFileSync(`${B}/page/target/wasm32-unknown-unknown/release/page.wasm`, path.join(PUB, 'vm.wasm'));
console.log(name, files.reduce((a, f) => a + f.packed, 0), 'bytes packed,', files.reduce((a, f) => a + f.bytes, 0), 'unpacked; vm.wasm', fs.statSync(path.join(PUB, 'vm.wasm')).size);
