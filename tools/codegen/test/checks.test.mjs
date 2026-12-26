// Each check that fails generation, failing on a planted violation; and the 3.1 to 3.0 projection.

import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import test from 'node:test';

import { checkDocument, checkInternalCodes } from '../lib/checks.mjs';
import { GenerationError, readStrictYaml } from '../lib/document.mjs';
import { postPass } from '../lib/postpass.mjs';
import { hoistInlineStructs, projectTo30, secretMembers, structModels } from '../lib/project.mjs';
import { emitValidator } from '../lib/validator.mjs';

const TARGET = { spec: 'doc.yaml', routeVersion: 'v1', errorCodes: 'ErrorCode' };
const INTERNAL = { spec: 'internal.yaml', routeVersion: 'v1', errorCodes: 'InternalErrorCode' };

function base() {
  return {
    openapi: '3.1.0',
    info: { title: 't', version: '1.0.0' },
    paths: {
      '/v1/things/{id}': {
        get: {
          operationId: 'getThing',
          security: [{ bearer: [] }],
          'x-agentrun-callers': ['reader'],
          parameters: [{ name: 'id', in: 'path', required: true, schema: { type: 'string' } }],
          responses: { 200: { description: 'ok', content: { 'application/json': { schema: { $ref: '#/components/schemas/Thing' } } } } },
        },
      },
    },
    components: {
      securitySchemes: { bearer: { type: 'http', scheme: 'bearer', 'x-agentrun-roles': ['reader', 'writer'] } },
      schemas: {
        Thing: { type: 'object', additionalProperties: false, required: ['code'], properties: { code: { $ref: '#/components/schemas/ErrorCode' } } },
        ErrorCode: { type: 'string', enum: ['not_found', 'internal'] },
      },
    },
  };
}

function internalDoc() {
  const d = base();
  d.components.schemas.Thing.properties.code = { $ref: '#/components/schemas/InternalErrorCode' };
  delete d.components.schemas.ErrorCode;
  d.components.schemas.InternalErrorCode = { type: 'string', enum: ['not_found', 'not_here'], 'x-internal-only': ['not_here'] };
  return d;
}

const problems = (doc) => checkDocument(doc, TARGET);
const has = (list, text) => assert.ok(list.some((p) => p.includes(text)), `expected "${text}" in:\n${list.join('\n')}`);

test('a valid document passes', () => {
  assert.deepEqual(problems(base()), []);
});

test('info.version must be 1.0.0', () => {
  const d = base();
  d.info.version = '1.1.0';
  has(problems(d), 'info.version must be 1.0.0');
});

test('every versioned path uses the route version, and one route does', () => {
  const d = base();
  d.paths['/v2/other'] = { get: { operationId: 'other', responses: { 204: { description: 'none' } } } };
  has(problems(d), 'names another route version');
  const none = base();
  none.paths = { '/things': none.paths['/v1/things/{id}'] };
  none.paths['/things'].get.parameters = [];
  has(problems(none), 'no route uses the route version v1');
  has(checkDocument(base(), { ...TARGET, routeVersion: 'version1' }), 'does not match');
});

test('an operation names its callers, of the roles of its credentials', () => {
  const found = (change) => {
    const d = base();
    change(d.paths['/v1/things/{id}'].get, d.components.securitySchemes);
    return problems(d);
  };
  for (const callers of [undefined, [], 'reader', ['reader', 'reader']]) {
    has(found((op) => { op['x-agentrun-callers'] = callers; }), 'names no callers');
  }
  has(found((op) => { op['x-agentrun-callers'] = ['reader', 'stranger']; }), 'stands for the caller stranger');
  has(found((op) => { delete op.security; }), 'no credential scheme');
  has(found((op) => { op.security = [{ other: [] }]; }), 'the credential scheme other is not declared');
  has(found((op, schemes) => { delete schemes.bearer['x-agentrun-roles']; }), 'names no roles');
  // The document speaks for an operation that names no credential.
  const whole = base();
  const { get } = whole.paths['/v1/things/{id}'];
  for (const member of ['security', 'x-agentrun-callers']) {
    whole[member] = get[member];
    delete get[member];
  }
  assert.deepEqual(problems(whole), []);
  // A credential that no caller holds stands there for nobody.
  has(found((op, schemes) => {
    schemes.admin = { type: 'http', scheme: 'bearer', 'x-agentrun-roles': ['admin'] };
    op.security.push({ admin: [] });
  }), 'no caller holds a token of admin');
});

