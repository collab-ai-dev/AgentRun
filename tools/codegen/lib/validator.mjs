// Emits the boundary validation of a document as Rust: one function per named schema, which checks a
// `serde_json::Value` against every constraint the generated models do not carry (patterns, lengths, bounds,
// counts, unique items, closed values, unknown fields). The schema keywords it reads are the JSON Schema
// subset the documents use; any other keyword fails generation, so no constraint is ever skipped.

import { fail, schemaRefName } from './document.mjs';
import { header } from './postpass.mjs';

const ANNOTATIONS = new Set([
  'format', 'default', 'description', 'discriminator', 'title', 'example', 'examples', 'readOnly', 'writeOnly',
  'deprecated', '$comment', 'contentEncoding', 'contentMediaType', 'externalDocs', 'xml',
]);
const HANDLED = new Set([
  '$ref', 'type', 'const', 'enum', 'oneOf', 'anyOf', 'allOf', 'not', 'properties', 'required', 'additionalProperties',
  'maxProperties', 'minProperties', 'items', 'minItems', 'maxItems', 'uniqueItems', 'minimum', 'maximum',
  'exclusiveMinimum', 'exclusiveMaximum', 'minLength', 'maxLength', 'pattern',
]);

const snake = (name) => name.replace(/([a-z0-9])([A-Z])/g, '$1_$2').replace(/([A-Z]+)([A-Z][a-z])/g, '$1_$2').toLowerCase();

function rustStr(s) {
  let hashes = '';
  while (s.includes(`"${hashes}`)) hashes += '#';
  return `r${hashes}"${s}"${hashes}`;
}

// A rule text is a static string; it names what the value breaks.
const quote = (s) => JSON.stringify(s);

class Emitter {
  constructor(doc) {
    this.doc = doc;
    this.schemas = doc.components?.schemas ?? {};
    this.fns = [];
    this.regexes = new Map();
    this.helpers = new Set();
    this.counter = 0;
    this.problems = [];
  }

  fnName(component) {
    return `check_${snake(component)}`;
  }

  regex(pattern) {
    if (!this.regexes.has(pattern)) this.regexes.set(pattern, `RE_${this.regexes.size}`);
    return this.regexes.get(pattern);
  }

  use(helper) {
    this.helpers.add(helper);
    return helper;
  }

  fresh(prefix) {
    this.counter += 1;
    return `${prefix}${this.counter}`;
  }

  /** Emits a function `name(v, at)` for `schema`. */
  function(name, schema, where) {
    const body = this.emit(schema, 'v', 'at', name, where);
    if (body.length === 0) this.fns.push(`fn ${name}(_: &Value, _: &At<'_>) -> R {\n    Ok(())\n}`);
    else this.fns.push(`fn ${name}(v: &Value, at: &At<'_>) -> R {\n${indent(body).join('\n')}\n    Ok(())\n}`);
  }

  member(owner, schema, where) {
    const name = `${owner}_m${(this.memberCount = (this.memberCount ?? 0) + 1)}`;
    this.function(name, schema, where);
    return name;
  }

