// The checks that fail generation, run over each canonical 3.1 document before anything is generated.

import {
  CALLERS,
  ROLES,
  SCHEMA_PREFIX,
  SECRET_MARK,
  operations,
  resolvePointer,
  schemaRefName,
  walk,
  walkSchema,
} from './document.mjs';

const VERSION_SEGMENT = /^v\d+$/;

/** Answers every problem of one document; an empty list passes. */
export function checkDocument(doc, target) {
  const problems = [];
  const at = (m) => problems.push(`${target.spec}: ${m}`);

  if (typeof doc.openapi !== 'string' || !/^3\.1\.\d+$/.test(doc.openapi)) at(`openapi must be 3.1.x, found ${doc.openapi}`);
  if (doc.info?.version !== '1.0.0') at(`info.version must be 1.0.0, found ${doc.info?.version}`);

  checkRouteVersion(doc, target, at);
  checkReferences(doc, at);
  checkPathParameters(doc, at);
  checkCallers(doc, at);
  checkBodies(doc, at);
  checkReachability(doc, at);
  checkDiscriminators(doc, at);
  checkPatterns(doc, at);
  checkUuids(doc, target, at);
  checkCanonical(doc, at);
  checkSecrets(doc, at);
  return problems;
}

function checkRouteVersion(doc, target, at) {
  const version = target.routeVersion;
  if (!VERSION_SEGMENT.test(version)) {
    at(`the route version ${version} does not match ^v\\d+$`);
    return;
  }
  let versioned = 0;
  for (const path of Object.keys(doc.paths ?? {})) {
    if (!path.startsWith('/')) at(`the path ${path} does not start with /`);
    const segments = path.split('/').map((s) => s.split(':')[0]);
    const found = segments.filter((s) => VERSION_SEGMENT.test(s));
    if (found.length === 0) continue;
    if (found.some((s) => s !== version) || found.length > 1) at(`the path ${path} names another route version than ${version}`);
    else versioned += 1;
  }
  if (versioned === 0) at(`no route uses the route version ${version}`);
}

function checkReferences(doc, at) {
  walk(doc, (node, path) => {
    if (Array.isArray(node)) return;
    if (Object.hasOwn(node, '$ref')) {
      const ref = node.$ref;
      if (typeof ref !== 'string' || !ref.startsWith('#/')) at(`${path}: the reference ${ref} is not local`);
      else if (resolvePointer(doc, ref) === undefined) at(`${path}: the reference ${ref} resolves to nothing`);
    }
    if (node.discriminator && typeof node.discriminator === 'object') {
      for (const [key, ref] of Object.entries(node.discriminator.mapping ?? {})) {
        if (typeof ref !== 'string' || !ref.startsWith('#/')) at(`${path}: the mapping ${key} is not local`);
        else if (resolvePointer(doc, ref) === undefined) at(`${path}: the mapping ${key} resolves to nothing`);
      }
    }
  });
}

function checkPathParameters(doc, at) {
  const ids = new Set();
  for (const { path, method, item, op } of operations(doc)) {
    const where = `${method.toUpperCase()} ${path}`;
    if (typeof op.operationId !== 'string' || op.operationId === '') at(`${where}: no operationId`);
    else if (ids.has(op.operationId)) at(`${where}: the operationId ${op.operationId} repeats`);
    else ids.add(op.operationId);

    const named = [...path.matchAll(/\{([^}]*)\}/g)].map((m) => m[1]);
    if (new Set(named).size !== named.length) at(`${where}: a path parameter repeats`);
    const params = [...(item.parameters ?? []), ...(op.parameters ?? [])].map((p) => (p.$ref ? resolvePointer(doc, p.$ref) : p));
    const seen = new Set();
    for (const p of params) {
      if (!p) continue;
      const key = `${p.in}:${p.name}`;
      if (seen.has(key)) at(`${where}: the parameter ${p.name} in ${p.in} repeats`);
      seen.add(key);
    }
    const declared = params.filter((p) => p?.in === 'path');
    const declaredNames = declared.map((p) => p.name);
    for (const n of named) if (!declaredNames.includes(n)) at(`${where}: the path parameter {${n}} is not declared`);
    for (const p of declared) {
      if (!named.includes(p.name)) at(`${where}: the path parameter ${p.name} is not in the path`);
      if (p.required !== true) at(`${where}: the path parameter ${p.name} is not required`);
    }
  }
}

