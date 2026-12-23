// The OpenAPI generator jar: pinned by version and SHA-256, placed before the npm wrapper runs.
//
// Order: the checkout's copy, else the host cache (AGENTRUN_CODEGEN_CACHE, else
// $XDG_CACHE_HOME/agentrun/openapi-generator, else ~/.cache/agentrun/openapi-generator), else a download into
// the cache, from the first of its sources that serves the pinned file. A copy whose digest differs is deleted;
// every copy lands by one rename.

import crypto from 'node:crypto';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';

import { fail } from './document.mjs';

export function sha256File(file) {
  return crypto.createHash('sha256').update(fs.readFileSync(file)).digest('hex');
}

export function hostCacheDir(env = process.env) {
  if (env.AGENTRUN_CODEGEN_CACHE) return path.resolve(env.AGENTRUN_CODEGEN_CACHE);
  if (env.XDG_CACHE_HOME) return path.join(path.resolve(env.XDG_CACHE_HOME), 'agentrun', 'openapi-generator');
  return path.join(os.homedir(), '.cache', 'agentrun', 'openapi-generator');
}

/** Keeps `file` when its digest is `want`; deletes a copy with another digest. Answers whether it is good. */
function verified(file, want, log) {
  if (!fs.existsSync(file)) return false;
  const got = sha256File(file);
  if (got === want) return true;
  log(`deleting ${file}: its SHA-256 is ${got}, the pin is ${want}`);
  fs.rmSync(file, { force: true });
  return false;
}

function landByRename(dir, name, write) {
  fs.mkdirSync(dir, { recursive: true });
  const tmp = path.join(dir, `.${name}.${process.pid}.${crypto.randomBytes(4).toString('hex')}.tmp`);
  try {
    write(tmp);
    fs.renameSync(tmp, path.join(dir, name));
  } finally {
    fs.rmSync(tmp, { force: true });
  }
}

/** The waits before the sources are asked again, in ms: a registry that limits its callers answers 429 for a while. */
const WAITS_MS = [5_000, 20_000];
/** The longest one source may take to serve the file. */
const SOURCE_TIMEOUT_MS = 120_000;

/** Writes the file with the digest `want` to `file` from the first of `urls` that serves it, each asked once a round. */
async function download(urls, want, file, waits, log) {
  const failures = [];
  for (const wait of [0, ...waits]) {
    if (wait > 0) {
      log(`asking again in ${wait / 1000} s: ${failures.at(-1)}`);
      await sleep(wait);
    }
    for (const url of urls) {
      try {
        const res = await fetch(url, { redirect: 'follow', signal: AbortSignal.timeout(SOURCE_TIMEOUT_MS) });
        if (!res.ok) {
          await res.body?.cancel();
          failures.push(`${url} answered ${res.status}`);
          continue;
        }
        fs.writeFileSync(file, Buffer.from(await res.arrayBuffer()));
      } catch (error) {
        failures.push(`${url}: ${error.cause?.code ?? error.message}`);
        continue;
      }
      const got = sha256File(file);
      if (got === want) return;
      failures.push(`${url} served a file with SHA-256 ${got}, the pin is ${want}`);
    }
  }
  fail(`the generator was not downloaded:\n  ${failures.join('\n  ')}`);
}

/**
 * Places the pinned jar at `<storageDir>/<version>.jar` and answers its path.
 * `pins` maps each version to its SHA-256; a version with no pin is refused. `urls` are the sources in the order they
 * are asked, `waits` the pauses between two rounds over them.
 */
export async function placeJar({ version, pins, storageDir, urls, waits = WAITS_MS, log = console.error }) {
  const want = pins[version];
  if (!/^[0-9a-f]{64}$/.test(want ?? '')) fail(`the generator version ${version} has no SHA-256 pin`);
  const name = `${version}.jar`;
  const local = path.join(storageDir, name);
  if (verified(local, want, log)) return local;

  const cacheDir = hostCacheDir();
  const cached = path.join(cacheDir, name);
  if (!verified(cached, want, log)) {
    const sources = urls.map((url) => url.replaceAll('{version}', version));
    log(`downloading the generator ${version} into ${cacheDir}`);
    fs.mkdirSync(cacheDir, { recursive: true });
    // A partial or wrong download never carries the final name.
    const tmp = path.join(cacheDir, `.${name}.${process.pid}.${crypto.randomBytes(4).toString('hex')}.download`);
    try {
      await download(sources, want, tmp, waits, log);
      fs.renameSync(tmp, cached);
    } finally {
      fs.rmSync(tmp, { force: true });
    }
  }
  landByRename(storageDir, name, (tmp) => fs.copyFileSync(cached, tmp, fs.constants.COPYFILE_FICLONE));
  if (!verified(local, want, log)) fail(`the generator copy at ${local} does not match its pin`);
  return local;
}
