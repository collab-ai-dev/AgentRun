// The generator jar's download: a source that limits its callers, is gone or serves another file is passed over.

import assert from 'node:assert/strict';
import crypto from 'node:crypto';
import fs from 'node:fs';
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';
import test from 'node:test';

import { GenerationError } from '../lib/document.mjs';
import { placeJar } from '../lib/jar.mjs';

const JAR = Buffer.from('the pinned jar');
const PINS = { '1.2.3': crypto.createHash('sha256').update(JAR).digest('hex') };

/** Runs `body` over a server that gives each path its answers in turn, the last one from then on. */
async function served(answers, body) {
  const asked = [];
  const server = http.createServer((request, response) => {
    asked.push(request.url);
    const left = answers[request.url];
    const [status, bytes] = left.length > 1 ? left.shift() : left[0];
    response.writeHead(status).end(bytes);
  });
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'agentrun-jar-'));
  const before = process.env.AGENTRUN_CODEGEN_CACHE;
  process.env.AGENTRUN_CODEGEN_CACHE = path.join(dir, 'cache');
  try {
    const place = (paths) =>
      placeJar({
        version: '1.2.3',
        pins: PINS,
        storageDir: path.join(dir, 'storage'),
        urls: paths.map((p) => `http://127.0.0.1:${server.address().port}${p}`),
        waits: [1, 1],
        log: () => {},
      });
    await body({ place, asked, cache: path.join(dir, 'cache') });
  } finally {
    if (before === undefined) delete process.env.AGENTRUN_CODEGEN_CACHE;
    else process.env.AGENTRUN_CODEGEN_CACHE = before;
    server.closeAllConnections();
    server.close();
    fs.rmSync(dir, { recursive: true, force: true });
  }
}

test('a source that limits its callers is passed over for the next one', () =>
  served({ '/a': [[429, '']], '/b/1.2.3': [[200, JAR]] }, async ({ place, asked }) => {
    assert.deepEqual(fs.readFileSync(await place(['/a', '/b/{version}'])), JAR);
    assert.deepEqual(asked, ['/a', '/b/1.2.3']);
  }));

test('the sources are asked again after a wait', () =>
  served({ '/a': [[429, ''], [503, ''], [200, JAR]] }, async ({ place, asked }) => {
    assert.deepEqual(fs.readFileSync(await place(['/a'])), JAR);
    assert.equal(asked.length, 3);
  }));

test('a file with another digest is never kept', () =>
  served({ '/a': [[200, 'another jar']], '/b': [[200, JAR]] }, async ({ place }) => {
    assert.deepEqual(fs.readFileSync(await place(['/a', '/b'])), JAR);
  }));

test('a download no source serves fails, names each answer and leaves no file', () =>
  served({ '/a': [[429, '']], '/b': [[200, 'another jar']] }, async ({ place, asked, cache }) => {
    await assert.rejects(place(['/a', '/b']), (error) => {
      assert.ok(error instanceof GenerationError);
      assert.match(error.message, /\/a answered 429/);
      assert.match(error.message, /\/b served a file with SHA-256/);
      return true;
    });
    assert.equal(asked.length, 6);
    assert.deepEqual(fs.readdirSync(cache), []);
  }));
