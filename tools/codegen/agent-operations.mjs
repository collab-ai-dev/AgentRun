#!/usr/bin/env node
// Code generation of the guest wire's control frames and operation payloads: `write` regenerates the wire crate's
// checked-in models from the agent operations JSON Schema; `check` regenerates them into a scratch directory and
// compares byte for byte, writing nothing under source control.
//
// Why a generator of its own: the schema is JSON Schema 2020-12, not an OpenAPI document, and every one of its unions is
// tagged by a property each member pins (`op`; `operation` with its `payload`; `kind` under a discriminator). This
// generator maps each union to serde's tagged enum, so a frame decodes with one dispatch on its tag rather than a trial
// of every member, and its Rust names are the schema's own (`HostFrame::Hello(Hello)`, `AgentRequest::Probe`). The
// boundary validation is the OpenAPI pipeline's own emitter (`lib/validator.mjs`) over the same definitions, so every
// pattern, length, bound, count and closed value is checked the same way as in every other generated crate. It runs on
// Node and the pinned toolchain's rustfmt alone: no download and no JVM.
//
// Steps: read the schema strictly, check it, plan one Rust type per definition and per inline union member, emit the
// models, emit the validation, format, and write the generated-file manifest.

import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

import { GenerationError, fail, readStrictYaml, walk } from './lib/document.mjs';
import { MANIFEST, listFiles, manifestText } from './lib/manifest.mjs';
import { header, rustfmt } from './lib/postpass.mjs';
import { emitValidator } from './lib/validator.mjs';

const REPO = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..');
const CONFIG_FILE = 'tools/codegen/agent-operations.config.json';
const DIALECT = 'https://json-schema.org/draft/2020-12/schema';
const DEFS = '#/$defs/';
const COMPONENTS = '#/components/schemas/';
const MODELS = 'models.rs';
const VALIDATE = 'validate.rs';
// 2^64 - 1 has no exact double: a parser reads it as 2^64. It is the bound of an unsigned 64-bit integer, which the
// model's type carries and a JSON number past it never decodes as an integer.
const U64_MAX_AS_READ = 2 ** 64;
const U32_MAX = 4294967295;
const I32_MIN = -2147483648;
const I32_MAX = 2147483647;

const RUST_KEYWORDS = new Set([
  'as', 'async', 'await', 'break', 'const', 'continue', 'dyn', 'else', 'enum', 'extern', 'false', 'fn', 'for', 'gen',
  'if', 'impl', 'in', 'let', 'loop', 'match', 'mod', 'move', 'mut', 'pub', 'ref', 'return', 'static', 'struct', 'trait',
  'true', 'try', 'type', 'unsafe', 'use', 'where', 'while', 'abstract', 'become', 'box', 'do', 'final', 'macro',
  'override', 'priv', 'typeof', 'unsized', 'virtual', 'yield',
]);
const UNRAW = new Set(['crate', 'self', 'super', 'Self']);

const pascal = (s) => s.split(/[^A-Za-z0-9]+/).filter(Boolean).map((w) => w[0].toUpperCase() + w.slice(1)).join('');
const lastWord = (name) => name.match(/[A-Z][a-z0-9]*$/)?.[0] ?? name;
const quote = (s) => JSON.stringify(s);
const refName = (ref) => (typeof ref === 'string' && ref.startsWith(DEFS) ? ref.slice(DEFS.length) : undefined);
const byteOrder = (a, b) => (a < b ? -1 : a > b ? 1 : 0);

function readJson(rel) {
  return JSON.parse(fs.readFileSync(path.join(REPO, rel), 'utf8'));
}

/** Reads the schema: JSON, with every key unique (the strict reader refuses a repeated key JSON.parse would take). */
function readSchema(rel) {
  const file = path.join(REPO, rel);
  readStrictYaml(file, rel);
  return JSON.parse(fs.readFileSync(file, 'utf8'));
}

/** The one value a closed schema allows (`const`, or an enumeration of one), or `undefined`. */
function closedValue(s) {
  if (!s || typeof s !== 'object') return undefined;
  if (Object.hasOwn(s, 'const')) return s.const;
  if (Array.isArray(s.enum) && s.enum.length === 1) return s.enum[0];
  return undefined;
}