  /** Answers the statements that check value `v` (a `&Value` expression) at path `at` (a `&At` expression). */
  emit(s, v, at, owner, where) {
    if (s === true || s === undefined) return [];
    if (s === false) return [`return ${at}.fail("no value is allowed here");`];
    if (typeof s !== 'object' || Array.isArray(s)) {
      this.problems.push(`${where}: not a schema`);
      return [];
    }
    for (const k of Object.keys(s)) {
      if (!HANDLED.has(k) && !ANNOTATIONS.has(k) && !k.startsWith('x-')) this.problems.push(`${where}: the keyword ${k} has no validation`);
    }
    const out = [];
    // One check is one line: the rule is refused at `at` when the condition holds.
    const failIf = (cond, rule) => out.push(`${this.use('refuse')}(${cond}, ${at}, ${quote(rule)})?;`);

    if (s.$ref) {
      const target = schemaRefName(s.$ref);
      if (!target || !this.schemas[target]) this.problems.push(`${where}: the reference ${s.$ref} is not a named model`);
      else out.push(`${this.fnName(target)}(${v}, ${at})?;`);
    }

    if (s.type !== undefined) {
      const types = Array.isArray(s.type) ? s.type : [s.type];
      const conds = types.map((t) => {
        switch (t) {
          case 'object': return `${v}.is_object()`;
          case 'array': return `${v}.is_array()`;
          case 'string': return `${v}.is_string()`;
          case 'boolean': return `${v}.is_boolean()`;
          case 'null': return `${v}.is_null()`;
          case 'number': return `${v}.is_number()`;
          case 'integer': return `${this.use('is_integer')}(${v})`;
          default:
            this.problems.push(`${where}: the type ${t} is unknown`);
            return 'false';
        }
      });
      failIf(`!(${conds.join(' || ')})`, `not ${types.join(' or ')}`);
    }

    if (Object.hasOwn(s, 'const')) failIf(`!(${this.literalsCond([s.const], v, where)})`, `not ${JSON.stringify(s.const)}`);
    if (Array.isArray(s.enum)) failIf(`!(${this.literalsCond(s.enum, v, where)})`, 'not a value of the enumeration');

    if (Array.isArray(s.oneOf)) {
      const parts = s.oneOf.map((m, i) => this.memberCall(owner, m, v, at, `${where}/oneOf/${i}`));
      out.push(`let matched = ${parts.map((p) => `usize::from(${p})`).join(' + ')};`);
      failIf('matched != 1', 'does not match exactly one member of oneOf');
    }
    if (Array.isArray(s.anyOf)) {
      const parts = s.anyOf.map((m, i) => this.memberCall(owner, m, v, at, `${where}/anyOf/${i}`));
      failIf(`!(${parts.join(' || ')})`, 'matches no member of anyOf');
    }
    if (Array.isArray(s.allOf)) s.allOf.forEach((m, i) => out.push(...this.emit(m, v, at, owner, `${where}/allOf/${i}`)));
    if (s.not !== undefined) failIf(this.memberCall(owner, s.not, v, at, `${where}/not`), 'matches a schema it must not');

    // Objects.
    for (const r of s.required ?? []) failIf(`${this.use('missing')}(${v}, ${quote(r)})`, `missing field ${r}`);
    if (s.maxProperties !== undefined) failIf(`${this.use('fields_above')}(${v}, ${s.maxProperties})`, `more than ${s.maxProperties} fields`);
    if (s.minProperties !== undefined) failIf(`${this.use('fields_below')}(${v}, ${s.minProperties})`, `fewer than ${s.minProperties} fields`);
    if (s.properties || (s.additionalProperties !== undefined && s.additionalProperties !== true)) {
      out.push(...this.fields(s, v, at, owner, where));
    }

    // Arrays.
    if (s.minItems !== undefined) failIf(`${this.use('items_below')}(${v}, ${s.minItems})`, `fewer than ${s.minItems} items`);
    if (s.maxItems !== undefined) failIf(`${this.use('items_above')}(${v}, ${s.maxItems})`, `more than ${s.maxItems} items`);
    if (s.uniqueItems === true) failIf(`!${this.use('unique')}(${v})`, 'items repeat');
    if (s.items !== undefined && s.items !== true) {
      if (Array.isArray(s.items)) this.problems.push(`${where}: a tuple of items has no validation`);
      else {
        const x = this.fresh('x');
        const here = this.fresh('at');
        const inner = this.emit(s.items, x, here, owner, `${where}/items`);
        if (inner.length) {
          out.push(`for (i, ${x}) in ${v}.as_array().into_iter().flatten().enumerate() {`, `    let ${here} = &At::Index(${at}, i);`, ...indent(inner), '}');
        }
      }
    }

    // Numbers.
    const bound = (key, helper, rule) => {
      if (s[key] === undefined) return;
      const b = s[key];
      if (typeof b !== 'number') {
        this.problems.push(`${where}: ${key} is not a number`);
        return;
      }
      const lit = Number.isInteger(b) ? `${b}` : null;
      if (lit === null || !Number.isSafeInteger(b)) this.problems.push(`${where}: ${key} ${b} is not an exact integer`);
      failIf(`${this.use(helper)}(${v}, ${lit})`, `${rule} ${b}`);
    };
    bound('minimum', 'below', 'below');
    bound('maximum', 'above', 'above');
    bound('exclusiveMinimum', 'at_most', 'not above');
    bound('exclusiveMaximum', 'at_least', 'not below');

    // Strings.
    if (s.minLength !== undefined) failIf(`${this.use('chars_below')}(${v}, ${s.minLength})`, `shorter than ${s.minLength} characters`);
    if (s.maxLength !== undefined) failIf(`${this.use('chars_above')}(${v}, ${s.maxLength})`, `longer than ${s.maxLength} characters`);
    if (s.pattern !== undefined) failIf(`!${this.use('fits')}(&${this.regex(s.pattern)}, ${v})`, `does not match ${s.pattern}`);
    return out;
  }

