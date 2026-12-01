// Running the pinned OpenAPI generator through the npm wrapper, offline, models only.

import { spawn } from 'node:child_process';
import path from 'node:path';

import { GenerationError } from './document.mjs';

// The options every Rust model generation uses.
export const GLOBAL_PROPERTIES = 'models,modelDocs=false,modelTests=false,apis=false,supportingFiles=false';
export const ADDITIONAL_PROPERTIES = 'avoidBoxedModels=true,bestFitInt=true,preferUnsignedInt=true';

// The wrapper joins its arguments into one shell command line.
function shellWord(word) {
  return /^[A-Za-z0-9_./=,:@+-]+$/.test(word) ? word : `'${word.replaceAll("'", "'\\''")}'`;
}

/** The generator's type mappings of a document target: a UUID becomes the Rust type the target names. */
export function typeMappings(target) {
  return target.uuidType ? { UUID: target.uuidType } : {};
}

/** Generates Rust models from the 3.0 document `input` into `output`, with `mappings` from generator type to Rust type. */
export function runGenerator({ repo, openapitools, input, output, mappings = {} }) {
  const args = [
    'exec', '--offline', '--',
    'openapi-generator-cli',
    '--openapitools', shellWord(path.relative(repo, openapitools)),
    'generate',
    '--input-spec', shellWord(input),
    '--generator-name', 'rust',
    '--output', shellWord(output),
    '--global-property', GLOBAL_PROPERTIES,
    '--additional-properties', ADDITIONAL_PROPERTIES,
  ];
  const mapped = Object.entries(mappings).map(([from, to]) => `${from}=${to}`);
  if (mapped.length) args.push('--type-mappings', shellWord(mapped.join(',')));
  // The wrapper loads ES modules with require(), which a Node release before 22.12 (other than 20.19 and later
  // 20.x) enables only behind a flag.
  const env = { ...process.env, PWD: repo, INIT_CWD: repo, npm_config_update_notifier: 'false' };
  if (process.features?.require_module !== true) {
    env.NODE_OPTIONS = `${env.NODE_OPTIONS ?? ''} --experimental-require-module`.trim();
  }
  return new Promise((resolve, reject) => {
    const child = spawn('npm', args, {
      cwd: repo,
      // The wrapper resolves its configuration and its jar against PWD.
      env,
      stdio: ['ignore', 'pipe', 'pipe'],
    });
    let log = '';
    child.stdout.on('data', (d) => (log += d));
    child.stderr.on('data', (d) => (log += d));
    child.on('error', (e) => reject(new GenerationError(`the generator did not start: ${e.message}`)));
    child.on('close', (code) => {
      if (code !== 0) reject(new GenerationError(`the generator failed on ${input} (exit ${code}):\n${log}`));
      // The wrapper fetches a jar it does not find; the jar is always placed first, so a fetch is a defect.
      else if (/\bDownload(ed|ing)? /.test(log)) reject(new GenerationError(`the generator wrapper fetched a jar:\n${log}`));
      else resolve(log);
    });
  });
}
