import assert from "node:assert/strict";
import { test } from "node:test";

import { EXPIRED, LEFT, RECONNECTABLE, closed, failed, said } from "../src/ending.js";

const error = (kind, details) => ({ kind: () => kind, rdcleanpathDetails: () => details });

test("a transport that failed can be tried again, and an end of the desktop cannot", () => {
  for (const code of RECONNECTABLE) assert.ok(closed(code).reconnect, code);
  assert.ok(closed(undefined).reconnect);
  for (const code of [1000, 1002, 1003, 1008, 1009, 4003, 4999]) {
    assert.ok(!closed(code).reconnect, code);
  }
  assert.ok(!said("logged off").reconnect && /logged off/.test(said("logged off").text));
  assert.match(closed(4003).text, /elsewhere/);
  assert.ok(LEFT.reconnect && /keep running/.test(LEFT.text));
});

test("a refusal says what to do", () => {
  const status = (httpStatusCode) => failed(error(4, { httpStatusCode }), 1008);
  assert.equal(status(401), EXPIRED);
  assert.match(EXPIRED.text, /agentrun desktop browser/);
  assert.ok(!status(403).reconnect);
  for (const code of [429, 502, 503, 504]) assert.ok(status(code).reconnect, code);
  // Another certificate: the desktop was closed, or this sandbox is a copy.
  const pin = failed(error(4, { tlsAlertCode: 42, errorCode: 105 }), 1008);
  assert.ok(!pin.reconnect && /closed or copied/.test(pin.text));
  assert.ok(!failed(error(2), 1000).reconnect);
  assert.match(failed(error(5), 1006).text, /may be full/);
  assert.ok(failed(error(0), 4002).reconnect);
  // An error of another library has neither.
  assert.ok(failed(new Error("x"), 1006).reconnect);
});