  // A union member is checked by its own function, so a failure inside it stays inside it.
  memberCall(owner, m, v, at, where) {
    if (m && typeof m === 'object' && m.type === 'null' && Object.keys(m).length === 1) return `${v}.is_null()`;
    const ref = m && typeof m === 'object' && Object.keys(m).length === 1 ? schemaRefName(m.$ref) : undefined;
    if (ref && this.schemas[ref]) return `${this.fnName(ref)}(${v}, ${at}).is_ok()`;
    return `${this.member(owner, m, where)}(${v}, ${at}).is_ok()`;
  }

  fields(s, v, at, owner, where) {
    const k = this.fresh('k');
    const x = this.fresh('x');
    const here = this.fresh('at');
    const arms = [];
    for (const [name, sub] of Object.entries(s.properties ?? {})) {
      const code = this.emit(sub, x, here, owner, `${where}/properties/${name}`);
      arms.push([name, code]);
    }
    const extra = s.additionalProperties;
    let fallback = [];
    if (extra === false) fallback = [`return ${here}.fail("unknown field");`];
    else if (extra && typeof extra === 'object') fallback = this.emit(extra, x, here, owner, `${where}/additionalProperties`);
    const live = arms.filter(([, code]) => code.length);
    if (live.length === 0 && fallback.length === 0) return [];

    let body;
    if (fallback.length === 0 && live.length === 1) {
      const [name, code] = live[0];
      body = [`if ${k} == ${quote(name)} {`, ...indent(code), '}'];
    } else if (arms.length === 0) {
      body = fallback;
    } else {
      body = [`match ${k}.as_str() {`];
      const named = fallback.length ? arms : live;
      for (const [name, code] of named) {
        if (code.length) body.push(`    ${quote(name)} => {`, ...indent(indent(code)), '    }');
        else body.push(`    ${quote(name)} => {}`);
      }
      if (fallback.length) body.push('    _ => {', ...indent(indent(fallback)), '    }');
      else body.push('    _ => {}');
      body.push('}');
    }
    const text = body.join('\n');
    const usesX = new RegExp(`\\b${x}\\b`).test(text);
    const usesHere = new RegExp(`\\b${here}\\b`).test(text);
    const usesK = usesHere || new RegExp(`\\b${k}\\b`).test(text);
    const head = `for (${usesK ? k : '_'}, ${usesX ? x : '_'}) in ${v}.as_object().into_iter().flatten() {`;
    const lines = [head];
    if (usesHere) lines.push(`    let ${here} = &At::Key(${at}, ${k});`);
    lines.push(...indent(body), '}');
    return lines;
  }

  literalsCond(values, v, where) {
    const strings = values.filter((x) => typeof x === 'string');
    const conds = [];
    if (strings.length) conds.push(`matches!(${v}.as_str(), Some(${strings.map(quote).join(' | ')}))`);
    if (values.includes(null)) conds.push(`${v}.is_null()`);
    for (const b of values.filter((x) => typeof x === 'boolean')) conds.push(`${v}.as_bool() == Some(${b})`);
    for (const n of values.filter((x) => typeof x === 'number')) {
      if (!Number.isSafeInteger(n)) this.problems.push(`${where}: the value ${n} is not an exact integer`);
      conds.push(`${this.use('int_eq')}(${v}, ${n})`);
    }
    if (values.some((x) => x !== null && typeof x === 'object')) this.problems.push(`${where}: a structured constant has no validation`);
    return conds.length ? conds.join(' || ') : 'false';
  }
}

function indent(lines) {
  return lines.flatMap((l) => l.split('\n')).map((l) => (l ? `    ${l}` : l));
}

