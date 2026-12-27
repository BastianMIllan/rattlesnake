// Runs one cart in one engine. The page's own engine keeps the clock (35 pictures a second); a second engine with the same exports can follow it picture by picture.
//  in:  load {wasm, cart, follow} | start | pause | key {down, code} | digests {on} | step {tic, keys} (only a follower) | bench {n, keys}
//  out: bytes {got, all} | ready {sounds} | picture {tic, used, ms, keys, screen, palette, sounds, status, digest} | digest {tic, used, digest} | bench {...} | error {text}
const T = 1000 / 35, HEAD = 8;
let vm, tic = 0, running = false, over = false, digests = false, follow = false, next = 0, queue = [], heard = 0, colours = '', timer = 0;
const say = (t, o = {}, move = []) => postMessage({ t, ...o }, move);
const bytes = (p, n) => new Uint8Array(vm.memory.buffer, p, n);
const why = () => { const a = new Uint8Array(vm.memory.buffer), p = vm.why(); return new TextDecoder().decode(a.slice(p, a.indexOf(0, p))); };
const hex = () => Array.from(bytes(vm.digest(), 16), b => b.toString(16).padStart(2, '0')).join('');
const head = () => new Uint32Array(vm.memory.buffer.slice(vm.ram(), vm.ram() + HEAD * 4));
const fail = e => { running = false; over = true; say('error', { text: String(e && e.message || e) }); };

async function load({ wasm, cart, follow: f }) {
  follow = !!f; const info = await get(cart + '/cart.json', { cache: 'no-cache' }).then(r => r.json()), all = info.files.reduce((a, x) => a + x.packed, 0); let got = 0;
  say('bytes', { got, all });
  const r = await get(wasm); vm = (await WebAssembly.instantiate(await r.arrayBuffer(), {})).instance.exports;
  const size = {}, at = {}; for (const x of info.files) size[x.kind] = Math.max(size[x.kind] || 0, x.at + x.bytes);
  for (const k of ['text', 'rodata', 'ram', 'wad']) at[k] = size[k] ? vm.room(size[k]) : 0;
  await Promise.all(info.files.map(async x => {
    const count = new TransformStream({ transform(c, o) { got += c.length; say('bytes', { got, all }); o.enqueue(c); } });
    const s = (await get(`${cart}/${x.file}?v=${x.v}`)).body.pipeThrough(count).pipeThrough(new DecompressionStream('gzip')).getReader(); let p = at[x.kind] + x.at, end = p + x.bytes;
    for (;;) { const { done, value } = await s.read(); if (done) break; if (p + value.length > end) throw new Error(x.file + ' is too long'); bytes(p, value.length).set(value); p += value.length; }
    if (p !== end) throw new Error(x.file + ' is not complete');
  }));
  const sounds = follow || !size.wad ? [] : lumps(bytes(at.wad, size.wad));
  if (vm.load(at.text, size.text || 0, at.rodata, size.rodata || 0, at.ram, size.ram || 0, info.ram_len, at.wad, size.wad || 0)) throw new Error(why());
  if (!follow) for (let i = 0; i < 70 && !over; i++) { const p = one([]), s = new Uint8Array(p.screen); if (over || i === 69 || s.some(v => v !== s[0])) { say('picture', { ...p, before: true }, [p.screen]); break; } say('picture', { ...p, before: true, empty: true }); }
  if (!over) say('ready', { sounds }, sounds.map(s => s.pcm));
}
async function get(u, o) { const r = await fetch(u, o); if (!r.ok) throw new Error(`${u} answers ${r.status}`); return r; }

// the sounds of the level file: lumps DS..., 8-bit samples with 16 bytes of padding at both ends
function lumps(w) {
  const d = new DataView(w.buffer, w.byteOffset, w.length), n = d.getUint32(4, true), dir = d.getUint32(8, true), out = [];
  for (let i = 0; i < n; i++) {
    const e = dir + i * 16, p = d.getUint32(e, true), len = d.getUint32(e + 4, true); if (w[e + 8] !== 68 || w[e + 9] !== 83 || len < 48 || d.getUint16(p, true) !== 3) continue;
    const m = Math.min(d.getUint32(p + 4, true), len - 8) - 32; if (m > 0) out.push({ lump: i, rate: d.getUint16(p + 2, true), pcm: w.slice(p + 24, p + 24 + m).buffer });
  }
  return out;
}

// One picture is one call of the program.
function one(keys) {
  for (const [d, c] of keys) vm.key(d, c);
  tic++; const t0 = performance.now(), used = vm.picture(tic), ms = performance.now() - t0;
  if (!(used >= 0)) { fail(why()); return { tic, used: 0, ms, keys, screen: new ArrayBuffer(64000), sounds: [], status: 2 }; }
  const h = head(), ram = vm.ram(), o = { tic, used, ms, keys, screen: bytes(ram + h[2], 64000).slice().buffer, sounds: [], status: h[6] };
  const pal = bytes(ram + h[3], 768), now = pal.join(); if (now !== colours) { colours = now; o.palette = pal.slice(); }
  for (let i = Math.max(heard, h[5] - 64); i < h[5]; i++) { const s = bytes(ram + h[4] + (i % 64) * 4, 4); o.sounds.push([s[0] | s[1] << 8, s[2], s[3]]); } heard = h[5];
  if (digests) o.digest = hex(); if (h[6]) { running = false; over = true; } return o;
}
// A key that goes down and up between two pictures still counts for one picture.
function due() { const down = new Set(), now = [], later = []; for (const k of queue) { if (later.some(x => x[1] === k[1]) || (!k[0] && down.has(k[1]))) later.push(k); else { now.push(k); if (k[0]) down.add(k[1]); } } queue = later; return now; }

const soon = new MessageChannel(); soon.port1.onmessage = () => beat();
function beat() {
  if (!running) return; let now = performance.now(); if (now < next - .5) { timer = setTimeout(beat, next - now); return; }
  let p; try { p = one(due()); } catch (e) { return fail(e); } if (p.status === 2 && !running && !p.used) return; say('picture', p, [p.screen]);
  next += T; now = performance.now(); if (now > next + T) next = now;                 // too slow: the game slows down, no picture is left out
  if (next - now > 4) timer = setTimeout(beat, next - now); else soon.port2.postMessage(0);
}
function bench(n, keys) { const t0 = performance.now(); let used = 0, most = 0, slow = 0, vmms = 0, i = 0; for (; i < n && !over; i++) { const p = one(keys.filter(k => k[0] === i).map(k => [k[1], k[2]])); used += p.used; most = Math.max(most, p.used); vmms += p.ms; slow = Math.max(slow, p.ms); } say('bench', { pictures: i, ms: performance.now() - t0, vmms, used, most, slow }); }

onmessage = ({ data: m }) => {
  try {
    if (m.t === 'load') load(m).catch(fail);
    else if (m.t === 'key') queue.push([m.down ? 1 : 0, m.code]);
    else if (m.t === 'start') { if (!running && !over) { running = true; next = performance.now(); beat(); } }
    else if (m.t === 'pause') { running = false; clearTimeout(timer); }
    else if (m.t === 'digests') digests = m.on;
    else if (m.t === 'step' && follow && !over) { for (const [d, c] of m.keys) vm.key(d, c); const used = vm.picture(m.tic); if (used < 0) fail(why()); else say('digest', { tic: m.tic, used, digest: hex() }); }
    else if (m.t === 'bench') bench(m.n, m.keys || []);
  } catch (e) { fail(e); }
};
