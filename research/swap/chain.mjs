// node chain.mjs            asks a public Solana node for the 30 trades and compares them with trades.json
// node chain.mjs programs   fetches the two token programs from the chain into replay/programs/ (1.5 MB)
// Another node: RPC=https://... node chain.mjs
import {readFileSync, writeFileSync, mkdirSync, existsSync} from 'node:fs';
import {createHash} from 'node:crypto';
const NODE = process.env.RPC || 'https://api.mainnet-beta.solana.com', here = f => new URL(f, import.meta.url);
const PUMPSWAP = 'pAMMBay6oceH9fJKBRHGP5D4bD4sWpmSwMn52FMfXEA', SOL = 'So11111111111111111111111111111111111111112';
const sleep = ms => new Promise(r => setTimeout(r, ms)), sha256 = b => createHash('sha256').update(b).digest('hex');

// The public node lets only a few questions through at a time, so a refused one is asked again a little later.
async function ask(method, params) {
  for (let wait = 1000, why; ; wait *= 2) {
    try {
      const r = await fetch(NODE, {method: 'POST', headers: {'content-type': 'application/json'}, body: JSON.stringify({jsonrpc: '2.0', id: 1, method, params}), signal: AbortSignal.timeout(60000)});
      const j = r.ok ? await r.json() : {error: {message: 'HTTP ' + r.status}};
      if (!j.error) return j.result;
      why = j.error.message;
      if (/not supported|Invalid param/.test(why)) wait = 64000;    // asking again wouldn't help
    } catch (e) { why = e.message }
    if (wait > 32000) throw Error(`the node doesn't answer ${method}: ${why}`);
    await sleep(wait);
  }
}

// ---- the token programs, exactly these files
const PROGRAMS = {
  TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA: [108600, '8190d3f7ceb6cb7a7a8d8924bff89f9f611e15ce1f806f2b6237f3311a98f697'],
  TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb: [1382016, '15a2e615a42e20f31714bbaaee43002ae6f1cda2e8d7118243117ab3c1342e2d'],
};
const A = '123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz';
const base58 = b => { let n = BigInt('0x' + b.toString('hex')), s = ''; while (n) { s = A[Number(n % 58n)] + s; n /= 58n } for (const x of b) { if (x) break; s = '1' + s } return s };
async function programs() {
  mkdirSync(here('replay/programs'), {recursive: true}); let bad = 0;
  for (const [id, [size, hash]] of Object.entries(PROGRAMS)) {
    const file = here(`replay/programs/${id}.so`);
    if (existsSync(file) && sha256(readFileSync(file)) === hash) { console.log(id, 'is here already'); continue }
    const get = async a => Buffer.from((await ask('getAccountInfo', [a, {encoding: 'base64'}])).value.data[0], 'base64');
    const program = await get(id);                                 // 4 bytes kind, then the address of the account with the code
    const code = (await get(base58(program.subarray(4, 36)))).subarray(45, 45 + size), found = sha256(code);
    if (found !== hash) { bad++; console.log(`${id}: SHA-256 ${found}, not ${hash}. The program on the chain has been changed since our measurement.`); continue }
    writeFileSync(file, code); console.log(id, size, 'bytes, SHA-256', hash);
  }
  return bad;
}

