#!/usr/bin/env node
// OpenAPI code generation of the E2B-compatible document: `write` regenerates the facade crate's checked-in models;
// `check` fails where the manifest does not hold, and, where anything changed since the commit the checkout builds on,
// regenerates into a scratch directory and compares byte for byte, writing nothing under source control.
//
// The document is not one of the native API's documents, so it has its own configuration
// (`tools/codegen/openapi-e2b.config.json`) and its own route version, and it takes no part in the error code check
// between the public and internal documents. Every other step is the shared pipeline's, from the same modules with the
// same pinned generator: read the 3.1 document strictly, run the checks that fail generation, place the pinned jar,
// name inline structs, project to 3.0, generate Rust models (models only), run the post-pass, emit the boundary
// validation, format, and write the generated-file manifest, which covers the shared inputs as well as this script.

import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

import { checkDocument } from './lib/checks.mjs';
import { GenerationError, fail, readStrictYaml } from './lib/document.mjs';
import { runGenerator, typeMappings } from './lib/generate.mjs';
import { placeJar } from './lib/jar.mjs';
import { MANIFEST, listFiles, manifestText, sha256, signatureProblems, unchangedSinceBase } from './lib/manifest.mjs';
import { postPass, rustfmt } from './lib/postpass.mjs';
import { hoistInlineStructs, projectTo30, secretMembers, structModels } from './lib/project.mjs';
import { emitValidator } from './lib/validator.mjs';

const REPO = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..');
const CONFIG_FILE = 'tools/codegen/openapi-e2b.config.json';
const GENERATED = 'src/generated';
const STALE = 'the checked-in generated code is stale: run code generation (npm run codegen)';

function readJson(rel) {
  return JSON.parse(fs.readFileSync(path.join(REPO, rel), 'utf8'));
}

/** The shared configuration's inputs, then this document's own, then the document. */
function inputsOf(base, config) {
  return [...base.inputs, ...config.inputs, config.document.spec];
}

function checkInputs(base, config) {
  const problems = [];
  const listed = new Set(base.inputs);
  for (const f of listFiles(path.join(REPO, 'tools/codegen/lib'))) {
    if (!listed.has(`tools/codegen/lib/${f}`)) problems.push(`${config.base}: tools/codegen/lib/${f} is not a listed input`);
  }
  const all = inputsOf(base, config);
  for (const f of all) if (!fs.existsSync(path.join(REPO, f))) problems.push(`${CONFIG_FILE}: the input ${f} does not exist`);
  if (new Set(all).size !== all.length) problems.push(`${CONFIG_FILE}: an input is listed twice`);
  for (const own of [CONFIG_FILE, 'tools/codegen/openapi-e2b.mjs']) {
    if (!config.inputs.includes(own)) problems.push(`${CONFIG_FILE}: ${own} is not a listed input`);
  }
  if (base.documents.some((d) => d.name === config.document.name || d.crate === config.document.crate)) {
    problems.push(`${CONFIG_FILE}: the document ${config.document.name} collides with a document of ${config.base}`);
  }
  if (problems.length) fail(problems);
}

/** Generates the document's crate files into `outDir` (a crate-shaped directory). */
async function generate({ target, doc }, base, config, scratch, outDir) {
  const work = path.join(scratch, target.name);
  fs.mkdirSync(work, { recursive: true });
  const named = hoistInlineStructs(doc);
  const projected = projectTo30(named);
  const input = path.join(work, 'document.json');
  fs.writeFileSync(input, JSON.stringify(projected, null, 2));
  const raw = path.join(work, 'rust');
  await runGenerator({ repo: REPO, openapitools: path.join(REPO, base.generator.openapitools), input, output: raw, mappings: typeMappings(target) });

  const modelsDir = path.join(raw, 'src', 'models');
  const models = postPass({ modelsDir, structs: structModels(projected), secrets: secretMembers(named), specLabel: target.spec });
  const generated = path.join(outDir, GENERATED);
  fs.mkdirSync(generated, { recursive: true });
  fs.cpSync(modelsDir, path.join(generated, 'models'), { recursive: true });
  fs.writeFileSync(path.join(generated, 'validate.rs'), emitValidator({ doc: named, models, specLabel: target.spec }));
  rustfmt(REPO, listFiles(generated).filter((f) => f.endsWith('.rs')).map((f) => path.join(generated, f)));

  const files = listFiles(generated).map((f) => [`${GENERATED}/${f}`, fs.readFileSync(path.join(generated, f))]);
  const text = manifestText({ repo: REPO, crate: target.crate, inputs: inputsOf(base, config), generated: files });
  fs.writeFileSync(path.join(outDir, MANIFEST), text);
}