test('a reference must be local and resolve', () => {
  const d = base();
  d.components.schemas.Thing.properties.other = { $ref: 'other.yaml#/components/schemas/X' };
  has(problems(d), 'is not local');
  const e = base();
  e.components.schemas.Thing.properties.other = { $ref: '#/components/schemas/Missing' };
  has(problems(e), 'resolves to nothing');
});

test('path parameters equal the names of the path and are required', () => {
  const d = base();
  d.paths['/v1/things/{id}'].get.parameters[0].required = false;
  has(problems(d), 'is not required');
  const e = base();
  e.paths['/v1/things/{id}'].get.parameters[0].name = 'thing_id';
  has(problems(e), 'the path parameter {id} is not declared');
  has(problems(e), 'the path parameter thing_id is not in the path');
});

test('no model is unreachable from a path', () => {
  const d = base();
  d.components.schemas.Orphan = { type: 'string' };
  has(problems(d), 'the model Orphan is unreachable');
});

test('a tagged union member pins its tag', () => {
  const d = base();
  d.components.schemas.Thing.properties.source = { $ref: '#/components/schemas/Source' };
  d.components.schemas.Source = {
    oneOf: [{ $ref: '#/components/schemas/A' }],
    discriminator: { propertyName: 'kind', mapping: { a: '#/components/schemas/A' } },
  };
  d.components.schemas.A = { type: 'object', required: ['kind'], properties: { kind: { type: 'string' } } };
  has(problems(d), 'does not require kind with a closed value');
});

test('a pattern with an engine-dependent class is refused', () => {
  const d = base();
  d.components.schemas.Thing.properties.n = { type: 'string', pattern: '^\\d+$' };
  has(problems(d), 'differs between engines');
});

const scratch = fs.mkdtempSync(path.join(os.tmpdir(), 'codegen-test-'));
test.after(() => fs.rmSync(scratch, { recursive: true, force: true }));
let written = 0;

function writeYaml(text) {
  written += 1;
  const file = path.join(scratch, `doc-${written}.yaml`);
  fs.writeFileSync(file, text);
  return file;
}

test('YAML is read with unique keys, no merge keys, no aliases and no tags', () => {
  for (const [text, want] of [
    ['a: 1\na: 2\n', 'Map keys must be unique'],
    ['a: &x {b: 1}\nc: *x\n', 'alias'],
    ['a: {b: 1}\nc:\n  <<: {b: 2}\n', 'merge key'],
    ['a: !!str 1\n', 'explicit tag'],
  ]) {
    const file = writeYaml(text);
    assert.throws(() => readStrictYaml(file), (e) => e instanceof GenerationError && e.message.includes(want), text);
  }
  assert.deepEqual(readStrictYaml(writeYaml('a: [1, 2]\nb: {c: d}\n')), { a: [1, 2], b: { c: 'd' } });
});

test('an internal-only code never appears in the public document', () => {
  assert.deepEqual(checkInternalCodes(base(), TARGET, internalDoc(), INTERNAL), []);
  const asValue = base();
  asValue.components.schemas.ErrorCode.enum.push('not_here');
  has(checkInternalCodes(asValue, TARGET, internalDoc(), INTERNAL), 'the internal code not_here appears as a value');
  const asKey = base();
  asKey.components.schemas.Thing.properties.not_here = { type: 'string' };
  has(checkInternalCodes(asKey, TARGET, internalDoc(), INTERNAL), 'the internal code not_here appears as a key');
});

