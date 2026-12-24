// The generated-file manifest: lines `<sha256>  <label>`, sorted by label, each label relative to the crate's
// checked-in directory. It covers the canonical document, the generator's configuration and scripts, the lock
// file and every generated file; the crate's build script recomputes it.

import { spawnSync } from 'node:child_process';
import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';

export const MANIFEST = 'generated-files.sha256';
const GENERATED = 'src/generated';

export function sha256(bytes) {
  return crypto.createHash('sha256').update(bytes).digest('hex');
}

/** Every file below `dir`, as paths relative to `dir` with `/` separators, sorted. */
export function listFiles(dir) {
  const out = [];
  const visit = (d, rel) => {
    for (const e of fs.readdirSync(d, { withFileTypes: true })) {
      const r = rel ? `${rel}/${e.name}` : e.name;
      if (e.isDirectory()) visit(path.join(d, e.name), r);
      else out.push(r);
    }
  };
  if (fs.existsSync(dir)) visit(dir, '');
  return out.sort();
}

const byteOrder = (a, b) => (a < b ? -1 : a > b ? 1 : 0);

/**
 * Answers the manifest text. `inputs` are repository-relative files; `generated` maps crate-relative labels to
 * their bytes.
 */
export function manifestText({ repo, crate, inputs, generated }) {
  const lines = [];
  for (const file of inputs) {
    const label = path.relative(path.join(repo, crate), path.join(repo, file)).split(path.sep).join('/');
    lines.push([label, sha256(fs.readFileSync(path.join(repo, file)))]);
  }
  for (const [label, bytes] of generated) lines.push([label, sha256(bytes)]);
  lines.sort((a, b) => byteOrder(a[0], b[0]));
  for (let i = 1; i < lines.length; i += 1) if (lines[i][0] === lines[i - 1][0]) throw new Error(`the label ${lines[i][0]} repeats`);
  return lines.map(([label, digest]) => `${digest}  ${label}\n`).join('');
}

/**
 * What the checked-in manifest records otherwise than the inputs and the generated files are now. Empty where the
 * signature holds; any difference means the generated code is stale, whatever the generator would write.
 */
export function signatureProblems({ repo, crate, inputs }) {
  const dir = path.join(repo, crate);
  const generated = listFiles(path.join(dir, GENERATED)).map((f) => [`${GENERATED}/${f}`, fs.readFileSync(path.join(dir, GENERATED, f))]);
  const digests = (text) => new Map(text.split('\n').filter(Boolean).map((line) => [line.slice(66), line.slice(0, 64)]));
  const file = path.join(dir, MANIFEST);
  const recorded = digests(fs.existsSync(file) ? fs.readFileSync(file, 'utf8') : '');
  const now = digests(manifestText({ repo, crate, inputs, generated }));
  const labels = [...new Set([...recorded.keys(), ...now.keys()])].sort(byteOrder);
  return labels.filter((l) => recorded.get(l) !== now.get(l)).map((l) => `${crate}/${MANIFEST}: ${path.posix.normalize(`${crate}/${l}`)} ${recorded.has(l) ? (now.has(l) ? 'changed' : 'is gone') : 'is not recorded'} since the last generation`);
}

/**
 * Whether the inputs, the generated files and the formatter's pin are those of the commit this checkout builds on (the
 * main branch's, or the parent of its last commit), whose own check answered for them. False where git cannot tell.
 */
export function unchangedSinceBase({ repo, crate, inputs }) {
  const git = (...args) => spawnSync('git', ['-C', repo, ...args], { encoding: 'utf8' });
  const commit = (...args) => {
    const answer = git(...args);
    return answer.status === 0 ? answer.stdout.trim() : '';
  };
  const head = commit('rev-parse', 'HEAD');
  let base = commit('merge-base', 'HEAD', 'origin/main');
  if (base === '' || base === head) base = commit('rev-parse', '--verify', '--quiet', 'HEAD^1');
  if (base === '') return false;
  return git('diff', '--quiet', base, '--', ...inputs, 'rust-toolchain.toml', `${crate}/${GENERATED}`, `${crate}/${MANIFEST}`).status === 0;
}