/** The checked-in files the document's generation owns, crate-relative. */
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

function checkDigest(base, config) {
  const h = crypto.createHash('sha256');
  for (const f of inputsOf(base, config)) h.update(`${f}\0${sha256(fs.readFileSync(path.join(REPO, f)))}\n`);
  const crateDir = path.join(REPO, config.document.crate);
  for (const f of ownedFiles(crateDir)) h.update(`${f}\0${sha256(fs.readFileSync(path.join(crateDir, f)))}\n`);
  return h.digest('hex');
}

async function main(mode) {
  if (mode !== 'write' && mode !== 'check') fail('usage: openapi-e2b.mjs write|check');
  const config = readJson(CONFIG_FILE);
  const base = readJson(config.base);
  checkInputs(base, config);

  const target = { ...config.document };
  const doc = readStrictYaml(path.join(REPO, target.spec), target.spec);
  const problems = checkDocument(doc, target);
  if (problems.length) fail(problems);

  if (mode === 'check') {
    const signed = { repo: REPO, crate: target.crate, inputs: inputsOf(base, config) };
    const stale = signatureProblems(signed);
    if (stale.length) fail([...stale, STALE]);
    if (unchangedSinceBase(signed)) {
      console.error(`${target.name}: its manifest holds and nothing changed since the base commit`);
      return;
    }
  }

  const checkDir = path.join(REPO, 'target', 'codegen-check');
  const digestFile = path.join(checkDir, `${target.name}.sha256`);
  if (mode === 'check' && fs.existsSync(digestFile) && fs.readFileSync(digestFile, 'utf8').trim() === checkDigest(base, config)) {
    console.error(`${target.name}: unchanged since its last check`);
    return;
  }

  const openapitools = readJson(base.generator.openapitools);
  const version = openapitools['generator-cli']?.version;
  if (!openapitools['generator-cli']?.storageDir) fail(`${base.generator.openapitools}: no storageDir`);
  const storageDir = path.resolve(REPO, openapitools['generator-cli'].storageDir);
  await placeJar({ version, pins: base.generator.sha256, storageDir, urls: base.generator.download });

  const scratch = path.join(REPO, 'target', 'codegen', `openapi-e2b-${process.pid}-${crypto.randomBytes(4).toString('hex')}`);
  fs.mkdirSync(scratch, { recursive: true });
  try {
    const out = path.join(scratch, 'out', target.name);
    await generate({ target, doc }, base, config, path.join(scratch, 'work'), out);
    const crateDir = path.join(REPO, target.crate);
    if (mode === 'write') {
      fs.rmSync(path.join(crateDir, GENERATED), { recursive: true, force: true });
      fs.mkdirSync(path.dirname(path.join(crateDir, GENERATED)), { recursive: true });
      fs.renameSync(path.join(out, GENERATED), path.join(crateDir, GENERATED));
      fs.copyFileSync(path.join(out, MANIFEST), path.join(crateDir, MANIFEST));
      console.error(`${target.name}: wrote ${target.crate}/${GENERATED} and ${MANIFEST}`);
    } else {
      const found = compareTrees(out, crateDir, target.crate);
      if (found.length) fail([...found, STALE]);
      fs.mkdirSync(checkDir, { recursive: true });
      fs.writeFileSync(digestFile, `${checkDigest(base, config)}\n`);
      console.error(`${target.name}: generated code matches ${target.spec}`);
    }
  } finally {
    fs.rmSync(scratch, { recursive: true, force: true });
  }
}

main(process.argv[2]).catch((e) => {
  if (e instanceof GenerationError) console.error(`code generation failed:\n${e.message}`);
  else console.error(e);
  process.exit(1);
});