// An operation says who may call it, each a role that a token of its credential schemes stands for; one that takes the
// document's credentials takes its callers too. The tests of each server hold its routes to that.
function checkCallers(doc, at) {
  const names = (value) => (Array.isArray(value) && value.length && value.every((v) => typeof v === 'string') && new Set(value).size === value.length ? value : undefined);
  const roles = new Map();
  for (const [name, scheme] of Object.entries(doc.components?.securitySchemes ?? {})) {
    const held = names(scheme[ROLES]);
    if (!held) at(`the credential scheme ${name} names no roles (${ROLES})`);
    roles.set(name, held ?? []);
  }
  for (const { path, method, op } of operations(doc)) {
    const where = `${method.toUpperCase()} ${path}`;
    const from = op.security ? op : doc;
    const schemes = [...new Set((from.security ?? []).flatMap((s) => Object.keys(s)))];
    if (!schemes.length) at(`${where}: no credential scheme`);
    for (const s of schemes) if (!roles.has(s)) at(`${where}: the credential scheme ${s} is not declared`);
    const callers = names(from[CALLERS]);
    if (!callers) {
      at(`${where}: names no callers (${CALLERS})`);
      continue;
    }
    const held = schemes.map((s) => [s, roles.get(s) ?? []]);
    for (const c of callers) if (!held.some(([, r]) => r.includes(c))) at(`${where}: no token of its credential schemes stands for the caller ${c}`);
    for (const [s, r] of held) if (r.length && !r.some((role) => callers.includes(role))) at(`${where}: no caller holds a token of ${s}`);
  }
}

// Every body is a named model, so each generated type has one schema and one name.
function checkBodies(doc, at) {
  for (const { path, method, op } of operations(doc)) {
    const where = `${method.toUpperCase()} ${path}`;
    const bodies = [];
    if (op.requestBody) bodies.push(['request', op.requestBody]);
    for (const [code, r] of Object.entries(op.responses ?? {})) bodies.push([`answer ${code}`, r]);
    for (const [what, b0] of bodies) {
      const b = b0.$ref ? resolvePointer(doc, b0.$ref) : b0;
      for (const [media, content] of Object.entries(b?.content ?? {})) {
        const s = content.schema;
        if (media.endsWith('json') && s && !schemaRefName(s.$ref)) at(`${where}: the ${what} body (${media}) is not a named model`);
      }
    }
  }
}

function collectSchemaRefs(value, into) {
  walk(value, (node) => {
    if (Array.isArray(node)) return;
    const name = schemaRefName(node.$ref);
    if (name) into.push(name);
    if (node.discriminator?.mapping) for (const ref of Object.values(node.discriminator.mapping)) {
      const n = schemaRefName(ref);
      if (n) into.push(n);
    }
  });
}

function checkReachability(doc, at) {
  const schemas = doc.components?.schemas ?? {};
  const pending = [];
  collectSchemaRefs(doc.paths ?? {}, pending);
  // Shared responses, parameters and bodies count where a path names them.
  const seenComponents = new Set();
  walk(doc.paths ?? {}, (node) => {
    if (Array.isArray(node) || typeof node.$ref !== 'string' || node.$ref.startsWith(SCHEMA_PREFIX)) return;
    if (seenComponents.has(node.$ref)) return;
    seenComponents.add(node.$ref);
    collectSchemaRefs(resolvePointer(doc, node.$ref), pending);
  });
  const reached = new Set();
  while (pending.length) {
    const name = pending.pop();
    if (reached.has(name) || !schemas[name]) continue;
    reached.add(name);
    collectSchemaRefs(schemas[name], pending);
  }
  for (const name of Object.keys(schemas)) if (!reached.has(name)) at(`the model ${name} is unreachable from every path`);
}

