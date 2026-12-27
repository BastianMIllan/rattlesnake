// node test.mjs CART PICTURES KEYS|- [WAD|-] : page.wasm (our VM) and web.wasm (Solana's interpreter), the same digest after every picture?
import fs from 'node:fs'; import path from 'node:path';
const [cart, n, keysFile, wadFile] = process.argv.slice(2), here = import.meta.dirname, rd = f => fs.readFileSync(path.join(cart, f));
const json = JSON.parse(rd('cart.json')), keys = keysFile === '-' ? [] : fs.readFileSync(keysFile, 'utf8').split('\n').filter(l => l.trim() && l[0] !== '#').map(l => l.trim().split(/\s+/));
const wad = wadFile && wadFile !== '-' ? fs.readFileSync(wadFile) : Buffer.alloc(0);
const files = { ours: path.join(here, '../../page/target/wasm32-unknown-unknown/release/page.wasm'), solana: path.join(here, 'target/wasm32-unknown-unknown/release/web.wasm') };
async function open(f) {
  const e = (await WebAssembly.instantiate(fs.readFileSync(f), {})).instance.exports, put = b => { const p = e.room(b.length); new Uint8Array(e.memory.buffer, p, b.length).set(b); return [p, b.length]; };
  const why = () => { const m = new Uint8Array(e.memory.buffer), p = e.why(); return Buffer.from(m.slice(p, m.indexOf(0, p))).toString(); };
  const a = [...put(rd('text.bin')), ...put(rd('rodata.bin')), ...put(rd('ram.bin')), json.ram_len, ...put(wad)]; if (e.load(...a)) throw Error(f + ': ' + why());
  return { e, why, ms: 0, used: 0, step(t) { for (const k of keys) if (+k[0] === t) e.key(+k[1], parseInt(k[2], 16)); const s = performance.now(), u = e.picture(t); this.ms += performance.now() - s; this.used += Math.max(u, 0); const d = e.digest(); return u + ' ' + Buffer.from(new Uint8Array(e.memory.buffer, d, 16)).toString('hex'); } };
}
const o = await open(files.ours), s = await open(files.solana); let last = '';
for (let t = 0; t < +n; t++) { const a = o.step(t), b = s.step(t); if (a !== b) { console.log(`DIFFERENT at picture ${t}: ours ${a} ${o.why()}, Solana's ${b} ${s.why()}`); process.exit(1); } last = a; if (a[0] === '-') { console.log(`picture ${t} ended early in both: ${o.why()} | ${s.why()}`); break; } }
console.log(`${n} pictures, ${o.used} instructions, the same digest after every one; the last: ${last}`);
for (const [k, v] of [['ours', o], ["Solana's interpreter", s]]) console.log(`${k}: ${(v.used / v.ms / 1e3).toFixed(0)} million a second, memory ${(v.e.memory.buffer.byteLength / 1e6).toFixed(0)} MB`);
console.log(`web.wasm ${fs.statSync(files.solana).size} bytes, page.wasm ${fs.statSync(files.ours).size} bytes`);
