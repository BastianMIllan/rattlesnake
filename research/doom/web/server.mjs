// node server.mjs : shows public/ on http://127.0.0.1:8793, only for this computer. Text and WASM are compressed once at the start; the .bin files are gzip already.
import http from 'node:http'; import fs from 'node:fs'; import path from 'node:path'; import zlib from 'node:zlib'; import { fileURLToPath } from 'node:url';
const ROOT = path.join(path.dirname(fileURLToPath(import.meta.url)), 'public'), PORT = +process.env.PORT || 8793;
const TYPES = { '.html': 'text/html; charset=utf-8', '.js': 'text/javascript; charset=utf-8', '.css': 'text/css; charset=utf-8', '.wasm': 'application/wasm', '.json': 'application/json', '.bin': 'application/octet-stream' };
const files = new Map();
for (const f of fs.readdirSync(ROOT, { recursive: true, withFileTypes: true })) {
  if (!f.isFile()) continue; const p = path.join(f.parentPath, f.name), ext = path.extname(p), raw = fs.readFileSync(p), pack = ext !== '.bin';
  files.set('/' + path.relative(ROOT, p).replaceAll('\\', '/'), { raw, type: TYPES[ext] || 'application/octet-stream', br: pack && zlib.brotliCompressSync(raw), gz: pack && zlib.gzipSync(raw, { level: 9 }) });
}
http.createServer((q, r) => {
  let p; try { p = decodeURIComponent(new URL(q.url, 'http://x').pathname); } catch { p = ''; } if (p === '/') p = '/index.html';
  const f = files.get(p); if (!f || !['GET', 'HEAD'].includes(q.method)) { r.writeHead(f ? 405 : 404, { 'content-type': 'text/plain' }); return r.end(f ? 'only GET' : 'not here'); }
  const ask = q.headers['accept-encoding'] || '', how = f.br && /\bbr\b/.test(ask) ? 'br' : f.gz && /\bgzip\b/.test(ask) ? 'gzip' : '', b = how === 'br' ? f.br : how ? f.gz : f.raw;
  r.writeHead(200, { 'content-type': f.type, 'content-length': b.length, 'cache-control': 'no-cache', vary: 'accept-encoding', 'x-content-type-options': 'nosniff', ...(how && { 'content-encoding': how }) }); r.end(q.method === 'HEAD' ? undefined : b);
}).listen(PORT, '127.0.0.1', () => console.log(`http://127.0.0.1:${PORT}`));