// A tagged union decodes by trying each member, so each member must pin its tag to its own values.
function checkDiscriminators(doc, at) {
  for (const [name, root] of Object.entries(doc.components?.schemas ?? {})) {
    walkSchema(root, (s, path) => {
      if (!s.discriminator) return;
      const prop = s.discriminator.propertyName;
      const mapping = s.discriminator.mapping ?? {};
      if (!Array.isArray(s.oneOf)) {
        at(`${path}: a discriminator without oneOf`);
        return;
      }
      const byTarget = new Map();
      for (const [key, ref] of Object.entries(mapping)) {
        if (!byTarget.has(ref)) byTarget.set(ref, []);
        byTarget.get(ref).push(key);
      }
      for (const member of s.oneOf) {
        const ref = member.$ref;
        const target = ref ? resolvePointer(doc, ref) : undefined;
        if (!target) {
          at(`${path}: every member of a tagged union must be a named model`);
          continue;
        }
        const keys = byTarget.get(ref) ?? [];
        if (keys.length === 0) at(`${path}: the member ${ref} has no tag in the mapping`);
        const tag = target.properties?.[prop];
        const values = tag?.enum ?? (tag && Object.hasOwn(tag, 'const') ? [tag.const] : undefined);
        if (!target.required?.includes(prop) || !values) {
          at(`${path}: the member ${ref} does not require ${prop} with a closed value`);
          continue;
        }
        const extra = values.filter((v) => !keys.includes(v));
        const missing = keys.filter((v) => !values.includes(v));
        if (extra.length || missing.length) at(`${path}: the member ${ref} takes ${prop} ${values.join(', ')}, the mapping ${keys.join(', ')}`);
      }
    }, `#/components/schemas/${name}`);
  }
}

