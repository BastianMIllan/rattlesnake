// den.mjs: talks to the Den. The same file runs in the browser and in Node, without dependencies.

// ---- bytes and addresses
const A = '123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz'
export function b58(bytes) {
  let n = 0n, s = ''
  for (const b of bytes) n = n << 8n | BigInt(b)
  while (n) { s = A[Number(n % 58n)] + s; n /= 58n }
  for (const b of bytes) { if (b) break; s = '1' + s }
  return s
}
export function un58(s) {
  let n = 0n
  for (const c of s) { const i = A.indexOf(c); if (i < 0) throw new Error('that is not an address'); n = n * 58n + BigInt(i) }
  const out = []
  while (n) { out.unshift(Number(n & 255n)); n >>= 8n }
  for (const c of s) { if (c !== '1') break; out.unshift(0) }
  return new Uint8Array(out)
}
export const b64 = bytes => { let s = ''; for (let i = 0; i < bytes.length; i += 8192) s += String.fromCharCode(...bytes.subarray(i, i + 8192)); return btoa(s) }
export const un64 = s => Uint8Array.from(atob(s), c => c.charCodeAt(0))
const u64 = n => { const b = new Uint8Array(8); new DataView(b.buffer).setBigUint64(0, BigInt(n), true); return b }
const same = (a, b) => a.length === b.length && a.every((x, i) => x === b[i])
const enc = s => new TextEncoder().encode(s)
const untext = b => new TextDecoder().decode(b.slice(0, (i => i < 0 ? b.length : i)(b.indexOf(0))))
const wait = ms => new Promise(r => setTimeout(r, ms))

export const SYSTEM = un58('11111111111111111111111111111111')
export const TOKEN = un58('TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA')
export const ATA = un58('ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL')
export const RENT = un58('SysvarRent111111111111111111111111111111111')
export const WSOL = un58('So11111111111111111111111111111111111111112')
export const METAPLEX = un58('metaqbxxUerdq28cj1RbAWkYQm3ybzjb6a8bt518x1s') // the names and pictures that wallets show
export const RAYDIUM = un58('CPMMoo8L3F4NbTegBCKVNunggL7H1ZpdTHKxQB5qKP1C') // where a coin goes when it's sold out
export const RAYCONFIG = un58('D4FPEruKEHrG5TenZ2mpDGEfu1iUvTiqBxvpU8HLBvC2')
export const RAYFEE = un58('DNXgeM9EiiaAbaWvwjHj9fQQLAX5ZsfHyvmYUNRAdNC8')
export let DEN = un58('DENLBw1CJpxWueUqDJGnu1Hz2sHVCwWTZW8ffAKT5u4k')
export const useDen = address => { DEN = un58(address) } // only for tests of a copy at another address

const P = 2n ** 255n - 19n, DD = 37095705934669439343138083508754565189542113879843219016388785533085940283555n
const mod = a => (a % P + P) % P
const pow = (b, e) => { let r = 1n; for (b = mod(b); e; e >>= 1n, b = b * b % P) if (e & 1n) r = r * b % P; return r }
function onCurve(k) {
  let y = 0n
  for (let i = 31; i >= 0; i--) y = y << 8n | BigInt(i === 31 ? k[i] & 127 : k[i])
  const y2 = y * y % P, w = mod(mod(y2 - 1n) * pow(DD * y2 + 1n, P - 2n))
  return w === 0n || pow(w, (P - 1n) / 2n) === 1n
}
export const hashed = async (seeds, bump, program) => new Uint8Array(await crypto.subtle.digest('SHA-256', new Uint8Array([...seeds.flatMap(s => [...s]), bump, ...program, ...enc('ProgramDerivedAddress')])))
export async function pda(seeds, program) { for (let bump = 255; bump >= 0; bump--) { const key = await hashed(seeds, bump, program); if (!onCurve(key)) return { key, bump } } }
// the 1% goes to an address without a key that belongs to the program itself. Only the program can sign for it, and this version never does.
// The program's code has this address in it.
export const REWARDS = (await pda([enc('rewards')], DEN)).key
export const tokenAccount = async (owner, mint) => (await pda([owner, TOKEN, mint], ATA)).key

