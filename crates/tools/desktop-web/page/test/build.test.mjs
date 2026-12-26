import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { brotliDecompressSync, gunzipSync } from "node:zlib";

import { assemble, forms, splitWasm } from "../build.mjs";

const read = (name) => readFileSync(new URL(`../src/${name}`, import.meta.url), "utf8");
const SOURCE = Object.fromEntries(
  ["link.js", "ending.js", "main.js", "style.css", "index.html"].map((name) => [name, read(name)]),
);
const WASM = Buffer.concat([Buffer.from([0, 0x61, 0x73, 0x6d, 1, 0, 0, 0]), Buffer.alloc(40, 7)]);
const BACKEND = `const FA = "data:application/wasm;base64,${WASM.toString("base64")}";\nexport { FA };\n`;
const build = () =>
  assemble(SOURCE, { component: "export {};\n", backend: BACKEND }, "the licence\n", "about\n");

test("every file but the page is named by its digest and named where it is used", () => {
  const files = build();
  for (const [name, bytes] of files) {
    if (["index.html", "LICENSE.txt", "SOURCE.txt"].includes(name)) continue;
    const digest = createHash("sha256").update(bytes).digest("hex");
    assert.ok(name.includes(`.${digest.slice(0, 16)}.`), name);
  }
  const main = [...files.keys()].find((name) => name.startsWith("main."));
  assert.ok(files.get("index.html").toString().includes(`"./${main}"`));
  const text = files.get(main).toString();
  assert.ok(!text.includes('"./link.js"') && !text.includes('"./iron-remote-desktop.js"'));
  const about = files.get("SOURCE.txt").toString();
  for (const name of files.keys()) assert.ok(name === "SOURCE.txt" || about.includes(name), name);
});

test("two builds give the same bytes", () => {
  assert.deepEqual(build(), build());
});

test("the WebAssembly is a file of its own and no address holds it", () => {
  const files = build();
  const wasm = [...files.keys()].find((name) => name.endsWith(".wasm"));
  assert.deepEqual(files.get(wasm), WASM);
  for (const [name, bytes] of files) assert.ok(!bytes.includes("data:application/wasm"), name);
  assert.throws(() => splitWasm("no module"), /0 WebAssembly/);
  assert.throws(() => splitWasm(BACKEND + BACKEND), /2 WebAssembly/);
  assert.throws(() => splitWasm('"data:application/wasm;base64,AAAAAAAA"'), /no WebAssembly/);
});

test("a compressed form is the file, and is there only where it is smaller", () => {
  const text = Buffer.from(SOURCE["main.js"]);
  const { br, gz } = forms(text);
  assert.ok(brotliDecompressSync(br).equals(text) && gunzipSync(gz).equals(text));
  assert.deepEqual(forms(Buffer.from("short")), {});
  const random = createHash("sha512").update("x").digest();
  const noise = Buffer.concat(
    Array.from({ length: 40 }, (_, i) => createHash("sha512").update(random).update(`${i}`).digest()),
  );
  assert.deepEqual(forms(noise), {});
});
