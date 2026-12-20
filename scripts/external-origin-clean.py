#!/usr/bin/env python3
"""Removes everything one run wrote to an S3-compatible store, and nothing else.

    external-origin-clean.py ENDPOINT REGION BUCKET PREFIX ADDRESSING BASE

PREFIX must be a prefix a run made under BASE: ``<BASE>run-<YYYYmmddTHHMMSSZ>-<hex>/``. Anything
else is refused, so a mistaken argument cannot reach data this run did not write. ADDRESSING is
``path`` (``ENDPOINT/BUCKET/key``) or ``virtual_host`` (``BUCKET.ENDPOINT/key``), the node
configuration's names; ``virtual`` is taken for ``virtual_host``. Credentials come from
AWS_ACCESS_KEY_ID and AWS_SECRET_ACCESS_KEY (and AWS_SESSION_TOKEN where set).

It gives up the open multipart uploads under the prefix where the store lists them (some gateways
do not), deletes every object under it, and lists it once more: exit 0 when nothing is left, 1
when anything is, 2 on a refused argument. Every request shares one connection, so an unreachable
address costs one wait and not one per object.
"""

import base64
import datetime
import hashlib
import hmac
import http.client
import os
import re
import sys
import urllib.parse
import xml.etree.ElementTree as ET

RUN_PREFIX = re.compile(r"run-[0-9]{8}T[0-9]{6}Z-[0-9a-f]{8,}/")
TIMEOUT = 30
# The names of virtual-host addressing: the node configuration's, and the short one.
VIRTUAL_HOST = ("virtual_host", "virtual")


def refuse(why):
    print(f"external-origin-clean: {why}", file=sys.stderr)
    sys.exit(2)


def quote(text, safe="-_.~"):
    return urllib.parse.quote(text, safe=safe)


class Store:
    """One kept-alive connection to the store, signing each request with SigV4."""

    def __init__(self, endpoint, region, bucket, addressing):
        url = urllib.parse.urlsplit(endpoint)
        if url.scheme not in ("http", "https") or not url.hostname:
            refuse(f"{endpoint} is no http(s) endpoint")
        self.region, self.bucket = region, bucket
        self.key_id = os.environ.get("AWS_ACCESS_KEY_ID", "")
        self.secret = os.environ.get("AWS_SECRET_ACCESS_KEY", "")
        self.token = os.environ.get("AWS_SESSION_TOKEN", "")
        if not self.key_id or not self.secret:
            refuse("AWS_ACCESS_KEY_ID and AWS_SECRET_ACCESS_KEY are not both set")
        host = url.netloc
        if addressing in VIRTUAL_HOST:
            addressing = "virtual_host"
            self.host, self.base = f"{bucket}.{host}", url.path.rstrip("/")
        elif addressing == "path":
            self.host, self.base = host, f"{url.path.rstrip('/')}/{quote(bucket)}"
        else:
            refuse(f"addressing {addressing!r} is neither path nor virtual_host")
        kind = http.client.HTTPSConnection if url.scheme == "https" else http.client.HTTPConnection
        port = url.port
        connect_host = url.hostname if addressing == "path" else f"{bucket}.{url.hostname}"
        self.connection = kind(connect_host, port, timeout=TIMEOUT)

    def request(self, method, key="", query=None, body=b""):
        query = sorted((query or {}).items())
        path = self.base + ("/" + quote(key, safe="-_.~/") if key else "/")
        canonical_query = "&".join(f"{quote(k)}={quote(v)}" for k, v in query)
        now = datetime.datetime.now(datetime.timezone.utc)
        stamp, day = now.strftime("%Y%m%dT%H%M%SZ"), now.strftime("%Y%m%d")
        payload = hashlib.sha256(body).hexdigest()
        headers = {"host": self.host, "x-amz-content-sha256": payload, "x-amz-date": stamp}
        if self.token:
            headers["x-amz-security-token"] = self.token
        if body:
            headers["content-md5"] = base64.b64encode(hashlib.md5(body).digest()).decode()
            headers["content-type"] = "application/xml"
        names = sorted(headers)
        canonical = "\n".join([
            method, path, canonical_query,
            "".join(f"{name}:{headers[name].strip()}\n" for name in names),
            ";".join(names), payload,
        ])
        scope = f"{day}/{self.region}/s3/aws4_request"
        to_sign = "\n".join([
            "AWS4-HMAC-SHA256", stamp, scope, hashlib.sha256(canonical.encode()).hexdigest(),
        ])
        key_bytes = ("AWS4" + self.secret).encode()
        for part in (day, self.region, "s3", "aws4_request"):
            key_bytes = hmac.new(key_bytes, part.encode(), hashlib.sha256).digest()
        signature = hmac.new(key_bytes, to_sign.encode(), hashlib.sha256).hexdigest()
        headers["authorization"] = (
            f"AWS4-HMAC-SHA256 Credential={self.key_id}/{scope}, "
            f"SignedHeaders={';'.join(names)}, Signature={signature}"
        )
        target = path + ("?" + canonical_query if canonical_query else "")
        self.connection.request(method, target, body=body or None, headers=headers)
        answer = self.connection.getresponse()
        return answer.status, answer.read()


