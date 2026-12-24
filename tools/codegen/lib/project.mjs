// Shaping a checked 3.1 document for the Rust generator: inline structs become named models, then the
// document is projected to OpenAPI 3.0.

import { SCHEMA_LIST_KEYS, SECRET_MARK, clone, fail, resolvePointer, schemaRefName } from './document.mjs';

const pascal = (s) => s.split(/[^A-Za-z0-9]+/).filter(Boolean).map((w) => w[0].toUpperCase() + w.slice(1)).join('');

const isNullSchema = (s) => s && typeof s === 'object' && s.type === 'null' && Object.keys(s).length === 1;

function makesStruct(s) {
  if (!s || typeof s !== 'object' || s.$ref) return false;
  const types = Array.isArray(s.type) ? s.type : [s.type];
  return types.includes('object') && s.properties && typeof s.properties === 'object';
}

/**
 * Moves every inline object with properties into a named model, so each generated struct has exactly one
 * schema. A name is the owner's name and the property's (`Item` for an array's items, `Value` for a map's
 * values, `Variant<N>` for a union member). Answers a new document.
 */
export function hoistInlineStructs(source) {
  const doc = clone(source);
  const schemas = doc.components?.schemas ?? {};
  const problems = [];
  const queue = Object.keys(schemas);

  const hoist = (s, name) => {
    if (Object.hasOwn(schemas, name)) {
      problems.push(`the inline model ${name} collides with a named model; name it`);
      return s;
    }
    const types = Array.isArray(s.type) ? s.type : [s.type];
    const nullable = types.includes('null');
    const moved = { ...s, type: 'object' };
    schemas[name] = moved;
    queue.push(name);
    const ref = { $ref: `#/components/schemas/${name}` };
    return nullable ? { oneOf: [ref, { type: 'null' }] } : ref;
  };

  const visit = (s, owner) => {
    if (!s || typeof s !== 'object' || Array.isArray(s)) return;
    if (s.properties) {
      for (const [prop, sub] of Object.entries(s.properties)) {
        const name = owner + pascal(prop);
        if (makesStruct(sub)) s.properties[prop] = hoist(sub, name);
        else visitNested(sub, name);
      }
    }
    if (s.items && !Array.isArray(s.items)) {
      if (makesStruct(s.items)) s.items = hoist(s.items, `${owner}Item`);
      else visitNested(s.items, `${owner}Item`);
    }
    if (s.additionalProperties && typeof s.additionalProperties === 'object') {
      if (makesStruct(s.additionalProperties)) s.additionalProperties = hoist(s.additionalProperties, `${owner}Value`);
      else visitNested(s.additionalProperties, `${owner}Value`);
    }
    for (const k of SCHEMA_LIST_KEYS) {
      if (!Array.isArray(s[k])) continue;
      s[k] = s[k].map((m, i) => (makesStruct(m) ? hoist(m, `${owner}Variant${i + 1}`) : (visitNested(m, `${owner}Variant${i + 1}`), m)));
    }
  };
  // A nested schema that is not itself a struct keeps its owner's name for what it holds.
  const visitNested = (s, owner) => visit(s, owner);

  while (queue.length) {
    const name = queue.shift();
    visit(schemas[name], name);
  }
  if (problems.length) fail(problems);
  return doc;
}

const DROPPED = new Set(['contentEncoding', 'contentMediaType', '$schema', '$id', '$comment', 'examples', 'discriminator']);

/**
 * Projects a 3.1 document to 3.0: `contentEncoding`, `$schema` and `$id` are dropped; `type: [T, "null"]`
 * becomes `type: T, nullable: true` (any other union is refused); `const: v` becomes `enum: [v]`;
 * `oneOf: [X, {type: null}]` becomes `allOf: [X]` (X a reference) or X inlined, with `nullable: true`; every
 * `integer` without a format gets `int64`. A union keeps no discriminator: each member pins its own tag, and
 * the generated Rust union then decodes and encodes the tag through the member. A member an object does not
 * require is not nullable in 3.0: absent and `null` are one value, so its Rust field is one `Option` that reads
 * either as `None` and writes `None` as absent.
 */