// ---- keys that live in this page or this test only
async function wrap(k) {
  return {
    key: new Uint8Array(await crypto.subtle.exportKey('raw', k.publicKey)),
    sign: async m => new Uint8Array(await crypto.subtle.sign('Ed25519', k.privateKey, m)),
    save: async () => JSON.stringify([b64(new Uint8Array(await crypto.subtle.exportKey('raw', k.publicKey))), b64(new Uint8Array(await crypto.subtle.exportKey('pkcs8', k.privateKey)))]),
  }
}
export const newKey = async () => wrap(await crypto.subtle.generateKey('Ed25519', true, ['sign', 'verify']).catch(() => { throw new Error('this browser is too old to make the keys of a new coin. Please update it, or use another one') }))
export async function loadKey(saved) {
  const [pub, sec] = JSON.parse(saved).map(un64)
  return wrap({ publicKey: await crypto.subtle.importKey('raw', pub, 'Ed25519', true, ['verify']), privateKey: await crypto.subtle.importKey('pkcs8', sec, 'Ed25519', true, ['sign']) })
}

// a key file of Solana's tools: 64 numbers, the first 32 are the secret
export const fileKey = async list => wrap({
  publicKey: await crypto.subtle.importKey('raw', new Uint8Array(list.slice(32)), 'Ed25519', true, ['verify']),
  privateKey: await crypto.subtle.importKey('pkcs8', new Uint8Array([48, 46, 2, 1, 0, 48, 5, 6, 3, 43, 101, 112, 4, 34, 4, 32, ...list.slice(0, 32)]), 'Ed25519', true, ['sign']),
})