const isNullSchema = (s) => s && typeof s === 'object' && s.type === 'null' && Object.keys(s).length === 1;

/** The non-null member of `oneOf: [X, {type: null}]`, or `undefined`. */
function nullableInner(s) {
  if (!Array.isArray(s?.oneOf) || s.oneOf.length !== 2) return undefined;
  const nulls = s.oneOf.filter(isNullSchema);
  return nulls.length === 1 ? s.oneOf.find((m) => !isNullSchema(m)) : undefined;
}

function canonical(value) {
  if (Array.isArray(value)) return `[${value.map(canonical).join(',')}]`;
  if (value && typeof value === 'object') {
    return `{${Object.keys(value).sort(byteOrder).map((k) => `${quote(k)}:${canonical(value[k])}`).join(',')}}`;
  }
  return JSON.stringify(value);
}

/** An object schema without the property `tag`: what a member of a union tagged by `tag` holds besides its tag. */
function withoutTag(s, tag) {
  const properties = { ...(s.properties ?? {}) };
  delete properties[tag];
  return {
    properties,
    required: (s.required ?? []).filter((r) => r !== tag),
    additionalProperties: s.additionalProperties,
  };
}

const sameShape = (a, b) =>
  canonical({ p: a.properties, r: [...a.required].sort(byteOrder), x: a.additionalProperties ?? true })
  === canonical({ p: b.properties, r: [...b.required].sort(byteOrder), x: b.additionalProperties ?? true });

// ---------------------------------------------------------------------------------------------------------- checks

