import assert from "node:assert/strict";
import { test } from "node:test";

import { MAX_FRAGMENT_CHARS, isUsable, readLink } from "../src/link.js";

/** The fields that the SDK writes, in the form it writes them. */
const LAUNCH = {
  access: {
    sandbox_id: "ar1-t0a1b2c3-0000000000000000000000001-n0000001",
    data_plane_endpoint: "https://node1.example:7443",
    connect_ticket: "atk1.e30.c2ln",
    certificate_sha256: "ab".repeat(32),
  },
  username: "agentrun-d1",
  password: `Aa1!${"0f".repeat(32)}`,
  ticket_expires_at: 1_800_000_000,
};

const fragment = (value) => Buffer.from(JSON.stringify(value)).toString("base64url");

test("a link is read with and without its #", () => {
  for (const text of [`#${fragment(LAUNCH)}`, fragment(LAUNCH)]) {
    const link = readLink(text);
    assert.equal(link.sandbox, LAUNCH.access.sandbox_id);
    assert.deepEqual(JSON.parse(link.access), LAUNCH.access);
    assert.equal(link.username, LAUNCH.username);
    assert.equal(link.password, LAUNCH.password);
    assert.equal(link.expiresAt, LAUNCH.ticket_expires_at);
  }
});

test("a link that is not whole is none, whatever is wrong with it", () => {
  const { username, ...without } = LAUNCH;
  const wrong = {
    empty: "",
    "no base64url": "a+b/",
    "no JSON": Buffer.from("{").toString("base64url"),
    "no UTF-8": Buffer.from([0x22, 0xff, 0x22]).toString("base64url"),
    null: fragment(null),
    "a missing field": fragment(without),
    "an unknown field": fragment({ ...LAUNCH, origin: "x" }),
    "an unknown field of the access": fragment({ ...LAUNCH, access: { ...LAUNCH.access, x: 1 } }),
    "a password that is no text": fragment({ ...LAUNCH, password: 5 }),
    "an empty user": fragment({ ...LAUNCH, username: "" }),
    "a wrong pin": fragment({ ...LAUNCH, access: { ...LAUNCH.access, certificate_sha256: "ab" } }),
    "an end that is no number": fragment({ ...LAUNCH, ticket_expires_at: "1800000000" }),
    "too long": fragment({ ...LAUNCH, username: "x".repeat(MAX_FRAGMENT_CHARS) }),
  };
  for (const [what, text] of Object.entries(wrong)) assert.equal(readLink(text), null, what);
});

test("a link is usable until its ticket ends", () => {
  const link = readLink(fragment(LAUNCH));
  assert.ok(isUsable(link, LAUNCH.ticket_expires_at - 1));
  assert.ok(!isUsable(link, LAUNCH.ticket_expires_at));
});