test('the internal-only subset is named, non-empty and exactly the non-public codes', () => {
  const unnamed = internalDoc();
  delete unnamed.components.schemas.InternalErrorCode['x-internal-only'];
  has(checkInternalCodes(base(), TARGET, unnamed, INTERNAL), 'names no internal-only subset');
  const wrong = internalDoc();
  wrong.components.schemas.InternalErrorCode.enum.push('stock_held');
  has(checkInternalCodes(base(), TARGET, wrong, INTERNAL), 'must be exactly the codes that are not public codes');
});

test('the projection rewrites the 3.1 forms', () => {
  const d = base();
  const s = d.components.schemas;
  s.Thing.properties = {
    a: { type: ['string', 'null'] },
    b: { oneOf: [{ $ref: '#/components/schemas/ErrorCode' }, { type: 'null' }] },
    c: { const: 'x' },
    n: { type: 'integer' },
    m: { type: 'integer', format: 'int32' },
    e: { type: 'string', contentEncoding: 'base64' },
    u: { oneOf: [{ type: 'string', minLength: 1 }, { type: 'null' }] },
  };
  s.Thing.required = ['a', 'b', 'u'];
  const p = projectTo30(d);
  const props = p.components.schemas.Thing.properties;
  assert.equal(p.openapi, '3.0.3');
  assert.deepEqual(props.a, { type: 'string', nullable: true });
  assert.deepEqual(props.b, { allOf: [{ $ref: '#/components/schemas/ErrorCode' }], nullable: true });
  assert.deepEqual(props.c, { enum: ['x'] });
  assert.equal(props.n.format, 'int64');
  assert.equal(props.m.format, 'int32');
  assert.equal(props.e.contentEncoding, undefined);
  assert.deepEqual(props.u, { type: 'string', minLength: 1, nullable: true });
});

test('a member that takes null and is not required is one Option: absent and null are one value', () => {
  const d = base();
  d.components.schemas.Thing.properties = {
    a: { type: ['string', 'null'] },
    b: { oneOf: [{ $ref: '#/components/schemas/ErrorCode' }, { type: 'null' }], description: 'd' },
    r: { type: ['integer', 'null'] },
  };
  d.components.schemas.Thing.required = ['r'];
  const props = projectTo30(d).components.schemas.Thing.properties;
  assert.deepEqual(props.a, { type: 'string' });
  assert.deepEqual(props.b, { $ref: '#/components/schemas/ErrorCode' });
  assert.deepEqual(props.r, { type: 'integer', format: 'int64', nullable: true });
});

test('a uuid states its one spelling, and its target names a Rust type', () => {
  const d = base();
  d.components.schemas.Thing.properties.id = { type: 'string', format: 'uuid' };
  has(problems(d), 'a uuid states the pattern ^[0-9a-f]{32}$');
  has(problems(d), 'names no uuidType');
  d.components.schemas.Thing.properties.id = { type: 'string', format: 'uuid', pattern: '^[0-9a-f]{32}$' };
  assert.deepEqual(checkDocument(d, { ...TARGET, uuidType: 'String' }), []);
  d.components.schemas.Thing.properties.id = { type: 'integer', format: 'uuid', pattern: '^[0-9a-f]{32}$' };
  has(checkDocument(d, { ...TARGET, uuidType: 'String' }), 'a uuid is a string');
});

test('nothing a canonical body reaches requires a member that takes null', () => {
  const d = base();
  const s = d.components.schemas;
  s.Thing['x-canonical-json'] = true;
  s.Thing.properties.limit = { $ref: '#/components/schemas/Limit' };
  s.Limit = {
    type: 'object',
    required: ['rate', 'burst'],
    properties: { rate: { type: ['integer', 'null'] }, burst: { type: 'integer' } },
  };
  has(problems(d), 'rate takes null, so a canonical body may leave it out');
  s.Limit.required = ['burst'];
  assert.deepEqual(problems(d), []);
  // Thing requires code; a reference that takes null counts too.
  s.ErrorCode = { oneOf: [{ type: 'string', enum: ['not_found'] }, { type: 'null' }] };
  has(problems(d), 'code takes null');
  delete s.Thing['x-canonical-json'];
  assert.deepEqual(problems(d), [], 'a body that is not canonical may require a null');
});