// ---- instructions: { program, keys: [[key, signer, writable]], data }
const ix = (program, keys, ...data) => ({ program, keys, data: new Uint8Array(data.flatMap(d => typeof d === 'number' ? [d] : [...d])) })
const u32 = n => u64(n).slice(0, 4)
export const createAccount = (from, key, lamports, size, owner) => ix(SYSTEM, [[from, 1, 1], [key, 1, 1]], u32(0), u64(lamports), u64(size), owner)
export const pay = (from, to, lamports) => ix(SYSTEM, [[from, 1, 1], [to, 0, 1]], u32(2), u64(lamports))
export const initMint = (mint, authority) => ix(TOKEN, [[mint, 0, 1]], 20, 6, authority, 0)
export const createTokenAccount = async (payer, owner, mint) => ix(ATA, [[payer, 1, 1], [await tokenAccount(owner, mint), 0, 1], [owner, 0, 0], [mint, 0, 0], [SYSTEM, 0, 0], [TOKEN, 0, 0]], 1)
export const mintTo = (mint, to, authority, amount) => ix(TOKEN, [[mint, 0, 1], [to, 0, 1], [authority, 1, 0]], 7, u64(amount))
export const noMoreMinting = (mint, authority) => ix(TOKEN, [[mint, 0, 1], [authority, 1, 0]], 6, 0, 0)
export const syncNative = account => ix(TOKEN, [[account, 0, 1]], 17)
const str = s => { const b = enc(s); return new Uint8Array([...u32(b.length), ...b]) }
export const metadataOf = async mint => (await pda([enc('metadata'), METAPLEX, mint], METAPLEX)).key
// name, ticker and the link to the picture. Nobody can change them afterwards: the last zeros say so.
export async function describe({ mint, creator, name, symbol, link }) {
  for (const [what, v, n] of [['name', name, 32], ['ticker', symbol, 10], ['link', link, 200]]) if (!v || enc(v).length > n) throw new Error(`the ${what} needs 1 to ${n} bytes`)
  return ix(METAPLEX, [[await metadataOf(mint), 0, 1], [mint, 0, 0], [creator, 1, 0], [creator, 1, 1], [creator, 0, 0], [SYSTEM, 0, 0]], 33, str(name), str(symbol), str(link), 0, 0, 0, 0, 0, 0, 0)
}
export function readMetadata(b) {
  if (!b || b[0] !== 4) return null
  const v = new DataView(b.buffer, b.byteOffset, b.byteLength); let at = 65
  const next = () => { const n = v.getUint32(at, true), t = untext(b.slice(at + 4, at + 4 + n)); at += 4 + n; return t }
  const name = next(), symbol = next(), link = next(); at += 2; if (b[at]) at += 4 + 34 * v.getUint32(at + 1, true); at++
  return { name, symbol, link, fixed: b[at + 1] === 0 }
}
const BUDGET = un58('ComputeBudget111111111111111111111111111111')
// How many units a trade asks for: what it takes, and at least 18,000 on top for what a wallet puts in. A purchase looks for the buyer's token account,
// and every step below the first address costs 1,500.
export const units = async (side, owner, mint, first) => side === 'sell' ? 20000 : (first ? 45000 : 30000) + 1500 * (255 - (await pda([owner, TOKEN, mint], ATA)).bump)
// `bytes`: how much data a transaction may load. If it doesn't say so, Solana counts 64 MB for it, and that weighs as much as 16,384 units when trades are sorted.
export const budget = (units, microLamports = 0, bytes = 0) => [ix(BUDGET, [], 2, u32(units)), ...microLamports ? [ix(BUDGET, [], 3, u64(microLamports))] : [], ...bytes ? [ix(BUDGET, [], 4, u32(bytes))] : []]
export const sendTokens = (from, to, owner, amount) => ix(TOKEN, [[from, 0, 1], [to, 0, 1], [owner, 1, 0]], 3, u64(amount))

export const open = ({ pot, vault, mint, authority, bump, creator }) => ix(DEN, [[pot, 1, 1], [vault, 0, 1], [mint, 0, 0], [authority, 0, 0], [TOKEN, 0, 0], [creator, 1, 1]], 0, u64(bump))
export const buy = ({ pot, vault, authority }, receiver, change, tokens) =>
  ix(DEN, [[pot, 0, 1], [vault, 0, 1], [receiver, 0, 1], [authority, 0, 0], [TOKEN, 0, 0], [change, 0, 1]], 1, u64(tokens))
export const sell = ({ pot, vault }, receiver, least) => ix(DEN, [[pot, 0, 1], [vault, 0, 0], [receiver, 0, 1]], 2, u64(least))
export const payCreator = ({ pot, creator }) => ix(DEN, [[pot, 0, 1], [creator, 0, 1]], 3)
export const payRewards = ({ pot }) => ix(DEN, [[pot, 0, 1], [REWARDS, 0, 1]], 4)
export const move = (c, sol, cost) => ix(DEN, [[c.pot, 0, 1], [c.authority, 0, 1], [sol, 0, 1], [c.vault, 0, 0]], 5, u64(cost))
export const pool = (c, p, signed = 0) => ix(DEN, [[c.pot, 0, 1], [RAYDIUM, 0, 0], [c.authority, 0, 1], [RAYCONFIG, 0, 0], [p.owner, 0, 0], [p.pool, signed, 1], [WSOL, 0, 0], [c.mint, 0, 0], [p.shares, 0, 1], [p.sol, 0, 1], [c.vault, 0, 1],
  [p.ours, 0, 1], [p.solVault, 0, 1], [p.coinVault, 0, 1], [RAYFEE, 0, 1], [p.seen, 0, 1], [TOKEN, 0, 0], [TOKEN, 0, 0], [TOKEN, 0, 0], [ATA, 0, 0], [SYSTEM, 0, 0], [RENT, 0, 0]], 6)

