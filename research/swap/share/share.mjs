// How much of Solana's compute goes to which program?
// node share.mjs       12 of our 144 blocks from 29 December 2026, compared with blocks.json (about a minute)
// node share.mjs all   all 144 blocks (ten to fifteen minutes)
// node share.mjs now   12 blocks from the last 24 hours, only printed
// Another node: RPC=https://... node share.mjs
import {readFileSync} from 'node:fs';
const NODE = process.env.RPC || 'https://api.mainnet-beta.solana.com', mode = process.argv[2] ?? '';
if (!['', 'all', 'now'].includes(mode)) { console.log('node share.mjs, node share.mjs all or node share.mjs now'); process.exit(2) }
const PUMPSWAP = 'pAMMBay6oceH9fJKBRHGP5D4bD4sWpmSwMn52FMfXEA';
const PUMP = {                                                      // pump.fun's programs: these six have the same update key
  [PUMPSWAP]: 'PumpSwap', '6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P': 'pump.fun, the curve', pfeeUxB6jkeY1Hxd7CsFCAjcbHA9rWtchMGdZ6VojVZ: 'pump.fun, the fees',
  MAyhSmzXzV1pTf7LsNkrNwkWKTo4ougAJ1PPg47MD4e: 'pump.fun, MAyhSmzX...', '6Vo3245eszAb5wuqEMw8mGdbfRUdKbHhDHP5LcaGuTAB': 'pump.fun, 6Vo3245e...', Dsug6JqUcLJaTJCx7ufPREeHjnMakmVEAYSi5oaAEnzK: 'pump.fun, Dsug6JqU...',
};
const NAMES = {...PUMP,
  ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL: 'Associated Token Account', TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb: 'Token-2022', TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA: 'Token, the classic one',
  LBUZKhRxPF3XUpBCjp4YzTKgLccjZhTSDM9YuVaPwxo: 'Meteora DLMM', CAMMCzo5YL8w4VFF8KVHrK22GGUsp5VTaW7grrKgrWqK: 'Raydium CLMM', whirLbMiicVdio4qvUfM5KAg6Ct8VwpYzGff3uctyCc: 'Orca Whirlpools', JUP6LkbZbjS1jKKwapdHNy74zcZ3tLUZoi5QNyVTaV4: 'Jupiter',
};
const BUILT_IN = 'built-in programs (no number in the log)', NOT_SEEN = 'not visible (the log is cut)';
const sleep = ms => new Promise(r => setTimeout(r, ms));

// The public node lets only a few questions through at a time, so a refused one is asked again a little later.
async function ask(method, params) {
  for (let tries = 1, why; ; tries++) {
    let wait = 2 * tries;
    try {
      const r = await fetch(NODE, {method: 'POST', headers: {'content-type': 'application/json'}, body: JSON.stringify({jsonrpc: '2.0', id: 1, method, params}), signal: AbortSignal.timeout(60000)});
      const j = r.ok ? await r.json() : {error: {message: 'HTTP ' + r.status}};
      if (!j.error) return j.result;
      if ([-32007, -32009].includes(j.error.code)) return null;     // no block in this slot
      why = j.error.message; wait = +r.headers.get('retry-after') || wait;
    } catch (e) { why = e.message }
    if (tries === 10) throw Error(`the node doesn't answer ${method}: ${why}`);
    await sleep(1000 * wait);
  }
}

// One transaction. The log says for every call how many units it consumed, with the calls inside. We take those off,
// and what's left is the program's own code. The public node keeps only the first 10,000 bytes of a log, at least of
// older blocks, so we stop there with every node. Then everybody counts the same.
function count({computeUnitsConsumed: units, logMessages: log}, own) {
  const open = [], add = (who, n) => { own[who] = (own[who] ?? 0) + n; units -= n }; let bytes = 0, rest = BUILT_IN;
  for (const line of log ?? []) {
    let m;
    if (line === 'Log truncated' || (bytes += Buffer.byteLength(line)) >= 10000) { rest = NOT_SEEN; break }
    if (m = /^Program (\w+) invoke \[\d+\]$/.exec(line)) open.push({program: m[1], units: 0, inside: 0});
    else if (m = /^Program \w+ consumed (\d+) of \d+ compute units$/.exec(line)) open.at(-1).units = +m[1];
    else if (/^Program \w{32,44} (success|failed)/.test(line)) {
      const call = open.pop(); add(call.program, call.units - call.inside);
      if (open.length) open.at(-1).inside += call.units;
    }
  }
  add(rest, units);                                                 // so all of it together is what the transaction reports
}
async function block(slot) {
  const b = await ask('getBlock', [slot, {encoding: 'json', transactionDetails: 'full', maxSupportedTransactionVersion: 1, rewards: false, commitment: 'finalized'}]);
  if (!b) return null;
  const own = {}; let units = 0;
  for (const {meta} of b.transactions) { units += meta.computeUnitsConsumed; count(meta, own) }   // failed ones too
  return {slot, time: new Date(b.blockTime * 1000).toISOString(), transactions: b.transactions.length, units, own};
}