def local(tag):
    return tag.rsplit("}", 1)[-1]


def children(document, name):
    return [node for node in document.iter() if local(node.tag) == name]


def text_of(node, name):
    for child in node:
        if local(child.tag) == name:
            return child.text or ""
    return ""


def list_keys(store, prefix):
    keys, token = [], None
    while True:
        query = {"list-type": "2", "prefix": prefix}
        if token:
            query["continuation-token"] = token
        status, body = store.request("GET", query=query)
        if status != 200:
            raise RuntimeError(f"listing {prefix} answered {status}: {body[:200]!r}")
        document = ET.fromstring(body)
        keys += [text_of(node, "Key") for node in children(document, "Contents")]
        truncated = any((node.text or "") == "true" for node in children(document, "IsTruncated"))
        tokens = children(document, "NextContinuationToken")
        if not truncated or not tokens:
            return keys
        token = tokens[0].text


def abort_uploads(store, prefix):
    status, body = store.request("GET", query={"uploads": "", "prefix": prefix})
    if status in (400, 404, 405, 501):
        print(f"the store lists no multipart uploads ({status}); none given up")
        return 0
    if status != 200:
        raise RuntimeError(f"listing uploads answered {status}: {body[:200]!r}")
    aborted = 0
    for upload in children(ET.fromstring(body), "Upload"):
        key, upload_id = text_of(upload, "Key"), text_of(upload, "UploadId")
        if not key.startswith(prefix):
            continue
        status, _ = store.request("DELETE", key, {"uploadId": upload_id})
        if status in (200, 204, 404):
            aborted += 1
    return aborted


def delete_keys(store, keys):
    deleted = 0
    for start in range(0, len(keys), 1000):
        batch = keys[start:start + 1000]
        body = "<Delete><Quiet>true</Quiet>" + "".join(
            f"<Object><Key>{key.replace('&', '&amp;').replace('<', '&lt;')}</Key></Object>"
            for key in batch
        ) + "</Delete>"
        status, answer = store.request("POST", query={"delete": ""}, body=body.encode())
        if status == 200 and not children(ET.fromstring(answer), "Error"):
            deleted += len(batch)
            continue
        # A gateway without the batch delete, or one that refused some: one at a time.
        for key in batch:
            status, _ = store.request("DELETE", key)
            if status in (200, 204, 404):
                deleted += 1
    return deleted


def main(argv):
    if len(argv) != 7:
        refuse("usage: external-origin-clean.py ENDPOINT REGION BUCKET PREFIX ADDRESSING BASE")
    endpoint, region, bucket, prefix, addressing, base = argv[1:]
    if base and not base.endswith("/"):
        refuse(f"BASE {base!r} does not end in /")
    if not prefix.startswith(base) or not RUN_PREFIX.fullmatch(prefix[len(base):]):
        refuse(f"PREFIX {prefix!r} is no run's prefix under {base!r}: nothing is removed")
    if not bucket or "/" in bucket:
        refuse(f"BUCKET {bucket!r} is no bucket name")
    store = Store(endpoint, region, bucket, addressing)
    try:
        aborted = abort_uploads(store, prefix)
        keys = list_keys(store, prefix)
        deleted = delete_keys(store, keys)
        left = list_keys(store, prefix)
    except (OSError, http.client.HTTPException, RuntimeError, ET.ParseError) as error:
        print(f"external-origin-clean: {error}", file=sys.stderr)
        return 1
    print(f"{prefix}: {aborted} upload(s) given up, {deleted} of {len(keys)} object(s) deleted, {len(left)} left")
    return 0 if not left else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv))
