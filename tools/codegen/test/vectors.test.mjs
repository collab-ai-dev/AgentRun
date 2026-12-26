// The vectors hold the whole internal contract: each member of each type stands in a body, and each form of each choice.

import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';

import { readStrictYaml } from '../lib/document.mjs';

const REPO = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..', '..');

test('every member of the internal contract stands in a whole body', () => {
  const schemas = readStrictYaml(path.join(REPO, 'specs/openapi/internal.yaml')).components.schemas;
  const bodies = JSON.parse(fs.readFileSync(path.join(REPO, 'fixtures/vectors/node-control/whole-bodies.valid.json'), 'utf8'));
  const seen = new Set();
  // Whether a schema that is one form of a choice is the one this value has: by its discriminator, or by its members.
  const fits = (s, value) => {
    const at = s.$ref ? schemas[s.$ref.split('/').pop()] : s;
    if (at.oneOf) return at.oneOf.some((form) => fits(form, value));
    if (at.type === 'null') return value === null;
    if (value === null || typeof value !== 'object' || Array.isArray(value)) return !at.properties;
    return Object.entries(value).every(([k, v]) => at.properties?.[k] && (at.properties[k].enum?.includes(v) ?? true) && (at.properties[k].const ?? v) === v);
  };
  const read = (s, value, name) => {
    if (s.$ref) {
      const of = s.$ref.split('/').pop();
      seen.add(of);
      return read(schemas[of], value, of);
    }
    if (s.oneOf) {
      const at = s.oneOf.findIndex((form) => fits(form, value));
      if (at < 0) return undefined;
      seen.add(`${name} form ${at}`);
      return read(s.oneOf[at], value, name);
    }
    if (Array.isArray(value)) return value.forEach((v) => read(s.items ?? {}, v, name));
    if (value === null || typeof value !== 'object') return undefined;
    for (const [k, v] of Object.entries(value)) {
      const member = s.properties?.[k];
      if (member) seen.add(`${name}.${k}`);
      if (member ?? s.additionalProperties?.type ?? s.additionalProperties?.$ref) read(member ?? s.additionalProperties, v, `${name}.${member ? k : '*'}`);
    }
    return undefined;
  };
  for (const { type, body } of bodies) read({ $ref: type }, body, type);

  const missing = [];
  const walk = (s, name) => {
    if (!s || typeof s !== 'object' || s.$ref) return;
    s.oneOf?.forEach((form, i) => {
      if (form.type !== 'null' && !seen.has(`${name} form ${i}`)) missing.push(`${name} form ${i}`);
      walk(form, name);
    });
    for (const [k, member] of Object.entries(s.properties ?? {})) {
      if (!seen.has(`${name}.${k}`)) missing.push(`${name}.${k}`);
      walk(member, `${name}.${k}`);
    }
    walk(s.items, name);
    if (typeof s.additionalProperties === 'object') walk(s.additionalProperties, `${name}.*`);
  };
  for (const [name, schema] of Object.entries(schemas)) {
    if (!seen.has(name)) missing.push(name);
    walk(schema, name);
  }
  assert.deepEqual(missing, [], 'the vectors are older than the contract');
});
