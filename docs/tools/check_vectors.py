#!/usr/bin/env python3
"""Check (or, with --write, produce) the golden vectors of docs/vectors/.

Every encoder and decoder here is written from the page that defines its format,
not from any implementation. A vector is a valid input with its expected decode,
or an invalid input with its expected refusal. The check fails when any vector
does not decode as its expected file says, or when a listed vector is missing.

Standard library only.
"""
import argparse
import base64
import hashlib
import hmac
import ipaddress
import json
import os
import re
import struct
import sys

DOCS = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
VEC = os.path.join(DOCS, "vectors")

# ---------------------------------------------------------------- primitives

def _crc32c_table():
    poly = 0x82F63B78
    table = []
    for i in range(256):
        c = i
        for _ in range(8):
            c = (c >> 1) ^ poly if c & 1 else c >> 1
        table.append(c)
    return table

_CRC = _crc32c_table()


def crc32c(data: bytes) -> int:
    c = 0xFFFFFFFF
    for b in data:
        c = _CRC[(c ^ b) & 0xFF] ^ (c >> 8)
    return c ^ 0xFFFFFFFF


def H(domain: str, *fields: bytes) -> bytes:
    """contracts/identity.md, the shared hash."""
    h = hashlib.sha256()
    for part in (domain.encode("ascii"),) + fields:
        h.update(struct.pack(">Q", len(part)))
        h.update(part)
    return h.digest()


def v8(d: bytes) -> bytes:
    b = bytearray(d[:16])
    b[6] = (d[6] & 0x0F) | 0x80
    b[8] = (d[8] & 0x3F) | 0x80
    return bytes(b)


def v7(t_ms: int, d: bytes) -> bytes:
    b = bytearray(d[:16])
    b[0:6] = t_ms.to_bytes(6, "big")
    b[6] = (d[6] & 0x0F) | 0x70
    b[8] = (d[8] & 0x3F) | 0x80
    return bytes(b)


def keep(s: bytes, d: bytes) -> bytes:
    b = bytearray(d[:16])
    b[0:6] = s[0:6]
    b[6] = (s[6] & 0xF0) | (d[6] & 0x0F)
    b[8] = (s[8] & 0xC0) | (d[8] & 0x3F)
    return bytes(b)


def follow_on(source: bytes, fallback_ms: int, domain: str, *fields: bytes) -> bytes:
    """contracts/identity.md: an operation that follows another keeps a v7 source's hint."""
    d = H(domain, source, *fields)
    return keep(source, d) if source[6] >> 4 == 7 else v7(fallback_ms, d)


B36 = "0123456789abcdefghijklmnopqrstuvwxyz"


def base36(n: int, width: int) -> str:
    out = []
    while n:
        n, r = divmod(n, 36)
        out.append(B36[r])
    s = "".join(reversed(out)) or "0"
    if len(s) > width:
        raise ValueError("too wide")
    return s.rjust(width, "0")


def uuid_bytes(text: str) -> bytes:
    if len(text) != 32 or any(c not in "0123456789abcdef" for c in text):
        raise ValueError("UUID text is 32 lower-case hexadecimal digits")
    return bytes.fromhex(text)


def sandbox_id(tenant: str, ident: bytes, tag: str) -> str:
    return f"ar1-{tenant}-{base36(int.from_bytes(ident, 'big'), 25)}-{tag}"


def parse_sandbox_id(text: str):
    """contracts/identity.md, Sandbox ID validation, in order."""
    if len(text) != 47:
        return {"refused": "invalid_length"}
    if text[3] != "-" or text[12] != "-" or text[38] != "-" or text[0:3] != "ar1":
        return {"refused": "invalid_format"}
    body = text[4:12] + text[13:38] + text[39:47]
    if any(c not in B36 for c in body):
        return {"refused": "invalid_character"}
    value = int(text[13:38], 36)
    if value > (1 << 128) - 1:
        return {"refused": "out_of_range"}
    return {"tenant": text[4:12], "id_hex": value.to_bytes(16, "big").hex(), "tag": text[39:47]}


def strip_nulls(v):
    if isinstance(v, dict):
        return {k: strip_nulls(x) for k, x in v.items() if x is not None}
    if isinstance(v, list):
        return [strip_nulls(x) for x in v]
    return v


def canon(body) -> bytes:
    """contracts/identity.md, canon(body)."""
    def check(v):
        if isinstance(v, float):
            raise ValueError("no floating-point number in a request body")
        if isinstance(v, dict):
            for x in v.values():
                check(x)
        if isinstance(v, list):
            for x in v:
                check(x)
    body = strip_nulls(body)
    check(body)
    return json.dumps(body, sort_keys=True, separators=(",", ":"), ensure_ascii=False).encode("utf-8")


def request_digest(route: str, body) -> str:
    data = b"agentrun-request-v1\x00" + route.encode() + b"\x00" + canon(body)
    return "sha256:" + hashlib.sha256(data).hexdigest()

# ---------------------------------------------------------------- identity

T = "t0a1b2c3"
TAG = "n9x8y7w6"
OP = "0190f1e2d3c47a5b8c6d7e8f90a1b2c3"      # a v7 operation
OP8 = "6f1d2c3b4a5948e7a6b5c4d3e2f10a9b"     # a v8 operation
INST = "0190f000aaaa7bbb8ccc0dddeeeefff0"
EXE = "0190f00011117222833304445555aaaa"


def parse_disk_version_id(text: str):
    """contracts/identity.md, Operations: `dv1-{sandbox}-{uuid}`, checked in the order of the sandbox ID."""
    if len(text) != 84:
        return {"refused": "invalid_length"}
    if text[0:4] != "dv1-" or text[51] != "-":
        return {"refused": "invalid_format"}
    sandbox = parse_sandbox_id(text[4:51])
    if "refused" in sandbox:
        return sandbox
    if any(c not in "0123456789abcdef" for c in text[52:]):
        return {"refused": "invalid_character"}
    return {"sandbox": text[4:51], "tenant": sandbox["tenant"], "tag": sandbox["tag"], "uuid": text[52:]}


def disk_version_id_vectors():
    sid, last = sandbox_id(T, int(OP, 16).to_bytes(16, "big"), TAG), sandbox_id(T, ((1 << 128) - 1).to_bytes(16, "big"), TAG)
    good = f"dv1-{sid}-{OP}"
    valid = [f"dv1-{sandbox_id(T, bytes(16), TAG)}-{'0' * 32}", good, f"dv1-{last}-{'f' * 32}"]
    invalid = [good[:-1], good + "x", good[:52], "dv2" + good[3:], good[:52] + OP.upper(),
               good[:43] + TAG.upper() + good[51:], good[:41] + good[42:] + "a"]
    return {
        "identity/disk-version-id.valid.json": [{"text": t, "expect": parse_disk_version_id(t)} for t in valid],
        "identity/disk-version-id.invalid.json": [{"text": t, "expect": parse_disk_version_id(t)} for t in invalid],
    }


def identity_vectors():
    sid_values = [0, 1, (1 << 128) - 1, int(OP, 16)]
    valid = []
    for v in sid_values:
        text = sandbox_id(T, v.to_bytes(16, "big"), TAG)
        valid.append({"text": text, "expect": parse_sandbox_id(text)})
    too_big = "ar1-" + T + "-" + base36((1 << 128), 25) + "-" + TAG
    invalid = [
        {"text": "ar1-" + T + "-" + "0" * 24 + "-" + TAG, "expect": {"refused": "invalid_length"}},
        {"text": "ar2-" + T + "-" + "0" * 25 + "-" + TAG, "expect": {"refused": "invalid_format"}},
        {"text": "ar1_" + T + "-" + "0" * 25 + "-" + TAG, "expect": {"refused": "invalid_format"}},
        {"text": "ar1-" + T.upper() + "-" + "0" * 25 + "-" + TAG, "expect": {"refused": "invalid_character"}},
        {"text": "ar1-" + T + "-" + "0" * 24 + "+" + "-" + TAG, "expect": {"refused": "invalid_character"}},
        {"text": too_big, "expect": {"refused": "out_of_range"}},
    ]
    op, op8, inst, exe = map(uuid_bytes, (OP, OP8, INST, EXE))
    t_bytes = T.encode("ascii")
    sid = sandbox_id(T, int(OP, 16).to_bytes(16, "big"), TAG)
    accepted = 1767225600123
    derived = [
        {"name": "attempt_id from a v7 operation",
         "inputs": {"tenant": T, "operation": OP, "target_instance": INST, "tag": TAG},
         "expect": sandbox_id(T, keep(op, H("agentrun-create-attempt", t_bytes, op, inst)), TAG)},
        {"name": "attempt_id from a v8 operation",
         "inputs": {"tenant": T, "operation": OP8, "target_instance": INST, "tag": TAG},
         "expect": sandbox_id(T, keep(op8, H("agentrun-create-attempt", t_bytes, op8, inst)), TAG)},
        {"name": "fork child",
         "inputs": {"tenant": T, "operation": OP, "accepted_at_ms": accepted, "slot": 3, "target_instance": INST, "tag": TAG},
         "expect": sandbox_id(T, v7(accepted, H("agentrun-fork-child", t_bytes, op, struct.pack(">Q", accepted), struct.pack(">I", 3), inst)), TAG)},
        {"name": "mutation operation",
         "inputs": {"tenant": T, "resource": sid, "key": "retry-key-1"},
         "expect": v8(H("agentrun-mutation", t_bytes, sid.encode(), b"retry-key-1")).hex()},
        {"name": "mutation operation, same key on another resource",
         "inputs": {"tenant": T, "resource": "templates", "key": "retry-key-1"},
         "expect": v8(H("agentrun-mutation", t_bytes, b"templates", b"retry-key-1")).hex()},
        {"name": "resume attempt",
         "inputs": {"request_operation": OP, "tenancy": 7},
         "expect": v8(H("agentrun-resume-attempt", op, struct.pack(">Q", 7))).hex()},
        {"name": "resume execution",
         "inputs": {"attempt_operation": OP8},
         "expect": v8(H("agentrun-resume-execution", op8)).hex()},
        {"name": "archive artifact",
         "inputs": {"sandbox": sid, "tenancy": 7, "pause_operation": OP},
         "expect": "art1-" + T + "-" + v8(H("agentrun-archive-artifact", sid.encode(), struct.pack(">Q", 7), op)).hex()},
        {"name": "disk version artifact",
         "inputs": {"version": f"dv1-{sid}-{OP}"},
         "expect": "art1-" + T + "-" + v8(H("agentrun-disk-version-artifact", sid.encode(), op)).hex()},
        {"name": "traffic resume",
         "inputs": {"sandbox": sid, "tenancy": 2, "execution": EXE},
         "expect": v8(H("agentrun-traffic-resume", sid.encode(), struct.pack(">Q", 2), exe)).hex()},
        {"name": "own pause",
         "inputs": {"sandbox": sid, "cause": "expiry-pause", "anchor": 1795000000, "attempt": 0},
         "expect": v8(H("agentrun-own-pause", sid.encode(), b"expiry-pause", struct.pack(">q", 1795000000), struct.pack(">I", 0))).hex()},
        {"name": "replica round",
         "inputs": {"sandbox": sid, "tenancy": 2, "round": 5},
         "expect": v8(H("agentrun-replica-round", sid.encode(), struct.pack(">Q", 2), struct.pack(">Q", 5))).hex()},
        {"name": "mutation operation, migration",
         "inputs": {"tenant": T, "resource": "migrations", "key": "mig-1"},
         "expect": v8(H("agentrun-mutation", t_bytes, b"migrations", b"mig-1")).hex()},
        {"name": "handoff pause",
         "inputs": {"migration_operation": OP},
         "expect": v8(H("agentrun-handoff-pause", op)).hex()},
        {"name": "build recorder",
         "inputs": {"tenant": T, "operation": OP, "target_instance": INST, "tag": TAG},
         "expect": sandbox_id(T, keep(op, H("agentrun-build-recorder", t_bytes, op, inst)), TAG)},
        {"name": "local fork child",
         "inputs": {"tenant": T, "operation": OP8, "slot": 2, "node_instance": INST, "tag": TAG},
         "expect": sandbox_id(T, keep(op8, H("agentrun-local-fork-child", t_bytes, op8, struct.pack(">I", 2), inst)), TAG)},
    ] + [
        {"name": "operation artifact, " + purpose,
         "inputs": {"operation": OP8, "purpose": purpose},
         "expect": v8(H("agentrun-operation-artifact", op8, purpose.encode("ascii"))).hex()}
        for purpose in ("fork-source", "startup-checkpoint", "template-publish", "template-publish-startup", "toolkit")
    ] + [
        {"name": "warm refill after a v7 take",
         "inputs": {"source": OP, "fallback_ms": accepted},
         "expect": follow_on(op, accepted, "agentrun-warm-refill").hex()},
        {"name": "warm refill after a v8 take",
         "inputs": {"source": OP8, "fallback_ms": accepted},
         "expect": follow_on(op8, accepted, "agentrun-warm-refill").hex()},
    ]
    bodies = [
        {"route": "sandboxes.pause", "body": {"retention": "archived", "kind": "memory", "archive_after_secs": None}},
        {"route": "sandboxes.pause", "body": {"kind": "memory", "retention": "archived"}},
        {"route": "sandboxes.resize", "body": {"vcpus": 4}},
        {"route": "sandboxes.environment.update", "body": {"mode": "patch", "env": {"Z": "1", "A": "ü"}, "remove": [], "expected_revision": 3, "expected_epoch": "e1"}},
    ]
    digests = [{"route": b["route"], "body": b["body"], "expect": request_digest(b["route"], b["body"])} for b in bodies]
    return {
        "identity/sandbox-id.valid.json": valid,
        "identity/sandbox-id.invalid.json": invalid,
        "identity/derived.valid.json": derived,
        "identity/request-digest.valid.json": digests,
    }


def check_identity(files):
    for item in files["identity/disk-version-id.valid.json"] + files["identity/disk-version-id.invalid.json"]:
        assert parse_disk_version_id(item["text"]) == item["expect"], item
    assert all("refused" not in item["expect"] for item in files["identity/disk-version-id.valid.json"])
    assert all("refused" in item["expect"] for item in files["identity/disk-version-id.invalid.json"])
    for item in files["identity/sandbox-id.valid.json"] + files["identity/sandbox-id.invalid.json"]:
        assert parse_sandbox_id(item["text"]) == item["expect"], item
    for item in files["identity/derived.valid.json"]:
        i = item["inputs"]
        t_bytes = i.get("tenant", T).encode("ascii")
        n = item["name"]
        if n.startswith("attempt_id"):
            op, inst = uuid_bytes(i["operation"]), uuid_bytes(i["target_instance"])
            got = sandbox_id(i["tenant"], keep(op, H("agentrun-create-attempt", t_bytes, op, inst)), i["tag"])
        elif n == "fork child":
            op, inst = uuid_bytes(i["operation"]), uuid_bytes(i["target_instance"])
            got = sandbox_id(i["tenant"], v7(i["accepted_at_ms"], H("agentrun-fork-child", t_bytes, op, struct.pack(">Q", i["accepted_at_ms"]), struct.pack(">I", i["slot"]), inst)), i["tag"])
        elif n.startswith("mutation"):
            got = v8(H("agentrun-mutation", t_bytes, i["resource"].encode(), i["key"].encode())).hex()
        elif n == "resume attempt":
            got = v8(H("agentrun-resume-attempt", uuid_bytes(i["request_operation"]), struct.pack(">Q", i["tenancy"]))).hex()
        elif n == "resume execution":
            got = v8(H("agentrun-resume-execution", uuid_bytes(i["attempt_operation"]))).hex()
        elif n == "archive artifact":
            got = "art1-" + T + "-" + v8(H("agentrun-archive-artifact", i["sandbox"].encode(), struct.pack(">Q", i["tenancy"]), uuid_bytes(i["pause_operation"]))).hex()
        elif n == "disk version artifact":
            v = parse_disk_version_id(i["version"])
            got = "art1-" + v["tenant"] + "-" + v8(H("agentrun-disk-version-artifact", v["sandbox"].encode(), uuid_bytes(v["uuid"]))).hex()
        elif n == "traffic resume":
            got = v8(H("agentrun-traffic-resume", i["sandbox"].encode(), struct.pack(">Q", i["tenancy"]), uuid_bytes(i["execution"]))).hex()
        elif n == "own pause":
            got = v8(H("agentrun-own-pause", i["sandbox"].encode(), i["cause"].encode(), struct.pack(">q", i["anchor"]), struct.pack(">I", i["attempt"]))).hex()
        elif n == "replica round":
            got = v8(H("agentrun-replica-round", i["sandbox"].encode(), struct.pack(">Q", i["tenancy"]), struct.pack(">Q", i["round"]))).hex()
        elif n == "handoff pause":
            got = v8(H("agentrun-handoff-pause", uuid_bytes(i["migration_operation"]))).hex()
        elif n == "build recorder":
            op, inst = uuid_bytes(i["operation"]), uuid_bytes(i["target_instance"])
            got = sandbox_id(i["tenant"], keep(op, H("agentrun-build-recorder", t_bytes, op, inst)), i["tag"])
        elif n == "local fork child":
            op, inst = uuid_bytes(i["operation"]), uuid_bytes(i["node_instance"])
            got = sandbox_id(i["tenant"], keep(op, H("agentrun-local-fork-child", t_bytes, op, struct.pack(">I", i["slot"]), inst)), i["tag"])
        elif n.startswith("operation artifact"):
            got = v8(H("agentrun-operation-artifact", uuid_bytes(i["operation"]), i["purpose"].encode("ascii"))).hex()
        elif n.startswith("warm refill"):
            got = follow_on(uuid_bytes(i["source"]), i["fallback_ms"], "agentrun-warm-refill").hex()
        else:
            raise AssertionError(f"unknown derived vector {n}")
        assert got == item["expect"], (n, got, item["expect"])
    d = files["identity/request-digest.valid.json"]
    for item in d:
        assert request_digest(item["route"], item["body"]) == item["expect"], item
    assert d[0]["expect"] == d[1]["expect"], "field order and nulls must not change a digest"

# ---------------------------------------------------------------- owner lease

LEASE_KEY = bytes(range(32))


