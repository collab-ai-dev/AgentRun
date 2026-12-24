// Builds the directory that the desktop gateway serves (`assets_dir`):
//
//     node build.mjs --out <new directory> [--gateway <agentrun-desktop-gateway>]
//
// The inputs are the files of `src/` and the two packages of the RDP client at the versions and
// digests of `package-lock.json`; no script of a package runs. The same inputs and the same Node
// give the same bytes. With `--gateway`, that gateway's own check loads the result.

import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { cpSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { argv, versions } from "node:process";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";
import { brotliCompressSync, brotliDecompressSync, constants, gunzipSync, gzipSync } from "node:zlib";

const HERE = dirname(fileURLToPath(import.meta.url));
const COMPONENT = "@devolutions/iron-remote-desktop";
const BACKEND = "@devolutions/iron-remote-desktop-rdp";

/** The files of `src/`, in the order of their imports. */
const OWN = ["link.js", "ending.js", "main.js", "style.css", "index.html"];

/** A smaller file is sent as it is. */
const COMPRESS_FROM_BYTES = 1024;

const digest = (bytes) => createHash("sha256").update(bytes).digest("hex");

/** `name.ext` with the beginning of its digest in it: the gateway lets a browser keep such a file
 *  for good, and a new release has new names. */
function named(name, bytes) {
  const dot = name.lastIndexOf(".");
  return `${name.slice(0, dot)}.${digest(bytes).slice(0, 16)}${name.slice(dot)}`;
}

/** Takes the WebAssembly out of the RDP client, which holds it as a `data:` address: as a file of
 *  its own it is compiled while it loads, and the page needs no right to load `data:` addresses. */
export function splitWasm(script) {
  const held = [...script.matchAll(/"data:application\/wasm;base64,([A-Za-z0-9+/=]+)"/g)];
  if (held.length !== 1) throw new Error(`the RDP client holds ${held.length} WebAssembly modules`);
  const wasm = Buffer.from(held[0][1], "base64");
  if (wasm.readUInt32BE(0) !== 0x0061736d) throw new Error("the RDP client's module is no WebAssembly");
  const name = named("rdp.wasm", wasm);
  const address = `new URL("./${name}", import.meta.url).href`;
  return { name, wasm, script: script.replace(held[0][0], () => address) };
}

/** Every file of the directory, by name. `source` has the text of each file of `src/`, `packages`
 *  the text of the two packages' modules, `about` what else SOURCE.txt says. */
export function assemble(source, packages, license, about) {
  const files = new Map();
  /** Puts a file under a name with its digest, once the files it names have theirs. */
  const names = new Map();
  const put = (name, text) => {
    for (const [plain, placed] of names) text = text.replaceAll(`"./${plain}"`, `"./${placed}"`);
    const bytes = Buffer.from(text);
    const placed = name === "index.html" ? name : named(name, bytes);
    names.set(name, placed);
    files.set(placed, bytes);
  };
  const backend = splitWasm(packages.backend);
  files.set(backend.name, backend.wasm);
  put("iron-remote-desktop-rdp.js", backend.script);
  put("iron-remote-desktop.js", packages.component);
  for (const name of OWN) {
    put(name, source[name]);
    const text = files.get(names.get(name)).toString();
    for (const [, target] of text.matchAll(/"\.\/([\w.-]+)"/g)) {
      if (!files.has(target)) throw new Error(`${name} names ${target}, which is not there`);
    }
  }
  files.set("LICENSE.txt", Buffer.from(license));
  const digests = [...files].map(([name, bytes]) => `${digest(bytes)}  ${name}`);
  files.set("SOURCE.txt", Buffer.from(`${about}\n${digests.sort().join("\n")}\n`));
  return files;
}

/** The compressed forms of a file that are worth it, each compared with its original. */
export function forms(bytes) {
  if (bytes.length < COMPRESS_FROM_BYTES) return {};
  const params = {
    [constants.BROTLI_PARAM_QUALITY]: constants.BROTLI_MAX_QUALITY,
    [constants.BROTLI_PARAM_LGWIN]: constants.BROTLI_MAX_WINDOW_BITS,
    [constants.BROTLI_PARAM_SIZE_HINT]: bytes.length,
  };
  const br = brotliCompressSync(bytes, { params });
  const gz = gzipSync(bytes, { level: constants.Z_BEST_COMPRESSION });
  gz[9] = 255; // the system that compressed it, which is no part of the file
  if (!brotliDecompressSync(br).equals(bytes) || !gunzipSync(gz).equals(bytes)) {
    throw new Error("a compressed form is not the file");
  }
  return Object.fromEntries(
    Object.entries({ br, gz }).filter(([, form]) => form.length < bytes.length),
  );
}

/** The two packages, installed as the lock file pins them. */
function install() {
  const dir = mkdtempSync(join(tmpdir(), "desktop-page-"));
  try {
    for (const file of ["package.json", "package-lock.json"]) cpSync(join(HERE, file), join(dir, file));
    const npm = ["ci", "--ignore-scripts", "--no-audit", "--no-fund", "--omit=dev"];
    execFileSync("npm", npm, { cwd: dir, stdio: ["ignore", "ignore", "inherit"] });
    const module = (name, file) => readFileSync(join(dir, "node_modules", name, file), "utf8");
    return {
      component: module(COMPONENT, "iron-remote-desktop.js"),
      backend: module(BACKEND, "iron-remote-desktop-rdp.js"),
    };
  } finally {
    rmSync(dir, { recursive: true });
  }
}

/** Has `gateway` load the directory as it would before it serves. */
function check(gateway, out) {
  const dir = mkdtempSync(join(tmpdir(), "desktop-gateway-"));
  try {
    const config = join(dir, "gateway.toml");
    const text = [
      `assets_dir = ${JSON.stringify(out)}`,
      'browser_origin = "http://localhost:2683"',
      'owner_endpoints = ["http://127.0.0.1:1"]',
    ];
    writeFileSync(config, `${text.join("\n")}\n`);
    execFileSync(gateway, ["--config", config, "--check"], { stdio: "inherit" });
  } finally {
    rmSync(dir, { recursive: true });
  }
}

function main() {
  const { values } = parseArgs({ options: { out: { type: "string" }, gateway: { type: "string" } } });
  if (values.out === undefined) throw new Error("give --out <new directory>");
  const out = resolve(values.out);
  const source = Object.fromEntries(
    OWN.map((name) => [name, readFileSync(join(HERE, "src", name), "utf8")]),
  );
  const lock = JSON.parse(readFileSync(join(HERE, "package-lock.json"), "utf8"));
  const pinned = [COMPONENT, BACKEND].map((name) => {
    const { version, integrity, license } = lock.packages[`node_modules/${name}`];
    return `${name} ${version} (${license}, used under Apache-2.0)\n  ${integrity}`;
  });
  const about = `Built with Node ${versions.node} from this repository's page and:\n${pinned.join("\n")}\n`;
  const license = readFileSync(join(HERE, "../../../../LICENSE"), "utf8");
  const files = assemble(source, install(), license, about);
  // A directory with files of an older build would serve them: only a new one is written.
  mkdirSync(out);
  for (const [name, bytes] of files) {
    writeFileSync(join(out, name), bytes);
    for (const [suffix, form] of Object.entries(forms(bytes))) {
      writeFileSync(join(out, `${name}.${suffix}`), form);
    }
  }
  if (values.gateway !== undefined) check(resolve(values.gateway), out);
}

if (argv[1] !== undefined && resolve(argv[1]) === fileURLToPath(import.meta.url)) main();