const HELPERS = {
  refuse: `#[inline]
fn refuse(bad: bool, at: &At<'_>, rule: &'static str) -> R {
    if bad { at.fail(rule) } else { Ok(()) }
}`,
  is_integer: `fn is_integer(v: &Value) -> bool {
    v.is_i64() || v.is_u64()
}`,
  missing: `fn missing(v: &Value, field: &str) -> bool {
    v.as_object().is_some_and(|o| !o.contains_key(field))
}`,
  fields_above: `fn fields_above(v: &Value, n: usize) -> bool {
    v.as_object().is_some_and(|o| o.len() > n)
}`,
  fields_below: `fn fields_below(v: &Value, n: usize) -> bool {
    v.as_object().is_some_and(|o| o.len() < n)
}`,
  items_above: `fn items_above(v: &Value, n: usize) -> bool {
    v.as_array().is_some_and(|a| a.len() > n)
}`,
  items_below: `fn items_below(v: &Value, n: usize) -> bool {
    v.as_array().is_some_and(|a| a.len() < n)
}`,
  unique: `fn unique(v: &Value) -> bool {
    let Some(items) = v.as_array() else {
        return true;
    };
    if items.iter().all(Value::is_string) {
        let mut seen = std::collections::HashSet::with_capacity(items.len());
        return items.iter().all(|i| seen.insert(i.as_str()));
    }
    items
        .iter()
        .enumerate()
        .all(|(n, a)| items[..n].iter().all(|b| a != b))
}`,
  chars_above: `fn chars_above(v: &Value, n: usize) -> bool {
    v.as_str().is_some_and(|s| s.len() > n && s.chars().count() > n)
}`,
  chars_below: `fn chars_below(v: &Value, n: usize) -> bool {
    v.as_str().is_some_and(|s| s.len() < n || s.chars().count() < n)
}`,
  fits: `fn fits(re: &LazyLock<Option<Regex>>, v: &Value) -> bool {
    match v.as_str() {
        Some(s) => re.as_ref().is_some_and(|r| r.is_match(s)),
        None => true,
    }
}`,
  // An integer compares exactly; a fraction compares as a float.
  compare: `fn compare(v: &Value, bound: i128) -> Option<std::cmp::Ordering> {
    let n = v.as_number()?;
    if let Some(i) = n.as_i64() {
        return Some(i128::from(i).cmp(&bound));
    }
    if let Some(u) = n.as_u64() {
        return Some(i128::from(u).cmp(&bound));
    }
    n.as_f64().and_then(|f| f.partial_cmp(&(bound as f64)))
}`,
  below: `fn below(v: &Value, bound: i128) -> bool {
    compare(v, bound) == Some(std::cmp::Ordering::Less)
}`,
  above: `fn above(v: &Value, bound: i128) -> bool {
    compare(v, bound) == Some(std::cmp::Ordering::Greater)
}`,
  at_most: `fn at_most(v: &Value, bound: i128) -> bool {
    matches!(compare(v, bound), Some(std::cmp::Ordering::Less | std::cmp::Ordering::Equal))
}`,
  at_least: `fn at_least(v: &Value, bound: i128) -> bool {
    matches!(compare(v, bound), Some(std::cmp::Ordering::Greater | std::cmp::Ordering::Equal))
}`,
  int_eq: `fn int_eq(v: &Value, n: i128) -> bool {
    compare(v, n) == Some(std::cmp::Ordering::Equal)
}`,
};
const HELPER_NEEDS = { below: ['compare'], above: ['compare'], at_most: ['compare'], at_least: ['compare'], int_eq: ['compare'] };

/**
 * Answers the Rust source of the validation module for `doc` (a 3.1 document whose inline structs are already
 * named). `models` lists the model types the generator wrote; each with a schema of the same name gets an
 * implementation of `Validated`.
 */