/** Every problem of the schema that fails generation before anything is planned. */
function checkSchema(schema, label) {
  const problems = [];
  const at = (m) => problems.push(`${label}: ${m}`);
  if (schema.$schema !== DIALECT) at(`$schema must be ${DIALECT}`);
  const defs = schema.$defs;
  if (!defs || typeof defs !== 'object' || Object.keys(defs).length === 0) {
    at('the schema has no $defs');
    return problems;
  }
  walk(defs, (node, where) => {
    if (Array.isArray(node)) return;
    if (Object.hasOwn(node, '$ref')) {
      const name = refName(node.$ref);
      if (!name || !Object.hasOwn(defs, name)) at(`${where}: the reference ${node.$ref} names no definition`);
    }
    if (node.discriminator && typeof node.discriminator === 'object') {
      for (const [key, ref] of Object.entries(node.discriminator.mapping ?? {})) {
        const name = typeof ref === 'string' && ref.startsWith(COMPONENTS) ? ref.slice(COMPONENTS.length) : undefined;
        if (!name || !Object.hasOwn(defs, name)) at(`${where}: the discriminator's mapping ${key} names no definition`);
      }
    }
    for (const key of ['minimum', 'maximum', 'exclusiveMinimum', 'exclusiveMaximum']) {
      const b = node[key];
      if (typeof b !== 'number') continue;
      if (!Number.isSafeInteger(b) && !(key === 'maximum' && b === U64_MAX_AS_READ)) {
        at(`${where}: ${key} ${b} is not an exact integer`);
      }
    }
    // Patterns must mean the same in every regular expression engine the contract meets.
    if (typeof node.pattern === 'string') {
      const p = node.pattern;
      if (/\\[dDwWsSbB]/.test(p)) at(`${where}: the pattern ${p} uses a class whose meaning differs between engines`);
      if (/\(\?[=!<]|\\[1-9]/.test(p)) at(`${where}: the pattern ${p} uses a lookaround or a back reference`);
      try {
        new RegExp(p, 'u');
      } catch (e) {
        at(`${where}: the pattern ${p} does not compile: ${e.message}`);
      }
    }
  }, '$defs');
  return problems;
}

/**
 * The definitions as an OpenAPI components document for the shared validation emitter: every reference rewritten to
 * `#/components/schemas/`, and a maximum of 2^64 - 1 dropped (the integer type's own bound; a JSON number past it
 * never decodes as an integer, which the check refuses on its own).
 */
function asComponents(schema) {
  const doc = { components: { schemas: structuredClone(schema.$defs) } };
  walk(doc, (node) => {
    if (Array.isArray(node)) return;
    if (typeof node.$ref === 'string' && node.$ref.startsWith(DEFS)) node.$ref = COMPONENTS + node.$ref.slice(DEFS.length);
    if (node.maximum === U64_MAX_AS_READ) delete node.maximum;
  });
  return doc;
}

// ---------------------------------------------------------------------------------------------------------- planning

class Planner {
  constructor(schema, config, label) {
    this.defs = schema.$defs;
    this.config = config;
    this.label = label;
    this.problems = [];
    /** Rust type name -> plan: {kind: 'struct'|'enum'|'union'|'alias', ...}. */
    this.types = new Map();
    /** Definition name -> the tag property its tagged unions carry for it. */
    this.memberTags = new Map();
    this.helpers = new Set();
    this.copyMemo = new Map();
  }

  problem(m) {
    this.problems.push(`${this.label}: ${m}`);
  }

  plan() {
    const names = Object.keys(this.defs).sort(byteOrder);
    // Unions first: a member of a discriminated union leaves its tag to the union.
    for (const name of names) {
      const s = this.defs[name];
      if (Array.isArray(s.oneOf) && !nullableInner(s) && s.discriminator) this.claimMembers(name, s);
    }
    for (const name of names) {
      if (Object.hasOwn(this.config.types ?? {}, name)) continue;
      this.planDefinition(name, this.defs[name]);
    }
    return this;
  }

  claimMembers(name, s) {
    const tag = s.discriminator.propertyName;
    for (const m of s.oneOf) {
      const target = refName(m.$ref);
      if (!target) {
        this.problem(`${name}: every member of a discriminated union must be a definition`);
        continue;
      }
      const held = this.memberTags.get(target);
      if (held !== undefined && held !== tag) this.problem(`${target} is a member of unions tagged by ${held} and by ${tag}`);
      this.memberTags.set(target, tag);
    }
  }

  add(name, plan) {
    if (UNRAW.has(name) || RUST_KEYWORDS.has(name) || !/^[A-Z][A-Za-z0-9]*$/.test(name)) {
      this.problem(`${plan.where}: ${name} is not a Rust type name`);
    }
    const held = this.types.get(name);
    if (held) {
      if (held.kind === 'struct' && plan.kind === 'struct' && sameShape(held.shape, plan.shape)) return;
      this.problem(`${plan.where}: the type ${name} is already ${held.where}`);
      return;
    }
    this.types.set(name, plan);
  }

  planDefinition(name, s) {
    const where = `$defs/${name}`;
    const doc = s.description;
    if (nullableInner(s)) {
      this.problem(`${where}: a nullable definition has no model; make the field that holds it nullable`);
    } else if (Array.isArray(s.oneOf)) {
      this.planUnion(name, s, where);
    } else if (Array.isArray(s.enum)) {
      this.planEnum(name, s.enum, doc, where);
    } else if (s.type === 'object' && s.properties) {
      const tag = this.memberTags.get(name);
      const shape = tag ? withoutTag(s, tag) : withoutTag(s, undefined);
      if (tag && closedValue(s.properties[tag]) === undefined) this.problem(`${where}: its tag ${tag} is not a closed value`);
      this.add(name, { kind: 'struct', where, doc, shape, owner: name, schemaName: name });
    } else {
      const type = this.typeOf(s, name, '', where);
      this.add(name, { kind: 'alias', where, doc, type, schemaName: name });
    }
  }

  planEnum(name, values, doc, where, schemaName = name) {
    if (!values.every((v) => typeof v === 'string')) {
      this.problem(`${where}: only an enumeration of strings has a model`);
      return;
    }
    const variants = values.map((v) => ({ value: v, name: pascal(v) }));
    this.checkVariants(variants, where);
    this.add(name, { kind: 'enum', where, doc, variants, schemaName });
  }

  checkVariants(variants, where) {
    const seen = new Set();
    for (const v of variants) {
      if (!/^[A-Z][A-Za-z0-9]*$/.test(v.name) || UNRAW.has(v.name)) this.problem(`${where}: ${quote(v.value)} makes no Rust variant name`);
      if (seen.has(v.name)) this.problem(`${where}: two values make the variant ${v.name}`);
      seen.add(v.name);
    }
  }

  planUnion(name, s, where) {
    const members = s.oneOf;
    if (s.discriminator) {
      const tag = s.discriminator.propertyName;
      const mapping = s.discriminator.mapping ?? {};
      const variants = [];
      for (const [i, m] of members.entries()) {
        const target = refName(m.$ref);
        const def = target && this.defs[target];
        const value = closedValue(def?.properties?.[tag]);
        if (!def || typeof value !== 'string' || !def.required?.includes(tag)) {
          this.problem(`${where}/oneOf/${i}: the member does not require ${tag} with one closed value`);
          continue;
        }
        if (mapping[value] !== COMPONENTS + target) this.problem(`${where}: the mapping of ${value} is not ${target}`);
        variants.push({ value, name: pascal(value), payload: this.named(target), doc: def.description });
      }
      this.checkVariants(variants, where);
      this.add(name, { kind: 'union', style: 'internal', tag, where, doc: s.description, variants, schemaName: name });
      return;
    }

    if (!members.every((m) => m && typeof m === 'object' && m.type === 'object' && m.properties && !m.$ref)) {
      this.problem(`${where}: a union without a discriminator must have inline object members`);
      return;
    }
    const tags = Object.keys(members[0].properties).filter((p) =>
      members.every((m) => typeof closedValue(m.properties[p]) === 'string' && m.required?.includes(p)));
    if (tags.length !== 1) {
      this.problem(`${where}: the members must pin exactly one tag property, found ${tags.length}`);
      return;
    }
    const tag = tags[0];
    const others = members.map((m) => Object.keys(m.properties).filter((p) => p !== tag));
    const contents = new Set(others.flat());
    const content = [...contents][0];
    const adjacent = contents.size === 1
      && others.every((o) => o.length <= 1)
      && members.every((m) => !Object.hasOwn(m.properties, content) || m.required?.includes(content));

    const variants = [];
    for (const [i, m] of members.entries()) {
      const value = closedValue(m.properties[tag]);
      const at = `${where}/oneOf/${i}`;
      // `true` says that it takes a field of a later minor: only a member whose sender cannot know yet
      // what the other end reads says so.
      if (m.additionalProperties !== false && (adjacent || m.additionalProperties !== true)) {
        this.problem(`${at}: a member must refuse unknown fields`);
      }
      if (adjacent) {
        const payload = Object.hasOwn(m.properties, content)
          ? this.typeOf(m.properties[content], `${name}${pascal(value)}`, content, `${at}/properties/${content}`)
          : undefined;
        variants.push({ value, name: pascal(value), payload, doc: m.description });
      } else {
        const shape = withoutTag(m, tag);
        const structName = this.config.names?.[`${name}/${value}`] ?? `${pascal(value)}${lastWord(name)}`;
        if (Object.hasOwn(this.defs, structName)) {
          const def = this.defs[structName];
          if (!(def.type === 'object' && def.properties && sameShape(withoutTag(def, undefined), shape))) {
            this.problem(`${at}: the member is named ${structName}, a definition of another shape`);
          }
        } else {
          this.add(structName, {
            kind: 'struct',
            where: at,
            doc: m.description ?? `The \`${value}\` member of [\`${name}\`].`,
            shape,
            owner: `${name}/${value}`,
          });
        }
        variants.push({ value, name: pascal(value), payload: { rust: structName, named: structName }, doc: m.description });
      }
    }
    this.checkVariants(variants, where);
    this.add(name, {
      kind: 'union',
      style: adjacent ? 'adjacent' : 'internal',
      tag,
      content: adjacent ? content : undefined,
      where,
      doc: s.description,
      variants,
      schemaName: name,
    });
  }

  /** The Rust type of a definition. */
  named(name) {
    const mapped = this.config.types?.[name];
    if (mapped) return { rust: mapped.rust, copy: mapped.copy === true };
    return { rust: name, named: name };
  }

  /** The Rust type of a field's schema: `{rust, nullable?, copy?, named?}`. */
  typeOf(s, owner, field, where) {
    if (!s || typeof s !== 'object') {
      this.problem(`${where}: not a schema`);
      return { rust: '()' };
    }
    const mapped = this.config.fieldTypes?.[`${owner}/${field}`];
    if (mapped) return { rust: mapped.rust, copy: mapped.copy === true };
    if (s.$ref) return this.named(refName(s.$ref));
    const inner = nullableInner(s);
    if (inner) {
      const t = this.typeOf(inner, owner, field, `${where}/oneOf`);
      return { ...t, nullable: true };
    }
    if (Array.isArray(s.oneOf) || Array.isArray(s.anyOf) || Array.isArray(s.allOf)) {
      this.problem(`${where}: an inline union has no model; name it as a definition`);
      return { rust: '()' };
    }
    const typeName = (suffix) => `${owner.split('/').map(pascal).join('')}${pascal(suffix)}`;
    if (Array.isArray(s.enum) || Object.hasOwn(s, 'const')) {
      const values = s.enum ?? [s.const];
      if (values.length < 2) {
        this.problem(`${where}: a closed value outside a union's tag has no model`);
        return { rust: '()' };
      }
      const name = typeName(field);
      this.planEnum(name, values, s.description, where, undefined);
      return { rust: name, named: name };
    }
    switch (s.type) {
      case 'boolean':
        return { rust: 'bool', copy: true };
      case 'string':
        return { rust: 'String' };
      case 'integer':
        return { rust: this.integer(s, where), copy: true };
      case 'array': {
        if (!s.items || Array.isArray(s.items)) {
          this.problem(`${where}: an array needs one schema of items`);
          return { rust: '()' };
        }
        const item = this.typeOf(s.items, owner, `${field}_item`, `${where}/items`);
        if (item.nullable) this.problem(`${where}: a nullable item has no model`);
        return { rust: `Vec<${item.rust}>` };
      }
      case 'object': {
        if (s.properties) {
          const name = typeName(field);
          this.add(name, { kind: 'struct', where, doc: s.description, shape: withoutTag(s, undefined), owner: name, schemaName: undefined });
          return { rust: name, named: name };
        }
        const values = s.additionalProperties;
        if (!values || typeof values !== 'object') {
          this.problem(`${where}: an object needs properties or a schema of its values`);
          return { rust: '()' };
        }
        const value = this.typeOf(values, owner, `${field}_value`, `${where}/additionalProperties`);
        return { rust: `BTreeMap<String, ${value.rust}>` };
      }
      default:
        this.problem(`${where}: the type ${JSON.stringify(s.type)} has no model`);
        return { rust: '()' };
    }
  }

  /**
   * The narrowest of u32, u64, i32 and i64 that holds every value of the schema's bounds, the way the OpenAPI models
   * fit theirs; `format` bounds what the schema leaves open.
   */
  integer(s, where) {
    let lo = typeof s.minimum === 'number' ? s.minimum : typeof s.exclusiveMinimum === 'number' ? s.exclusiveMinimum + 1 : undefined;
    let hi = typeof s.maximum === 'number' ? s.maximum : typeof s.exclusiveMaximum === 'number' ? s.exclusiveMaximum - 1 : undefined;
    if (s.format === 'int32') {
      lo ??= I32_MIN;
      hi ??= I32_MAX;
    } else if (s.format === 'int64') {
      hi ??= Number.MAX_SAFE_INTEGER * 2; // past u32: an int64 that is not negative needs 64 bits
    } else if (s.format !== undefined) {
      this.problem(`${where}: the integer format ${s.format} is unknown`);
    }
    if (lo !== undefined && lo >= 0) return hi !== undefined && hi <= U32_MAX ? 'u32' : 'u64';
    return lo !== undefined && hi !== undefined && lo >= I32_MIN && hi <= I32_MAX ? 'i32' : 'i64';
  }

  /** Whether a planned type is `Copy`. */
  isCopy(t) {
    if (t.copy !== undefined && !t.named) return t.copy;
    if (!t.named) return false;
    const name = t.named;
    if (this.copyMemo.has(name)) return this.copyMemo.get(name);
    this.copyMemo.set(name, false); // a cycle is not Copy
    const plan = this.types.get(name);
    let copy = false;
    if (!plan) copy = false;
    else if (plan.kind === 'enum') copy = true;
    else if (plan.kind === 'alias') copy = this.isCopy(plan.type);
    else if (plan.kind === 'struct') copy = this.fields(plan).every((f) => this.isCopy(f.type));
    else if (plan.kind === 'union') copy = plan.variants.every((v) => !v.payload || this.isCopy(v.payload));
    this.copyMemo.set(name, copy);
    return copy;
  }

  /** A struct's fields with their Rust types, in the schema's order. */
  fields(plan) {
    if (plan.fieldList) return plan.fieldList;
    const { properties, required } = plan.shape;
    plan.fieldList = Object.entries(properties).map(([field, s]) => {
      const where = `${plan.where}/properties/${field}`;
      const type = this.typeOf(s, plan.owner, field, where);
      const isRequired = required.includes(field);
      if (!isRequired && type.nullable) this.problem(`${where}: an optional nullable field has no model`);
      if (UNRAW.has(field) || !/^[a-z_][a-z0-9_]*$/.test(field)) this.problem(`${where}: ${field} is not a Rust field name`);
      return { field, type, required: isRequired, doc: s.description };
    });
    for (const r of required) if (!Object.hasOwn(properties, r)) this.problem(`${plan.where}: the required field ${r} is not a property`);
    return plan.fieldList;
  }
}

// ---------------------------------------------------------------------------------------------------------- emitting

function docLines(text, indent = '') {
  if (!text) return [];
  return String(text).trim().split('\n').map((l) => `${indent}///${l.trim() ? ` ${l.trimEnd()}` : ''}`);
}

const fieldName = (f) => (RUST_KEYWORDS.has(f) ? `r#${f}` : f);

function emitStruct(planner, name, plan) {
  const fields = planner.fields(plan);
  const derives = ['Clone'];
  if (planner.isCopy({ named: name })) derives.push('Copy');
  derives.push('Debug');
  if (fields.every((f) => !f.required)) derives.push('Default');
  derives.push('PartialEq', 'Eq', 'Serialize', 'Deserialize');
  const out = [...docLines(plan.doc), `#[derive(${derives.join(', ')})]`];
  if (plan.shape.additionalProperties === false) out.push('#[serde(deny_unknown_fields)]');
  if (fields.length === 0) {
    out.push(`pub struct ${name} {}`);
    return out;
  }
  out.push(`pub struct ${name} {`);
  for (const f of fields) {
    out.push(...docLines(f.doc, '    '));
    let rust = f.type.rust;
    if (f.type.nullable || !f.required) rust = `Option<${rust}>`;
    if (!f.required) {
      planner.helpers.add('present');
      out.push('    #[serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none")]');
    } else if (f.type.nullable) {
      planner.helpers.add('nullable');
      out.push('    #[serde(deserialize_with = "nullable")]');
    }
    out.push(`    pub ${fieldName(f.field)}: ${rust},`);
  }
  out.push('}');
  return out;
}

function emitEnum(name, plan) {
  const out = [
    ...docLines(plan.doc),
    '#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]',
    `pub enum ${name} {`,
  ];
  for (const v of plan.variants) out.push(`    #[serde(rename = ${quote(v.value)})]`, `    ${v.name},`);
  out.push('}', '', `impl ${name} {`);
  out.push(
    '    /// Every value, in the schema\'s order.',
    `    pub const ALL: [${name}; ${plan.variants.length}] = [${plan.variants.map((v) => `${name}::${v.name}`).join(', ')}];`,
    '',
    '    /// The value\'s text on the wire.',
    '    pub const fn as_str(self) -> &\'static str {',
    '        match self {',
  );
  for (const v of plan.variants) out.push(`            ${name}::${v.name} => ${quote(v.value)},`);
  out.push('        }', '    }', '}', '');
  out.push(
    `impl std::fmt::Display for ${name} {`,
    '    fn fmt(&self, f: &mut std::fmt::Formatter<\'_>) -> std::fmt::Result {',
    '        f.write_str(self.as_str())',
    '    }',
    '}',
  );
  return out;
}

function emitUnion(planner, name, plan) {
  const copy = planner.isCopy({ named: name });
  const out = [
    ...docLines(plan.doc),
    `#[derive(Clone${copy ? ', Copy' : ''}, Debug, PartialEq, Eq, Serialize, Deserialize)]`,
  ];
  if (plan.style === 'adjacent') out.push(`#[serde(tag = ${quote(plan.tag)}, content = ${quote(plan.content)}, deny_unknown_fields)]`);
  else out.push(`#[serde(tag = ${quote(plan.tag)})]`);
  out.push(`pub enum ${name} {`);
  for (const v of plan.variants) {
    out.push(...docLines(v.doc, '    '), `    #[serde(rename = ${quote(v.value)})]`);
    out.push(v.payload ? `    ${v.name}(${v.payload.rust}),` : `    ${v.name},`);
  }
  out.push('}', '');
  const tagConst = `${plan.tag.toUpperCase()}S`;
  const tagFn = fieldName(plan.tag);
  out.push(
    `impl ${name} {`,
    `    /// Every value of \`${plan.tag}\`, in the schema's order.`,
    `    pub const ${tagConst}: [&'static str; ${plan.variants.length}] = [${plan.variants.map((v) => quote(v.value)).join(', ')}];`,
    '',
    `    /// The value of \`${plan.tag}\` this ${name} carries.`,
    `    pub const fn ${tagFn}(&self) -> &'static str {`,
    '        match self {',
  );
  for (const v of plan.variants) out.push(`            ${name}::${v.name}${v.payload ? '(_)' : ''} => ${quote(v.value)},`);
  out.push('        }', '    }', '}');
  return out;
}

const HELPERS = {
  present: [
    '/// An optional field that, when present, holds a value: `null` is refused like any other value of the wrong type.',
    'fn present<\'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>',
    'where',
    '    D: Deserializer<\'de>,',
    '    T: Deserialize<\'de>,',
    '{',
    '    T::deserialize(deserializer).map(Some)',
    '}',
  ],
  nullable: [
    '/// A required field whose value may be `null`: absent is refused.',
    'fn nullable<\'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>',
    'where',
    '    D: Deserializer<\'de>,',
    '    T: Deserialize<\'de>,',
    '{',
    '    Option::<T>::deserialize(deserializer)',
    '}',
  ],
};

function emitModels(planner, specLabel) {
  const body = [];
  const names = [...planner.types.keys()].sort(byteOrder);
  for (const name of names) {
    const plan = planner.types.get(name);
    if (plan.kind === 'struct') body.push(...emitStruct(planner, name, plan), '');
    else if (plan.kind === 'enum') body.push(...emitEnum(name, plan), '');
    else if (plan.kind === 'union') body.push(...emitUnion(planner, name, plan), '');
    else body.push(...docLines(plan.doc), `pub type ${name} = ${plan.type.rust};`, '');
  }
  const usesMap = body.some((l) => l.includes('BTreeMap<'));
  const helpers = [...planner.helpers].sort(byteOrder);
  const out = [
    header(specLabel).trimEnd(),
    '',
    '//! The guest wire\'s control frames and operation payloads: one type per definition of the operation schema, and one',
    '//! per inline member of a tagged union. Every object but the greeting refuses an unknown field and every optional field refuses',
    '//! `null`; the validation module checks the patterns, lengths, bounds and counts the types do not carry.',
    '',
    '#![forbid(unsafe_code)]',
    '// A union holds its members unboxed: a frame is decoded once and moved, never copied by size.',
    '#![allow(clippy::large_enum_variant)]',
    '',
  ];
  if (usesMap) out.push('use std::collections::BTreeMap;', '');
  out.push(`use serde::{${helpers.length ? 'Deserialize, Deserializer, Serialize' : 'Deserialize, Serialize'}};`, '');
  out.push(...body);
  for (const h of helpers) out.push(...HELPERS[h], '');
  return `${out.join('\n').trimEnd()}\n`;
}

/** The validation module: the shared emitter's, reading the models of this module's parent. */
function emitValidation(schema, planner, specLabel) {
  const models = [...planner.types.entries()].filter(([name, p]) => p.schemaName === name && p.kind !== 'alias').map(([name]) => name);
  const text = emitValidator({ doc: asComponents(schema), models, specLabel });
  const from = 'use crate::models;\n';
  if (text.split(from).length !== 2) fail(`the validation emitter no longer writes ${from.trim()} once`);
  return text.replace(from, 'use super::models;\n');
}

// ---------------------------------------------------------------------------------------------------------- driver

/** Generates the crate's generated directory into `outDir`: the models, the validation and the manifest. */
function generate(config, outDir) {
  const schema = readSchema(config.schema);
  const problems = checkSchema(schema, config.schema);
  if (problems.length) fail(problems);
  const planner = new Planner(schema, config, config.schema).plan();
  const models = emitModels(planner, config.schema);
  if (planner.problems.length) fail(planner.problems);
  const validation = emitValidation(schema, planner, config.schema);

  fs.mkdirSync(outDir, { recursive: true });
  fs.writeFileSync(path.join(outDir, MODELS), models);
  fs.writeFileSync(path.join(outDir, VALIDATE), validation);
  rustfmt(REPO, [path.join(outDir, MODELS), path.join(outDir, VALIDATE)]);
  const generated = [MODELS, VALIDATE].map((f) => [f, fs.readFileSync(path.join(outDir, f))]);
  const crateGenerated = path.join(config.crate, config.generated);
  const text = manifestText({ repo: REPO, crate: crateGenerated, inputs: [...config.inputs, config.schema], generated });
  fs.writeFileSync(path.join(outDir, MANIFEST), text);
}

function checkInputs(config) {
  const problems = [];
  for (const own of [CONFIG_FILE, 'tools/codegen/agent-operations.mjs']) {
    if (!config.inputs.includes(own)) problems.push(`${CONFIG_FILE}: ${own} is not a listed input`);
  }
  for (const f of [...config.inputs, config.schema]) if (!fs.existsSync(path.join(REPO, f))) problems.push(`${CONFIG_FILE}: the input ${f} does not exist`);
  if (new Set(config.inputs).size !== config.inputs.length) problems.push(`${CONFIG_FILE}: an input is listed twice`);
  if (problems.length) fail(problems);
}

function main(mode) {
  if (mode !== 'write' && mode !== 'check') fail('usage: agent-operations.mjs write|check');
  const config = readJson(CONFIG_FILE);
  checkInputs(config);
  const target = path.join(REPO, config.crate, config.generated);
  const scratch = path.join(REPO, 'target', 'codegen', `agent-operations-${process.pid}-${crypto.randomBytes(4).toString('hex')}`);
  try {
    const out = path.join(scratch, 'out');
    generate(config, out);
    const label = path.join(config.crate, config.generated);
    if (mode === 'write') {
      fs.rmSync(target, { recursive: true, force: true });
      fs.mkdirSync(path.dirname(target), { recursive: true });
      fs.cpSync(out, target, { recursive: true });
      console.error(`agent-operations: wrote ${label}`);
      return;
    }
    const want = listFiles(out);
    const have = listFiles(target);
    const problems = [];
    for (const f of want) {
      if (!have.includes(f)) problems.push(`${label}/${f} is missing`);
      else if (!fs.readFileSync(path.join(out, f)).equals(fs.readFileSync(path.join(target, f)))) problems.push(`${label}/${f} differs`);
    }
    for (const f of have) if (!want.includes(f)) problems.push(`${label}/${f} is not generated`);
    if (problems.length) fail([...problems, 'the checked-in generated code is stale: run code generation (npm run codegen)']);
    console.error(`agent-operations: generated code matches ${config.schema}`);
  } finally {
    fs.rmSync(scratch, { recursive: true, force: true });
  }
}

try {
  main(process.argv[2]);
} catch (e) {
  if (e instanceof GenerationError) console.error(`code generation failed:\n${e.message}`);
  else console.error(e);
  process.exit(1);
}
