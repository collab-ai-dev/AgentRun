#!/usr/bin/env node
// The routes of every OpenAPI document, for the comparison with the routes the servers register.
//
// No server registers its routes yet, so this lists each document's routes and checks that a route is
// declared once; `--json` prints them as one JSON object keyed by document name.

import path from 'node:path';
import fs from 'node:fs';
import { fileURLToPath } from 'node:url';

import { GenerationError, operations, readStrictYaml } from './lib/document.mjs';

const REPO = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..');

function main(args) {
  const config = JSON.parse(fs.readFileSync(path.join(REPO, 'tools/codegen/openapi.config.json'), 'utf8'));
  const out = {};
  const problems = [];
  for (const target of config.documents) {
    const doc = readStrictYaml(path.join(REPO, target.spec), target.spec);
    const routes = operations(doc).map(({ method, path: p }) => `${method.toUpperCase()} ${p}`);
    const seen = new Set();
    for (const r of routes) {
      if (seen.has(r)) problems.push(`${target.spec}: ${r} is declared twice`);
      seen.add(r);
    }
    out[target.name] = routes.sort();
  }
  if (problems.length) throw new GenerationError(problems.join('\n'));
  if (args.includes('--json')) {
    console.log(JSON.stringify(out, null, 2));
    return;
  }
  for (const [name, routes] of Object.entries(out)) {
    console.log(`${name}: ${routes.length} routes`);
    for (const r of routes) console.log(`  ${r}`);
  }
  console.log('no server registers routes yet: every route above is not served');
}

try {
  main(process.argv.slice(2));
} catch (e) {
  console.error(e instanceof GenerationError ? `route check failed:\n${e.message}` : e);
  process.exit(1);
}