// what belongs to a pot: the address that signs for it, and its vault
export async function parts(pot, mint) {
  const { key: authority, bump } = await pda([pot], DEN)
  return { pot, mint, authority, bump, vault: await tokenAccount(authority, mint) }
}
// a launch: a new coin whose whole supply goes into the vault, and its pot
export async function launch({ creator, mint, pot, name, symbol, link, rent }) {
  if (mint[0] < 7) throw new Error('a mint address like this one cannot go to Raydium, take another one')
  const c = { ...await parts(pot, mint), creator }
  return { ...c, ixs: [
    createAccount(creator, mint, rent(82), 82, TOKEN), initMint(mint, creator), await createTokenAccount(creator, c.authority, mint), mintTo(mint, c.vault, creator, C.SUPPLY),
    await describe({ mint, creator, name, symbol, link }), noMoreMinting(mint, creator), createAccount(creator, pot, rent(C.SIZE) > C.DEPOSIT ? rent(C.SIZE) : C.DEPOSIT, C.SIZE, DEN), open(c),
  ] }
}
export const newMint = async () => { for (;;) { const k = await newKey(); if (k.key[0] >= 7) return k } }

// ---- the way to Raydium, for a coin that's sold out. Anybody can send it.
export async function poolParts({ mint, authority }, address) {
  const at = (...seeds) => pda(seeds, RAYDIUM).then(x => x.key), pool = address ?? await at(enc('pool'), RAYCONFIG, WSOL, mint), shares = await at(enc('pool_lp_mint'), pool)
  return { pool, shares, owner: await at(enc('vault_and_lp_mint_auth_seed')), solVault: await at(enc('pool_vault'), pool, WSOL), coinVault: await at(enc('pool_vault'), pool, mint), seen: await at(enc('observation'), pool), sol: await tokenAccount(authority, WSOL), ours: await tokenAccount(authority, shares) }
}
// what Raydium takes: its fee, and the deposits of the accounts that it makes. The authority keeps the deposit of an empty account.
export const poolCost = (rent, fee) => (fee > 150000000n ? fee : 150000000n) + 3n * rent(165) + rent(637) + rent(82) + rent(4075) + rent(0)
// `key` is for the case that somebody has already taken the pool's usual address: a new key gives the pool another one
export async function toRaydium(c, payer, cost, key) {
  const p = await poolParts(c, key?.key)
  return { ...p, ixs: [await createTokenAccount(payer, c.authority, WSOL), move(c, p.sol, cost), syncNative(p.sol), pool(c, p, +!!key)] }
}
// one purchase: at most `most` lamports go in, the change comes back in the same transaction
export const buying = async (c, buyer, tokens, most) => [pay(buyer, c.pot, most), await createTokenAccount(buyer, buyer, c.mint), buy(c, await tokenAccount(buyer, c.mint), buyer, tokens)]
export const selling = async (c, seller, tokens, least) => [sendTokens(await tokenAccount(seller, c.mint), c.vault, seller, tokens), sell(c, seller, least)]

