// The page: draws the pictures, passes on the keys, plays the sounds and shows the numbers. The game itself runs in worker.js.
const $ = id => document.getElementById(id), root = document.documentElement, ask = new URLSearchParams(location.search);
const CART = 'carts/' + (/^\w+$/.test(ask.get('cart') || '') ? ask.get('cart') : root.dataset.cart), HOME = /^(127\.0\.0\.1|localhost)$/.test(location.hostname);
// the file of Solana's own engine stands in data-check; on this computer ?check=FILE tries another one, and our own engine never counts as Solana's
const CHECK = HOME && /^\w+\.wasm$/.test(ask.get('check') || '') ? ask.get('check') : (navigator.hardwareConcurrency || 0) >= 8 && matchMedia('(hover:hover) and (pointer:fine)').matches ? root.dataset.check : '';   // the second engine only where the computer has room for it
const K = { up: 0xad, down: 0xaf, left: 0xac, right: 0xae, sleft: 0xa0, sright: 0xa1, open: 0xa2, fire: 0xa3, run: 0xb6, enter: 13, menu: 27, map: 9 };
const KEYS = { ArrowUp: K.up, ArrowDown: K.down, ArrowLeft: K.left, ArrowRight: K.right, KeyW: K.up, KeyS: K.down, KeyA: K.sleft, KeyD: K.sright, ControlLeft: K.fire, ControlRight: K.fire, KeyF: K.fire, Space: K.open, KeyE: K.open, ShiftLeft: K.run, ShiftRight: K.run, Enter: K.enter, NumpadEnter: K.enter, Escape: K.menu, Tab: K.map };
for (let i = 0; i < 10; i++) KEYS['Digit' + i] = 48 + i;
const LETTERS = { y: 121, n: 110 };
let worker, second, playing = false, captured = false, since = 0, times = [], shown = 0, engine = 0;

// ---- picture: 320x200 with a palette, each pixel 5x6 points large, which is exactly 4:3; the browser only makes it smaller
const cv = $('screen'), ctx = cv.getContext('2d', { alpha: false }), small = new OffscreenCanvas(320, 200), sctx = small.getContext('2d', { alpha: false }), img = sctx.createImageData(320, 200), px = new Uint32Array(img.data.buffer), colour = new Uint32Array(256).fill(0xff000000);
function draw(m) {
  if (m.palette) for (let i = 0; i < 256; i++) colour[i] = 0xff000000 | m.palette[i * 3 + 2] << 16 | m.palette[i * 3 + 1] << 8 | m.palette[i * 3];
  if (!m.screen) return; const s = new Uint8Array(m.screen); for (let i = 0; i < 64000; i++) px[i] = colour[s[i]];
  sctx.putImageData(img, 0, 0); ctx.imageSmoothingEnabled = false; ctx.drawImage(small, 0, 0, 1600, 1200);
}

// ---- sound
let audio, master, muted = false, live = 0; const pcm = new Map(), ready = new Map();
function wake() { if (!audio) { const A = window.AudioContext || window.webkitAudioContext; if (!A) return; audio = new A({ latencyHint: 'interactive' }); master = audio.createGain(); master.gain.value = muted ? 0 : .8; master.connect(audio.destination); } if (audio.state !== 'running') audio.resume(); }
function sound([lump, volume, side]) {
  if (!audio || audio.state !== 'running' || live > 24) return; let b = ready.get(lump);
  if (!b) { const s = pcm.get(lump); if (!s) return; const a = new Uint8Array(s.pcm); b = audio.createBuffer(1, a.length, s.rate); const f = b.getChannelData(0); for (let i = 0; i < a.length; i++) f[i] = (a[i] - 128) / 128; ready.set(lump, b); }
  const n = audio.createBufferSource(), g = audio.createGain(); n.buffer = b; g.gain.value = Math.min(1, volume / 127);
  if (audio.createStereoPanner) { const p = audio.createStereoPanner(); p.pan.value = Math.max(-1, Math.min(1, (side - 128) / 127)); n.connect(g).connect(p).connect(master); } else n.connect(g).connect(master);
  live++; n.onended = () => live--; n.start(); state.sounds++;
}
$('sound').onclick = e => { muted = !muted; if (master) master.gain.value = muted ? 0 : .8; $('sound').setAttribute('aria-pressed', !muted); e.currentTarget.blur(); };