// Patterns must mean the same in every regular expression engine the contract meets.
function checkPatterns(doc, at) {
  walk(doc, (node, path) => {
    if (Array.isArray(node) || typeof node.pattern !== 'string') return;
    const p = node.pattern;
    if (/\\[dDwWsSbB]/.test(p)) at(`${path}: the pattern ${p} uses a class whose meaning differs between engines; spell it out`);
    if (/\(\?[=!<]|\\[1-9]/.test(p)) at(`${path}: the pattern ${p} uses a lookaround or a back reference`);
    try {
      new RegExp(p, 'u');
    } catch (e) {
      at(`${path}: the pattern ${p} does not compile: ${e.message}`);
    }
  });
}

/** The one spelling of UUID text: 32 lower-case hexadecimal digits, no hyphens. */
export const UUID_PATTERN = '^[0-9a-f]{32}$';

// A UUID is a string of its one spelling, which the schema states, and the target names the Rust type that
// reads and writes only that spelling.
function checkUuids(doc, target, at) {
  let spelled = false;
  walk(doc, (node, path) => {
    if (Array.isArray(node) || node.format !== 'uuid') return;
    spelled = true;
    const types = Array.isArray(node.type) ? node.type : [node.type];
    if (!types.includes('string') || types.some((t) => t !== 'string' && t !== 'null')) at(`${path}: a uuid is a string`);
    if (node.pattern !== UUID_PATTERN) at(`${path}: a uuid states the pattern ${UUID_PATTERN}`);
  });
  if (spelled && !target.uuidType) at('the document spells a uuid, and its target names no uuidType');
}

const SOUNDS_SECRET = /secret|token|passw|passphrase|private_?key|credential|(^|_)ticket$|(^|_)envs?$|^envVars$/i;

// A member that sounds like a secret says whether it is one: what is marked `true` is left out of what its
// model prints of itself.
function checkSecrets(doc, at) {
  for (const [name, root] of Object.entries(doc.components?.schemas ?? {})) {
    walkSchema(root, (s, path) => {
      for (const [member, schema] of Object.entries(s.properties ?? {})) {
        const mark = schema?.[SECRET_MARK];
        if (mark !== undefined && typeof mark !== 'boolean') at(`${path}: ${SECRET_MARK} of ${member} is true or false`);
        if (mark === undefined && SOUNDS_SECRET.test(member)) at(`${path}: ${member} sounds like a secret; state ${SECRET_MARK}: true or false`);
      }
    }, `#/components/schemas/${name}`);
  }
}

const isNull = (s) => s && typeof s === 'object' && s.type === 'null' && Object.keys(s).length === 1;

// Whether a schema takes `null`, through a reference too.
function takesNull(doc, s, seen = new Set()) {
  if (!s || typeof s !== 'object') return false;
  if (Array.isArray(s.type) && s.type.includes('null')) return true;
  if (Array.isArray(s.oneOf) && s.oneOf.some(isNull)) return true;
  if (Array.isArray(s.anyOf) && s.anyOf.some(isNull)) return true;
  const name = schemaRefName(s.$ref);
  if (name && !seen.has(name)) {
    seen.add(name);
    return takesNull(doc, doc.components?.schemas?.[name], seen);
  }
  return false;
}

/**
 * A model marked `x-canonical-json: true` travels as canonical JSON, which leaves out every null member. So no
 * object it reaches requires a member that takes `null`: such a member is optional, and absent means `null`.
 */
function checkCanonical(doc, at) {
  const schemas = doc.components?.schemas ?? {};
  const pending = Object.keys(schemas).filter((n) => schemas[n]['x-canonical-json'] === true);
  const reached = new Set();
  while (pending.length) {
    const name = pending.pop();
    if (reached.has(name) || !schemas[name]) continue;
    reached.add(name);
    const refs = [];
    collectSchemaRefs(schemas[name], refs);
    pending.push(...refs);
  }
  for (const name of [...reached].sort()) {
    walkSchema(schemas[name], (s, path) => {
      for (const member of s.required ?? []) {
        if (takesNull(doc, s.properties?.[member])) at(`${path}: ${member} takes null, so a canonical body may leave it out; make it optional`);
      }
    }, `#/components/schemas/${name}`);
  }
}

/**
 * The internal error code enumeration names its internal-only subset: the codes whose text is not a public
 * code. None of them may appear as a value or a key anywhere in the public document.
 */
export function checkInternalCodes(publicDoc, publicTarget, internalDoc, internalTarget) {
  const problems = [];
  const publicCodes = resolvePointer(publicDoc, SCHEMA_PREFIX + publicTarget.errorCodes)?.enum;
  const internal = resolvePointer(internalDoc, SCHEMA_PREFIX + internalTarget.errorCodes);
  if (!Array.isArray(publicCodes) || publicCodes.length === 0) {
    problems.push(`${publicTarget.spec}: the public error code enumeration ${publicTarget.errorCodes} is missing or empty`);
    return problems;
  }
  if (!Array.isArray(internal?.enum)) {
    problems.push(`${internalTarget.spec}: the internal error code enumeration ${internalTarget.errorCodes} is missing`);
    return problems;
  }
  const computed = internal.enum.filter((c) => !publicCodes.includes(c));
  const named = internal['x-internal-only'];
  if (!Array.isArray(named) || named.length === 0) {
    problems.push(`${internalTarget.spec}: ${internalTarget.errorCodes} names no internal-only subset (x-internal-only)`);
    return problems;
  }
  const a = [...named].sort().join(',');
  const b = [...computed].sort().join(',');
  if (a !== b) {
    problems.push(`${internalTarget.spec}: x-internal-only must be exactly the codes that are not public codes: ${computed.join(', ')}`);
  }
  const subset = new Set([...named, ...computed]);
  walk(publicDoc, (node, path) => {
    const entries = Array.isArray(node) ? node.map((v, i) => [String(i), v, false]) : Object.entries(node).map(([k, v]) => [k, v, true]);
    for (const [k, v, isKey] of entries) {
      if (isKey && subset.has(k)) problems.push(`${publicTarget.spec}: ${path}: the internal code ${k} appears as a key`);
      if (typeof v === 'string' && subset.has(v)) problems.push(`${publicTarget.spec}: ${path}.${k}: the internal code ${v} appears as a value`);
    }
  });
  return problems;
}