test('the projection refuses another type union', () => {
  const d = base();
  d.components.schemas.Thing.properties.a = { type: ['string', 'integer'] };
  assert.throws(() => projectTo30(d), /has no 3.0 form/);
});

test('an inline struct gets a name, so every generated struct has one schema', () => {
  const d = base();
  d.components.schemas.Thing.properties.items = {
    type: 'array',
    items: { type: 'object', additionalProperties: false, required: ['x'], properties: { x: { type: 'string' } } },
  };
  const h = hoistInlineStructs(d);
  assert.deepEqual(h.components.schemas.Thing.properties.items.items, { $ref: '#/components/schemas/ThingItemsItem' });
  assert.equal(structModels(h).get('ThingItemsItem'), true);
});

test('the validation emitter refuses a keyword it cannot check', () => {
  const d = base();
  d.components.schemas.Thing.properties.code = { type: 'string', multipleOf: 2 };
  assert.throws(() => emitValidator({ doc: d, models: ['Thing'], specLabel: 'doc.yaml' }), /has no validation/);
});

test('a member that sounds like a secret says whether it is one', () => {
  for (const [member, mark, holds] of [
    ['session_token', undefined, false],
    ['session_token', true, true],
    ['secret_ref', false, true],
    ['secret_ref', 'no', false],
    ['env', undefined, false],
    ['envd', undefined, true],
  ]) {
    const d = base();
    d.components.schemas.Thing.properties[member] = { type: 'string', ...(mark === undefined ? {} : { 'x-agentrun-secret': mark }) };
    const found = checkDocument(d, TARGET).filter((p) => p.includes(member));
    assert.equal(found.length, holds ? 0 : 1, `${member} ${mark}: ${found}`);
  }
});

test('a model prints none of its secrets', () => {
  const d = base();
  Object.assign(d.components.schemas.Thing.properties, {
    env: { type: 'string', 'x-agentrun-secret': true },
    session_token: { type: 'string', 'x-agentrun-secret': true },
  });
  const secrets = secretMembers(d);
  assert.deepEqual([...secrets], [['Thing', new Set(['env', 'session_token'])]]);
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'codegen-secrets-'));
  const model = (fields) => `#[derive(Clone, Default, Debug, PartialEq, Serialize)]\npub struct Thing {\n${fields}}\n\nimpl Thing {}\n`;
  const field = (member, name, type) => `    #[serde(rename = "${member}")]\n    pub ${name}: ${type},\n`;
  const pass = (fields) => {
    fs.writeFileSync(path.join(dir, 'thing.rs'), model(fields));
    postPass({ modelsDir: dir, structs: new Map([['Thing', true]]), secrets, specLabel: 'doc.yaml' });
    return fs.readFileSync(path.join(dir, 'thing.rs'), 'utf8');
  };
  try {
    const code = field('code', 'code', 'String') + field('env', 'env', 'String');
    const text = pass(code + field('session_token', 'session_token', 'Option<String>'));
    assert.match(text, /^#\[derive\(Clone, Default, PartialEq, Serialize\)\]$/m);
    assert.match(text, /\.field\("code", &self\.code\)/);
    assert.match(text, /\.field\("env", &"\(secret\)"\)/);
    assert.match(text, /\.field\("session_token", &self\.session_token\.as_ref\(\)\.map\(\|_\| "\(secret\)"\)\)/);
    assert.match(text, /^impl Thing \{\}$/m);
    // A field the generator named otherwise is not left to print itself.
    assert.throws(() => pass(code), GenerationError);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});