export function projectTo30(source) {
  const doc = clone(source);
  const problems = [];
  doc.openapi = '3.0.3';
  delete doc.jsonSchemaDialect;
  delete doc.webhooks;
  if (doc.info?.license) delete doc.info.license.identifier;

  const schema = (s, path) => {
    if (!s || typeof s !== 'object' || Array.isArray(s)) return s;
    for (const k of Object.keys(s)) if (DROPPED.has(k)) delete s[k];

    if (Array.isArray(s.oneOf) && s.oneOf.length === 2 && s.oneOf.some(isNullSchema)) {
      const other = s.oneOf.find((m) => !isNullSchema(m));
      delete s.oneOf;
      if (other.$ref) s.allOf = [other];
      else for (const [k, v] of Object.entries(other)) if (!Object.hasOwn(s, k)) s[k] = v;
      s.nullable = true;
    }
    if (Array.isArray(s.type)) {
      const rest = s.type.filter((t) => t !== 'null');
      if (rest.length !== 1 || s.type.length !== 2) problems.push(`${path}: the type union ${JSON.stringify(s.type)} has no 3.0 form`);
      else {
        s.type = rest[0];
        s.nullable = true;
        if (Array.isArray(s.enum)) s.enum = s.enum.filter((v) => v !== null);
      }
    }
    if (Object.hasOwn(s, 'const')) {
      s.enum = [s.const];
      delete s.const;
    }
    if (typeof s.exclusiveMinimum === 'number') {
      s.minimum = s.exclusiveMinimum;
      s.exclusiveMinimum = true;
    }
    if (typeof s.exclusiveMaximum === 'number') {
      s.maximum = s.exclusiveMaximum;
      s.exclusiveMaximum = true;
    }
    if (s.type === 'integer' && !s.format) s.format = 'int64';

    for (const k of ['items', 'additionalProperties', 'not']) if (s[k] && typeof s[k] === 'object') s[k] = schema(s[k], `${path}/${k}`);
    for (const k of SCHEMA_LIST_KEYS) if (Array.isArray(s[k])) s[k] = s[k].map((m, i) => schema(m, `${path}/${k}/${i}`));
    if (s.properties) {
      for (const [n, m] of Object.entries(s.properties)) {
        s.properties[n] = schema(m, `${path}/properties/${n}`);
        if (!(s.required ?? []).includes(n)) s.properties[n] = notNullable(s.properties[n]);
      }
    }
    return s;
  };

  for (const [name, s] of Object.entries(doc.components?.schemas ?? {})) doc.components.schemas[name] = schema(s, `#/components/schemas/${name}`);

  // Parameters and bodies carry schemas too.
  const params = (list, where) => (list ?? []).forEach((p, i) => p.schema && (p.schema = schema(p.schema, `${where}/parameters/${i}`)));
  const content = (c, where) => Object.entries(c ?? {}).forEach(([m, v]) => v.schema && (v.schema = schema(v.schema, `${where}/${m}`)));
  for (const [path, item] of Object.entries(doc.paths ?? {})) {
    params(item.parameters, path);
    for (const [method, op] of Object.entries(item)) {
      if (!op || typeof op !== 'object' || Array.isArray(op)) continue;
      params(op.parameters, `${path}/${method}`);
      content(op.requestBody?.content, `${path}/${method}/requestBody`);
      for (const [code, r] of Object.entries(op.responses ?? {})) content(r.content, `${path}/${method}/${code}`);
    }
  }
  for (const r of Object.values(doc.components?.responses ?? {})) content(r.content, '#/components/responses');
  if (problems.length) fail(problems);
  return doc;
}

// A projected member without its `nullable`: a lone `allOf` reference becomes the reference.
function notNullable(s) {
  if (!s || typeof s !== 'object' || s.nullable !== true) return s;
  const rest = { ...s };
  delete rest.nullable;
  const keys = Object.keys(rest).filter((k) => k !== 'description');
  if (keys.length === 1 && Array.isArray(rest.allOf) && rest.allOf.length === 1 && rest.allOf[0].$ref) return { $ref: rest.allOf[0].$ref };
  return rest;
}

/** The names of the models the generator writes a struct for, with whether each refuses unknown fields. */
export function structModels(doc) {
  const out = new Map();
  for (const [name, s] of Object.entries(doc.components?.schemas ?? {})) {
    if (makesStruct(s)) out.set(name, s.additionalProperties === false);
  }
  return out;
}

/** The members marked secret, by the name of the model that has them: `Map<model, Set<member>>`. */
export function secretMembers(doc) {
  const out = new Map();
  const members = (s, into) => {
    for (const [member, schema] of Object.entries(s?.properties ?? {})) if (schema?.[SECRET_MARK] === true) into.add(member);
    for (const part of s?.allOf ?? []) members(part.$ref ? resolvePointer(doc, part.$ref) : part, into);
    return into;
  };
  for (const [name, s] of Object.entries(doc.components?.schemas ?? {})) {
    const found = members(s, new Set());
    if (found.size) out.set(name, found);
  }
  return out;
}

export { schemaRefName };