// ---- which blocks
const {programs, blocks: all} = JSON.parse(readFileSync(new URL('blocks.json', import.meta.url)));
const ours = all.map(({slot, time, transactions, units, own}) => ({slot, time, transactions, units, own: Object.fromEntries(programs.map((p, i) => [p, own[i]]))}));
let noted = mode === 'all' ? ours : ours.filter((_, i) => i % 12 === 0), wrong = 0; const found = [];
if (mode === 'now') { const now = await ask('getSlot', [{commitment: 'finalized'}]); noted = Array.from({length: 12}, (_, i) => ({slot: now - 100 - 33000 * (11 - i)})) }
for (const n of noted) {
  let b = await block(n.slot);
  for (let i = 1; !b && mode === 'now' && i < 50; i++) b = await block(n.slot + i);                  // some slots have no block
  if (!b) { wrong++; console.log(`slot ${n.slot}: the node doesn't have this block (RPC= takes another one)`); continue }
  found.push(b);
  const other = mode === 'now' ? [] : [...['time', 'transactions', 'units'].filter(k => b[k] !== n[k]), ...programs.filter(p => (b.own[p] ?? 0) !== n.own[p]).map(p => NAMES[p] ?? p)];
  if (other.length) wrong++;
  const share = 100 * (b.own[PUMPSWAP] ?? 0) / b.units;
  console.log(b.slot, b.time.slice(0, 16).replace('T', ' '), String(b.transactions).padStart(5), 'transactions', (b.units / 1e6).toFixed(1).padStart(5), 'million units, PumpSwap', share.toFixed(1).padStart(4) + '%', mode === 'now' ? '' : other.length ? 'DIFFERENT: ' + other.join(', ') : 'the same');
}

// ---- all of them together
const sum = (list, f) => list.reduce((s, b) => s + (f(b) ?? 0), 0), who = [...new Set(found.flatMap(b => Object.keys(b.own)))];
const total = sum(found, b => b.units), notedTotal = sum(noted, b => b.units), percent = (n, t) => (100 * n / t).toFixed(2).padStart(6) + '%';
function line(name, ids) {                                          // the units of these programs, their share, and the share that we noted
  const units = list => sum(list, b => ids.reduce((s, p) => s + (b.own[p] ?? 0), 0));
  return name.padEnd(44) + units(found).toLocaleString('en-US').padStart(14) + ' ' + percent(units(found), total) + (mode === 'now' || !ids.every(p => programs.includes(p)) ? '' : '   ' + percent(units(noted), notedTotal));
}
console.log(`\n${found.length} blocks, ${sum(found, b => b.transactions).toLocaleString('en-US')} transactions, ${total.toLocaleString('en-US')} units\n`);
console.log(' '.repeat(4) + "a program's own code".padEnd(44), 'units'.padStart(13), '  share' + (mode === 'now' ? '' : '     noted'));
const top = who.filter(p => p !== BUILT_IN && p !== NOT_SEEN).sort((a, b) => sum(found, x => x.own[b]) - sum(found, x => x.own[a])).slice(0, 10);
top.forEach((p, i) => console.log(String(i + 1).padStart(2) + ' ', line(NAMES[p] ?? p, [p])));
console.log('   ', line(BUILT_IN, [BUILT_IN])); console.log('   ', line(NOT_SEEN, [NOT_SEEN]));
console.log('\n   ', line("pump.fun's six programs together", Object.keys(PUMP)));
if (mode !== 'now') console.log(wrong ? `\n${wrong} of ${noted.length} blocks DIFFERENT` : `\nall ${noted.length} blocks are the same as in blocks.json`);
if (mode === '') {
  const all144 = ids => percent(sum(ours, b => ids.reduce((s, p) => s + b.own[p], 0)), sum(ours, b => b.units)).trim();
  console.log(`These 12 are every twelfth one. In the notes of all 144 blocks PumpSwap has ${all144([PUMPSWAP])}, pump.fun's six programs ${all144(Object.keys(PUMP))}.`);
}
process.exitCode = wrong ? 1 : 0;
