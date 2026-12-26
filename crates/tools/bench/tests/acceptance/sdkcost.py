"""What the SDK's daemon adds to a start, to a resume and to a call, over real guests and one sandbox at a time.

Three arms in turn: a template that runs the daemon, the same without it, and that second one once more. A
difference smaller than the one between the two equal arms says nothing. Prints one line of JSON for each figure.
"""

import http.client
import json
import os
import ssl
import time

ROUNDS = int(os.environ.get("SDK_COST_ROUNDS") or "3")
CALLS = int(os.environ.get("SDK_COST_CALLS") or "50")
TENANT = os.environ["SDK_COST_TENANT"]
DOMAIN = os.environ["E2B_DOMAIN"]
ARMS = (("with the daemon", "with"), ("without it", "without"), ("without it, again", "without"))
STAT = "/filesystem.Filesystem/Stat"
# The node freezes a daemon that nobody talked to for 5 s.
AT_REST = 7

with open(os.environ["AGENTRUN_TENANT_TOKEN_FILE"], encoding="utf-8") as handle:
    BEARER = {"Authorization": f"Bearer {handle.read().strip()}"}
API = http.client.HTTPConnection(os.environ["AGENTRUN_API_URL"].removeprefix("http://"), timeout=90)
TLS = ssl.create_default_context(cafile=os.environ["SSL_CERT_FILE"])
samples = {}
keys = iter(range(1 << 30))


def ask(connection, method, path, headers, body=None):
    """One request on a kept connection; the milliseconds to the whole answer, and what it says."""
    headers = {**headers, "Content-Type": "application/json"}
    began = time.perf_counter()
    connection.request(method, path, None if body is None else json.dumps(body), headers)
    answer = connection.getresponse()
    text = answer.read()
    took = (time.perf_counter() - began) * 1e3
    if not 200 <= answer.status < 300:
        raise SystemExit(f"FAIL {method} {path}: {answer.status} {text.decode(errors='replace')[:300]}")
    return took, json.loads(text) if text else {}


def native(method, path, body=None):
    """A native call that changes a sandbox; each has a key of its own."""
    return ask(API, method, path, {**BEARER, "Idempotency-Key": f"cost-{next(keys)}"}, body)


def create(source, template):
    source = {"restore": {"kind": "restore", "from": {"kind": "startup"}}, "boot": {"kind": "boot"}}[source]
    took, made = ask(API, "POST", "/v1/sandboxes", BEARER, {"source": {**source, "template": f"{TENANT}/{template}"}})
    return took, made["sandbox_id"]


def note(name, took):
    samples.setdefault(name, []).append(took)


class Daemon:
    """The daemon of one sandbox, as the SDK reaches it."""

    def __init__(self, sandbox):
        key = {"X-API-Key": os.environ["E2B_API_KEY"]}
        _, detail = ask(API, "GET", f"/e2b/sandboxes/{sandbox}", key)
        self.host = f"49983-{sandbox}.{DOMAIN}"
        self.headers = {"X-Access-Token": detail["envdAccessToken"], "Connect-Protocol-Version": "1"}
        self.connection = None

    def stat(self, fresh=False):
        if fresh or self.connection is None:
            self.connection = http.client.HTTPSConnection(self.host, 443, timeout=30, context=TLS)
            self.connection.connect()
        took, _ = ask(self.connection, "POST", STAT, self.headers, {"path": "/etc/hosts"})
        return took


def one(arm, template):
    """One sandbox of each kind of start, paused and resumed; each is gone before the next."""
    took, sandbox = create("restore", template)
    note(f"create by restore, {arm}", took)
    if template == "with":
        note("first call after a create by restore", Daemon(sandbox).stat())
    took, _ = native("POST", f"/v1/sandboxes/{sandbox}:pause", {"retention": "node_local"})
    note(f"pause, {arm}", took)
    took, _ = native("POST", f"/v1/sandboxes/{sandbox}:resume", {})
    note(f"resume, {arm}", took)
    if template == "with":
        note("first call after a resume", Daemon(sandbox).stat())
    native("DELETE", f"/v1/sandboxes/{sandbox}")
    took, sandbox = create("boot", template)
    note(f"create by boot, {arm}", took)
    native("DELETE", f"/v1/sandboxes/{sandbox}")


def calls():
    _, sandbox = create("restore", "with")
    daemon = Daemon(sandbox)
    for _ in range(10):
        daemon.stat()
    for _ in range(CALLS):
        note("a call on a kept connection", daemon.stat())
    for _ in range(CALLS // 5):
        note("a call on a connection of its own, without its handshake", daemon.stat(fresh=True))
    for _ in range(3):
        time.sleep(AT_REST)
        note("a call to a daemon at rest", daemon.stat())
    native("DELETE", f"/v1/sandboxes/{sandbox}")


def main():
    for turn in range(ROUNDS):
        for place in range(len(ARMS)):
            one(*ARMS[(turn + place) % len(ARMS)])
    calls()
    for name, took in sorted(samples.items()):
        took.sort()
        line = {
            "name": name,
            "unit": "ms",
            "p50": round(took[len(took) // 2], 2),
            "p99": round(took[min(len(took) - 1, len(took) * 99 // 100)], 2),
            "count": len(took),
        }
        print(json.dumps(line), flush=True)


main()
