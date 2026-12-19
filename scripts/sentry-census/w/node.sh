# census: net=yes
# Node.js on its common modules: 50 small files written synchronously and counted, a shell pipeline from
# execSync, a worker thread that hashes, an HTTP server and a client over loopback, an inotify watch;
# then npm and pnpm installs through the guest's proxy into the user's own caches. Status only (set -e).
set -e
cd "$(mktemp -d)"
cat > t.js <<'JS'
const fs = require('fs');
const os = require('os');
const cp = require('child_process');
const http = require('http');
const { Worker } = require('worker_threads');

for (let i = 0; i < 50; i++) fs.writeFileSync('f' + i, JSON.stringify({ i }));
console.log(fs.readdirSync('.').length, os.cpus().length);
console.log(cp.execSync('ls | wc -l').toString().trim());
const w = new Worker(
  "require('crypto').createHash('sha256').update(Buffer.alloc(1000000, 'x')).digest('hex');",
  { eval: true });
w.on('exit', () => {
  const s = http.createServer((q, r) => r.end('ok')).listen(0, () => {
    http.get({ port: s.address().port }, (r) => {
      r.resume();
      r.on('end', () => {
        s.close();
        fs.watch('.').close();
        console.log('done');
      });
    });
  });
});
JS
node t.js
npm init -y > /dev/null
npm install --no-audit --no-fund --loglevel=error lodash express
node -e 'console.log(require("lodash").chunk([1, 2, 3, 4], 2).length)'
mkdir p
cd p
pnpm init
pnpm add lodash > /dev/null
ls node_modules
