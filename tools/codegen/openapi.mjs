#!/usr/bin/env node
// OpenAPI code generation: `write` regenerates the checked-in models of every document; `check` fails where the
// manifest does not hold, and regenerates into a scratch directory and compares byte for byte the documents that
// changed since the commit the checkout builds on, writing nothing under source control.
//
// Steps: read each 3.1 document strictly, run the checks that fail generation, place the pinned generator jar,
// name inline structs, project to 3.0, generate Rust models (models only), run the post-pass, emit the boundary
// validation, format, and write the generated-file manifest.

import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

import { checkDocument, checkInternalCodes } from './lib/checks.mjs';
import { GenerationError, fail, readStrictYaml } from './lib/document.mjs';
import { runGenerator, typeMappings } from './lib/generate.mjs';
import { placeJar } from './lib/jar.mjs';
import { MANIFEST, listFiles, manifestText, sha256, signatureProblems, unchangedSinceBase } from './lib/manifest.mjs';
import { postPass, rustfmt } from './lib/postpass.mjs';
import { hoistInlineStructs, projectTo30, secretMembers, structModels } from './lib/project.mjs';
import { emitValidator } from './lib/validator.mjs';

const REPO = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..');
const CONFIG_FILE = 'tools/codegen/openapi.config.json';
const GENERATED = 'src/generated';
const STALE = 'the checked-in generated code is stale: run code generation (npm run codegen)';

function readJson(rel) {
  return JSON.parse(fs.readFileSync(path.join(REPO, rel), 'utf8'));
}

function checkInputsListed(config) {
  const listed = new Set(config.inputs);
  const problems = [];
  for (const f of listFiles(path.join(REPO, 'tools/codegen/lib'))) {
    if (!listed.has(`tools/codegen/lib/${f}`)) problems.push(`${CONFIG_FILE}: tools/codegen/lib/${f} is not a listed input`);
  }
  for (const f of config.inputs) if (!fs.existsSync(path.join(REPO, f))) problems.push(`${CONFIG_FILE}: the input ${f} does not exist`);
  if (problems.length) fail(problems);
}

function loadAndCheck(config) {
  const docs = new Map();
  const problems = [];
  for (const target of config.documents) {
    const t = { ...target, routeVersion: config.routeVersion };
    const doc = readStrictYaml(path.join(REPO, t.spec), t.spec);
    problems.push(...checkDocument(doc, t));
    docs.set(t.name, { target: t, doc });
  }
  const pub = [...docs.values()].find((d) => d.target.role === 'public');
  const internal = [...docs.values()].filter((d) => d.target.role === 'internal');
  if (!pub || internal.length === 0) problems.push(`${CONFIG_FILE}: one public and at least one internal document are needed`);
  else for (const i of internal) problems.push(...checkInternalCodes(pub.doc, pub.target, i.doc, i.target));
  if (problems.length) fail(problems);
  return docs;
}

/** Generates one document's crate files into `outDir` (a crate-shaped directory). */
async function generate({ target, doc }, config, scratch, outDir) {
  const work = path.join(scratch, target.name);
  fs.mkdirSync(work, { recursive: true });
  const named = hoistInlineStructs(doc);
  const projected = projectTo30(named);
  const input = path.join(work, 'document.json');
  fs.writeFileSync(input, JSON.stringify(projected, null, 2));
  const raw = path.join(work, 'rust');
  await runGenerator({ repo: REPO, openapitools: path.join(REPO, config.generator.openapitools), input, output: raw, mappings: typeMappings(target) });

  const modelsDir = path.join(raw, 'src', 'models');
  const models = postPass({ modelsDir, structs: structModels(projected), secrets: secretMembers(named), specLabel: target.spec });
  const generated = path.join(outDir, GENERATED);
  fs.mkdirSync(generated, { recursive: true });
  fs.cpSync(modelsDir, path.join(generated, 'models'), { recursive: true });
  fs.writeFileSync(path.join(generated, 'validate.rs'), emitValidator({ doc: named, models, specLabel: target.spec }));
  rustfmt(REPO, listFiles(generated).filter((f) => f.endsWith('.rs')).map((f) => path.join(generated, f)));

  const files = listFiles(generated).map((f) => [`${GENERATED}/${f}`, fs.readFileSync(path.join(generated, f))]);
  const text = manifestText({ repo: REPO, crate: target.crate, inputs: [...config.inputs, target.spec], generated: files });
  fs.writeFileSync(path.join(outDir, MANIFEST), text);
}

