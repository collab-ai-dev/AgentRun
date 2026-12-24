// The post-pass over the generator's Rust models: `#[serde(deny_unknown_fields)]` where the schema says
// `additionalProperties: false`, a `Debug` that hides what is marked secret, the module file with `#![forbid(unsafe_code)]`, and `rustfmt --edition 2024`.

import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';

import { fail } from './document.mjs';

/** The lints the generator's shapes trip and no option avoids. */
const MODEL_ALLOWS = [
  // A constructor takes every required field.
  'clippy::too_many_arguments',
  // Union members are unboxed (`avoidBoxedModels`): a member's size is its own.
  'clippy::large_enum_variant',
  // The generator writes `Default` by hand for one-value enums and unions.
  'clippy::derivable_impls',
];

export function header(specLabel) {
  return `// Generated from ${specLabel} by \`npm run codegen\`. Never edit by hand.\n`;
}

const snake = (name) => name.replace(/([a-z0-9])([A-Z])/g, '$1_$2').replace(/([A-Z]+)([A-Z][a-z])/g, '$1_$2').toLowerCase();

/**
 * Rewrites the generated model files of `modelsDir` in place and writes their `mod.rs`.
 * `structs` maps each model name the generator writes a struct for to whether it refuses unknown fields;
 * `secrets` maps a model name to the members it keeps out of its `Debug`.
 * Answers the model type names, sorted.
 */
export function postPass({ modelsDir, structs, secrets, specLabel }) {
  const problems = [];
  const files = fs.readdirSync(modelsDir).filter((f) => f.endsWith('.rs') && f !== 'mod.rs').sort();
  const types = [];
  const hiding = new Set(secrets.keys());
  for (const file of files) {
    const full = path.join(modelsDir, file);
    let text = fs.readFileSync(full, 'utf8');
    // The generator's banner names the document's title and version; one line replaces it.
    text = text.replace(/^\/\*[\s\S]*?\*\/\n+/, '');
    // An empty doc comment says nothing.
    text = text.replace(/^[ \t]*\/\/\/[ \t]*\n/gm, '');
    if (!/\bmodels::/.test(text.replace(/^use crate::models;\n/m, ''))) text = text.replace(/^use crate::models;\n/m, '');

    const stem = file.slice(0, -3);
    let primary;
    text = text.replace(/^(#\[derive\([^\n]*\)\]\n)((?:#\[[^\n]*\]\n)*)pub (struct|enum) ([A-Za-z0-9_]+)/gm, (all, derive, attrs, kind, name) => {
      if (snake(name) === stem && !primary) primary = name;
      if (kind !== 'struct') return all;
      if (!structs.has(name)) {
        problems.push(`${file}: the struct ${name} has no named model; name the inline object in the document`);
        return all;
      }
      return structs.get(name) ? `${derive}#[serde(deny_unknown_fields)]\n${attrs}pub struct ${name}` : all;
    });
    if (!primary) problems.push(`${file}: no type named after the file`);
    else types.push([stem, primary]);
    for (const [name, members] of secrets) {
      const hidden = hideSecrets(text, name, members);
      if (hidden === undefined) continue;
      if (hidden.missing.length) problems.push(`${file}: ${name} has no field for the secret ${hidden.missing.join(', ')}`);
      hiding.delete(name);
      text = hidden.text;
    }
    fs.writeFileSync(full, header(specLabel) + '\n' + text);
  }
  for (const name of hiding) problems.push(`the model ${name} has secret members and no struct`);
  if (problems.length) fail(problems);

  const lines = [
    header(specLabel).trimEnd(),
    '',
    '//! The models of the document, one module per model.',
    '',
    '#![forbid(unsafe_code)]',
    `#![allow(${MODEL_ALLOWS.join(', ')})]`,
    '',
  ];
  for (const [stem, name] of types) lines.push(`pub mod ${stem};`, `pub use self::${stem}::${name};`);
  fs.writeFileSync(path.join(modelsDir, 'mod.rs'), lines.join('\n') + '\n');
  return types.map(([, name]) => name).sort();
}

/**
 * Writes the `Debug` of the struct `name` by hand, where `text` has it: every field, and `(secret)` for the value of
 * one of `members`. A derive would print a key or an environment into whatever line names the model.
 */
function hideSecrets(text, name, members) {
  const struct = new RegExp(`^(#\\[derive\\([^\\n]*\\)\\]\\n)((?:#\\[[^\\n]*\\]\\n)*pub struct ${name} \\{\\n)([\\s\\S]*?)^\\}\\n`, 'm');
  const found = struct.exec(text);
  if (!found) return undefined;
  const [whole, derive, head, body] = found;
  const missing = new Set(members);
  const lines = [];
  for (const [, member, field, type] of body.matchAll(/rename = "([^"]*)"[\s\S]*?\n\s*pub ([^:\n]+): ([^\n]*),\n/g)) {
    const label = field.replace(/^r#/, '');
    if (!missing.delete(member)) lines.push(`.field("${label}", &self.${field})`);
    else if (type.startsWith('Option<')) lines.push(`.field("${label}", &self.${field}.as_ref().map(|_| "(secret)"))`);
    else lines.push(`.field("${label}", &"(secret)")`);
  }
  const debug = [
    `impl std::fmt::Debug for ${name} {`,
    `fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {`,
    `f.debug_struct("${name}")${lines.join('')}.finish()`,
    '}',
    '}',
  ].join('\n');
  const plain = derive.replace(/\bDebug, |, Debug\b/, '');
  const at = found.index;
  return {
    text: `${text.slice(0, at)}${plain}${head}${body}}\n\n${debug}\n${text.slice(at + whole.length)}`,
    missing: [...missing],
  };
}

/** Formats Rust files with the pinned toolchain's rustfmt, edition 2024. */
export function rustfmt(repo, files) {
  for (let i = 0; i < files.length; i += 200) {
    const batch = files.slice(i, i + 200);
    const res = spawnSync('rustfmt', ['--edition', '2024', ...batch], { cwd: repo, encoding: 'utf8' });
    if (res.error) fail(`rustfmt did not start: ${res.error.message}`);
    if (res.status !== 0) fail(`rustfmt failed:\n${res.stdout}\n${res.stderr}`);
  }
}