def lease_mac(key, version, sandbox, tenant, generation, nonce):
    m = b"agentrun-owner-lease-v1" + bytes([version])
    m += struct.pack(">Q", len(sandbox)) + sandbox.encode()
    if tenant is None:
        m += b"\x00"
    else:
        m += b"\x01" + struct.pack(">Q", len(tenant)) + tenant.encode()
    m += struct.pack(">Q", generation)
    m += struct.pack(">Q", len(nonce)) + nonce.encode()
    return hmac.new(key, m, hashlib.sha256).hexdigest()


def lease_vectors():
    sid = sandbox_id(T, int(OP, 16).to_bytes(16, "big"), TAG)
    nonce = "aa" * 32
    good = {"version": 1, "sandbox_id": sid, "tenant": T, "generation": 5, "nonce": nonce}
    good["signature"] = lease_mac(LEASE_KEY, 1, sid, T, 5, nonce)
    none = dict(good, tenant=None)
    none["signature"] = lease_mac(LEASE_KEY, 1, sid, None, 5, nonce)
    forged = dict(good, generation=6)
    return {"node/owner-lease.valid.json": {"key_hex": LEASE_KEY.hex(), "claims": [
        {"claim": good, "expect": "verifies"},
        {"claim": none, "expect": "verifies"},
        {"claim": forged, "expect": "refused"}]}}


def check_lease(files):
    v = files["node/owner-lease.valid.json"]
    key = bytes.fromhex(v["key_hex"])
    for item in v["claims"]:
        c = item["claim"]
        ok = hmac.compare_digest(lease_mac(key, c["version"], c["sandbox_id"], c["tenant"], c["generation"], c["nonce"]), c["signature"])
        assert ("verifies" if ok else "refused") == item["expect"], item

# ---------------------------------------------------------------- disk delta header

def delta_header(size, sealed, parent_kind, parent_name, level=0, crc_ok=True):
    h = bytearray(4096)
    h[0:8] = b"ARCOW001"
    struct.pack_into("<Q", h, 8, size)
    h[16] = sealed
    h[17] = parent_kind
    name = parent_name.encode()
    struct.pack_into("<H", h, 18, len(name))
    h[22] = level
    h[32:32 + len(name)] = name
    crc = crc32c(bytes(h))
    struct.pack_into("<I", h, 28, crc if crc_ok else crc ^ 1)
    return bytes(h)