/** The checked-in files a document's generation owns, crate-relative. */
function ownedFiles(crateDir) {
  const out = listFiles(path.join(crateDir, GENERATED)).map((f) => `${GENERATED}/${f}`);
  if (fs.existsSync(path.join(crateDir, MANIFEST))) out.push(MANIFEST);
  return out.sort();
}

function compareTrees(expectedDir, actualDir, label) {
  const want = ownedFiles(expectedDir);
  const have = ownedFiles(actualDir);
  const problems = [];
  for (const f of want) {
    if (!have.includes(f)) problems.push(`${label}/${f} is missing`);
    else if (!fs.readFileSync(path.join(expectedDir, f)).equals(fs.readFileSync(path.join(actualDir, f)))) problems.push(`${label}/${f} differs`);
  }
  for (const f of have) if (!want.includes(f)) problems.push(`${label}/${f} is not generated`);
  return problems;
}

function checkDigest(config, target) {
  const h = crypto.createHash('sha256');
  for (const f of [...config.inputs, target.spec]) h.update(`${f}\0${sha256(fs.readFileSync(path.join(REPO, f)))}\n`);
  const crateDir = path.join(REPO, target.crate);
  for (const f of ownedFiles(crateDir)) h.update(`${f}\0${sha256(fs.readFileSync(path.join(crateDir, f)))}\n`);
  return h.digest('hex');
}

async function main(mode) {
  if (mode !== 'write' && mode !== 'check') fail('usage: openapi.mjs write|check');
  const config = readJson(CONFIG_FILE);
  checkInputsListed(config);
  const docs = loadAndCheck(config);

  const checkDir = path.join(REPO, 'target', 'codegen-check');
  let pending = [...docs.values()];
  if (mode === 'check') {
    const signed = ({ target }) => ({ repo: REPO, crate: target.crate, inputs: [...config.inputs, target.spec] });
    const stale = pending.flatMap((d) => signatureProblems(signed(d)));
    if (stale.length) fail([...stale, STALE]);
    pending = pending.filter((d) => {
      const { target } = d;
      if (unchangedSinceBase(signed(d))) {
        console.error(`${target.name}: its manifest holds and nothing changed since the base commit`);
        return false;
      }
      const file = path.join(checkDir, `${target.name}.sha256`);
      const same = fs.existsSync(file) && fs.readFileSync(file, 'utf8').trim() === checkDigest(config, target);
      if (same) console.error(`${target.name}: unchanged since its last check`);
      return !same;
    });
    if (pending.length === 0) return;
  }

  const openapitools = readJson(config.generator.openapitools);
  const version = openapitools['generator-cli']?.version;
  const storageDir = path.resolve(REPO, openapitools['generator-cli']?.storageDir ?? '');
  if (!openapitools['generator-cli']?.storageDir) fail(`${config.generator.openapitools}: no storageDir`);
  await placeJar({ version, pins: config.generator.sha256, storageDir, urls: config.generator.download });

  const scratch = path.join(REPO, 'target', 'codegen', `openapi-${process.pid}-${crypto.randomBytes(4).toString('hex')}`);
  fs.mkdirSync(scratch, { recursive: true });
  try {
    const outs = new Map(pending.map((d) => [d.target.name, path.join(scratch, 'out', d.target.name)]));
    await Promise.all(pending.map((d) => generate(d, config, path.join(scratch, 'work'), outs.get(d.target.name))));
    const problems = [];
    for (const { target } of pending) {
      const crateDir = path.join(REPO, target.crate);
      const out = outs.get(target.name);
      if (mode === 'write') {
        fs.rmSync(path.join(crateDir, GENERATED), { recursive: true, force: true });
        fs.mkdirSync(path.dirname(path.join(crateDir, GENERATED)), { recursive: true });
        fs.renameSync(path.join(out, GENERATED), path.join(crateDir, GENERATED));
        fs.copyFileSync(path.join(out, MANIFEST), path.join(crateDir, MANIFEST));
        console.error(`${target.name}: wrote ${target.crate}/${GENERATED} and ${MANIFEST}`);
      } else {
        const found = compareTrees(out, crateDir, target.crate);
        if (found.length) problems.push(...found);
        else {
          fs.mkdirSync(checkDir, { recursive: true });
          fs.writeFileSync(path.join(checkDir, `${target.name}.sha256`), `${checkDigest(config, target)}\n`);
          console.error(`${target.name}: generated code matches ${target.spec}`);
        }
      }
    }
    if (problems.length) fail([...problems, STALE]);
  } finally {
    fs.rmSync(scratch, { recursive: true, force: true });
  }
}

main(process.argv[2]).catch((e) => {
  if (e instanceof GenerationError) console.error(`code generation failed:\n${e.message}`);
  else console.error(e);
  process.exit(1);
});