// ---- the pot, and the same arithmetic as in the program
export const C = { SUPPLY: 1000000000000000n, V: 30000000000n, T: 1073000000000000n, D: 73000000000000n, YMIN: 279900000000000n, POOL: 206900000000000n, SIZE: 2304, DEPOSIT: 6262400n }
export const PHASE = { OPEN: 1n, SOLD: 2n, MOVING: 3n, RAYDIUM: 4n }
export function readPot(b) {
  const v = new DataView(b.buffer, b.byteOffset, b.byteLength), n = o => v.getBigUint64(o, true)
  if (b.length !== C.SIZE || untext(b.slice(0, 8)) !== 'rattlden') return null
  return { x: n(8), y: n(16), moved: n(24), pool: b.slice(32, 64), feesR: n(64), feesC: n(72), bump: Number(n(80)), phase: n(88), mint: b.slice(96, 128), vault: b.slice(128, 160), creator: b.slice(160, 192), time: Number(n(192)), trades: n(200), volume: n(208), rent: n(216), chart: points(n) }
}
// the chart that the program itself keeps in the pot: [time, X], oldest first. A point stands at the end of its step.
// The fine ring has everything of its last 128 steps, so the coarse one is only for the time before.
function points(n) {
  const ring = (from, step) => Array.from({ length: 128 }, (_, i) => n(from + 8 * i)).filter(v => v).map(v => [Number(v >> 32n) * step + step - 1, (v & 0xffffffffn) * 32n]).sort((a, b) => a[0] - b[0])
  const fine = ring(256, 15), since = fine.length ? fine.at(-1)[0] - 128 * 15 : 0
  return [...ring(1280, 900).filter(p => p[0] <= since), ...fine].sort((a, b) => a[0] - b[0])
}
// what a chart can show: everything since the launch, or only the last 32 hours if the coin is older, because the pot keeps 128 steps of 15 minutes
export function history(p, now) {
  const all = p.chart.map(([t, x]) => [Math.min(t, now), Number(x)]), step = Math.floor(now / 900) - 127, whole = Math.floor(p.time / 900) >= step
  if (whole) return { whole, from: p.time, points: [[p.time, Number(C.V)], ...all] }
  const from = step * 900, late = all.filter(q => q[0] >= from); return { whole, from, points: late.length ? late : [[from, all.at(-1)?.[1] ?? Number(C.V)]] }
}
// puts one trade, its time and the X after it, into a list of candles: [start, open, high, low, close, volume]. There's one for every step of time in which somebody traded, and it opens where the last one closed.
export function candle(l, step, t, x) {
  const at = Math.floor(t / step) * step, c = l.at(-1), from = c ? c[4] : Number(C.V)
  if (c && at <= c[0]) { c[2] = Math.max(c[2], x); c[3] = Math.min(c[3], x); c[4] = x; c[5] += Math.abs(x - from) } else l.push([at, from, Math.max(from, x), Math.min(from, x), x, Math.abs(x - from)])
  return l
}
export const price = x => Number(x) ** 2 * 1e3 / 3.219e25 // SOL for a million tokens, on the curve; a thousand times that is the market cap
export const fresh = () => ({ x: C.V, y: C.T, feesR: 0n, feesC: 0n, phase: 1n, trades: 0n, volume: 0n })
export function afterBuy(p, tokens) {
  if (p.phase !== 1n || tokens <= 0n || tokens > p.y - C.YMIN) return null
  const y = p.y - tokens, price = p.x * tokens / y + 1n, r = price / 100n, c = price / 400n
  return { ...p, x: p.x + price, y, feesR: p.feesR + r, feesC: p.feesC + c, phase: y === C.YMIN ? 2n : 1n, trades: p.trades + 1n, volume: p.volume + price, price, tokens, total: price + r + c }
}
export function afterSell(p, tokens) {
  if (p.phase !== 1n || tokens <= 0n || tokens > C.T - p.y) return null
  const y = p.y + tokens, price = p.x * tokens / y, r = price / 100n, c = price / 400n
  return { ...p, x: p.x - price, y, feesR: p.feesR + r, feesC: p.feesC + c, trades: p.trades + 1n, volume: p.volume + price, price, tokens, total: price - r - c }
}
// the most tokens for `sol` lamports, fees included
export function buyFor(p, sol) {
  let lo = 0n, hi = p.y - C.YMIN
  while (lo < hi) { const m = (lo + hi + 1n) / 2n; if (afterBuy(p, m)?.total <= sol) lo = m; else hi = m - 1n }
  return afterBuy(p, lo)
}
// what has to be in the pot at any time
export const owed = p => p.rent + p.x - C.V + p.feesR + p.feesC

