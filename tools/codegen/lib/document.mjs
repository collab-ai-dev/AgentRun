// Reading an OpenAPI document strictly, and the small tree helpers every step shares.

import fs from 'node:fs';
import YAML from 'yaml';

export class GenerationError extends Error {}

/** Fails generation with every problem found, one per line. */
export function fail(problems) {
  const list = Array.isArray(problems) ? problems : [problems];
  throw new GenerationError(list.join('\n'));
}

/**
 * Reads a YAML document with unique keys, no merge keys, no anchors, no aliases and no explicit tags.
 * Answers the plain JavaScript value.
 */
export function readStrictYaml(file, label = file) {
  const text = fs.readFileSync(file, 'utf8');
  const doc = YAML.parseDocument(text, { version: '1.2', uniqueKeys: true, merge: false, strict: true, prettyErrors: true });
  const problems = [];
  for (const e of doc.errors) problems.push(`${label}: ${e.message}`);
  for (const w of doc.warnings) problems.push(`${label}: ${w.message}`);
  YAML.visit(doc, {
    Alias(_, node) {
      problems.push(`${label}: an alias (*${node.source}) is not allowed`);
    },
    Node(_, node) {
      if (node.anchor) problems.push(`${label}: an anchor (&${node.anchor}) is not allowed`);
      // A parsed node carries a tag only where the text names one.
      if (node.tag) problems.push(`${label}: an explicit tag (${node.tag}) is not allowed`);
    },
    Pair(_, pair) {
      const key = YAML.isScalar(pair.key) ? pair.key.value : undefined;
      if (key === '<<') problems.push(`${label}: a merge key is not allowed`);
      if (pair.key !== null && !YAML.isScalar(pair.key)) problems.push(`${label}: a key must be a scalar`);
    },
  });
  if (problems.length) fail(problems);
  return doc.toJS({ maxAliasCount: 0 });
}

/** Answers a deep copy of a JSON value. */
export function clone(value) {
  return structuredClone(value);
}

/** Resolves a local JSON pointer (`#/a/b`) in `root`; answers `undefined` when it names nothing. */
export function resolvePointer(root, ref) {
  if (typeof ref !== 'string' || !ref.startsWith('#')) return undefined;
  if (ref === '#') return root;
  if (!ref.startsWith('#/')) return undefined;
  let node = root;
  for (const raw of ref.slice(2).split('/')) {
    const key = decodeURIComponent(raw).replaceAll('~1', '/').replaceAll('~0', '~');
    if (node === null || typeof node !== 'object' || !Object.hasOwn(node, key)) return undefined;
    node = node[key];
  }
  return node;
}

export const SCHEMA_PREFIX = '#/components/schemas/';

/** The component name a schema reference names, or `undefined`. */
export function schemaRefName(ref) {
  return typeof ref === 'string' && ref.startsWith(SCHEMA_PREFIX) ? ref.slice(SCHEMA_PREFIX.length) : undefined;
}

/** Calls `visit(value, path)` for every object and array in `value`, depth first. */
export function walk(value, visit, path = '$') {
  if (value === null || typeof value !== 'object') return;
  visit(value, path);
  if (Array.isArray(value)) value.forEach((v, i) => walk(v, visit, `${path}[${i}]`));
  else for (const [k, v] of Object.entries(value)) walk(v, visit, `${path}.${k}`);
}

/** Keywords whose value is a schema. */
export const SCHEMA_KEYS = ['items', 'additionalProperties', 'not', 'contains', 'propertyNames', 'if', 'then', 'else'];
/** Keywords whose value is a list of schemas. */
export const SCHEMA_LIST_KEYS = ['oneOf', 'anyOf', 'allOf', 'prefixItems'];
/** Keywords whose value maps names to schemas. */
export const SCHEMA_MAP_KEYS = ['properties', 'patternProperties', 'dependentSchemas', '$defs'];

/** Calls `visit(schema, path)` for `schema` and every subschema in it. */
export function walkSchema(schema, visit, path) {
  if (schema === null || typeof schema !== 'object' || Array.isArray(schema)) return;
  visit(schema, path);
  for (const k of SCHEMA_KEYS) if (schema[k] && typeof schema[k] === 'object') walkSchema(schema[k], visit, `${path}/${k}`);
  for (const k of SCHEMA_LIST_KEYS) if (Array.isArray(schema[k])) schema[k].forEach((s, i) => walkSchema(s, visit, `${path}/${k}/${i}`));
  for (const k of SCHEMA_MAP_KEYS) {
    if (schema[k] && typeof schema[k] === 'object') for (const [n, s] of Object.entries(schema[k])) walkSchema(s, visit, `${path}/${k}/${n}`);
  }
}

/** The mark of a member whose value no log may hold. */
export const SECRET_MARK = 'x-agentrun-secret';

/** The roles that may call an operation. */
export const CALLERS = 'x-agentrun-callers';

/** The roles that a credential scheme's tokens stand for. */
export const ROLES = 'x-agentrun-roles';

export const METHODS = ['get', 'put', 'post', 'delete', 'options', 'head', 'patch', 'trace'];

/** Every operation of a document as `{path, method, item, op}`. */
export function operations(doc) {
  const out = [];
  for (const [path, item] of Object.entries(doc.paths ?? {})) {
    for (const method of METHODS) if (item[method]) out.push({ path, method, item, op: item[method] });
  }
  return out;
}