def decode_delta_header(b: bytes):
    """node/disks/format.md, Header and Validation."""
    if len(b) != 4096:
        return {"refused": "header_size"}
    if b[0:8] != b"ARCOW001":
        return {"refused": "magic"}
    body = bytearray(b)
    want = struct.unpack_from("<I", b, 28)[0]
    body[28:32] = b"\0\0\0\0"
    if crc32c(bytes(body)) != want:
        return {"refused": "header_crc"}
    size = struct.unpack_from("<Q", b, 8)[0]
    if size == 0 or size % 4096 or size > 256 << 30:
        return {"refused": "size"}
    if b[16] > 1 or b[17] > 2:
        return {"refused": "kind"}
    n = struct.unpack_from("<H", b, 18)[0]
    if not 1 <= n <= 4024:
        return {"refused": "parent_name"}
    name = b[32:32 + n].decode("utf-8")
    if "/" in name or name in (".", ".."):
        return {"refused": "parent_name"}
    if any(b[26:28]) or any(b[32 + n:4056]):
        return {"refused": "reserved"}
    map_len = -(-(-(-size // 4096)) // 4096) * 4096
    crc_len = -(-(4 * map_len // 4096) // 4096) * 4096
    return {"size": size, "sealed": b[16], "parent_kind": b[17], "parent_name": name,
            "level": b[22], "payload_offset": 4096 + map_len + crc_len}

# ---------------------------------------------------------------- memory run table

def run_table(file_size, layers, runs, crc_ok=True):
    t = bytearray(32 + 32 * len(runs))
    t[0:8] = b"ARRUN001"
    struct.pack_into("<IIQ", t, 8, layers, len(runs), file_size)
    for i, (first, length, source, offset) in enumerate(runs):
        struct.pack_into("<QQIIQ", t, 32 + 32 * i, first, length, source, 0, offset)
    crc = crc32c(bytes(t))
    struct.pack_into("<I", t, 24, crc if crc_ok else crc ^ 1)
    return bytes(t)


def decode_run_table(b: bytes):
    """node/memory/layers.md, Run table."""
    if len(b) < 32 or b[0:8] != b"ARRUN001":
        return {"refused": "magic"}
    layers, count, file_size = struct.unpack_from("<IIQ", b, 8)
    if count > 1 << 20 or len(b) != 32 + 32 * count:
        return {"refused": "count"}
    body = bytearray(b)
    want = struct.unpack_from("<I", b, 24)[0]
    body[24:28] = b"\0\0\0\0"
    if crc32c(bytes(body)) != want:
        return {"refused": "crc"}
    runs, end = [], 0
    for i in range(count):
        first, length, source, res, offset = struct.unpack_from("<QQIIQ", b, 32 + 32 * i)
        if res or first % 4096 or length % 4096 or offset % 4096 or length == 0:
            return {"refused": "alignment"}
        if first < end:
            return {"refused": "overlap"}
        if first + length > file_size:
            return {"refused": "bounds"}
        if source != 0xFFFFFFFF and not 1 <= source <= layers:
            return {"refused": "source"}
        if source == 0xFFFFFFFF and offset:
            return {"refused": "zero_offset"}
        end = first + length
        runs.append([first, length, "zero" if source == 0xFFFFFFFF else source, offset])
    return {"layers": layers, "file_size": file_size, "runs": runs}

# ---------------------------------------------------------------- chunk record and bitmap

def chunk_record(chunk: bytes, kind=b"CHNK"):
    return struct.pack("<I", crc32c(chunk)) + kind


def decode_chunk_record(record: bytes, chunk: bytes):
    """artifacts/formats.md, sparse chunk record."""
    if record == b"\0" * 8:
        return {"present": False}
    if record[4:8] == b"FMTC":
        return {"present": True, "kind": "FMTC"}
    if record[4:8] != b"CHNK":
        return {"refused": "kind"}
    if struct.unpack("<I", record[:4])[0] != crc32c(chunk):
        return {"refused": "crc"}
    return {"present": True, "kind": "CHNK"}


def bitmap(pages, owned):
    words = [0] * (-(-pages // 64))
    for p in owned:
        words[p // 64] |= 1 << (p % 64)
    data = b"".join(struct.pack("<Q", w) for w in words)
    return data + struct.pack("<I", crc32c(data))


def decode_bitmap(b: bytes, pages: int):
    """artifacts/formats.md, generation bitmap."""
    n = -(-pages // 64) * 8
    if len(b) != n + 4:
        return {"refused": "length"}
    if struct.unpack("<I", b[n:])[0] != crc32c(b[:n]):
        return {"refused": "crc"}
    owned = [64 * w + i for w in range(n // 8) for i in range(64)
             if struct.unpack_from("<Q", b, 8 * w)[0] >> i & 1]
    if any(p >= pages for p in owned):
        return {"refused": "bits_past_end"}
    return {"owned": owned}

# ---------------------------------------------------------------- network policy

TRANSPORT = {"any": 0, "tcp": 1, "udp": 2, "icmp": 3, "icmpv6": 4}
ALLOW = {"unrestricted": 0, "none": 1, "rules": 2}
AUDIT = {"none": 0, "metadata": 1, "full": 2}


def norm_rule(r):
    if len(r.get("domains", [])) > 16384 or len(r.get("cidrs", [])) > 16384 or len(r.get("ports", [])) > 1024:
        raise ValueError("a rule over its list bounds")
    if not (r.get("domains") or r.get("cidrs")):
        raise ValueError("a rule needs domains or cidrs")
    if r.get("ports") and r["transport"] not in ("tcp", "udp"):
        raise ValueError("ports restrict tcp or udp only")
    doms = set()
    for d in r.get("domains", []):
        d = d.lower().rstrip(".")
        kind = 1 if d.startswith("*.") else 0
        name = d[2:] if kind else d
        labels = name.split(".")
        if not all(l and all(c.isalnum() or c == "-" for c in l) and l[0] != "-" and l[-1] != "-" for l in labels):
            raise ValueError("bad domain label")
        try:
            ipaddress.ip_address(name)
        except ValueError:
            pass
        else:
            raise ValueError("an IP address is no domain")
        doms.add((kind, name))
    nets = []
    for c in r.get("cidrs", []):
        n = ipaddress.ip_network(c, strict=False)
        if n.version == 6 and n.network_address.ipv4_mapped and n.prefixlen >= 96:
            n = ipaddress.ip_network(f"{n.network_address.ipv4_mapped}/{n.prefixlen - 96}")
        nets.append(n)
    v4 = list(ipaddress.collapse_addresses([n for n in nets if n.version == 4]))
    v6 = list(ipaddress.collapse_addresses([n for n in nets if n.version == 6]))
    cidrs = [(4, n.network_address.packed, n.prefixlen) for n in v4] + [(6, n.network_address.packed, n.prefixlen) for n in v6]
    ports = sorted((p["first"], p["last"]) for p in r.get("ports", []))
    merged = []
    for a, b in ports:
        if not 1 <= a <= b <= 65535:
            raise ValueError("bad port range")
        if merged and a <= merged[-1][1] + 1:
            merged[-1] = (merged[-1][0], max(merged[-1][1], b))
        else:
            merged.append((a, b))
    return (TRANSPORT[r["transport"]], tuple(sorted(doms)), tuple(sorted(cidrs)), tuple(merged))


def enc_rules(rules):
    out = struct.pack(">I", len(rules))
    for t, doms, cidrs, ports in rules:
        out += bytes([t]) + struct.pack(">I", len(doms))
        for kind, name in doms:
            out += bytes([kind]) + struct.pack(">I", len(name)) + name.encode("ascii")
        out += struct.pack(">I", len(cidrs))
        for fam, addr, plen in cidrs:
            out += bytes([fam]) + addr + bytes([plen])
        out += struct.pack(">I", len(ports))
        for a, b in ports:
            out += struct.pack(">HH", a, b)
    return out


def policy_bytes(doc):
    """contracts/api/network-policies.md, Canonical bytes."""
    mode = doc["allow"]["mode"]
    rules = doc["allow"].get("rules", [])
    if (mode == "rules") != bool(rules):
        raise ValueError("rules present exactly for mode rules")
    if len(rules) > 1024 or len(doc.get("deny", [])) > 1024:
        raise ValueError("more than 1,024 rules")
    if len(json.dumps(doc, separators=(",", ":")).encode()) > 1 << 20:
        raise ValueError("a serialized document over 1 MiB")
    allow = sorted(set(norm_rule(r) for r in rules))
    deny = sorted(set(norm_rule(r) for r in doc.get("deny", [])))
    out = bytes.fromhex("6167656e7472756e2d6e6574776f726b2d706f6c6963790002") + bytes([ALLOW[mode]])
    if mode == "rules":
        out += enc_rules(allow)
    out += enc_rules(deny) + bytes([AUDIT[doc.get("audit", "none")]])
    return out


def policy_vectors():
    docs = [
        {"allow": {"mode": "none"}, "deny": []},
        {"allow": {"mode": "unrestricted"}, "deny": [{"transport": "any", "cidrs": ["10.0.0.0/8"]}], "audit": "metadata"},
        {"allow": {"mode": "rules", "rules": [
            {"transport": "tcp", "domains": ["API.Example.com.", "*.example.org"], "ports": [{"first": 443, "last": 443}, {"first": 80, "last": 80}, {"first": 81, "last": 90}]},
            {"transport": "udp", "cidrs": ["192.0.2.7/24", "192.0.3.0/24", "::ffff:198.51.100.0/120"]}]}, "deny": []},
    ]
    valid = [{"document": d, "canonical_hex": policy_bytes(d).hex(), "digest": "sha256:" + hashlib.sha256(policy_bytes(d)).hexdigest()} for d in docs]
    invalid = [
        {"document": {"allow": {"mode": "rules", "rules": []}, "deny": []}, "expect": "refused"},
        {"document": {"allow": {"mode": "rules", "rules": [{"transport": "tcp"}]}, "deny": []}, "expect": "refused"},
        {"document": {"allow": {"mode": "rules", "rules": [{"transport": "icmp", "cidrs": ["0.0.0.0/0"], "ports": [{"first": 1, "last": 2}]}]}, "deny": []}, "expect": "refused"},
        {"document": {"allow": {"mode": "rules", "rules": [{"transport": "tcp", "domains": ["a..b"]}]}, "deny": []}, "expect": "refused"},
        {"document": {"allow": {"mode": "none"}, "deny": [{"transport": "any", "domains": ["203.0.113.10"]}]}, "expect": "refused"},
        {"document": {"allow": {"mode": "rules", "rules": [{"transport": "tcp", "cidrs": ["10.0.0.0/33"]}]}, "deny": []}, "expect": "refused"},
        {"document": {"allow": {"mode": "rules", "rules": [{"transport": "tcp", "cidrs": [f"10.{i // 256}.{i % 256}.0/24"]} for i in range(1025)]}, "deny": []}, "expect": "refused"},
    ]
    return {"network-policy/documents.valid.json": valid, "network-policy/documents.invalid.json": invalid}


def check_policy(files):
    for item in files["network-policy/documents.valid.json"]:
        b = policy_bytes(item["document"])
        assert b.hex() == item["canonical_hex"], item
        assert "sha256:" + hashlib.sha256(b).hexdigest() == item["digest"]
    for item in files["network-policy/documents.invalid.json"]:
        try:
            policy_bytes(item["document"])
        except (ValueError, KeyError):
            continue
        raise AssertionError(f"accepted an invalid document: {item}")

# ---------------------------------------------------------------- errors

def error_codes():
    path = os.path.join(DOCS, "contracts", "errors.md")
    rows, inside = [], False
    for line in open(path, encoding="utf-8"):
        if line.startswith("## Public codes"):
            inside = True
            continue
        if inside and line.startswith("## "):
            break
        if inside and line.startswith("| `"):
            cells = [c.strip() for c in line.strip().strip("|").split("|")]
            rows.append({"code": cells[0].strip("`"), "http": cells[1], "retryable": cells[2]})
    return rows

# ---------------------------------------------------------------- pause plan

def pause_plans():
    """The rows of lifecycle/pause-resume.md, The pause plan."""
    path = os.path.join(DOCS, "lifecycle", "pause-resume.md")
    rows, inside = [], False
    for line in open(path, encoding="utf-8"):
        if line.startswith("## The pause plan"):
            inside = True
            continue
        if inside and line.startswith("## "):
            break
        if not inside or not line.startswith("| ") or line.startswith("| `retention` |"):
            continue
        cells = [c.strip() for c in line.strip().strip("|").split("|")]
        words = cells.pop()
        if words.startswith("Local pause; the node archives it N seconds"):
            plan = "local_then_archive"
        elif words == "Local pause, no archive":
            plan = "local"
        elif words.startswith("Archived pause"):
            plan = "archived"
        else:
            plan = words.strip("`").split(" ")[1]
        names = ("retention", "archive_after_secs", "target", "tenant_delay")
        rows.append(dict(zip(names, (c.strip("`") for c in cells), strict=True), plan=plan))
    return rows

# ---------------------------------------------------------------- driver


# ---- Ed25519 (RFC 8032, section 6), for ticket vectors ----

_P = 2 ** 255 - 19
_Q = 2 ** 252 + 27742317777372353535851937790883648493
_D = -121665 * pow(121666, _P - 2, _P) % _P
_SQRT_M1 = pow(2, (_P - 1) // 4, _P)


def _padd(a, b):
    x = (a[1] - a[0]) * (b[1] - b[0]) % _P
    y = (a[1] + a[0]) * (b[1] + b[0]) % _P
    c = 2 * a[3] * b[3] * _D % _P
    d = 2 * a[2] * b[2] % _P
    e, f, g, h = y - x, d - c, d + c, y + x
    return (e * f % _P, g * h % _P, f * g % _P, e * h % _P)


def _pmul(s, pt):
    acc = (0, 1, 1, 0)
    while s > 0:
        if s & 1:
            acc = _padd(acc, pt)
        pt = _padd(pt, pt)
        s >>= 1
    return acc


def _recover_x(y, sign):
    if y >= _P:
        return None
    x2 = (y * y - 1) * pow(_D * y * y + 1, _P - 2, _P) % _P
    if x2 == 0:
        return None if sign else 0
    x = pow(x2, (_P + 3) // 8, _P)
    if (x * x - x2) % _P:
        x = x * _SQRT_M1 % _P
    if (x * x - x2) % _P:
        return None
    if (x & 1) != sign:
        x = _P - x
    return x


_GY = 4 * pow(5, _P - 2, _P) % _P
_GX = _recover_x(_GY, 0)
_G = (_GX, _GY, 1, _GX * _GY % _P)


def _compress(pt):
    zi = pow(pt[2], _P - 2, _P)
    x, y = pt[0] * zi % _P, pt[1] * zi % _P
    return (y | ((x & 1) << 255)).to_bytes(32, "little")


def _decompress(b):
    if len(b) != 32:
        return None
    y = int.from_bytes(b, "little")
    sign = y >> 255
    y &= (1 << 255) - 1
    x = _recover_x(y, sign)
    return None if x is None else (x, y, 1, x * y % _P)


def _expand(seed):
    h = hashlib.sha512(seed).digest()
    a = int.from_bytes(h[:32], "little")
    a &= (1 << 254) - 8
    a |= 1 << 254
    return a, h[32:]


def ed25519_public(seed: bytes) -> bytes:
    return _compress(_pmul(_expand(seed)[0], _G))


def ed25519_sign(seed: bytes, msg: bytes) -> bytes:
    a, prefix = _expand(seed)
    pub = _compress(_pmul(a, _G))
    r = int.from_bytes(hashlib.sha512(prefix + msg).digest(), "little") % _Q
    rs = _compress(_pmul(r, _G))
    h = int.from_bytes(hashlib.sha512(rs + pub + msg).digest(), "little") % _Q
    return rs + ((r + h * a) % _Q).to_bytes(32, "little")


def ed25519_verify(pub: bytes, msg: bytes, sig: bytes) -> bool:
    if len(pub) != 32 or len(sig) != 64:
        return False
    a, r = _decompress(pub), _decompress(sig[:32])
    if a is None or r is None:
        return False
    s = int.from_bytes(sig[32:], "little")
    if s >= _Q:
        return False
    h = int.from_bytes(hashlib.sha512(sig[:32] + pub + msg).digest(), "little") % _Q
    lhs, rhs = _pmul(s, _G), _padd(r, _pmul(h, a))
    return (lhs[0] * rhs[2] - rhs[0] * lhs[2]) % _P == 0 and (lhs[1] * rhs[2] - rhs[1] * lhs[2]) % _P == 0


def _rfc8032_self_test():
    seed = bytes.fromhex("9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60")
    assert ed25519_public(seed).hex() == "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a"
    sig = ed25519_sign(seed, b"")
    assert sig.hex() == ("e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e065224901555fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b")
    assert ed25519_verify(ed25519_public(seed), b"", sig)


# ---- Tickets (contracts/tickets.md) ----

def b64u(b: bytes) -> str:
    return base64.urlsafe_b64encode(b).rstrip(b"=").decode()


def unb64u(t: str) -> bytes:
    if "=" in t or not re.fullmatch(r"[A-Za-z0-9_-]*", t):
        raise ValueError("not unpadded base64url")
    return base64.urlsafe_b64decode(t + "=" * (-len(t) % 4))


TICKET_CLAIMS = {"ver", "kid", "profile", "tenant", "sandbox_id", "port", "iat", "exp"}


def make_ticket(seed: bytes, claims: dict) -> str:
    payload = canon(claims)
    return "atk1." + b64u(payload) + "." + b64u(ed25519_sign(seed, payload))


def with_claims(token: str, claims: dict) -> str:
    """The token with other claims and the old signature."""
    return "atk1." + b64u(canon(claims)) + "." + token.rsplit(".", 1)[1]


def verify_ticket(token: str, keys: dict, now: int, skew: int):
    """Steps 1 to 6 of contracts/tickets.md, Verification. Answers the claims or a refusal code."""
    bad = {"refused": "invalid_capability"}
    if len(token) > 8192 or token.count(".") != 2 or not token.startswith("atk1."):
        return bad
    _, p, g = token.split(".")
    try:
        payload, sig = unb64u(p), unb64u(g)
        claims = json.loads(payload)
    except (ValueError, json.JSONDecodeError):
        return bad
    if not isinstance(claims, dict):
        return bad
    if claims.get("ver") != 1:
        return {"refused": "unsupported_capability_version"}
    if set(claims) - TICKET_CLAIMS:
        return bad
    kid = claims.get("kid")
    if not isinstance(kid, str) or not re.fullmatch(r"[A-Za-z0-9._-]{1,128}", kid):
        return bad
    try:
        parsed = parse_sandbox_id(claims.get("sandbox_id", ""))
    except Exception:
        return bad
    if "refused" in parsed or parsed.get("tenant") != claims.get("tenant"):
        return bad
    if claims.get("profile") not in ("connect", "ingress", "port"):
        return bad
    if (claims["profile"] != "connect") != ("port" in claims):
        return bad
    if "port" in claims and not (isinstance(claims["port"], int) and 1 <= claims["port"] <= 65535):
        return bad
    if not all(isinstance(claims.get(k), int) for k in ("iat", "exp")):
        return bad
    if kid not in keys:
        return bad
    if not ed25519_verify(unb64u(keys[kid]), payload, sig):
        return bad
    if now > claims["exp"] + skew:
        return {"refused": "capability_expired"}
    return {"claims": claims}


def ticket_vectors():
    _rfc8032_self_test()
    seed = hashlib.sha256(b"agentrun-vector-ticket-seed-1").digest()
    other = hashlib.sha256(b"agentrun-vector-ticket-seed-2").digest()
    keys = {"k1": b64u(ed25519_public(seed))}
    sid = sandbox_id(T, int(OP, 16).to_bytes(16, "big"), TAG)
    now = 1767225600
    base = {"ver": 1, "kid": "k1", "profile": "connect", "tenant": T, "sandbox_id": sid, "iat": now - 10, "exp": now + 290}
    ing = dict(base, profile="ingress", port=8080, exp=now + 3600)
    raw = dict(base, profile="port", port=3389, exp=now + 28800)
    ctx = {"keys": keys, "now": now, "skew_secs": 30}

    def case(name, token, expect):
        return dict({"name": name, "token": token, "expect": expect}, **ctx)

    good = make_ticket(seed, base)
    flipped = good[:-2] + ("A" if good[-2] != "A" else "B") + good[-1]
    valid = [
        case("connect", good, {"claims": base}),
        case("ingress", make_ticket(seed, ing), {"claims": ing}),
        case("port", make_ticket(seed, raw), {"claims": raw}),
        case("expired inside the skew", make_ticket(seed, dict(base, exp=now - 20)), {"claims": dict(base, exp=now - 20)}),
    ]
    invalid = [
        case("another ver", make_ticket(seed, dict(base, ver=2)), {"refused": "unsupported_capability_version"}),
        case("unknown kid", make_ticket(seed, dict(base, kid="k9")), {"refused": "invalid_capability"}),
        case("tenant not the sandbox's", make_ticket(seed, dict(base, tenant="t9z9z9z9")), {"refused": "invalid_capability"}),
        case("port on a connect ticket", make_ticket(seed, dict(base, port=80)), {"refused": "invalid_capability"}),
        case("no port on a port ticket", make_ticket(seed, {k: v for k, v in raw.items() if k != "port"}), {"refused": "invalid_capability"}),
        case("another port under the signature", with_claims(make_ticket(seed, raw), dict(raw, port=22)), {"refused": "invalid_capability"}),
        case("unknown profile", make_ticket(seed, dict(base, profile="admin")), {"refused": "invalid_capability"}),
        case("unknown claim", make_ticket(seed, dict(base, node="n1")), {"refused": "invalid_capability"}),
        case("kid outside its characters", make_ticket(seed, dict(base, kid="k 1")), {"refused": "invalid_capability"}),
        case("flipped signature byte", flipped, {"refused": "invalid_capability"}),
        case("signed by another key", make_ticket(other, base), {"refused": "invalid_capability"}),
        case("expired outside the skew", make_ticket(seed, dict(base, exp=now - 31)), {"refused": "capability_expired"}),
        case("oversize", "atk1." + "A" * 8200 + ".AA", {"refused": "invalid_capability"}),
        case("wrong shape", "atk2.e30.AA", {"refused": "invalid_capability"}),
    ]
    return {"tickets/tickets.valid.json": valid, "tickets/tickets.invalid.json": invalid}


def check_tickets(files):
    for item in files["tickets/tickets.valid.json"] + files["tickets/tickets.invalid.json"]:
        got = verify_ticket(item["token"], item["keys"], item["now"], item["skew_secs"])
        assert got == item["expect"], (item["name"], got, item["expect"])


# ---- Forwarded metadata (control-plane/ingress.md) ----

def forwarded_signature(key: bytes, fields: list) -> str:
    mac = hmac.new(key, digestmod=hashlib.sha256)
    for f in [b"agentrun-forwarded-v1"] + [x.encode() for x in fields]:
        mac.update(struct.pack(">Q", len(f)))
        mac.update(f)
    return b64u(mac.digest())


FWD_ORDER = ["at", "client", "scheme", "sandbox_id", "port", "method", "path", "host", "ticket"]


def forwarded_vectors():
    key = hashlib.sha256(b"agentrun-vector-forwarded-key").digest()
    sid = sandbox_id(T, int(OP, 16).to_bytes(16, "big"), TAG)
    m = {"at": "1767225600", "client": "203.0.113.7", "scheme": "https", "sandbox_id": sid, "port": "8080", "method": "GET",
         "path": "/api/items?x=1", "host": "app.example.com", "ticket": "atk1.e30.AA"}
    sig = forwarded_signature(key, [m[k] for k in FWD_ORDER])
    valid = [
        {"name": "signed metadata", "key": key.hex(), "now": 1767225610, "max_age_secs": 30, "fields": m, "signature": sig, "expect": "accepted"},
        {"name": "no Host header", "key": key.hex(), "now": 1767225600, "max_age_secs": 30, "fields": dict(m, host=""),
         "signature": forwarded_signature(key, [dict(m, host="")[k] for k in FWD_ORDER]), "expect": "accepted"},
    ]
    invalid = [
        {"name": "a field changed after signing", "key": key.hex(), "now": 1767225600, "max_age_secs": 30, "fields": dict(m, path="/admin"), "signature": sig, "expect": "refused"},
        {"name": "older than the bound", "key": key.hex(), "now": 1767225631, "max_age_secs": 30, "fields": m, "signature": sig, "expect": "refused"},
        {"name": "ahead of the bound", "key": key.hex(), "now": 1767225569, "max_age_secs": 30, "fields": m, "signature": sig, "expect": "refused"},
    ]
    return {"forwarded-metadata/forwarded.valid.json": valid, "forwarded-metadata/forwarded.invalid.json": invalid}


def check_forwarded(files):
    for item in files["forwarded-metadata/forwarded.valid.json"] + files["forwarded-metadata/forwarded.invalid.json"]:
        f = item["fields"]
        ok = hmac.compare_digest(forwarded_signature(bytes.fromhex(item["key"]), [f[k] for k in FWD_ORDER]), item["signature"])
        ok = ok and abs(item["now"] - int(f["at"])) <= item["max_age_secs"]
        assert ("accepted" if ok else "refused") == item["expect"], item["name"]


# ---- JSON Schema (the subset the contract files use) ----

SCHEMAS = os.path.join(DOCS, "contracts", "schemas")


def load_schema(name):
    return json.load(open(os.path.join(SCHEMAS, name), encoding="utf-8"))


def validate(value, schema, root, path="$"):
    """Raise ValueError at the first place `value` breaks `schema`. Keywords: $ref, type, const, enum, oneOf, not,
    properties, required, additionalProperties, maxProperties, items, minItems, maxItems, uniqueItems, minimum,
    maximum, minLength, maxLength, pattern. Annotations (format, default, description, discriminator) are ignored."""
    if "$ref" in schema:
        name = schema["$ref"].rsplit("/", 1)[-1]
        return validate(value, root["$defs"][name], root, path)
    t = schema.get("type")
    if t is not None:
        kinds = t if isinstance(t, list) else [t]
        ok = {
            "object": isinstance(value, dict), "array": isinstance(value, list), "string": isinstance(value, str),
            "boolean": isinstance(value, bool), "null": value is None,
            "integer": isinstance(value, int) and not isinstance(value, bool),
            "number": isinstance(value, (int, float)) and not isinstance(value, bool),
        }
        if not any(ok[k] for k in kinds):
            raise ValueError(f"{path}: not {t}")
    if "const" in schema and value != schema["const"]:
        raise ValueError(f"{path}: not {schema['const']!r}")
    if "enum" in schema and value not in schema["enum"]:
        raise ValueError(f"{path}: {value!r} not in the enum")
    if "oneOf" in schema:
        n = 0
        for sub in schema["oneOf"]:
            try:
                validate(value, sub, root, path)
                n += 1
            except ValueError:
                pass
        if n != 1:
            raise ValueError(f"{path}: matches {n} of oneOf")
    if "not" in schema:
        try:
            validate(value, schema["not"], root, path)
        except ValueError:
            pass
        else:
            raise ValueError(f"{path}: matches not")
    if isinstance(value, dict):
        props = schema.get("properties", {})
        for k in schema.get("required", []):
            if k not in value:
                raise ValueError(f"{path}: missing {k}")
        extra = schema.get("additionalProperties", True)
        for k, v in value.items():
            if k in props:
                validate(v, props[k], root, f"{path}.{k}")
            elif extra is False:
                raise ValueError(f"{path}: unknown field {k}")
            elif isinstance(extra, dict):
                validate(v, extra, root, f"{path}.{k}")
        if "maxProperties" in schema and len(value) > schema["maxProperties"]:
            raise ValueError(f"{path}: too many properties")
    if isinstance(value, list):
        if "items" in schema:
            for i, v in enumerate(value):
                validate(v, schema["items"], root, f"{path}[{i}]")
        if len(value) < schema.get("minItems", 0) or len(value) > schema.get("maxItems", 1 << 62):
            raise ValueError(f"{path}: item count {len(value)}")
        if schema.get("uniqueItems") and len({json.dumps(v, sort_keys=True) for v in value}) != len(value):
            raise ValueError(f"{path}: items repeat")
    if isinstance(value, (int, float)) and not isinstance(value, bool):
        if "minimum" in schema and value < schema["minimum"]:
            raise ValueError(f"{path}: below {schema['minimum']}")
        if "maximum" in schema and value > schema["maximum"]:
            raise ValueError(f"{path}: above {schema['maximum']}")
    if isinstance(value, str):
        if len(value) < schema.get("minLength", 0) or len(value) > schema.get("maxLength", 1 << 62):
            raise ValueError(f"{path}: length {len(value)}")
        if "pattern" in schema and not re.search(schema["pattern"], value):
            raise ValueError(f"{path}: does not match {schema['pattern']}")


def check_against(schema_file, type_name, value):
    root = load_schema(schema_file)
    validate(value, root["$defs"][type_name], root)


# ---- Guest wire frames (contracts/guest-wire.md) ----

def varint(n):
    out = bytearray()
    while True:
        b = n & 0x7F
        n >>= 7
        out.append(b | (0x80 if n else 0))
        if not n:
            return bytes(out)


def guest_frame_bytes(frame):
    """A control frame: canonical JSON in field 1 (control_json) of the envelope, framed by a 4-byte big-endian length."""
    body = canon(frame)
    envelope = b"\x0a" + varint(len(body)) + body
    return struct.pack(">I", len(envelope)) + envelope


def decode_guest_frame(data: bytes, direction: str):
    if len(data) < 4:
        return {"refused": "short"}
    n = struct.unpack(">I", data[:4])[0]
    if n == 0 or n > 1 << 20:
        return {"refused": "frame_length"}
    if len(data) != 4 + n or data[4] != 0x0A:
        return {"refused": "envelope"}
    i, ln, shift = 5, 0, 0
    while True:
        b = data[i]; i += 1
        ln |= (b & 0x7F) << shift; shift += 7
        if not b & 0x80:
            break
    if i + ln != len(data):
        return {"refused": "envelope"}
    frame = json.loads(data[i:])
    try:
        check_against("agent-operations.schema.json", "HostFrame" if direction == "host" else "GuestFrame", frame)
    except ValueError as e:
        return {"refused": "schema", "at": str(e).split(":")[0]}
    return {"frame": frame}


def guest_wire_vectors():
    sid = sandbox_id(T, int(OP, 16).to_bytes(16, "big"), TAG)
    hello = {"op": "hello", "wire": "1.2"}
    seed = {"op": "hello", "wire": "1.2", "restore": {"machine_id": "4f2c0a9e8b7d4c3a9f1e2d3c4b5a6978", "wall_clock_unix_nanos": 1767225600000000000}}
    ack = {"op": "hello_ack", "wire": "1.2", "agent": "agentrun-agent 1.0.0"}
    ping = {"op": "request", "request_id": 1, "idempotency_key": "probe-1", "request": {"operation": "probe"}}
    alive = {"op": "response", "request_id": 1, "response": {"operation": "alive"}}
    err = {"op": "error", "request_id": 7, "error": {"code": "resource_exhausted", "message": "jobs are full", "retryable": True}}
    keep = {"op": "keepalive"}
    shed = {"op": "request", "request_id": 2, "idempotency_key": "op-1:shed",
            "request": {"operation": "reclaim_guest", "payload": {"generation": 1, "steps": ["stop_reclaim"], "step_budget_ms": 5000}}}
    back = {"op": "request", "request_id": 3, "idempotency_key": "op-2:write-back",
            "request": {"operation": "write_back_block", "payload": {"name": "data"}}}
    off = {"after_secs": 0, "min_growth_mib": 32, "max_cpu_millicores": 50}
    asked = {"after_secs": 120, "min_growth_mib": 32, "max_cpu_millicores": 50}
    rests = dict(seed, wire="1.7", reclaim_min_age_ms=5000, trim_free_lists_secs=10, idle_reclaim=off)
    told = {"op": "hello", "wire": "1.7", "idle_reclaim": asked}
    root = {"op": "request", "request_id": 4, "idempotency_key": "op-3:write-back", "request": {"operation": "write_back_block", "payload": {}}}
    valid = []
    for name, d, f in (("hello", "host", hello), ("hello with a restore seed", "host", seed), ("hello_ack", "guest", ack),
                       ("probe request", "host", ping), ("alive response", "guest", alive), ("a refusal at admission", "guest", err),
                       ("keepalive", "host", keep), ("a startup build's reclaim stop (wire 1.3)", "host", shed),
                       ("the write-back of the data disk (wire 1.5)", "host", back),
                       ("the write-back of the root (wire 1.6)", "host", root),
                       ("the hello of a restore that says both settings of a resting guest (wire 1.7)", "host", rests),
                       ("the hello of a take of stock that asks for its caches back (wire 1.7)", "host", told)):
        valid.append({"name": name, "direction": d, "bytes_hex": guest_frame_bytes(f).hex(), "expect": {"frame": f}})
    # Only a greeting may say more than its reader knows: `later` names that field, which the frame is read without.
    for name, d, f in (("a hello with a field of a later minor", "host", seed), ("a hello_ack with a field of a later minor", "guest", ack)):
        valid.append({"name": name, "direction": d, "bytes_hex": guest_frame_bytes(dict(f, x_later=[1])).hex(),
                      "expect": {"frame": f}, "later": "x_later"})
    bad_key = dict(ping, idempotency_key="k" * 129)
    invalid = [
        {"name": "an unknown op", "direction": "host", "bytes_hex": guest_frame_bytes({"op": "reboot"}).hex(), "expect": {"refused": "schema", "at": "$"}},
        {"name": "an idempotency key of 129 bytes", "direction": "host", "bytes_hex": guest_frame_bytes(bad_key).hex(), "expect": {"refused": "schema", "at": "$"}},
        {"name": "hello with no wire", "direction": "host", "bytes_hex": guest_frame_bytes({"op": "hello"}).hex(), "expect": {"refused": "schema", "at": "$"}},
        {"name": "an idle reclaim with no growth", "direction": "host", "bytes_hex": guest_frame_bytes(dict(told, idle_reclaim=dict(asked, min_growth_mib=0))).hex(), "expect": {"refused": "schema", "at": "$"}},
        {"name": "a look at the free lists past an hour", "direction": "host", "bytes_hex": guest_frame_bytes(dict(told, trim_free_lists_secs=3601)).hex(), "expect": {"refused": "schema", "at": "$"}},
        {"name": "an unknown field in a keepalive", "direction": "host", "bytes_hex": guest_frame_bytes(dict(keep, extra=1)).hex(), "expect": {"refused": "schema", "at": "$"}},
        {"name": "an execution's input as a control frame", "direction": "host",
         "bytes_hex": guest_frame_bytes({"op": "execution_input", "execution_id": 1, "data": "YQ=="}).hex(), "expect": {"refused": "schema", "at": "$"}},
        {"name": "an execution's output as a control frame", "direction": "guest",
         "bytes_hex": guest_frame_bytes({"op": "stdout", "execution_id": 1, "offset": 0, "data": "YQ=="}).hex(), "expect": {"refused": "schema", "at": "$"}},
        {"name": "an unknown field", "direction": "guest", "bytes_hex": guest_frame_bytes(dict(alive, extra=1)).hex(), "expect": {"refused": "schema", "at": "$"}},
        {"name": "a zero length", "direction": "host", "bytes_hex": "00000000", "expect": {"refused": "frame_length"}},
        {"name": "a length over 1 MiB", "direction": "host", "bytes_hex": "00100001" + "0a", "expect": {"refused": "frame_length"}},
    ]
    return {"guest-wire/frames.valid.json": valid, "guest-wire/frames.invalid.json": invalid}


def check_guest_wire(files):
    for item in files["guest-wire/frames.valid.json"] + files["guest-wire/frames.invalid.json"]:
        got = decode_guest_frame(bytes.fromhex(item["bytes_hex"]), item["direction"])
        if "later" in item:
            del got["frame"][item["later"]]
        assert got == item["expect"], (item["name"], got)


# ---- Node control bodies (contracts/node-control.md, schemas/internal-api.schema.json) ----

def node_control_vectors():
    sid = sandbox_id(T, int(OP, 16).to_bytes(16, "big"), TAG)
    valid = [
        {"name": "warm kill", "type": "NodeWarmKillRequest", "body": {"tenant_id": T, "sandbox_id": sid}},
        {"name": "warm list", "type": "NodeWarmListRequest", "body": {"tenant_id": T, "key": "python-3.12"}},
        {"name": "warm list answer", "type": "NodeWarmListResponse", "body": {"sandboxes": [{"sandbox_id": sid, "ready_age_secs": 42, "held_for_offer": False}], "truncated": False}},
        {"name": "archive commit answer", "type": "ArchiveCommitAnswer", "body": {"outcome": "superseded"}},
        {"name": "replica commit answer", "type": "ReplicaCommitAnswer", "body": {"outcome": "stale"}},
        {"name": "copies present", "type": "OriginCopiesRequest", "body": {"names": ["layers/" + "ab" * 32]}},
    ]
    invalid = [
        {"name": "a sandbox ID of another format", "type": "NodeWarmKillRequest", "body": {"tenant_id": T, "sandbox_id": "sb1-" + sid[4:]}},
        {"name": "an unknown field", "type": "NodeWarmKillRequest", "body": {"tenant_id": T, "sandbox_id": sid, "force": True}},
        {"name": "an unknown outcome", "type": "ArchiveCommitAnswer", "body": {"outcome": "maybe"}},
        {"name": "a tenant of 9 characters", "type": "NodeWarmListRequest", "body": {"tenant_id": T + "x", "key": "python-3.12"}},
        {"name": "no names", "type": "OriginCopiesRequest", "body": {"names": []}},
    ]
    return {"node-control/bodies.valid.json": valid, "node-control/bodies.invalid.json": invalid, WHOLE_BODIES: whole_bodies()}


WHOLE_BODIES = "node-control/whole-bodies.valid.json"

# One text of each pattern the schema page uses, for a number of up to six digits.
PATTERN_TEXTS = {
    r"^sha256:[0-9a-f]{64}$": lambda n: f"sha256:{n:064x}",
    r"^[0-9a-f]{64}$": lambda n: f"{n:064x}",
    r"^[0-9a-f]{32}$": lambda n: f"0190f1e2d3c47a5b8c6d{n:012x}",
    r"^[0-9a-f]{40}$": lambda n: f"{n:040x}",
    r"^[0-9a-f]{16}$": lambda n: f"{n:016x}",
    r"^[a-z0-9]{8}$": lambda n: T,
    r"^ar1-[a-z0-9]{8}-[a-z0-9]{25}-[a-z0-9]{8}$": lambda n: sandbox_id(T, int(OP, 16).to_bytes(16, "big"), TAG),
    r"^art1-(pub-)?[a-z0-9]{8}-[0-9a-f]{12}[78][0-9a-f]{3}[89ab][0-9a-f]{15}$": lambda n: f"art1-{T}-{OP[:20]}{n:012x}",
    r"^(blobs/(sha256:[0-9a-f]{64}|uuid7:[0-9a-z]{8}-[0-9a-f]{12}7[0-9a-f]{19})|roots/sha256:[0-9a-f]{64})$": lambda n: f"blobs/sha256:{n:064x}",
    r"^(sha256:[0-9a-f]{64}|uuid7:[0-9a-z]{8}-[0-9a-f]{12}7[0-9a-f]{19})$": lambda n: f"uuid7:{T}-{OP[:20]}{n:012x}",
    r"^(0|[1-9][0-9]{0,19})$": lambda n: str((1 << 53) + n),
    r"^[1-9][0-9]{0,19}$": lambda n: str((1 << 53) + n),
    r"^[1-9][0-9]{0,18}$": lambda n: str((1 << 53) + n),
    r"^(0|[1-9][0-9]{0,4})[.](0|[1-9][0-9]{0,4})$": lambda n: f"1.{n % 65536}",
    r"^(0|[1-9][0-9]{0,4})[.](0|[1-9][0-9]{0,4})[.](0|[1-9][0-9]{0,4})$": lambda n: f"1.{n % 65536}.0",
    r"^/": lambda n: f"/srv/{n}",
    r"^(objects|roots)/": lambda n: f"roots/sha256:{n:064x}.{OP[:20]}{n:012x}",
    r"^dv1-ar1-[a-z0-9]{8}-[a-z0-9]{25}-[a-z0-9]{8}-[0-9a-f]{32}$":
        lambda n: f"dv1-{sandbox_id(T, int(OP, 16).to_bytes(16, 'big'), TAG)}-{OP[:20]}{n:012x}",
    r"^[0-9a-f-]+$": lambda n: f"0190f1e2-d3c4-7a5b-8c6d-{n:012x}",
}


def number_of(path):
    """The number a value is made from: of its own place alone, so an added field moves no other value."""
    return crc32c("/".join(map(str, path)).encode()) % 1000000


class WholeBodies:
    """Bodies with every field of a type, those that may be missing among them. A value is made from its own place, so a
    field that is read in place of another shows. A type that a body has shown whole keeps its required fields after it, and a
    choice between forms takes its forms in turn until each was shown."""

    def __init__(self, root):
        self.root, self.path = root, []
        self.shown, self.turns = set(), {}
        self.inside = {of: self.choices(of) for of in root["$defs"]}

    def choices(self, of):
        """The choices of a type and of the types in it: where each stands, and how many forms it has."""
        found, seen, todo = {}, {of}, [(self.root["$defs"][of], of)]
        while todo:
            schema, at = todo.pop()
            if "$ref" in schema:
                named = schema["$ref"].rsplit("/", 1)[-1]
                if named not in seen:
                    seen.add(named)
                    todo.append((self.root["$defs"][named], named))
            forms = [x for x in schema.get("oneOf", ()) if x.get("type") != "null"]
            if len(forms) > 1:
                found[at] = len(forms)
            todo += [(form, at) for form in forms]
            todo += [(x, f"{at}.{k}") for k, x in schema.get("properties", {}).items()]
            todo += [(schema[k], at) for k in ("items", "additionalProperties") if isinstance(schema.get(k), dict)]
        return found

    def unfinished(self, of):
        return any(self.turns.get(at, 0) < count for at, count in self.inside[of].items())

    def inner(self, step, schema, name, at):
        self.path.append(step)
        found = self.value(schema, name, at)
        self.path.pop()
        return found

    def text(self, schema, name):
        n = number_of(self.path)
        low, high = schema.get("minLength", 0), schema.get("maxLength", 1 << 62)
        if "pattern" in schema and schema["pattern"] in PATTERN_TEXTS:
            return PATTERN_TEXTS[schema["pattern"]](n)
        if schema.get("format") == "uuid":
            return PATTERN_TEXTS["^[0-9a-f]{32}$"](n)
        if schema.get("format") == "uri":
            return f"https://node-{n}.cell.example:7443"
        value = f"{name.replace('_', '-')[:max(1, min(high, 26) - 7)].rstrip('-')}-{n}"[:high]
        return value.ljust(low, "x")

    def number(self, schema):
        n = number_of(self.path)
        if schema.get("type") == "number":
            return n % 100 + 0.5
        low = schema.get("minimum", 0)
        usual = (1 << 40) + n if schema.get("format") == "int64" else 1000 + n
        high = schema.get("maximum", usual)
        return usual if usual <= high else low + n % (high - low + 1)

    def value(self, schema, name, at):
        if "$ref" in schema:
            of = schema["$ref"].rsplit("/", 1)[-1]
            schema = self.root["$defs"][of]
            if of in self.shown and not self.unfinished(of) and "properties" in schema:
                required = schema.get("required", [])
                schema = dict(schema, properties={k: v for k, v in schema["properties"].items() if k in required})
            self.shown.add(of)
            return self.value(schema, name or of, of)
        if "const" in schema:
            return schema["const"]
        if "enum" in schema:
            named = [x for x in schema["enum"] if x is not None]
            return named[number_of(self.path) % len(named)]
        if "oneOf" in schema:
            forms = [x for x in schema["oneOf"] if x.get("type") != "null"]
            turn = self.turns.get(at, 0)
            if len(forms) > 1:
                self.turns[at] = turn + 1
            return self.value(forms[turn % len(forms)], name, at)
        kinds = schema.get("type", "object")
        kind = next(k for k in (kinds if isinstance(kinds, list) else [kinds]) if k != "null")
        if kind == "boolean":
            return True
        if kind in ("integer", "number"):
            return self.number(dict(schema, type=kind))
        if kind == "string":
            return self.text(schema, name)
        if kind == "array":
            count = max(1, schema.get("minItems", 0))
            items = [self.inner(i, schema["items"], name, at) for i in range(count)]
            if schema.get("uniqueItems"):
                items = [x for i, x in enumerate(items) if x not in items[:i]]
            return items
        body = {k: self.inner(k, v, k, f"{at}.{k}") for k, v in schema.get("properties", {}).items()}
        extra = schema.get("additionalProperties")
        if isinstance(extra, dict):
            body["KEY"] = self.inner("KEY", extra, name, at)
        elif extra is True:
            body["any"] = {"thing": [1, None, "text"]}
        return body

    def bodies(self, of):
        """As many bodies as show each form of each choice inside `of`."""
        found = []
        while not found or self.unfinished(of):
            assert len(found) < 64, f"{of}: some form is not reached"
            self.path = [of, len(found) + 1]
            found.append(self.value({"$ref": of}, "", of))
        return found


def whole_bodies():
    """Every type that is no part of another one: the requests, the answers and the records of the store."""
    root = load_schema("internal-api.schema.json")
    named = set()

    def names(value, of):
        for k, v in value.items() if isinstance(value, dict) else enumerate(value):
            if k == "$ref" and v.rsplit("/", 1)[-1] != of:
                named.add(v.rsplit("/", 1)[-1])
            elif isinstance(v, (dict, list)):
                names(v, of)

    for of, schema in root["$defs"].items():
        names(schema, of)
    out, whole = [], WholeBodies(root)
    for of in sorted(set(root["$defs"]) - named):
        for i, body in enumerate(whole.bodies(of)):
            out.append({"name": f"{of} {i + 1}", "type": of, "body": body})
    return out


def check_node_control(files):
    for item in files["node-control/bodies.valid.json"] + files[WHOLE_BODIES]:
        check_against("internal-api.schema.json", item["type"], item["body"])
    for item in files["node-control/bodies.invalid.json"]:
        try:
            check_against("internal-api.schema.json", item["type"], item["body"])
        except ValueError:
            continue
        raise AssertionError(f"accepted an invalid body: {item['name']}")


# ---- Protobuf (a proto3 subset: the contracts' files) ----

SCALARS_VARINT = {"uint32", "uint64", "int32", "int64", "bool"}


SCALAR_TYPES = SCALARS_VARINT | {"sfixed64", "fixed64", "string", "bytes"}


def parse_protos():
    """Messages and enums of every contract .proto, keyed by package-qualified name; field types are resolved to
    qualified names (a bare name is the file's own package's)."""
    messages, enums, pending = {}, {}, []
    for name in sorted(os.listdir(SCHEMAS)):
        if not name.endswith(".proto"):
            continue
        text = re.sub(r"//[^\n]*", "", open(os.path.join(SCHEMAS, name), encoding="utf-8").read())
        pkg = re.search(r"^package ([\w.]+);", text, re.M).group(1)
        for m in re.finditer(r"^enum (\w+) \{(.*?)^\}", text, re.M | re.S):
            enums[f"{pkg}.{m.group(1)}"] = {k: int(v) for k, v in re.findall(r"(\w+)\s*=\s*(\d+)\s*;", m.group(2))}
        for m in re.finditer(r"^message (\w+) \{", text, re.M):
            depth, i = 1, m.end()
            while depth:
                depth += {"{": 1, "}": -1}.get(text[i], 0)
                i += 1
            body = text[m.end():i - 1]
            fields = {}
            for fm in re.finditer(r"(repeated |optional )?(map<\s*(\w+)\s*,\s*([\w.]+)\s*>|[\w.]+)\s+(\w+)\s*=\s*(\d+)\s*;", body):
                label, typ, mk, mv, fname, num = fm.groups()
                if typ.startswith("map<"):
                    fields[fname] = {"num": int(num), "type": "map", "key": mk, "value": mv, "repeated": True}
                else:
                    fields[fname] = {"num": int(num), "type": typ, "repeated": label == "repeated ", "optional": label == "optional "}
            for blk in re.findall(r"oneof \w+ \{(.*?)\}", body, re.S):
                for f in re.findall(r"\s(\w+)\s*=", blk):
                    fields[f]["optional"] = fields[f]["arm"] = True
            messages[f"{pkg}.{m.group(1)}"] = fields
            pending.append((pkg, fields))
    known = set(messages) | set(enums)
    for pkg, fields in pending:
        for f in fields.values():
            for k in ("type", "value"):
                t = f.get(k)
                if t is None or t == "map" or t in SCALAR_TYPES:
                    continue
                full = t if t in known else f"{pkg}.{t}"
                if full not in known:
                    raise ValueError(f"unknown type {t} in {pkg}")
                f[k] = full
    return messages, enums


def _key(num, wt):
    return varint((num << 3) | wt)


def _zigless(v, typ):
    return v & ((1 << 64) - 1) if typ in ("int32", "int64") and v < 0 else v


def pb_encode(mname, value, msgs, enums):
    """Encode a dict (bytes as hex, enums by name) with fields in field-number order; proto3 defaults are not written
    unless the field is `optional` or a oneof member."""
    out = bytearray()
    fields = msgs[mname]
    for fname, f in sorted(fields.items(), key=lambda kv: kv[1]["num"]):
        if fname not in value:
            continue
        v = value[fname]
        if f["type"] == "map":
            for k in sorted(v):
                entry = pb_scalar_field(1, f["key"], k, msgs, enums) + pb_scalar_field(2, f["value"], v[k], msgs, enums)
                out += _key(f["num"], 2) + varint(len(entry)) + entry
            continue
        items = v if f["repeated"] else [v]
        if f["repeated"] and (f["type"] in SCALARS_VARINT or f["type"] in enums):
            packed = b"".join(varint(_zigless(enums[f["type"]][x] if f["type"] in enums else int(x), f["type"])) for x in items)
            if packed:
                out += _key(f["num"], 2) + varint(len(packed)) + packed
            continue
        for x in items:
            if not f["repeated"] and not f.get("optional") and x in (0, False, "", None) and f["type"] not in msgs:
                continue
            out += pb_scalar_field(f["num"], f["type"], x, msgs, enums)
    return bytes(out)


def pb_scalar_field(num, typ, x, msgs, enums):
    if typ in msgs:
        b = pb_encode(typ, x, msgs, enums)
        return _key(num, 2) + varint(len(b)) + b
    if typ in enums:
        return _key(num, 0) + varint(enums[typ][x])
    if typ in SCALARS_VARINT:
        return _key(num, 0) + varint(_zigless(int(x), typ))
    if typ in ("sfixed64", "fixed64"):
        return _key(num, 1) + struct.pack("<q" if typ == "sfixed64" else "<Q", x)
    if typ == "string":
        b = x.encode()
        return _key(num, 2) + varint(len(b)) + b
    if typ == "bytes":
        b = bytes.fromhex(x)
        return _key(num, 2) + varint(len(b)) + b
    raise ValueError(f"type {typ}")


def _read_varint(data, i):
    n, shift = 0, 0
    for k in range(10):
        if i >= len(data):
            raise ValueError("truncated")
        b = data[i]; i += 1
        n |= (b & 0x7F) << shift; shift += 7
        if not b & 0x80:
            return n, i
    raise ValueError("varint over 10 bytes")


def pb_decode(mname, data, msgs, enums):
    """Decode into the dict form pb_encode takes; unknown fields are skipped; a wire type that does not fit a known field,
    a truncated value or a varint over 10 bytes is refused (ValueError)."""
    fields = {f["num"]: (n, f) for n, f in msgs[mname].items()}
    rev = {e: {v: k for k, v in vals.items()} for e, vals in enums.items()}
    out, i = {}, 0
    while i < len(data):
        key, i = _read_varint(data, i)
        num, wt = key >> 3, key & 7
        if wt == 0:
            raw, i = _read_varint(data, i)
        elif wt == 1:
            if i + 8 > len(data):
                raise ValueError("truncated")
            raw, i = data[i:i + 8], i + 8
        elif wt == 2:
            ln, i = _read_varint(data, i)
            if i + ln > len(data):
                raise ValueError("truncated")
            raw, i = data[i:i + ln], i + ln
        elif wt == 5:
            if i + 4 > len(data):
                raise ValueError("truncated")
            raw, i = data[i:i + 4], i + 4
        else:
            raise ValueError(f"wire type {wt}")
        if num not in fields:
            continue
        name, f = fields[num]
        typ = f["type"]
        def scalar(t, w, r):
            if t in msgs:
                if w != 2: raise ValueError("wire type")
                return pb_decode(t, r, msgs, enums)
            if t in enums:
                if w != 0: raise ValueError("wire type")
                return rev[t].get(r, r)
            if t in SCALARS_VARINT:
                if w != 0: raise ValueError("wire type")
                if t == "bool": return bool(r)
                if t in ("int32", "int64") and r >= 1 << 63: return r - (1 << 64)
                return r
            if t in ("sfixed64", "fixed64"):
                if w != 1: raise ValueError("wire type")
                return struct.unpack("<q" if t == "sfixed64" else "<Q", r)[0]
            if t == "string":
                if w != 2: raise ValueError("wire type")
                return r.decode()
            if t == "bytes":
                if w != 2: raise ValueError("wire type")
                return r.hex()
            raise ValueError(t)
        if typ == "map":
            entry = pb_decode_map_entry(f, raw, msgs, enums)
            out.setdefault(name, {}).update(entry)
        elif f["repeated"] and wt == 2 and (typ in SCALARS_VARINT or typ in enums):
            j, vals = 0, []
            while j < len(raw):
                r, j = _read_varint(raw, j)
                vals.append(scalar(typ, 0, r))
            out.setdefault(name, []).extend(vals)
        elif f["repeated"]:
            out.setdefault(name, []).append(scalar(typ, wt, raw))
        else:
            out[name] = scalar(typ, wt, raw)
    return out


def pb_decode_map_entry(f, raw, msgs, enums):
    tmp = {"key": {"num": 1, "type": f["key"], "repeated": False}, "value": {"num": 2, "type": f["value"], "repeated": False}}
    msgs = dict(msgs, __entry__=tmp)
    e = pb_decode("__entry__", raw, msgs, enums)
    return {e.get("key", ""): e.get("value", "")}


# The messages that one end of a channel or a call sends the other.
WHOLE_MESSAGES = {
    "fact-plane": ["agentrun.node.v1." + m for m in ("FactRequest", "NodeFact")],
    "placement": ["agentrun.placement.v1." + m for m in (
        "SchedulerFrame", "NodeFrame", "TryCreateRequest", "CreateWithOfferRequest", "TakeWarmRequest", "QueryOperationRequest",
        "QueryOperationReply", "CancelCreateRequest", "CancelCreateReply", "CreateReply")],
}


def whole_messages(name, msgs, enums):
    """Messages with every field of a type; a type with a choice has one for each of its arms, and inside a message the
    arms take turns. A value is made from its own place, so a field that is read in place of another shows."""
    turns = {}

    def scalar(field, typ, path):
        i = number_of(path)
        if typ in msgs:
            return message(typ, path)
        if typ in enums:
            values = [k for k, v in enums[typ].items() if v]
            return values[i % len(values)]
        if typ == "string":
            known = {"node_id": "node-a", "tenant_id": T, "sandbox_id": sandbox_id(T, int(OP, 16).to_bytes(16, "big"), TAG), "node_tag": TAG}
            if field in known:
                return known[field]
            return f"0190f1e2d3c47a5b8c6d{i:012x}" if field.endswith(("_id", "_uid")) else f"{field.replace('_', '-')}-{i}"
        if typ == "bytes":
            return f"{i:032x}"
        if typ == "bool":
            return True
        return (1 << 40) + i if typ.endswith("64") else 1000 + i

    def message(typ, path, arm=None):
        out, arms = {}, [f for f, d in msgs[typ].items() if d.get("arm")]
        if arms and arm is None:
            turns[typ] = turns.get(typ, -1) + 1
            arm = arms[turns[typ] % len(arms)]
        for f, d in msgs[typ].items():
            if d.get("arm") and f != arm:
                continue
            at = path + [f]
            if d["type"] == "map":
                out[f] = {scalar(f, d["key"], at + ["key"]): scalar(f, d["value"], at + ["value"])}
            elif d["repeated"]:
                inner = [x for x in msgs.get(d["type"], {}).values() if x.get("arm")]
                out[f] = [scalar(f, d["type"], at + [i]) for i in range(max(2, len(inner)))]
            else:
                out[f] = scalar(f, d["type"], at)
        return out

    short = re.sub(r"(?<!^)(?=[A-Z])", " ", name.rsplit(".", 1)[-1]).lower()
    arms = [f for f, d in msgs[name].items() if d.get("arm")]
    # Every arm of a choice further down is seen too.
    for arm in arms or [None]:
        yield f"a whole {short}" + (f": {arm}" if arm else ""), message(name, [name, arm], arm)


def proto_vectors():
    msgs, enums = parse_protos()
    v1 = {"major": 1, "minor": 0}
    sid_key = int(OP, 16).to_bytes(16, "big").hex()
    cases = {
        "fact-plane": [
            ("agentrun.node.v1.FactRequest", "subscribe", {"subscribe": {"version": v1, "consumer_id": "scheduler-1", "roster_cursor": 0, "sections": ["STATE_SECTION_TOTALS", "STATE_SECTION_HOST"]}}),
            ("agentrun.node.v1.NodeFact", "a roster delta", {"sequence": 7, "roster": {"from_seq": 3, "to_seq": 9, "upserts": [{"sandbox_key": sid_key, "tenant_ordinal": 0, "state": "SANDBOX_STATE_RUNNING", "expires_at_bucket": 1767226200, "tenancy": 1, "seq": 9}], "count": 1, "digest": "00" * 16}}),
            ("agentrun.node.v1.NodeFact", "a compressed state", {"sequence": 8, "compressed": {"kind": "FACT_KIND_STATE", "uncompressed_bytes": 600, "data": "789c"}}),
        ],
        "placement": [
            ("agentrun.placement.v1.SchedulerFrame", "hello", {"sequence": 1, "hello": {"version": v1, "scheduler_instance_id": INST, "node_id": "node-a", "instance_uid": EXE, "stream_epoch": 3, "sections": ["STATE_SECTION_TOTALS"]}}),
            ("agentrun.placement.v1.CreateReply", "a rejection", {"operation_id": OP, "rejected": {"operation_id": OP, "code": "REJECTION_CODE_NODE_BUSY", "phase": "REJECTION_PHASE_DIRECT_CREATE", "retry_after_ms": 250}}),
        ],
        "peer-transport": [
            ("agentrun.peer.v1.RangeRead", "a range read", {"version": v1, "request_id": OP, "artifact_id": "art1-" + T + "-" + OP, "manifest_digest": "ab" * 32, "blob": "memory", "object": "sha256:" + "cd" * 32, "object_size": 1 << 20, "first_chunk": 2, "chunk_count": 4, "offset": 32768, "length": 65536, "tenant_id": T, "max_returned_bytes": 65536, "deadline_ms": 2000, "priority": "RANGE_PRIORITY_FOREGROUND"}),
            ("agentrun.peer.v1.RangeRead", "a range read of an object that its writer named", {"version": v1, "request_id": OP, "manifest_digest": "ab" * 32, "blob": "rootfs", "object": "uuid7:" + T + "-" + OP, "object_size": 1 << 20, "first_chunk": 0, "chunk_count": 1, "offset": 0, "length": 16384, "tenant_id": T, "max_returned_bytes": 16384, "deadline_ms": 2000, "priority": "RANGE_PRIORITY_FOREGROUND"}),
            ("agentrun.peer.v1.RangeAnswer", "a busy answer", {"version": v1, "request_id": OP, "status": "READ_STATUS_BUSY", "retryable": True}),
            ("agentrun.peer.v1.RangeAnswer", "an answer that the provider does not hold the object", {"version": v1, "request_id": OP, "status": "READ_STATUS_NOT_HELD"}),
        ],
        "node-channels": [
            ("agentrun.remote.v1.Request", "the remote channel's hello", {"version": v1, "hello": {}}),
            ("agentrun.net.v1.ToNet", "the network channel's unroute", {"version": v1, "unroute": {"sandbox_id": sandbox_id(T, int(OP, 16).to_bytes(16, "big"), TAG)}}),
            ("agentrun.net.v1.ToNet", "a usage ask with the TAP's counters", {"version": v1, "usage": {"ask": 5, "key": {"network_epoch": "e1", "mark": 4097}, "counters": {"rx_bytes": 1048576, "rx_packets": 900, "tx_bytes": 65536, "tx_packets": 120}}}),
        ],
    }
    wrong_wire = {"fact-plane": ("agentrun.node.v1.FactAck", "0a0100"), "placement": ("agentrun.placement.v1.SchedulerFrame", "0a0100"),
                  "peer-transport": ("agentrun.peer.v1.RangeAnswer", "1a0100"), "node-channels": ("agentrun.remote.v1.Version", "0a0100")}
    files = {}
    for contract, items in cases.items():
        # The value is stored in its canonical form: proto3 writes no zero of a plain field, so none comes back.
        valid = []
        for m, n, v in items:
            b = pb_encode(m, v, msgs, enums)
            valid.append({"name": n, "message": m, "value": pb_decode(m, b, msgs, enums), "bytes_hex": b.hex()})
        for m in WHOLE_MESSAGES.get(contract, ()):
            for n, v in whole_messages(m, msgs, enums):
                b = pb_encode(m, v, msgs, enums)
                valid.append({"name": n, "message": m, "value": pb_decode(m, b, msgs, enums), "bytes_hex": b.hex()})
        first = bytes.fromhex(valid[0]["bytes_hex"])
        invalid = [
            {"name": "a truncated length-delimited field", "message": items[0][0], "bytes_hex": first[:-1].hex(), "expect": "refused"},
            {"name": "a varint of 11 bytes", "message": items[0][0], "bytes_hex": "08" + "ff" * 10 + "01", "expect": "refused"},
            {"name": "wire type 2 for a varint or enum field", "message": wrong_wire[contract][0], "bytes_hex": wrong_wire[contract][1], "expect": "refused"},
        ]
        files[f"{contract}/messages.valid.json"] = valid
        files[f"{contract}/messages.invalid.json"] = invalid
    return files


def check_protos(files):
    msgs, enums = parse_protos()
    for contract in ("fact-plane", "placement", "peer-transport", "node-channels"):
        for item in files[f"{contract}/messages.valid.json"]:
            assert pb_encode(item["message"], item["value"], msgs, enums).hex() == item["bytes_hex"], item["name"]
            assert pb_decode(item["message"], bytes.fromhex(item["bytes_hex"]), msgs, enums) == item["value"], item["name"]
        for item in files[f"{contract}/messages.invalid.json"]:
            try:
                pb_decode(item["message"], bytes.fromhex(item["bytes_hex"]), msgs, enums)
            except (ValueError, IndexError):
                continue
            raise AssertionError(f"{contract}: decoded an invalid message: {item['name']}")


# ---- Disk delta files, chain index, device descriptor (node/disks/format.md) ----

def _round4k(n):
    return (n + 4095) // 4096 * 4096


def delta_layout(size):
    blocks = (size + 4095) // 4096
    map_len = _round4k(blocks)
    crc_len = _round4k(4 * map_len // 4096)
    return blocks, map_len, crc_len, 4096 + map_len + crc_len


def sealed_delta_segments(size, parent_kind, parent_name, owned, payload):
    """A sealed delta as sparse segments: header, the complete map, the map CRCs, and payload blocks (block -> 4096 bytes)."""
    blocks, map_len, crc_len, off = delta_layout(size)
    m = bytearray(map_len)
    for b, v in owned.items():
        m[b] = v
    crcs = bytearray(crc_len)
    for page in range(map_len // 4096):
        struct.pack_into("<I", crcs, 4 * page, crc32c(bytes(m[page * 4096:(page + 1) * 4096])))
    segs = [{"offset": 0, "hex": delta_header(size, 1, parent_kind, parent_name).hex()},
            {"offset": 4096, "hex": bytes(m).hex()}, {"offset": 4096 + map_len, "hex": bytes(crcs).hex()}]
    for b, data in sorted(payload.items()):
        segs.append({"offset": off + b * 4096, "hex": data.hex()})
    return {"size": size, "file_length": off + size, "segments": segs}


def read_sealed_delta(vec, parent_block):
    """Open the sparse file, validate header and map CRCs, and read every block through the parent (block -> bytes)."""
    size = vec["size"]
    blocks, map_len, crc_len, off = delta_layout(size)
    data = {}
    for seg in vec["segments"]:
        data[seg["offset"]] = bytes.fromhex(seg["hex"])
    head = decode_delta_header(data[0])
    if "refused" in head:
        return head
    m, crcs = data[4096], data[4096 + map_len]
    for page in range(map_len // 4096):
        if crc32c(m[page * 4096:(page + 1) * 4096]) != struct.unpack_from("<I", crcs, 4 * page)[0]:
            return {"refused": "map_crc"}
    out = {}
    for b in range(blocks):
        v = m[b]
        if v > 2:
            return {"refused": "map_byte"}
        if v == 0:
            out[b] = parent_block(b)
        elif v == 2:
            out[b] = bytes(4096)
        else:
            out[b] = data.get(off + b * 4096, bytes(4096))
    return {"blocks": out}


def disk_vectors():
    size = 1 << 20
    merged = bytes([0x11]) * 100 + bytes([0xAB]) * 512 + bytes([0x11]) * (4096 - 612)
    pw = sealed_delta_segments(size, 0, "base.raw", {1: 1}, {1: merged})
    pw.update({"name": "a partial write over an inherited block", "parent": {"kind": "raw", "every_byte": "11"},
               "expect": {"block_sha256": {"0": hashlib.sha256(bytes([0x11]) * 4096).hexdigest(), "1": hashlib.sha256(merged).hexdigest()},
                          "map": {"1": 1}, "payload_offset": 12288}})
    zd = sealed_delta_segments(size, 1, "parent.delta", {0: 2, 1: 2}, {})
    zd.update({"name": "a zero over older data", "parent": {"kind": "sealed delta owning blocks 0 and 1", "every_byte": "5a"},
               "expect": {"block_sha256": {"0": hashlib.sha256(bytes(4096)).hexdigest(), "1": hashlib.sha256(bytes(4096)).hexdigest(),
                                           "2": hashlib.sha256(bytes([0x5a]) * 4096).hexdigest()}, "map": {"0": 2, "1": 2}, "payload_offset": 12288}})
    # A chain index of a 1 MiB chain of two sealed files: block 0 owned by file 1 (newest), block 5 an owned zero.
    owner_pages = ((size + 4095) // 4096 + 4095) // 4096
    idx = bytearray(4096)
    idx[0:8] = b"ARCIX001"
    struct.pack_into("<Q", idx, 8, size)
    idx[16] = 2
    struct.pack_into("<QQ", idx, 64, 1001, 1000)
    idx[320] = 0x01
    owners = bytearray(4096)
    owners[0], owners[5] = 1, 255
    crcs = bytearray(_round4k(4 * owner_pages))
    struct.pack_into("<I", crcs, 0, crc32c(bytes(owners)))
    struct.pack_into("<I", idx, 20, crc32c(bytes(idx)))
    index = bytes(idx) + bytes(crcs) + bytes(owners)
    # A device descriptor of a 1 GiB device named "dev0" with no metadata.
    name = b"dev0"
    d = bytearray(80 + len(name))
    d[0:8] = b"ARCDB001"
    struct.pack_into("<QQQ", d, 8, 1 << 30, (259 << 20) | 3, 42)
    d[32:64] = bytes.fromhex("ab" * 32)
    struct.pack_into("<HI", d, 64, len(name), 0)
    d[80:] = name
    struct.pack_into("<I", d, 76, crc32c(bytes(d)))
    # A dirty set of one slot of 128 pages, pages 0, 63, 64 and 127 written (vmm/firecracker.md).
    ds = bytearray(b"ARDIRTY1") + struct.pack("<QQ", 4096, 1)
    ds += struct.pack("<II", 0, 0) + struct.pack("<QQQQ", 0, 128 * 4096, 0x7f0000000000, 2)
    ds += struct.pack("<QQ", (1 << 0) | (1 << 63), (1 << 0) | (1 << 63))
    bad_pad = bytearray(ds); bad_pad[24 + 4] = 1
    return {
        "disk/partial-write.valid.json": pw, "disk/zero-over-data.valid.json": zd,
        "disk/chain-index.valid.bin": index,
        "disk/chain-index.valid.expected.json": {"size": size, "count": 2, "inodes": [1001, 1000], "owners": {"0": 1, "5": 255}, "other": 0},
        "disk/device-descriptor.valid.bin": bytes(d),
        "disk/device-descriptor.valid.expected.json": {"size": 1 << 30, "device_number": (259 << 20) | 3, "disk_sequence": 42, "content": "ab" * 32, "name": "dev0", "metadata_len": 0},
        "vmm/dirty-set.valid.bin": bytes(ds),
        "vmm/dirty-set.valid.expected.json": {"page_size": 4096, "slots": [{"slot": 0, "guest_address": 0, "size": 524288, "host_address": 0x7f0000000000, "written_pages": [0, 63, 64, 127]}]},
        "vmm/dirty-set.invalid-padding.bin": bytes(bad_pad),
        "vmm/dirty-set.invalid-padding.expected.json": {"refused": "padding"},
    }


def decode_chain_index(b):
    if b[0:8] != b"ARCIX001":
        return {"refused": "magic"}
    h = bytearray(b[:4096]); want = struct.unpack_from("<I", h, 20)[0]; h[20:24] = b"\0" * 4
    if crc32c(bytes(h)) != want:
        return {"refused": "header_crc"}
    size, count = struct.unpack_from("<Q", b, 8)[0], b[16]
    owner_pages = ((size + 4095) // 4096 + 4095) // 4096
    o = 4096 + _round4k(4 * owner_pages)
    owners = {}
    for page in range(owner_pages):
        if not b[320 + page // 8] >> (page % 8) & 1:
            continue
        chunk = b[o + page * 4096:o + (page + 1) * 4096]
        if crc32c(chunk) != struct.unpack_from("<I", b, 4096 + 4 * page)[0]:
            return {"refused": "page_crc"}
        for i, v in enumerate(chunk):
            if v and not (1 <= v <= count or v == 255):
                return {"refused": "owner"}
            if v:
                owners[str(page * 4096 + i)] = v
    inodes = [x for x in struct.unpack_from("<32Q", b, 64) if x]
    return {"size": size, "count": count, "inodes": inodes, "owners": owners, "other": 0}


def decode_device_descriptor(b):
    if b[0:8] != b"ARCDB001":
        return {"refused": "magic"}
    n = struct.unpack_from("<H", b, 64)[0]
    h = bytearray(b[:80 + n]); want = struct.unpack_from("<I", h, 76)[0]; h[76:80] = b"\0" * 4
    if crc32c(bytes(h)) != want:
        return {"refused": "header_crc"}
    size, dev, seq = struct.unpack_from("<QQQ", b, 8)
    return {"size": size, "device_number": dev, "disk_sequence": seq, "content": b[32:64].hex(), "name": b[80:80 + n].decode(),
            "metadata_len": struct.unpack_from("<I", b, 66)[0]}


def decode_dirty_set(b):
    if b[0:8] != b"ARDIRTY1":
        return {"refused": "magic"}
    page, count = struct.unpack_from("<QQ", b, 8)
    if page == 0 or page & (page - 1):
        return {"refused": "page_size"}
    if count > 4096:
        return {"refused": "slots"}
    i, slots = 24, []
    for _ in range(count):
        slot, pad = struct.unpack_from("<II", b, i)
        if pad:
            return {"refused": "padding"}
        ga, sz, ha, words = struct.unpack_from("<QQQQ", b, i + 8)
        i += 40
        if sz % page or words != (sz // page + 63) // 64:
            return {"refused": "words"}
        bits = struct.unpack_from(f"<{words}Q", b, i); i += 8 * words
        pages = [w * 64 + k for w, x in enumerate(bits) for k in range(64) if x >> k & 1]
        slots.append({"slot": slot, "guest_address": ga, "size": sz, "host_address": ha, "written_pages": pages})
    if i != len(b):
        return {"refused": "trailing"}
    return {"page_size": page, "slots": slots}


# ---- What a version store keeps of a version (node/disks/versions.md) ----

RECORD_KEYS = ["id", "sequence", "cuts", "source", "taken_at_ms", "labels", "keep", "durability", "expires_at_ms", "upload_refused", "amendments"]


def validate_version_record(text):
    """A record: one JSON object with its keys in the order of the page, no space, and what is absent left out."""
    r = json.loads(text)
    check_keys(r, RECORD_KEYS, RECORD_KEYS[:8], "record")
    if "refused" in parse_disk_version_id(r["id"]) or r["source"] not in ("call", "schedule"):
        raise ValueError("record: id or source")
    if not r["cuts"] or [d for d in ("root", "data") if d in r["cuts"]] != list(r["cuts"]):
        raise ValueError("record: cuts")
    for cut in r["cuts"].values():
        check_keys(cut, ["head", "size_bytes"], ["head", "size_bytes"], "cut")
    where = r["durability"]
    if where.get("state") == "durable":
        check_keys(where, ["state", "chain"], ["state", "chain"], "durability")
        check_keys(where["chain"], ["document", "layers"], ["document"], "chain")
        for layer in where["chain"].get("layers", []):
            check_keys(layer, ["level", "blocks"], ["level"], "layer")
    else:
        check_keys(where, ["state"], ["state"], "durability")
        if where["state"] not in ("local", "uploading"):
            raise ValueError("record: state")
    if r.get("upload_refused", "failed") not in ("over_quota", "failed") or r.get("amendments", 1) == 0:
        raise ValueError("record: upload_refused or amendments")
    if list(r["labels"]) != sorted(r["labels"]) or compact(r).decode() != text:
        raise ValueError("record: another spelling")
    return r


def block_set(runs):
    return b"".join(struct.pack("<QQ", first, end) for first, end in runs)


def decode_block_set(b: bytes):
    if len(b) % 16:
        return {"refused": "length"}
    runs = [struct.unpack_from("<QQ", b, at) for at in range(0, len(b), 16)]
    for i, (first, end) in enumerate(runs):
        if first >= end or (i and runs[i - 1][1] >= first):
            return {"refused": "runs"}
    return {"runs": [list(run) for run in runs]}


def disk_version_vectors():
    vid = f"dv1-{sandbox_id(T, int(OP, 16).to_bytes(16, 'big'), TAG)}-{OP}"
    digest = lambda seed: "sha256:" + hashlib.sha256(seed).hexdigest()
    data = {"head": "c12.d1.cow", "size_bytes": 1 << 32}
    local = {"id": vid, "sequence": 12, "cuts": {"data": data}, "source": "call", "taken_at_ms": 1766900000000,
             "labels": {"step": "12"}, "keep": False, "durability": {"state": "local"}}
    chain = {"document": digest(b"document"), "layers": [{"level": 1}, {"level": 0, "blocks": digest(b"blocks")}]}
    durable = dict(local, source="schedule", keep=True, durability={"state": "durable", "chain": chain},
                   expires_at_ms=1767504800000, amendments=3)
    both = dict(local, cuts={"root": {"head": "c12.r1.cow", "size_bytes": 1 << 33}, "data": data}, labels={"a": "", "b": "é"})
    records = [("a local version of the data disk", local), ("a durable one with every field but a refusal", durable),
               ("one of both disks", both), ("one on its way", dict(local, durability={"state": "uploading"})),
               ("one that was refused", dict(local, upload_refused="over_quota")),
               ("a durable one whose layers are not known", dict(local, durability={"state": "durable", "chain": {"document": digest(b"document")}}))]
    text = compact(local).decode()
    bad = [("a field that nobody knows", text[:-1] + ',"later":1}'),
           ("one in a cut", text.replace('"size_bytes":4294967296', '"size_bytes":4294967296,"later":1')),
           ("one in the state", text.replace('"state":"local"', '"state":"local","later":1')),
           ("a disk that nobody knows", text.replace('"cuts":{"data"', '"cuts":{"swap"')),
           ("a state that nobody knows", text.replace('"state":"local"', '"state":"lost"')),
           ("no taken_at_ms", text.replace('"taken_at_ms":1766900000000,', "")),
           ("a durable one without its chain", text.replace('"state":"local"', '"state":"durable"')),
           ("an ID of another format", text.replace("dv1-", "dv2-")),
           ("half of a record", text[:len(text) // 2])]
    sets = [("no block", []), ("two runs", [(1, 3), (5, 6)]), ("a block past 2^32", [(1 << 40, (1 << 40) + 1)])]
    bad_sets = [("15 bytes", block_set([(1, 3)])[:15]), ("an empty run", block_set([(3, 3)])), ("a run backwards", block_set([(4, 3)])),
                ("two runs that touch", block_set([(1, 3), (3, 4)])), ("runs out of order", block_set([(5, 6), (1, 2)]))]
    return {
        "disk-versions/record.valid.json": [{"name": n, "record": r, "encoding": compact(r).decode()} for n, r in records],
        "disk-versions/record.invalid.json": [{"name": n, "encoding": t} for n, t in bad],
        "disk-versions/block-set.valid.json": [{"name": n, "bytes_hex": block_set(r).hex(), "expect": {"runs": [list(x) for x in r]}} for n, r in sets],
        "disk-versions/block-set.invalid.json": [{"name": n, "bytes_hex": b.hex(), "expect": decode_block_set(b)} for n, b in bad_sets],
    }


def check_disk_versions(files):
    for item in files["disk-versions/record.valid.json"]:
        assert validate_version_record(item["encoding"]) == item["record"], item["name"]
    for item in files["disk-versions/record.invalid.json"]:
        try:
            validate_version_record(item["encoding"])
        except (ValueError, KeyError):
            continue
        raise AssertionError(f"accepted an invalid record: {item['name']}")
    for item in files["disk-versions/block-set.valid.json"] + files["disk-versions/block-set.invalid.json"]:
        assert decode_block_set(bytes.fromhex(item["bytes_hex"])) == item["expect"], item["name"]
    assert all("refused" in item["expect"] for item in files["disk-versions/block-set.invalid.json"])


def check_disk(files):
    for name, fill in (("disk/partial-write.valid.json", None), ("disk/zero-over-data.valid.json", None)):
        v = files[name]
        parent = bytes.fromhex(v["parent"]["every_byte"]) * 4096
        got = read_sealed_delta(v, lambda b: parent)
        assert "refused" not in got, (name, got)
        for b, digest in v["expect"]["block_sha256"].items():
            assert hashlib.sha256(got["blocks"][int(b)]).hexdigest() == digest, (name, b)
        assert delta_layout(v["size"])[3] == v["expect"]["payload_offset"], name
    for stem, dec in (("disk/chain-index.valid", decode_chain_index), ("disk/device-descriptor.valid", decode_device_descriptor),
                      ("vmm/dirty-set.valid", decode_dirty_set), ("vmm/dirty-set.invalid-padding", decode_dirty_set)):
        assert dec(files[stem + ".bin"]) == files[stem + ".expected.json"], stem


# ---- Artifact manifest and chain documents (artifacts/README.md, artifacts/formats.md) ----

def compact(doc):
    """Compact JSON in the dict's own key order: the documents' encoding (not the sorted `canon`)."""
    return json.dumps(doc, separators=(",", ":"), ensure_ascii=False).encode()


HEX64 = re.compile(r"^[0-9a-f]{64}$")


def check_keys(obj, keys, required, where):
    if not isinstance(obj, dict):
        raise ValueError(f"{where}: not an object")
    for k in obj:
        if k not in keys:
            raise ValueError(f"{where}: unknown key {k}")
    for k in required:
        if k not in obj:
            raise ValueError(f"{where}: missing {k}")
    if [k for k in keys if k in obj] != list(obj):
        raise ValueError(f"{where}: keys out of order")


def validate_manifest(m):
    check_keys(m, ["version", "artifact_id", "kind", "tenant_id", "parent", "blobs"], ["version", "artifact_id", "kind", "tenant_id", "parent", "blobs"], "manifest")
    if m["version"] != 1 or m["kind"] not in ("rootfs", "snapshot", "toolkit"):
        raise ValueError("manifest: version or kind")
    if not re.fullmatch(r"art1-(pub-)?([a-z0-9]{8})-[0-9a-f]{32}", m["artifact_id"]) or m["artifact_id"].split("-")[-2] != m["tenant_id"]:
        raise ValueError("manifest: artifact_id or tenant")
    if m["parent"] is not None and not HEX64.match(m["parent"]):
        raise ValueError("manifest: parent")
    blobs = m["blobs"]
    if not 1 <= len(blobs) <= 16384:
        raise ValueError("manifest: blob count")
    names = [b.get("name") for b in blobs]
    if names != sorted(names) or len(set(names)) != len(names) or len({b.get("digest") for b in blobs}) != len(blobs):
        raise ValueError("manifest: blobs unsorted or repeated")
    for b in blobs:
        check_keys(b, ["name", "digest", "size", "media_type"], ["name", "digest", "size", "media_type"], "blob")
        parts = b["name"].split("/")
        if len(b["name"].encode()) > 240 or any(p in ("", ".", "..") for p in parts) or any(ord(c) < 0x20 or c == "\\" for c in b["name"]):
            raise ValueError("blob: name")
        if not HEX64.match(b["digest"]) or not 0 <= b["size"] <= 1 << 40:
            raise ValueError("blob: digest or size")


def printable(text):
    return 1 <= len(text) <= 256 and all(0x20 <= ord(c) <= 0x7e for c in text)


def validate_block_document(d):
    keys = ["major", "minimum_reader_major", "subject", "logical_block_size", "virtual_size", "filesystem", "root", "lowers",
            "writable_upper", "writable_upper_alignment", "max_layer_depth", "producer", "bootstrap", "prefetch"]
    check_keys(d, keys, keys[:-1], "disk chain document")
    if d["major"] != 2 or d["minimum_reader_major"] > 2 or not HEX64.match(d["subject"]):
        raise ValueError("disk chain document: major or subject")
    bs = d["logical_block_size"]
    if bs & (bs - 1) or not 512 <= bs <= 65536 or d["virtual_size"] <= 0 or d["virtual_size"] % bs:
        raise ValueError("disk chain document: geometry")
    if d["writable_upper"] != "sparse_bitmap_wal" or d["writable_upper_alignment"] & (d["writable_upper_alignment"] - 1) or d["writable_upper_alignment"] < bs:
        raise ValueError("disk chain document: upper")
    if not 1 <= len(d["lowers"]) <= min(d["max_layer_depth"], 128):
        raise ValueError("disk chain document: layer count")
    for l in d["lowers"]:
        lk = ["media_type", "digest", "encoded_size", "payload", "layer_size", "index", "index_entries"]
        check_keys(l, lk, lk, "layer")
        if not HEX64.match(l["digest"]) or not 1 <= l["index_entries"] <= 67108864 or l["index"]["length"] != 16 * l["index_entries"]:
            raise ValueError("layer: digest or index")
        payload, index = l["payload"], l["index"]
        if payload["length"] < 1 or payload["offset"] + payload["length"] > l["encoded_size"]:
            raise ValueError("layer: payload")
        if l["layer_size"] < 8192 or index["offset"] + index["length"] > l["layer_size"]:
            raise ValueError("layer: size")
        if not printable(l["media_type"]):
            raise ValueError("layer: media type")
    sizes = {l["digest"]: l["encoded_size"] for l in d["lowers"]}
    for b in d["bootstrap"]:
        end = b["extent"]["offset"] + b["extent"]["length"]
        if b["object"] not in sizes or b["extent"]["length"] < 1 or end > sizes[b["object"]]:
            raise ValueError("disk chain document: bootstrap extent")
    if not d["bootstrap"] or not 1 <= len(d["producer"]) <= 256 or len(d.get("prefetch", [])) > 4096:
        raise ValueError("disk chain document: bootstrap, producer or prefetch")
    if "prefetch" in d and not d["prefetch"]:
        raise ValueError("disk chain document: an empty prefetch is left out")
    if len(compact(d)) > 1 << 20:
        raise ValueError("disk chain document: over 1 MiB")


def assembly_digest(d):
    body = compact({"major": d["major"], "logical_block_size": d["logical_block_size"], "virtual_size": d["virtual_size"], "lowers": d["lowers"]})
    return "sha256:" + hashlib.sha256(b"agentrun-disk-assembly\0" + body).hexdigest()


def validate_memory_document(d):
    keys = ["major", "minimum_reader_major", "subject", "geometry", "vmm", "generations", "state", "max_generation_depth", "producer", "prefetch"]
    check_keys(d, keys, keys, "memory chain document")
    if d["major"] != 2 or not re.fullmatch(r"art1-(pub-)?[a-z0-9]{8}-[0-9a-f]{32}", d["subject"]):
        raise ValueError("memory chain document: major or subject")
    g = d["geometry"]
    check_keys(g, ["page_size", "regions"], ["page_size", "regions"], "geometry")
    if g["page_size"] != 4096:
        raise ValueError("geometry: page size")
    end, total = -1, 0
    for r in g["regions"]:
        check_keys(r, ["guest_base", "len"], ["guest_base", "len"], "region")
        if r["guest_base"] % 4096 or r["len"] % 4096 or r["len"] == 0 or r["guest_base"] <= end:
            raise ValueError("geometry: regions")
        end, total = r["guest_base"] + r["len"] - 1, total + r["len"]
    if not 1 <= total <= 2 << 40:
        raise ValueError("geometry: total")
    check_keys(d["vmm"], ["backend", "snapshot_format", "cpu_template"], ["backend", "snapshot_format", "cpu_template"], "vmm")
    if not all(printable(text) for text in d["vmm"].values()):
        raise ValueError("vmm: a name")
    # A handoff's round alone names no VMM, and so no state.
    if (d["state"]["size"] == 0) != (d["vmm"]["backend"] == "rounds"):
        raise ValueError("state: size")
    if not 1 <= len(d["generations"]) <= min(d["max_generation_depth"], 64) or d["max_generation_depth"] <= 0:
        raise ValueError("memory chain document: generations")
    for gen in d["generations"]:
        check_keys(gen, ["owned", "zero", "data", "owned_pages", "zero_pages"], ["owned", "zero", "data", "owned_pages", "zero_pages"], "generation")
        enc = gen["data"].get("encoding")
        want = {"empty": ["encoding"], "raw": ["encoding", "object"], "zfile_lz4": ["encoding", "object", "index", "frame_bytes"],
                "zfile_zstd": ["encoding", "object", "index", "frame_bytes"]}.get(enc)
        if want is None:
            raise ValueError("generation: encoding")
        check_keys(gen["data"], want, want, "data")
        if enc.startswith("zfile") and gen["data"]["frame_bytes"] != 65536:
            raise ValueError("generation: frame size")
        size = (gen["owned_pages"] - gen["zero_pages"]) * 4096
        if not 1 <= gen["owned_pages"] <= total // 4096 or size < 0:
            raise ValueError("generation: pages")
        if enc == "raw" and (size == 0 or gen["data"]["object"]["size"] != size):
            raise ValueError("generation: raw size")
        frames = -(-size // 65536)
        if enc.startswith("zfile") and (frames == 0 or gen["data"]["object"]["size"] < 1024 + 9 * frames
                                        or gen["data"]["index"]["size"] != 1024 + 4 * frames):
            raise ValueError("generation: compressed size")
    if len(d["prefetch"]) > 16384:
        raise ValueError("memory chain document: prefetch")


def manifest_vectors():
    obj = lambda mt, seed, size: {"media_type": mt, "digest": hashlib.sha256(seed).hexdigest(), "size": size}
    aid = "art1-" + T + "-" + OP
    man = {"version": 1, "artifact_id": aid, "kind": "snapshot", "tenant_id": T, "parent": None,
           "blobs": [{"name": "memory/state", "digest": hashlib.sha256(b"state").hexdigest(), "size": 4096, "media_type": "application/octet-stream"},
                     {"name": "rootfs/delta", "digest": hashlib.sha256(b"delta").hexdigest(), "size": 1 << 20, "media_type": "application/octet-stream"}]}
    layer = {"media_type": "application/vnd.agentrun.layer.v1.tar", "digest": hashlib.sha256(b"layer").hexdigest(), "encoded_size": 1 << 22,
             "payload": {"offset": 512, "length": (1 << 22) - 1024}, "layer_size": 1 << 30, "index": {"offset": 4096, "length": 16 * 256}, "index_entries": 256}
    block = {"major": 2, "minimum_reader_major": 2, "subject": hashlib.sha256(b"image").hexdigest(), "logical_block_size": 4096, "virtual_size": 1 << 30,
             "filesystem": {"kind": "ext4", "block_size": 4096, "incompat_features": 0x2C2, "ro_compat_features": 0x46B}, "root": {"kind": "disk"},
             "lowers": [layer], "writable_upper": "sparse_bitmap_wal", "writable_upper_alignment": 4096, "max_layer_depth": 16,
             "producer": "agentrun-remote-image 1.0.0", "bootstrap": [{"object": layer["digest"], "extent": {"offset": 0, "length": 65536}}]}
    gen = {"owned": obj("application/vnd.agentrun.bitmap.v1", b"owned", 32772), "zero": obj("application/vnd.agentrun.bitmap.v1", b"zero", 32772),
           "data": {"encoding": "raw", "object": obj("application/octet-stream", b"pages", 1 << 29)}, "owned_pages": 262144, "zero_pages": 131072}
    mem = {"major": 2, "minimum_reader_major": 2, "subject": aid, "geometry": {"page_size": 4096, "regions": [{"guest_base": 0, "len": 1 << 30}]},
           "vmm": {"backend": "firecracker", "snapshot_format": "firecracker-14", "cpu_template": "T2S"}, "generations": [gen],
           "state": obj("application/octet-stream", b"vmstate", 65536), "max_generation_depth": 8, "producer": "agentrun 1.0.0", "prefetch": []}
    def valid(doc, extra=None):
        v = {"document": doc, "encoding": compact(doc).decode(), "digest": "sha256:" + hashlib.sha256(compact(doc)).hexdigest()}
        if extra:
            v.update(extra)
        return v
    unsorted = dict(man, blobs=list(reversed(man["blobs"])))
    return {
        "artifacts/manifest.valid.json": valid(man),
        "artifacts/manifest.invalid.json": [{"name": "blobs not sorted", "document": unsorted}, {"name": "an unknown field", "document": dict(man, recovery={})},
                                            {"name": "a tenant not the artifact's", "document": dict(man, tenant_id="t9z9z9z9")},
                                            {"name": "a blob name with ..", "document": dict(man, blobs=[dict(man["blobs"][0], name="memory/../x")])}],
        "artifacts/block-manifest.valid.json": valid(block, {"assembly_digest": assembly_digest(block)}),
        "artifacts/block-manifest.invalid.json": [{"name": "a block size of 1000", "document": dict(block, logical_block_size=1000)},
                                                  {"name": "no lower", "document": dict(block, lowers=[])},
                                                  {"name": "an index length that is not 16 per entry", "document": dict(block, lowers=[dict(layer, index_entries=255)])},
                                                  {"name": "an empty prefetch written", "document": dict(block, prefetch=[])},
                                                  {"name": "a layer file shorter than its two records", "document": dict(block, lowers=[dict(layer, layer_size=8191)])},
                                                  {"name": "an empty payload", "document": dict(block, lowers=[dict(layer, payload={"offset": 512, "length": 0})])},
                                                  {"name": "a media type with a line break", "document": dict(block, lowers=[dict(layer, media_type="application/x\n")])},
                                                  {"name": "a bootstrap extent of no layer", "document": dict(block, bootstrap=[{"object": block["subject"], "extent": {"offset": 0, "length": 65536}}])},
                                                  {"name": "an empty bootstrap extent", "document": dict(block, bootstrap=[{"object": layer["digest"], "extent": {"offset": 0, "length": 0}}])},
                                                  {"name": "a bootstrap extent past its object", "document": dict(block, bootstrap=[{"object": layer["digest"], "extent": {"offset": 1 << 22, "length": 1}}])}],
        "artifacts/memory-manifest.valid.json": valid(mem),
        "artifacts/memory-manifest.invalid.json": [{"name": "a page size of 8192", "document": dict(mem, geometry={"page_size": 8192, "regions": mem["geometry"]["regions"]})},
                                                   {"name": "no prefetch key", "document": {k: v for k, v in mem.items() if k != "prefetch"}},
                                                   {"name": "overlapping regions", "document": dict(mem, geometry={"page_size": 4096, "regions": [{"guest_base": 0, "len": 8192}, {"guest_base": 4096, "len": 4096}]})},
                                                   {"name": "frames of 16 KiB", "document": dict(mem, generations=[dict(gen, data={"encoding": "zfile_lz4", "object": gen["data"]["object"], "index": gen["owned"], "frame_bytes": 16384})])},
                                                   {"name": "a generation that owns no page", "document": dict(mem, generations=[gen, dict(gen, data={"encoding": "empty"}, owned_pages=0, zero_pages=0)])},
                                                   {"name": "raw data of no page", "document": dict(mem, generations=[dict(gen, data={"encoding": "raw", "object": obj("application/octet-stream", b"", 0)}, zero_pages=262144)])},
                                                   {"name": "an empty state of a VMM", "document": dict(mem, state=obj("application/octet-stream", b"", 0))},
                                                   {"name": "a state of a handoff's round", "document": dict(mem, vmm={"backend": "rounds", "snapshot_format": "rounds", "cpu_template": "rounds"})},
                                                   {"name": "a VMM's name with a control character", "document": dict(mem, vmm=dict(mem["vmm"], cpu_template="T2S\n"))}],
    }


def check_manifests(files):
    for stem, val in (("artifacts/manifest", validate_manifest), ("artifacts/block-manifest", validate_block_document), ("artifacts/memory-manifest", validate_memory_document)):
        v = files[stem + ".valid.json"]
        val(v["document"])
        assert compact(v["document"]).decode() == v["encoding"], stem
        assert "sha256:" + hashlib.sha256(v["encoding"].encode()).hexdigest() == v["digest"], stem
        if "assembly_digest" in v:
            assert assembly_digest(v["document"]) == v["assembly_digest"], stem
        for item in files[stem + ".invalid.json"]:
            try:
                val(item["document"])
            except ValueError:
                continue
            raise AssertionError(f"{stem}: accepted {item['name']}")


# ---- LSMT layer file and ZFile (artifacts/formats.md) ----

LSMT_MAGIC1 = bytes.fromhex("657e63d29444084ca2d2c8ec4fcfae8a")
ZF_MAGIC1 = bytes.fromhex("74756a692e797966404 16c6962616261".replace(" ", ""))


def lsmt_record(flags, index_offset, entries, vsize):
    r = bytearray(4096)
    struct.pack_into("<Q", r, 0, 0x0002_0100_544D_534C)
    r[8:24] = LSMT_MAGIC1
    struct.pack_into("<IIQQQ", r, 24, 390, flags, index_offset, entries, vsize)
    r[132] = r[133] = 1
    return bytes(r)


def lsmt_mapping(offset, length, media_offset, zeroed=False):
    lo = offset | (length << 50)
    hi = media_offset | ((1 << 55) if zeroed else 0)
    return struct.pack("<QQ", lo, hi)


def decode_lsmt(b):
    def rec(r):
        if struct.unpack_from("<Q", r, 0)[0] != 0x0002_0100_544D_534C or r[8:24] != LSMT_MAGIC1:
            raise ValueError("magic")
        size, flags, off, n, vs = struct.unpack_from("<IIQQQ", r, 24)
        if size != 390:
            raise ValueError("size")
        return flags, off, n, vs
    try:
        hf, _, _, vs = rec(b[:4096])
        tf, off, n, tvs = rec(b[-4096:])
    except ValueError as e:
        return {"refused": str(e)}
    if hf & 1 == 0 or tf & 6 != 6 or vs != tvs or vs % 512:
        return {"refused": "flags"}
    maps = []
    for i in range(n):
        lo, hi = struct.unpack_from("<QQ", b, off + 16 * i)
        m = {"offset": lo & ((1 << 50) - 1), "length": lo >> 50, "media_offset": hi & ((1 << 55) - 1), "zeroed": bool(hi >> 55 & 1)}
        if hi >> 56:
            return {"refused": "tag"}
        if not m["zeroed"]:
            m["sha256"] = hashlib.sha256(b[m["media_offset"] * 512:(m["media_offset"] + m["length"]) * 512]).hexdigest()
        maps.append(m)
    return {"virtual_size": vs, "mappings": maps}


_CRC_TABLE = []
for _i in range(256):
    _c = _i
    for _ in range(8):
        _c = (_c >> 1) ^ 0x82F63B78 if _c & 1 else _c >> 1
    _CRC_TABLE.append(_c)


def crc32c_raw(seed, data):
    """CRC32C started from `seed` as its internal state, with no final complement (upstream's raw form)."""
    c = seed
    for x in data:
        c = _CRC_TABLE[(c ^ x) & 0xFF] ^ (c >> 8)
    return c


def lz4_literals(data):
    """An LZ4 block of one literal-only sequence: valid LZ4, compressing nothing."""
    n = len(data)
    out = bytearray([(min(n, 15) << 4)])
    if n >= 15:
        r = n - 15
        while r >= 255:
            out.append(255); r -= 255
        out.append(r)
    return bytes(out) + data


def lz4_decode(src, limit):
    out, i = bytearray(), 0
    while i < len(src):
        tok = src[i]; i += 1
        lit = tok >> 4
        if lit == 15:
            while True:
                b = src[i]; i += 1; lit += b
                if b != 255: break
        out += src[i:i + lit]; i += lit
        if i >= len(src):
            break
        off = src[i] | src[i + 1] << 8; i += 2
        ml = tok & 15
        if ml == 15:
            while True:
                b = src[i]; i += 1; ml += b
                if b != 255: break
        ml += 4
        if off == 0 or off > len(out):
            raise ValueError("lz4 offset")
        for _ in range(ml):
            out.append(out[-off])
        if len(out) > limit:
            raise ValueError("lz4 size")
    return bytes(out)


def zfile_record(flags, index_offset, entries, original, index_crc, block):
    r = bytearray(512)
    struct.pack_into("<Q", r, 0, int.from_bytes(b"ZFile\0\x01\0", "little"))
    r[8:24] = ZF_MAGIC1
    struct.pack_into("<I", r, 24, 96)
    struct.pack_into("<QQQQI", r, 32, flags, index_offset, entries, original, index_crc)
    struct.pack_into("<I", r, 72, block)
    r[76], r[77], r[88] = 1, 1, 1
    struct.pack_into("<I", r, 28, crc32c_raw(0, bytes(r)))
    return bytes(r)


def make_zfile(content, block=4096, break_block_crc=False):
    frames, table = bytearray(), bytearray()
    for k in range(0, len(content), block):
        c = lz4_literals(content[k:k + block])
        crc = crc32c_raw(100007, c) ^ (1 if break_block_crc and k == 0 else 0)
        frame = c + struct.pack("<I", crc)
        frames += frame
        table += struct.pack("<I", len(frame))
    entries = len(table) // 4
    return (zfile_record(0x13, 0, 0, 0, 0, block) + bytes(frames) + bytes(table) +
            zfile_record(0x16, 512 + len(frames), entries, len(content), crc32c_raw(0, bytes(table)), block))


def decode_zfile(b):
    def rec(r):
        if r[0:8] != b"ZFile\0\x01\0" or r[8:24] != ZF_MAGIC1:
            raise ValueError("magic")
        flags = struct.unpack_from("<Q", r, 32)[0]
        if flags & 16:
            z = bytearray(r); z[28:32] = b"\0" * 4
            if crc32c_raw(0, bytes(z)) != struct.unpack_from("<I", r, 28)[0]:
                raise ValueError("record_crc")
        return flags, struct.unpack_from("<QQQI", r, 40), struct.unpack_from("<I", r, 72)[0], r[76], r[88]
    try:
        rec(b[:512])
        tflags, (ioff, n, orig, icrc), block, codec, checks = rec(b[-512:])
    except ValueError as e:
        return {"refused": str(e)}
    if tflags & 4 == 0 or not 1 <= n <= 16777216 or block & (block - 1) or block > 65536 or codec != 1:
        return {"refused": "geometry"}
    table = b[ioff:ioff + 4 * n]
    if crc32c_raw(0, table) != icrc:
        return {"refused": "index_crc"}
    out, pos = bytearray(), 512
    for (ln,) in struct.iter_unpack("<I", table):
        if ln <= 4 or ln > block + block // 255 + 128 + 4:
            return {"refused": "frame_length"}
        frame = b[pos:pos + ln]; pos += ln
        if checks and crc32c_raw(100007, frame[:-4]) != struct.unpack_from("<I", frame, ln - 4)[0]:
            return {"refused": "block_crc"}
        out += lz4_decode(frame[:-4], block)
    if len(out) != orig:
        return {"refused": "original_size"}
    return {"original_size": orig, "blocks": n, "block_size": block, "sha256": hashlib.sha256(bytes(out)).hexdigest()}


def layer_vectors():
    vsize = 1 << 20
    data = bytes((i * 31 + 7) & 0xFF for i in range(4096))
    index = lsmt_mapping(16, 8, 8) + lsmt_mapping(64, 16, 0, zeroed=True)
    index = index + bytes(4096 - len(index))
    layer = lsmt_record(3, 0, 0, vsize) + data + index + lsmt_record(6, 8192, 2, vsize)
    bad = bytearray(layer); bad[-4096 + 24] = 1
    content = bytes((i * 7 + 3) & 0xFF for i in range(8192 + 1000))
    z = make_zfile(content)
    return {
        "artifacts/lsmt-layer.valid.bin": layer,
        "artifacts/lsmt-layer.valid.expected.json": {"virtual_size": vsize, "mappings": [
            {"offset": 16, "length": 8, "media_offset": 8, "zeroed": False, "sha256": hashlib.sha256(data).hexdigest()},
            {"offset": 64, "length": 16, "media_offset": 0, "zeroed": True}]},
        "artifacts/lsmt-layer.invalid-size.bin": bytes(bad), "artifacts/lsmt-layer.invalid-size.expected.json": {"refused": "size"},
        "artifacts/zfile.valid.bin": z,
        "artifacts/zfile.valid.expected.json": {"original_size": len(content), "blocks": 3, "block_size": 4096, "sha256": hashlib.sha256(content).hexdigest()},
        "artifacts/zfile.invalid-block-crc.bin": make_zfile(content, break_block_crc=True),
        "artifacts/zfile.invalid-block-crc.expected.json": {"refused": "block_crc"},
    }


def check_layers(files):
    for stem, dec in (("artifacts/lsmt-layer.valid", decode_lsmt), ("artifacts/lsmt-layer.invalid-size", decode_lsmt),
                      ("artifacts/zfile.valid", decode_zfile), ("artifacts/zfile.invalid-block-crc", decode_zfile)):
        assert dec(files[stem + ".bin"]) == files[stem + ".expected.json"], (stem, dec(files[stem + ".bin"]))


# ---- Image-reads document (artifacts/formats.md) ----

READ_BLOCK = 4096


def validate_image_reads(d):
    if not isinstance(d, dict) or next(iter(d), None) != "major" or d["major"] != 1:
        raise ValueError("image-reads: major")
    check_keys(d, ["major", "images"], ["major", "images"], "image-reads")
    if not isinstance(d["images"], list) or not 1 <= len(d["images"]) <= 5:
        raise ValueError("image-reads: images")
    seen = set()
    for one in d["images"]:
        check_keys(one, ["image", "reads"], ["image", "reads"], "image-reads image")
        if not isinstance(one["image"], str) or not re.fullmatch(r"[0-9a-f]{64}", one["image"]) or one["image"] in seen:
            raise ValueError("image-reads: image")
        seen.add(one["image"])
        if not isinstance(one["reads"], list) or not 1 <= len(one["reads"]) <= 16384:
            raise ValueError("image-reads: reads")
        for run in one["reads"]:
            check_keys(run, ["offset", "length"], ["offset", "length"], "image-reads run")
            if any(type(run[k]) is not int or run[k] < 0 or run[k] % READ_BLOCK for k in run) or not run["length"]:
                raise ValueError("image-reads: run")
        ordered = sorted((run["offset"], run["length"]) for run in one["reads"])
        if any(a + n > b for (a, n), (b, _) in zip(ordered, ordered[1:])):
            raise ValueError("image-reads: overlap")


def reads_of(d, image, virtual_size):
    """How many runs a reader that holds the image's chain document takes; none where one ends past the image."""
    runs = next((one["reads"] for one in d["images"] if one["image"] == image), [])
    return len(runs) if all(run["offset"] + run["length"] <= virtual_size for run in runs) else 0


def image_reads_vectors():
    run = lambda offset, length: {"offset": offset, "length": length}
    a, b = "2f795246934d952647733366777b712c7f8a0fa61d4639a407f0091687709d1f", "fd94c0739fc48fd9ccf1abbddaf101246f7d3d1965ffb17aca87b4a75cfd5dab"
    of_a, of_b = [run(0, 8192), run(1 << 20, 4096)], [run(65536, 16384), run(0, 4096), run(512 << 20, 1 << 20)]
    doc = lambda *images, **more: dict({"major": 1, "images": [{"image": i, "reads": reads} for i, reads in images]}, **more)
    valid = doc((a, of_a), (b, of_b))
    invalid = {
        "another major": dict(valid, major=2),
        "no image": doc(),
        "an image named twice": doc((a, of_a), (a, of_b)),
        "an image with no read": doc((a, []), (b, of_b)),
        "an empty run": doc((a, of_a + [run(1 << 30, 0)]), (b, of_b)),
        "a run not of whole 4 KiB blocks": doc((a, of_a + [run(1 << 30, 512)]), (b, of_b)),
        "a run at no block boundary": doc((a, of_a + [run((1 << 30) + 512, 4096)]), (b, of_b)),
        "two runs overlap": doc((a, of_a), (b, of_b + [run(65536 + 4096, 4096)])),
        "an image that is no digest": doc(("sha256:" + a, of_a), (b, of_b)),
        "an unknown key": doc((a, of_a), (b, of_b), producer="agentrun"),
        "a missing key": {"major": 1},
        "six images": doc(*((hashlib.sha256(bytes([i])).hexdigest(), [run(0, 4096)]) for i in range(6))),
    }
    encoding = compact(valid)
    return {
        "artifacts/image-reads.valid.json": {
            "document": valid, "encoding": encoding.decode(), "digest": "sha256:" + hashlib.sha256(encoding).hexdigest(),
            "reads_of": {"image": b, "virtual_size": 1 << 30, "reads": 3}},
        "artifacts/image-reads.invalid.json": [{"name": n, "document": d} for n, d in invalid.items()],
    }


def check_image_reads(files):
    v = files["artifacts/image-reads.valid.json"]
    validate_image_reads(v["document"])
    assert compact(v["document"]).decode() == v["encoding"], "image-reads encoding"
    assert "sha256:" + hashlib.sha256(v["encoding"].encode()).hexdigest() == v["digest"], "image-reads digest"
    one = v["reads_of"]
    assert reads_of(v["document"], one["image"], one["virtual_size"]) == one["reads"], "image-reads of one image"
    assert reads_of(v["document"], one["image"], 1 << 20) == 0, "image-reads past the image"
    for case in files["artifacts/image-reads.invalid.json"]:
        try:
            validate_image_reads(case["document"])
        except ValueError:
            continue
        raise AssertionError("image-reads took: " + case["name"])


# ---- Publication root (artifacts/formats.md) ----

ROOT_KEYS = ["version", "artifact_id", "manifest_digest", "manifest", "template", "agent_version", "closure", "memory_chain", "rootfs_chain",
             "rootfs_base", "tools", "toolkits", "image_reads", "bundle", "copies"]
ROOT_OPTIONAL = ("toolkits", "image_reads")
UUID7_TEXT = re.compile(r"^[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$")


def root_names(body):
    """Every object name a root references: what its copies must cover. Its base image is no object."""
    names = set()
    for chain in (body["memory_chain"], body["rootfs_chain"]):
        if chain:
            names.add("sha256:" + chain["document"])
            names.update("sha256:" + o["digest"] for o in chain["objects"])
    for one in (body["tools"], body.get("image_reads")):
        if one:
            names.add("sha256:" + one["digest"])
    return names


def root_sizes(body):
    """The size a root or its manifest states for each object a bundle may hold; None for a chain document."""
    sizes = {}
    for chain in (body["memory_chain"], body["rootfs_chain"]):
        if chain:
            sizes[chain["document"]] = None
            sizes.update((o["digest"], o["size"]) for o in chain["objects"])
    if body["tools"]:
        sizes[body["tools"]["digest"]] = body["tools"]["size"]
    sizes.update((blob["digest"], blob["size"]) for blob in body["manifest"]["blobs"])
    return sizes


def decode_root(b):
    nl = b.find(b"\n")
    if nl < 0:
        return {"refused": "no body"}
    try:
        body = json.loads(b[:nl])
    except json.JSONDecodeError:
        return {"refused": "body"}
    if not isinstance(body, dict) or next(iter(body), None) != "version" or body["version"] != 4:
        return {"refused": "version"}
    try:
        check_keys(body, ROOT_KEYS, [k for k in ROOT_KEYS if k not in ROOT_OPTIONAL], "root")
        validate_manifest(body["manifest"])
    except ValueError as e:
        return {"refused": str(e).split(":")[0]}
    if compact(body) != b[:nl]:
        return {"refused": "encoding"}
    names = [c["name"] for c in body["copies"]]
    if names != sorted(set(names)) or any(not UUID7_TEXT.match(c["copy"]) for c in body["copies"]):
        return {"refused": "copies"}
    if not root_names(body) <= set(names):
        return {"refused": "copies"}
    if hashlib.sha256(compact(body["manifest"])).hexdigest() != body["manifest_digest"]:
        return {"refused": "manifest_digest"}
    sizes = root_sizes(body)
    if any(sizes.pop(o["digest"], -1) not in (None, o["size"]) for o in body["bundle"]):
        return {"refused": "invalid"}
    rest, carried = b[nl + 1:], []
    if sum(o["size"] for o in body["bundle"]) != len(rest):
        return {"refused": "bundle_length"}
    pos = 0
    for o in body["bundle"]:
        part = rest[pos:pos + o["size"]]; pos += o["size"]
        carried.append(hashlib.sha256(part).hexdigest() == o["digest"])
    if len(b) > 4 << 20:
        return {"refused": "size"}
    decoded = {"name": hashlib.sha256(b).hexdigest(), "artifact_id": body["artifact_id"], "bundle_matches": carried}
    if "image_reads" in body:
        decoded["image_reads"] = body["image_reads"]
    return decoded


def root_vectors():
    m = manifest_vectors()["artifacts/manifest.valid.json"]["document"]
    doc_a, doc_b = b'{"major":2}', b'{"major":2,"x":1}'
    body = {"version": 4, "artifact_id": m["artifact_id"], "manifest_digest": hashlib.sha256(compact(m)).hexdigest(), "manifest": m,
            "template": T + "/python@3", "agent_version": "1.2",
            "closure": {"kind": "directory", "manifest": "manifest.json", "memory_image": {"name": "memory.bin", "size": 1 << 29}, "rootfs": None},
            "memory_chain": {"document": hashlib.sha256(doc_a).hexdigest(), "objects": [{"digest": hashlib.sha256(b"pages").hexdigest(), "size": 1 << 29}]},
            "rootfs_chain": None, "rootfs_base": None, "tools": {"digest": hashlib.sha256(b"tools").hexdigest(), "size": 1 << 26},
            "bundle": [{"digest": hashlib.sha256(doc_a).hexdigest(), "size": len(doc_a)}]}
    copy = ["01890a5d-ac96-774b-bcce-b302099a8057", "01890a5d-ac96-774b-bcce-b302099a8058", "01890a5d-ac96-774b-bcce-b302099a8059"]
    body["copies"] = [{"name": n, "copy": c} for n, c in zip(sorted(root_names(body)), copy)]
    root = compact(body) + b"\n" + doc_a
    unnamed = compact(dict(body, copies=body["copies"][1:])) + b"\n" + doc_a
    foreign = {"digest": hashlib.sha256(b"foreign").hexdigest(), "size": 7}
    foreign = compact(dict(body, bundle=body["bundle"] + [foreign])) + b"\n" + doc_a + b"foreign"
    lying = compact(dict(body, bundle=[{"digest": hashlib.sha256(doc_a).hexdigest(), "size": len(doc_b)}])) + b"\n" + doc_a
    reads = image_reads_vectors()["artifacts/image-reads.valid.json"]["encoding"].encode()
    reads = {"digest": hashlib.sha256(reads).hexdigest(), "size": len(reads)}
    recorded = {k: v for k, v in body.items() if k not in ("bundle", "copies")}
    recorded.update(image_reads=reads, bundle=body["bundle"], copies=body["copies"])
    uncopied = compact(recorded) + b"\n" + doc_a
    of_reads = {"name": "sha256:" + reads["digest"], "copy": "01890a5d-ac96-774b-bcce-b302099a805a"}
    recorded["copies"] = sorted(body["copies"] + [of_reads], key=lambda c: c["name"])
    recorded = compact(recorded) + b"\n" + doc_a
    # The lowest layer of the disk chain is a template's, whose image no copy names.
    based = dict(body, rootfs_chain={"document": hashlib.sha256(doc_b).hexdigest(), "objects": []},
                 rootfs_base={"layers": 1, "image": {"digest": hashlib.sha256(b"assembly").hexdigest(), "size": 1 << 30}},
                 closure=dict(body["closure"], rootfs={"name": "drive-0.img", "size": 1 << 30}))
    of_disk = {"name": "sha256:" + hashlib.sha256(doc_b).hexdigest(), "copy": "01890a5d-ac96-774b-bcce-b302099a805b"}
    based["copies"] = sorted(body["copies"] + [of_disk], key=lambda c: c["name"])
    based = compact(based) + b"\n" + doc_a
    v3 = compact(dict({"version": 3}, **{k: v for k, v in body.items() if k != "version"})) + b"\n" + doc_a
    return {
        "artifacts/root.valid.bin": root,
        "artifacts/root.valid.expected.json": {"name": hashlib.sha256(root).hexdigest(), "artifact_id": m["artifact_id"], "bundle_matches": [True]},
        "artifacts/root.invalid-bundle.bin": lying, "artifacts/root.invalid-bundle.expected.json": {"refused": "bundle_length"},
        "artifacts/root.invalid-bundled.bin": foreign, "artifacts/root.invalid-bundled.expected.json": {"refused": "invalid"},
        "artifacts/root.invalid-version.bin": v3, "artifacts/root.invalid-version.expected.json": {"refused": "version"},
        "artifacts/root.invalid-copies.bin": unnamed, "artifacts/root.invalid-copies.expected.json": {"refused": "copies"},
        "artifacts/root.valid-image-reads.bin": recorded,
        "artifacts/root.valid-image-reads.expected.json": {
            "name": hashlib.sha256(recorded).hexdigest(), "artifact_id": m["artifact_id"], "bundle_matches": [True], "image_reads": reads},
        "artifacts/root.valid-base.bin": based,
        "artifacts/root.valid-base.expected.json": {
            "name": hashlib.sha256(based).hexdigest(), "artifact_id": m["artifact_id"], "bundle_matches": [True]},
        "artifacts/root.invalid-image-reads-copy.bin": uncopied, "artifacts/root.invalid-image-reads-copy.expected.json": {"refused": "copies"},
    }


def check_roots(files):
    for stem in ("artifacts/root.valid", "artifacts/root.invalid-bundle", "artifacts/root.invalid-bundled", "artifacts/root.invalid-version", "artifacts/root.invalid-copies",
                 "artifacts/root.valid-image-reads", "artifacts/root.valid-base", "artifacts/root.invalid-image-reads-copy"):
        assert decode_root(files[stem + ".bin"]) == files[stem + ".expected.json"], (stem, decode_root(files[stem + ".bin"]))

def produce():
    files = {}
    files.update(identity_vectors())
    files.update(disk_version_id_vectors())
    files.update(disk_version_vectors())
    files.update(lease_vectors())
    files.update(policy_vectors())
    files.update(ticket_vectors())
    files.update(forwarded_vectors())
    files.update(guest_wire_vectors())
    files.update(node_control_vectors())
    files.update(proto_vectors())
    files.update(disk_vectors())
    files.update(manifest_vectors())
    files.update(layer_vectors())
    files.update(image_reads_vectors())
    files.update(root_vectors())
    files["errors/codes.valid.json"] = error_codes()
    files["lifecycle/pause-plan.valid.json"] = pause_plans()
    binary = {
        "disk/delta-header.valid.bin": delta_header(1 << 20, 1, 1, "base.delta", level=1),
        "disk/delta-header.invalid-crc.bin": delta_header(1 << 20, 1, 1, "base.delta", crc_ok=False),
        "disk/delta-header.invalid-name.bin": delta_header(1 << 20, 1, 1, "../escape"),
        "memory/run-table.valid.bin": run_table(64 << 20, 2, [(0, 4096, 1, 0), (8192, 16384, 0xFFFFFFFF, 0), (1 << 20, 1 << 20, 2, 4096)]),
        "memory/run-table.invalid-overlap.bin": run_table(64 << 20, 1, [(0, 8192, 1, 0), (4096, 4096, 1, 0)]),
        "memory/run-table.invalid-crc.bin": run_table(64 << 20, 1, [(0, 4096, 1, 0)], crc_ok=False),
    }
    chunk = bytes((i * 7) & 0xFF for i in range(16384))
    binary["artifacts/chunk-record.chunk.bin"] = chunk
    binary["artifacts/chunk-record.valid.bin"] = chunk_record(chunk)
    binary["artifacts/chunk-record.invalid-crc.bin"] = chunk_record(chunk[:-1] + b"\x00")
    binary["artifacts/bitmap.valid.bin"] = bitmap(130, [0, 1, 63, 64, 129])
    bad = bytearray(bitmap(130, [5]))
    bad[0] ^= 0x01
    binary["artifacts/bitmap.invalid-crc.bin"] = bytes(bad)
    for name, data in binary.items():
        files[name] = data
    expect = {
        "disk/delta-header.valid.bin": decode_delta_header(binary["disk/delta-header.valid.bin"]),
        "disk/delta-header.invalid-crc.bin": {"refused": "header_crc"},
        "disk/delta-header.invalid-name.bin": {"refused": "parent_name"},
        "memory/run-table.valid.bin": decode_run_table(binary["memory/run-table.valid.bin"]),
        "memory/run-table.invalid-overlap.bin": {"refused": "overlap"},
        "memory/run-table.invalid-crc.bin": {"refused": "crc"},
        "artifacts/chunk-record.valid.bin": {"present": True, "kind": "CHNK"},
        "artifacts/chunk-record.invalid-crc.bin": {"refused": "crc"},
        "artifacts/bitmap.valid.bin": {"pages": 130, "owned": [0, 1, 63, 64, 129]},
        "artifacts/bitmap.invalid-crc.bin": {"pages": 130, "refused": "crc"},
    }
    for name, e in expect.items():
        files[name.rsplit(".bin", 1)[0] + ".expected.json"] = e
    return files


def as_text(name, data):
    if name == WHOLE_BODIES:
        # One body a line: a change of a contract is the lines of the bodies it changes.
        return "[\n" + ",\n".join(json.dumps(item, ensure_ascii=False) for item in data) + "\n]\n"
    return json.dumps(data, indent=2, ensure_ascii=False) + "\n"


def write(files):
    for name, data in files.items():
        path = os.path.join(VEC, name)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        if isinstance(data, (bytes, bytearray)):
            open(path, "wb").write(data)
        else:
            open(path, "w", encoding="utf-8").write(as_text(name, data))


def load(name):
    path = os.path.join(VEC, name)
    if name.endswith(".bin"):
        return open(path, "rb").read()
    return json.load(open(path, encoding="utf-8"))


# Owed at milestone M0 (vectors/README.md): each entry is produced by a reference encoder added here, written from its defining page alone.
# A path ending in "/" is a directory that must hold at least one valid and one invalid vector.
OWED = [
    "disk/partial-write.valid.json", "disk/zero-over-data.valid.json", "disk/chain-index.valid.bin", "disk/device-descriptor.valid.bin",
    "vmm/dirty-set.valid.bin",
    "artifacts/lsmt-layer.valid.bin", "artifacts/zfile.valid.bin", "artifacts/root.valid.bin", "artifacts/manifest.valid.json",
    "artifacts/block-manifest.valid.json", "artifacts/memory-manifest.valid.json",
    "tickets/", "guest-wire/", "node-channels/", "fact-plane/", "placement/", "peer-transport/", "node-control/", "forwarded-metadata/",
]


def vector_files():
    out = []
    for root, _dirs, files in os.walk(VEC):
        for f in files:
            if f == "README.md" or f.startswith("."):
                continue
            out.append(os.path.relpath(os.path.join(root, f), VEC).replace(os.sep, "/"))
    return sorted(out)


def manifest():
    """The digest list an implementation's fixtures copy is compared with (vectors/README.md)."""
    for name in vector_files():
        print(hashlib.sha256(open(os.path.join(VEC, name), "rb").read()).hexdigest() + "  " + name)
    return 0


def check_m0():
    present = set(vector_files())
    missing = []
    for entry in OWED:
        if entry.endswith("/"):
            inside = [n for n in present if n.startswith(entry)]
            if not any(".valid" in n for n in inside) or not any(".invalid" in n for n in inside):
                missing.append(entry + " (needs valid and invalid vectors)")
        elif entry not in present:
            missing.append(entry)
    if missing:
        print("check_vectors --m0: owed vectors missing:", ", ".join(missing))
        return 1
    print("check_vectors --m0: every owed vector is present")
    return 0


def check():
    produced = produce()
    names = list(produced)
    stray = [n for n in vector_files() if n not in names and not n.endswith(".expected.json")]
    if stray:
        print("vectors with no page-written decoder in this checker:", ", ".join(stray))
        return 1
    missing = [n for n in names if not os.path.exists(os.path.join(VEC, n))]
    if missing:
        print("missing vectors:", ", ".join(missing))
        return 1
    files = {n: load(n) for n in names}
    errors = 0
    for n in names:
        # A changed contract page or schema changes the vectors in the same change.
        if files[n] != (produced[n] if n.endswith(".bin") else json.loads(as_text(n, produced[n]))):
            print("FAIL", n, "is not what the encoders produce now: run --write and copy the vectors")
            errors += 1
    for fn in (check_identity, check_disk_versions, check_lease, check_policy, check_tickets, check_forwarded, check_guest_wire, check_node_control, check_protos, check_disk, check_manifests, check_layers, check_image_reads, check_roots):
        try:
            fn(files)
        except AssertionError as e:
            print("FAIL", fn.__name__, e)
            errors += 1
    if files["errors/codes.valid.json"] != error_codes():
        print("FAIL errors/codes.valid.json differs from contracts/errors.md")
        errors += 1
    if files["lifecycle/pause-plan.valid.json"] != pause_plans():
        print("FAIL lifecycle/pause-plan.valid.json differs from lifecycle/pause-resume.md")
        errors += 1
    binary_checks = {
        "disk/delta-header": decode_delta_header,
        "memory/run-table": decode_run_table,
    }
    for name in names:
        if not name.endswith(".bin") or name.endswith(".chunk.bin") or name.startswith(("disk/chain-index", "disk/device-descriptor", "vmm/", "artifacts/lsmt-layer", "artifacts/zfile", "artifacts/root")):
            continue
        stem = name.rsplit(".bin", 1)[0]
        expect = files[stem + ".expected.json"]
        data = files[name]
        if stem.startswith("artifacts/chunk-record"):
            got = decode_chunk_record(data, files["artifacts/chunk-record.chunk.bin"])
        elif stem.startswith("artifacts/bitmap"):
            got = dict(decode_bitmap(data, expect["pages"]), pages=expect["pages"])
        else:
            got = binary_checks[stem.rsplit(".", 1)[0] if stem.count(".") else stem](data)
        if got != expect:
            print("FAIL", name, got, "!=", expect)
            errors += 1
    print(f"check_vectors: {len(names)} files, {errors} failures")
    return 1 if errors else 0


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--write", action="store_true", help="produce the vectors from the reference encoders")
    ap.add_argument("--manifest", action="store_true", help="print the SHA-256 manifest an implementation's fixtures copy must equal")
    ap.add_argument("--m0", action="store_true", help="also fail when a vector owed at milestone M0 is missing (the M0 exit)")
    args = ap.parse_args()
    if args.manifest:
        return manifest()
    if args.write:
        write(produce())
    status = check()
    if args.m0:
        status = check_m0() or status
    return status


if __name__ == "__main__":
    sys.exit(main())
