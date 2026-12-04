// The OpenAPI generator jar: pinned by version and SHA-256, placed before the npm wrapper runs.
//
// Order: the checkout's copy, else the host cache (AGENTRUN_CODEGEN_CACHE, else
// $XDG_CACHE_HOME/agentrun/openapi-generator, else ~/.cache/agentrun/openapi-generator), else a download into
// the cache. A copy whose digest differs is deleted; every copy lands by one rename.

import crypto from 'node:crypto';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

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

async function download(url, file) {
  const res = await fetch(url, { redirect: 'follow' });
  if (!res.ok) fail(`downloading ${url} answered ${res.status}`);
  fs.writeFileSync(file, Buffer.from(await res.arrayBuffer()));
}

/**
 * Places the pinned jar at `<storageDir>/<version>.jar` and answers its path.
 * `pins` maps each version to its SHA-256; a version with no pin is refused.
 */
export async function placeJar({ version, pins, storageDir, url, log = console.error }) {
  const want = pins[version];
  if (!/^[0-9a-f]{64}$/.test(want ?? '')) fail(`the generator version ${version} has no SHA-256 pin`);
  const name = `${version}.jar`;
  const local = path.join(storageDir, name);
  if (verified(local, want, log)) return local;

  const cacheDir = hostCacheDir();
  const cached = path.join(cacheDir, name);
  if (!verified(cached, want, log)) {
    const from = url.replaceAll('{version}', version);
    log(`downloading the generator ${version} into ${cacheDir}`);
    fs.mkdirSync(cacheDir, { recursive: true });
    // A partial or wrong download never carries the final name.
    const tmp = path.join(cacheDir, `.${name}.${process.pid}.${crypto.randomBytes(4).toString('hex')}.download`);
    try {
      await download(from, tmp);
      const digest = sha256File(tmp);
      if (digest !== want) fail(`the downloaded generator ${version} has SHA-256 ${digest}, the pin is ${want}`);
      fs.renameSync(tmp, cached);
    } finally {
      fs.rmSync(tmp, { force: true });
    }
  }
  landByRename(storageDir, name, (tmp) => fs.copyFileSync(cached, tmp, fs.constants.COPYFILE_FICLONE));
  if (!verified(local, want, log)) fail(`the generator copy at ${local} does not match its pin`);
  return local;
}
