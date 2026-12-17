# census: net=yes
# Node.js on its common modules (fs, path, os, crypto, zlib, stream, child_process, worker_threads,
# events, http over loopback, timers), each result asserted, then an npm install and a pnpm install
# through the guest's proxy into fresh caches, each package loaded and checked. Status only (set -e).
set -euo pipefail
export LC_ALL=C
d=$(mktemp -d); trap 'rm -rf "$d"' EXIT; cd "$d"
node - <<'JS'
const fs = require('fs'), path = require('path'), os = require('os'), crypto = require('crypto');
const zlib = require('zlib'), cp = require('child_process'), http = require('http'), assert = require('assert');
const { Worker } = require('worker_threads'), { pipeline, Readable } = require('stream'), { once } = require('events');
(async () => {
  const d = fs.mkdtempSync(path.join(os.tmpdir(), 'census-node-')), f = path.join(d, 'x');
  const data = crypto.randomBytes(1 << 20); fs.writeFileSync(f, data);
  assert.deepStrictEqual(zlib.gunzipSync(zlib.gzipSync(fs.readFileSync(f))), data);
  await new Promise((ok, no) => pipeline(Readable.from([data]), zlib.createGzip(), fs.createWriteStream(f + '.gz'), e => e ? no(e) : ok()));
  assert.deepStrictEqual(zlib.gunzipSync(fs.readFileSync(f + '.gz')), data);
  assert.strictEqual(cp.execFileSync('sha256sum', [f]).toString().split(' ')[0], crypto.createHash('sha256').update(data).digest('hex'));
  const w = new Worker('require("worker_threads").parentPort.postMessage(21 * 2)', { eval: true });
  assert.strictEqual((await once(w, 'message'))[0], 42);
  const s = http.createServer((q, r) => r.end('hi ' + q.url)).listen(0, '127.0.0.1'); await once(s, 'listening');
  const body = await new Promise(ok => http.get({ host: '127.0.0.1', port: s.address().port, path: '/x' }, r => { let b = ''; r.on('data', c => b += c); r.on('end', () => ok(b)); }));
  assert.strictEqual(body, 'hi /x'); s.close(); await new Promise(ok => setTimeout(ok, 50));
  fs.rmSync(d, { recursive: true }); console.log('node modules: ok');
})().catch(e => { console.error(e); process.exit(1); });
JS
mkdir n p; (cd n && npm init -y >/dev/null && npm install --cache "$d/npm-cache" --no-audit --no-fund lodash@4.17.21)
test "$(cd n && node -p 'require("lodash").VERSION + " " + require("lodash").sum([1, 2, 3])')" = "4.17.21 6"
(cd p && echo '{"name": "p", "version": "1.0.0"}' > package.json && pnpm add --store-dir "$d/pnpm-store" is-number@7.0.0)
test "$(cd p && node -p 'require("is-number")(5) && !require("is-number")("x")')" = true
echo "node: ok"
