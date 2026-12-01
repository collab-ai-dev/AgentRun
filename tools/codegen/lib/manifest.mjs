// The generated-file manifest: lines `<sha256>  <label>`, sorted by label, each label relative to the crate's
// checked-in directory. It covers the canonical document, the generator's configuration and scripts, the lock
// file and every generated file; the crate's build script recomputes it.

import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';

export const MANIFEST = 'generated-files.sha256';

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