export const WHY = ['', 'the instruction has the wrong length', 'an account is missing', "that isn't a pot of the Den, or its SOL is gone", 'this pot is open already', 'a signature is missing',
  "that isn't Solana's token program", 'somebody could still print or freeze this coin', "the vault isn't the coin's vault, or it doesn't hold the whole supply", "the vault isn't the Den's",
  'two accounts are the same', 'there is nothing to trade', "that's more than there is for sale", "that's more than was ever sold", 'the price went up by more than your slippage while you were buying. Nothing was bought', 'the price went down by more than your slippage while you were selling. Nothing was sold',
  'this coin is sold out', "the fees aren't for this address", 'an account has to be writable', "there's no such instruction", "it isn't time for this step", "that isn't Raydium or its settings", "that isn't the wrapped-SOL account of this coin", 'the pool may not cost that much']

// ---- a node
const short = n => { const o = []; do { let b = n & 127; n >>= 7; if (n) b |= 128; o.push(b) } while (n); return o }
export function message(payer, blockhash, ixs) {
  const all = new Map(), add = (k, s, w) => { const id = b58(k), h = all.get(id) ?? { id, k, s: 0, w: 0, n: all.size }; h.s ||= +!!s; h.w ||= +!!w; all.set(id, h) }
  add(payer, 1, 1)
  for (const i of ixs) { for (const [k, s, w] of i.keys) add(k, s, w); add(i.program, 0, 0) }
  const list = [...all.values()].sort((a, b) => b.s - a.s || b.w - a.w || a.n - b.n), at = new Map(list.map((h, i) => [h.id, i]))
  const out = [list.filter(h => h.s).length, list.filter(h => h.s && !h.w).length, list.filter(h => !h.s && !h.w).length, ...short(list.length)]
  for (const h of list) out.push(...h.k)
  out.push(...un58(blockhash), ...short(ixs.length))
  for (const i of ixs) out.push(at.get(b58(i.program)), ...short(i.keys.length), ...i.keys.map(([k]) => at.get(b58(k))), ...short(i.data.length), ...i.data)
  return { bytes: new Uint8Array(out), signers: list.filter(h => h.s).map(h => h.k) }
}
// a transaction that still needs its signatures, and the same with the signatures of `keys` put in
export function unsigned(payer, blockhash, ixs) {
  const m = message(payer, blockhash, ixs), tx = new Uint8Array([...short(m.signers.length), ...new Uint8Array(64 * m.signers.length), ...m.bytes])
  if (tx.length > 1232) throw new Error(`the transaction has ${tx.length} bytes, 1232 are allowed`)
  return tx
}
export async function sign(tx, keys) { // a wallet may have changed the message, so everything is read from what it gave back
  tx = tx.slice(); const n = tx[0], m = tx.slice(1 + 64 * n), at = i => m.slice(4 + 32 * i, 36 + 32 * i)
  if (n > 127 || m[0] !== n || m[3] > 127) throw new Error('the wallet gave back something else')
  for (const k of keys) { const i = Array.from({ length: n }, (_, j) => j).find(j => same(at(j), k.key)); if (i === undefined) throw new Error('nobody asked for this signature'); tx.set(await k.sign(m), 1 + 64 * i) }
  return tx
}
export function refusal(err, logs = []) { // `logs`: the first program that failed is the one whose number it is
  const w = err?.InstructionError?.[1], who = logs.find(l => / failed: /.test(l))?.split(' ')[1], own = !who || who === b58(DEN)
  const e = new Error(who === b58(SYSTEM) && w?.Custom === 1 || /InsufficientFunds|InvalidAccountForFee|AccountNotFound/.test(JSON.stringify(err)) ? 'insufficient SOL' : typeof w?.Custom === 'number' ? own && WHY[w.Custom] || `error ${w.Custom}${own ? '' : ' of ' + who}` : JSON.stringify(w ?? err))
  e.code = w?.Custom ?? (typeof w === 'string' ? w : JSON.stringify(w ?? err)); e.at = err?.InstructionError?.[0]; e.refused = true
  return e
}
export class Rpc {
  constructor(url, every = 40) { this.url = url; this.every = every } // `every`: how many milliseconds between two looks
  async call(method, params = []) {
    const r = await (await fetch(this.url, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ jsonrpc: '2.0', id: 1, method, params }), signal: AbortSignal.timeout(15000) })).json()
    if (r.error) throw r.error.data?.err ? refusal(r.error.data.err, r.error.data.logs ?? []) : new Error(r.error.message)
    return r.result
  }
  slot = async () => BigInt(await this.call('getSlot', [{ commitment: 'processed' }]))
  sol = async key => BigInt((await this.call('getBalance', [b58(key), { commitment: 'processed' }])).value)
  async rents() { const per = BigInt(await this.call('getMinimumBalanceForRentExemption', [0])) / 128n; return size => BigInt(size + 128) * per } // what an account of this size has to hold
  async data(key) { const v = (await this.call('getAccountInfo', [b58(key), { encoding: 'base64', commitment: 'processed' }])).value; return v && un64(v.data[0]) }
  async tokens(key) { const b = await this.data(key); return b ? new DataView(b.buffer).getBigUint64(64, true) : 0n }
  async pot(key) { const b = await this.data(key); return b && readPot(b) }
  async pots() {
    const l = await this.call('getProgramAccounts', [b58(DEN), { encoding: 'base64', commitment: 'processed', filters: [{ dataSize: C.SIZE }] }])
    return l.map(a => ({ pot: un58(a.pubkey), lamports: BigInt(a.account.lamports), ...readPot(un64(a.account.data[0])) })).filter(p => p.mint)
  }
  async arrived(sig, level = 'processed', again) {
    for (let end = Date.now() + 75000, next = Date.now() + 2000, late = 0;;) { // after 75 seconds Solana doesn't take it any more
      if (!late && Date.now() > end) late = Date.now() // maybe the phone was locked, so there's always one more look, and that one goes further back
      const r = await this.call('getSignatureStatuses', [[sig], { searchTransactionHistory: !!late }]).catch(() => null), s = r?.value?.[0] // no answer isn't a no
      if (s?.err) throw refusal(s.err)
      if (s && (level === 'processed' || s.confirmationStatus !== 'processed')) return { sig, slot: BigInt(s.slot) }
      if (late && (r || Date.now() > late + 20000)) throw new Error(r ? "Solana hasn't taken it after 75 seconds. Look into your wallet before you try again" : "there's no answer, so it isn't clear if it went through. Look into your wallet before you try again")
      if (again && Date.now() > next) { next = Date.now() + 2000; this.call('sendTransaction', [again, { encoding: 'base64', skipPreflight: true, maxRetries: 0 }]).catch(() => {}) } // the network drops some
      await wait(this.every)
    }
  }
  airdrop = async (key, lamports) => this.arrived(await this.call('requestAirdrop', [b58(key), Number(lamports)]))
  post = async (tx, level) => { // only the node's own trial run can refuse it; after anything else it may be on its way, and its first signature is its name
    const t = b64(tx); await this.call('sendTransaction', [t, { encoding: 'base64', preflightCommitment: 'processed' }]).catch(e => { if (e.refused && !/AlreadyProcessed/.test(e.message)) throw e }); return this.arrived(b58(tx.slice(1, 65)), level, t)
  }
  blockhash = async () => (await this.call('getLatestBlockhash', [{ commitment: 'processed' }])).value.blockhash
  async send(ixs, signers) { // the first signer pays the network's fee
    const tx = await sign(unsigned(signers[0].key, await this.blockhash(), ixs), signers)
    return { ...await this.post(tx), bytes: tx.length }
  }
}