// ---- keys: two physical keys may mean the same key of the game, so each code remembers who holds it
const held = new Map();
function press(who, code, down) { const h = held.get(code) || held.set(code, new Set()).get(code), was = h.size; down ? h.add(who) : h.delete(who); if (!was !== !h.size) { worker.postMessage({ t: 'key', down, code }); state.keys++; } }
function release() { for (const [code, h] of held) if (h.size) { h.clear(); worker.postMessage({ t: 'key', down: false, code }); } knob(0, 0); }
const codeOf = e => KEYS[e.code] ?? LETTERS[e.key.toLowerCase()];
addEventListener('keydown', e => { if (!playing || !captured || e.metaKey) return; const c = codeOf(e); if (c === undefined) return; e.preventDefault(); if (!e.repeat) press(e.code, c, true); });
addEventListener('keyup', e => { const c = codeOf(e); if (c !== undefined && playing) press(e.code, c, false); });
addEventListener('blur', release);
document.addEventListener('visibilitychange', () => { if (!playing) return; release(); times = []; worker.postMessage({ t: document.hidden ? 'pause' : 'start' }); });
// Ctrl fires and W walks: the browser would close the tab, so it asks first
addEventListener('beforeunload', e => { if (playing && [...held.get(K.fire) || []].some(k => k.startsWith?.('Control'))) e.preventDefault(); });
addEventListener('pointerdown', e => { if (!playing) return; const inside = e.target.closest('.game'); if (captured && !inside) release(); captured = !!inside; });
cv.addEventListener('pointerdown', e => { if (playing && e.pointerType === 'mouse' && e.button === 0) { press('mouse', K.fire, true); e.preventDefault(); } });
addEventListener('pointerup', e => { if (playing && e.pointerType === 'mouse' && e.button === 0) press('mouse', K.fire, false); });

// ---- touch: the stick walks and turns, pushed far out it runs; Open is also the choice in the menu
const stick = $('stick'); let finger = null;
function knob(x, y) { $('knob').style.transform = x || y ? `translate(${x}px,${y}px)` : ''; }
function lean(e) {
  const b = stick.getBoundingClientRect(), r = b.width / 2; let x = e.clientX - b.left - r, y = e.clientY - b.top - r; const l = Math.hypot(x, y); if (l > r) { x *= r / l; y *= r / l; } knob(x * .62, y * .62); x /= r; y /= r;
  press('stick', K.up, y < -.3); press('stick', K.down, y > .3); press('stick', K.left, x < -.38); press('stick', K.right, x > .38); press('stick', K.run, y * y > .5);
}
stick.onpointerdown = e => { finger = e.pointerId; stick.setPointerCapture(finger); lean(e); };
stick.onpointermove = e => { if (e.pointerId === finger) lean(e); };
stick.onpointerup = stick.onpointercancel = e => { if (e.pointerId !== finger) return; finger = null; knob(0, 0); for (const k of ['up', 'down', 'left', 'right', 'run']) press('stick', K[k], false); };
for (const b of document.querySelectorAll('[data-key]')) {
  const codes = b.dataset.key === 'open' ? [K.open, K.enter] : [K[b.dataset.key]], set = d => { b.classList.toggle('down', d); for (const c of codes) press(b, c, d); };
  b.onpointerdown = e => { b.setPointerCapture(e.pointerId); set(true); }; b.onpointerup = b.onpointercancel = () => set(false); b.oncontextmenu = e => e.preventDefault();
}

// ---- full screen, where Esc stays with the game if the browser allows it (a long press leaves); without it (iPhone) the game fills the window
const box = document.querySelector('.game'), big = (on, fill) => { box.classList.toggle('big', on); box.classList.toggle('fill', on && fill); };
$('full').onclick = async e => {
  e.currentTarget.blur(); if (document.fullscreenElement) return document.exitFullscreen(); if (box.classList.contains('fill')) return big(false);
  try { await box.requestFullscreen({ navigationUI: 'hide' }); await navigator.keyboard?.lock?.(); } catch { if (!document.fullscreenElement) big(true, true); }
};
document.addEventListener('fullscreenchange', () => { release(); big(!!document.fullscreenElement, false); if (!document.fullscreenElement) navigator.keyboard?.unlock?.(); });