// ---- the trades. PumpSwap writes an event with all numbers into the log; here are the ones we need, by their place in it
function event(b) {
  const kind = b.subarray(0, 8).toString('hex'), buy = kind === '67f4521f2cf57777', u = i => b.readBigUInt64LE(i);
  if (!buy && kind !== '3e2f370aa503dc2a') return null;
  let end = 360;                                                   // behind the creator's fee
  if (buy) { end += 1 + 5 * 8; end += 4 + b.readUInt32LE(end) }    // a purchase has more fields here, and a name
  return {buy, base: u(16), poolBase: u(48), poolQuote: u(56), quote: u(64), fees: [u(72), u(88), u(344)], userQuote: u(112), virtual: BigInt.asIntN(128, u(end + 32) | u(end + 40) << 64n)};
}
function calls(logs) {                                             // the calls in the log: who, the units, the events, the calls inside
  const all = [], open = [];
  for (const l of logs) {
    let m;
    if (m = /^Program (\S+) invoke/.exec(l)) { const c = {program: m[1], units: 0, inside: [], events: []}; open.at(-1)?.inside.push(c); open.push(c); all.push(c) }
    else if (m = /^Program log: Instruction: (.*)/.exec(l)) open.at(-1).name ??= m[1];
    else if (m = /^Program data: (\S+)/.exec(l)) { const e = event(Buffer.from(m[1], 'base64')); if (e) open.at(-1).events.push(e) }
    else if (m = /^Program \S+ consumed (\d+) of/.exec(l)) open.at(-1).units = +m[1];
    else if (/^Program \S+ (success|failed)/.test(l)) open.pop();
  }
  return all;
}
function compare(t, tx) {
  if (!tx) return ['the node doesn\'t know this transaction (RPC= takes another one)'];
  const wrong = [], same = (what, a, b) => { if (String(a) !== String(b)) wrong.push(`${what}: ${a} on the chain, ${b} here`) };
  same('slot', tx.slot, t.slot); same('error', tx.meta.err, null);
  const c = calls(tx.meta.logMessages).find(c => c.program === PUMPSWAP && c.name === t.call && c.units === t.pumpswap.units && c.events.length === 1);
  if (!c) return [...wrong, `no ${t.call} with ${t.pumpswap.units} units in this transaction`];
  const e = c.events[0], quote = e.poolQuote + e.virtual;
  same('own units', c.units - c.inside.reduce((s, i) => s + i.units, 0), t.pumpswap.ownUnits);
  same('side', e.buy !== t.solIsBase ? 'buy' : 'sell', t.side);
  same('SOL for the price', t.solIsBase ? e.poolBase : quote, t.sol); same('tokens for the price', t.solIsBase ? quote : e.poolBase, t.tokens);
  same('paid', e.buy ? (t.call === 'Buy' ? e.userQuote : e.quote) : e.base, t.paid); same('paid out', e.buy ? e.base : e.userQuote, t.pumpswap.paidOut);
  same('fees', e.fees, t.fees);
  // which of the two sides is SOL, and which coin it is
  const has = (mint, amount) => tx.meta.preTokenBalances.some(b => b.mint === mint && b.uiTokenAmount.amount === String(amount));
  if (!has(SOL, t.solIsBase ? e.poolBase : e.poolQuote) || !has(t.coin, t.solIsBase ? e.poolQuote : e.poolBase)) wrong.push('the pool holds other coins');
  return wrong;
}
async function trades() {
  const {trades, mints} = JSON.parse(readFileSync(here('trades.json'))); let bad = 0;
  for (const t of trades) {
    const wrong = compare(t, await ask('getTransaction', [t.signature, {encoding: 'json', maxSupportedTransactionVersion: 1, commitment: 'finalized'}]));
    if (wrong.length) bad++;
    console.log(String(t.trade).padStart(2), t.signature.slice(0, 12), t.call.padEnd(18), String(t.pumpswap.units).padStart(6), 'units ', wrong.length ? 'DIFFERENT: ' + wrong.join('; ') : 'the same');
    await sleep(400);
  }
  // the coins themselves: everything but the supply (bytes 36 to 43), which may change every day
  const names = Object.keys(mints), now = (await ask('getMultipleAccounts', [names, {encoding: 'base64'}])).value, fixed = b => Buffer.concat([b.subarray(0, 36), b.subarray(44)]);
  names.forEach((n, i) => { const m = mints[n], a = now[i];
    if (!a || a.owner !== m.owner || !fixed(Buffer.from(a.data[0], 'base64')).equals(fixed(Buffer.from(m.data, 'base64')))) { bad++; console.log(`coin ${n}: its account isn't the same any more`) } });
  console.log(bad ? `${bad} DIFFERENT` : `all ${trades.length} trades and their ${names.length} coins are on the chain with the same numbers`);
  return bad;
}
process.exitCode = await (process.argv[2] === 'programs' ? programs() : trades()) ? 1 : 0;
