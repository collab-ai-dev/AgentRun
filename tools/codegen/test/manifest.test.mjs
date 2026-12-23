// The recorded signature: what it finds stale, and when the generator need not run again.

import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import test from 'node:test';

import { MANIFEST, manifestText, signatureProblems, unchangedSinceBase } from '../lib/manifest.mjs';

const CRATE = 'crates/common/api';
const MODEL = `${CRATE}/src/generated/models/thing.rs`;

/** A repository of one document, its generated crate signed and committed, over an empty first commit. */
function repository(body) {
  const repo = fs.mkdtempSync(path.join(os.tmpdir(), 'agentrun-manifest-'));
  const write = (file, text) => {
    fs.mkdirSync(path.dirname(path.join(repo, file)), { recursive: true });
    fs.writeFileSync(path.join(repo, file), text);
  };
  const git = (...args) => {
    const done = spawnSync('git', ['-C', repo, '-c', 'user.name=t', '-c', 'user.email=t@localhost', '-c', 'commit.gpgsign=false', ...args], { encoding: 'utf8' });
    assert.equal(done.status, 0, done.stderr);
    return done.stdout.trim();
  };
  const signed = { repo, crate: CRATE, inputs: ['specs/doc.yaml'] };
  const sign = () => {
    const generated = [['src/generated/models/thing.rs', fs.readFileSync(path.join(repo, MODEL))]];
    write(`${CRATE}/${MANIFEST}`, manifestText({ ...signed, generated }));
  };
  const commit = (message) => {
    git('add', '-A');
    git('commit', '-q', '--allow-empty', '-m', message);
  };
  try {
    git('init', '-q', '-b', 'main');
    commit('empty');
    write('specs/doc.yaml', 'openapi: 3.1.0\n');
    write('rust-toolchain.toml', 'channel = "1"\n');
    write(MODEL, 'pub struct Thing;\n');
    sign();
    commit('generated');
    body({ write, git, sign, commit, signed });
  } finally {
    fs.rmSync(repo, { recursive: true, force: true });
  }
}

test('a signature holds until an input or a generated file changes', () =>
  repository(({ write, signed }) => {
    assert.deepEqual(signatureProblems(signed), []);
    write('specs/doc.yaml', 'openapi: 3.1.1\n');
    assert.match(signatureProblems(signed).join('\n'), /specs\/doc\.yaml changed since the last generation$/);
    write('specs/doc.yaml', 'openapi: 3.1.0\n');
    write(MODEL, 'pub struct Thing {}\n');
    assert.match(signatureProblems(signed).join('\n'), /thing\.rs changed since the last generation$/);
  }));

test('a generated file added, or a manifest gone, breaks the signature', () =>
  repository(({ write, signed }) => {
    write(`${CRATE}/src/generated/models/other.rs`, '');
    assert.match(signatureProblems(signed).join('\n'), /other\.rs is not recorded since/);
    fs.rmSync(path.join(signed.repo, CRATE, MANIFEST));
    assert.equal(signatureProblems(signed).length, 3);
  }));

test('a commit on a checked one that changes something else needs no generator', () =>
  repository(({ write, commit, signed }) => {
    // The commit that brought the generated code is compared with its parent, which had none.
    assert.equal(unchangedSinceBase(signed), false);
    write('README.md', 'more\n');
    commit('another file');
    assert.equal(unchangedSinceBase(signed), true);
    write('rust-toolchain.toml', 'channel = "2"\n');
    assert.equal(unchangedSinceBase(signed), false);
  }));

test('a hand edit that also rewrote the manifest needs the generator, however many commits ago', () =>
  repository(({ write, git, sign, commit, signed }) => {
    git('update-ref', 'refs/remotes/origin/main', 'HEAD');
    write(MODEL, 'pub struct Forged;\n');
    sign();
    assert.deepEqual(signatureProblems(signed), []);
    assert.equal(unchangedSinceBase(signed), false);
    commit('forged');
    write('README.md', 'more\n');
    commit('another file');
    assert.equal(unchangedSinceBase(signed), false);
  }));

test('outside a repository the generator runs', () =>
  repository(({ signed }) => {
    fs.rmSync(path.join(signed.repo, '.git'), { recursive: true });
    assert.equal(unchangedSinceBase(signed), false);
  }));