// ---- numbers
const group = new Intl.NumberFormat('en-US');
function numbers(m) {
  since += m.used; $('n2').textContent = group.format(since); const now = performance.now(); times.push(now); while (times[0] < now - 1000) times.shift();
  if (now - shown > 200) { shown = now; $('n1').textContent = group.format(m.used); $('n3').textContent = times.length > 2 ? Math.round((times.length - 1) * 1000 / (now - times[0])) : 0; }
}

// ---- a second engine runs the same pictures; equal digests count
const wait = new Map(); let same = 0;
function compare(tic, d) { const o = wait.get(tic); if (o === undefined) { wait.set(tic, d); return; } wait.delete(tic); if (o === d) $('n4').textContent = group.format(++same); else if (!$('checked').classList.contains('bad')) { $('checked').classList.add('bad'); $('n4').textContent = 'different at ' + tic; second.terminate(); second = null; } }

// ---- start
const state = window.game = { sounds: 0, keys: 0, pictures: 0, get audio() { return audio?.state; }, get same() { return same; }, get waiting() { return wait.size; }, get worker() { return worker; }, last: null };
function wrong(t) { $('wrong').textContent = t; $('wrong').hidden = false; root.classList.remove('waiting', 'playing'); playing = false; $('line').classList.add('done'); }
function begin(go) {
  worker?.terminate(); second?.terminate(); second = null; const id = ++engine; playing = false; held.clear(); wait.clear(); same = 0; root.classList.add('waiting'); $('play').disabled = true;
  worker = new Worker('worker.js'); worker.onerror = e => wrong(e.message || 'The game could not be loaded.');
  if (CHECK) { $('checked').hidden = false; if (CHECK === 'vm.wasm') $('checked').firstChild.textContent = 'test: our own engine a second time'; second = new Worker('worker.js'); second.onmessage = ({ data: m }) => { if (m.t === 'digest' && second) compare(m.tic, m.digest); if (m.t === 'ready') state.second = true; if (m.t === 'error') console.warn('second engine: ' + m.text); }; second.postMessage({ t: 'load', wasm: CHECK, cart: CART, follow: true }); worker.postMessage({ t: 'digests', on: true }); }
  let steps = []; state.second = false;
  worker.onmessage = ({ data: m }) => {
    if (id !== engine) return;
    if (m.t === 'bytes') { $('line').classList.remove('done'); $('line').style.transform = `scaleX(${m.all ? m.got / m.all : 0})`; }
    else if (m.t === 'picture') {
      draw(m); state.last = m; state.pictures++;
      if (second) { steps.push({ t: 'step', tic: m.tic, keys: m.keys }); if (state.second) { for (const s of steps) second.postMessage(s); steps = []; } compare(m.tic, m.digest); }
      if (!m.before) { numbers(m); for (const s of m.sounds) sound(s); } if (m.status) ended();
    }
    else if (m.t === 'ready') { $('line').classList.add('done'); for (const s of m.sounds) pcm.set(s.lump, s); $('play').disabled = false; state.ready = true; if (go) play(); }
    else if (m.t === 'bench') state.bench = m;
    else if (m.t === 'error') wrong(m.text);
  };
  worker.postMessage({ t: 'load', wasm: 'vm.wasm', cart: CART });
}
function ended() { playing = captured = false; root.classList.remove('playing'); root.classList.add('waiting'); $('play').disabled = false; again = true; if (document.fullscreenElement) document.exitFullscreen(); big(false); }
let again = false;
function play() {
  if (again) { again = false; return begin(true); } since = 0; times = []; playing = captured = true; root.classList.remove('waiting'); root.classList.add('playing'); cv.focus({ preventScroll: true });
  if (matchMedia('(max-width:900px),(max-height:500px)').matches) $('stage').scrollIntoView({ block: 'start' }); worker.postMessage({ t: 'start' });
}
$('play').onclick = () => { wake(); play(); };
begin(false);