export function emitValidator({ doc, models, specLabel }) {
  const e = new Emitter(doc);
  const names = Object.keys(e.schemas).sort();
  const fnNames = new Map();
  for (const n of names) {
    const f = e.fnName(n);
    if (fnNames.has(f)) e.problems.push(`the models ${fnNames.get(f)} and ${n} share the check name ${f}`);
    fnNames.set(f, n);
  }
  for (const n of names) {
    e.memberCount = 0;
    e.function(e.fnName(n), e.schemas[n], `#/components/schemas/${n}`);
  }
  if (e.problems.length) fail(e.problems);
  for (const h of [...e.helpers]) for (const need of HELPER_NEEDS[h] ?? []) e.helpers.add(need);

  const out = [];
  out.push(header(specLabel).trimEnd(), '');
  out.push(
    '//! Boundary validation: a JSON value is checked against its model\'s schema in the document before it is',
    '//! decoded, so every pattern, length, bound, count and closed value the schema states holds for a decoded',
    '//! model. The models alone enforce field names, types and enumerations only.',
    '',
    '#![forbid(unsafe_code)]',
    '',
  );
  if (e.regexes.size) out.push('use std::sync::LazyLock;', '');
  if (e.regexes.size) out.push('use regex::Regex;');
  out.push('use serde_json::Value;', '', 'use crate::models;', '');
  out.push(
    '/// Where a JSON value breaks its schema, and the rule it breaks.',
    '#[derive(Clone, Debug, PartialEq, Eq)]',
    'pub struct Violation {',
    '    /// The JSON path of the value: `$` for the whole value, `$.a[0]` below it.',
    '    pub at: String,',
    '    /// The rule the value breaks.',
    "    pub rule: &'static str,",
    '}',
    '',
    'impl std::fmt::Display for Violation {',
    "    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {",
    '        write!(f, "{}: {}", self.at, self.rule)',
    '    }',
    '}',
    '',
    '/// A model whose JSON form a schema of the document constrains.',
    'pub trait Validated {',
    '    /// The model\'s name in the document.',
    "    const NAME: &'static str;",
    '',
    '    /// Checks a JSON value against the model\'s schema.',
    '    fn validate(value: &Value) -> Result<(), Violation>;',
    '}',
    '',
    '/// Checks a JSON value against the schema the document names `name`; `None` when it names none.',
    'pub fn validate(name: &str, value: &Value) -> Option<Result<(), Violation>> {',
    "    let check: fn(&Value, &At<'_>) -> R = match name {",
  );
  for (const n of names) out.push(`        ${quote(n)} => ${e.fnName(n)},`);
  out.push('        _ => return None,', '    };', '    Some(check(value, &At::Root))', '}', '');
  out.push('/// Every schema name of the document, sorted.', `pub const NAMES: &[&str] = &[`);
  for (const n of names) out.push(`    ${quote(n)},`);
  out.push('];', '');
  const enums = names.filter((n) => Array.isArray(e.schemas[n].enum) && e.schemas[n].enum.every((x) => typeof x === 'string'));
  out.push(
    '/// The values of the document\'s string enumerations, by schema name, sorted by name.',
    "pub const ENUMERATIONS: &[(&str, &[&str])] = &[",
  );
  for (const n of enums) out.push(`    (${quote(n)}, &[${e.schemas[n].enum.map(quote).join(', ')}]),`);
  out.push(
    '];',
    '',
    '/// The values of the string enumeration the document names `name`.',
    "pub fn enumeration(name: &str) -> Option<&'static [&'static str]> {",
    '    ENUMERATIONS',
    '        .binary_search_by(|(n, _)| (*n).cmp(name))',
    '        .ok()',
    '        .map(|i| ENUMERATIONS[i].1)',
    '}',
    '',
  );
  out.push(
    '/// Whether every pattern of the document compiles.',
    'pub fn patterns_compile() -> bool {',
    e.regexes.size ? `    [${[...e.regexes.values()].map((r) => `&${r}`).join(', ')}].iter().all(|r| r.is_some())` : '    true',
    '}',
    '',
  );
  const modelSet = new Set(models);
  for (const n of names) {
    if (!modelSet.has(n)) continue;
    out.push(
      `impl Validated for models::${n} {`,
      `    const NAME: &'static str = ${quote(n)};`,
      '',
      '    fn validate(value: &Value) -> Result<(), Violation> {',
      `        ${e.fnName(n)}(value, &At::Root)`,
      '    }',
      '}',
      '',
    );
  }
  out.push(
    'type R = Result<(), Violation>;',
    '',
    '#[derive(Clone, Copy)]',
    "enum At<'a> {",
    '    Root,',
    "    Key(&'a At<'a>, &'a str),",
    "    Index(&'a At<'a>, usize),",
    '}',
    '',
    "impl At<'_> {",
    '    fn render(&self, out: &mut String) {',
    '        match self {',
    "            At::Root => out.push('$'),",
    '            At::Key(parent, key) => {',
    '                parent.render(out);',
    "                out.push('.');",
    '                out.push_str(key);',
    '            }',
    '            At::Index(parent, i) => {',
    '                parent.render(out);',
    '                out.push_str(&format!("[{i}]"));',
    '            }',
    '        }',
    '    }',
    '',
    '    #[cold]',
    "    fn fail(&self, rule: &'static str) -> R {",
    '        let mut at = String::new();',
    '        self.render(&mut at);',
    '        Err(Violation { at, rule })',
    '    }',
    '}',
    '',
  );
  for (const [pattern, name] of e.regexes) {
    out.push(`static ${name}: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(${rustStr(pattern)}).ok());`);
  }
  if (e.regexes.size) out.push('');
  for (const h of Object.keys(HELPERS)) if (e.helpers.has(h)) out.push(HELPERS[h], '');
  out.push(...e.fns.flatMap((f) => [f, '']));
  return out.join('\n');
}
