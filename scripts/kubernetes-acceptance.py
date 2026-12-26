#!/usr/bin/env python3
"""The shipped Kubernetes manifests, run: every image is built from the container file, a cluster of
its own is started in a container, the manifests are applied with their placeholders filled in as an
operator would, and the cell's processes are asked for what the manifests promise.

usage: scripts/kubernetes-acceptance.py --binaries DIR [--report FILE] [--name NAME] [--keep]
           [--k3s IMAGE] [--postgres IMAGE] [--python IMAGE]

  --binaries DIR   the container file's build context: the static binaries of every process, the
                   gateway's page in agentrun-desktop/ and ca-certificates.crt
  --report FILE    a line of JSON for each step: its name, whether it held, and what was measured
  --name NAME      the prefix of the containers and images made here (default agentrun-k8s)
  --keep           leave the cluster, for a look at what failed

It needs Docker with privileged containers and about 12 CPUs. Nothing outside its own containers is
touched, and they are removed at the end. The cluster has one node, whose network plugin enforces
policies. No AgentRun node runs in it: a stand-in registers as one and answers what the ingress
forwards, so the drill is of the deployment, not of sandboxes.

Exit 0 when every step held, 1 when one did not, 2 on a usage error.
"""

import argparse
import base64
import json
import pathlib
import re
import secrets
import shutil
import subprocess
import sys
import tempfile
import time

TREE = pathlib.Path(__file__).resolve().parent.parent
NAMESPACE = "agentrun"
IMAGES = ["store", "api-server", "admin", "collector", "operator", "ingress", "desktop-gateway"]
DEPLOYMENTS = {f"agentrun-{name}": 1 if name == "operator" else 2 for name in IMAGES}
NODE = "node-a-01"
NODE_TAG = "n0drill1"
TENANT_TAG = "t0drill1"
DESKTOP = "desktop.example.net"
ANSWER = "agentrun-answer"
LOAD = (TREE / "scripts/steady-load.py").read_text(encoding="utf-8")

# A node as the control plane knows it: it registers as itself, with its own certificate, and answers
# every request the ingress forwards. The ingress speaks HTTP/2 to it with no word of that in the TLS
# handshake, as to every node, and keeps the client's Host: no common server takes both, so the few
# frames are written here. The header blocks go unread, since every answer is the same.
STAND_IN = r"""
import http.client, json, socketserver, ssl, struct, threading, time
node = json.load(open("/drill/node.json"))
context = ssl.create_default_context(cafile="/drill/ca.crt")
context.load_cert_chain("/drill/tls.crt", "/drill/tls.key")
served = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
served.load_cert_chain("/drill/tls.crt", "/drill/tls.key")
DATA, HEADERS, SETTINGS, PING, END, ACK = 0, 1, 4, 6, 1, 1
def frame(kind, flags, stream, payload=b""):
    return struct.pack(">I", len(payload))[1:] + bytes([kind, flags]) + struct.pack(">I", stream) + payload
class Owner(socketserver.StreamRequestHandler):
    def setup(self):
        self.request = served.wrap_socket(self.request, server_side=True)
        super().setup()
    def handle(self):
        self.rfile.read(24)
        self.wfile.write(frame(SETTINGS, 0, 0))
        while len(head := self.rfile.read(9)) == 9:
            payload = self.rfile.read(int.from_bytes(head[:3], "big"))
            kind, flags, stream = head[3], head[4], int.from_bytes(head[5:], "big")
            if kind in (SETTINGS, PING) and not flags & ACK:
                self.wfile.write(frame(kind, ACK, 0, payload if kind == PING else b""))
            elif kind in (DATA, HEADERS) and flags & END:
                # 0x88 is ":status: 200"; its header block ends with it (0x4).
                self.wfile.write(frame(HEADERS, 4, stream, b"\x88")
                                 + frame(DATA, END, stream, node["answer"].encode()))
class Server(socketserver.ThreadingTCPServer):
    allow_reuse_address = daemon_threads = True
    def handle_error(self, request, address):
        pass
threading.Thread(target=Server(("", 8443), Owner).serve_forever, daemon=True).start()
while True:
    try:
        api = http.client.HTTPSConnection(node["api"], 8443, context=context, timeout=5)
        now = int(time.time() * 1000)
        node["registration"]["sent_at"] = now
        node["registration"]["network"].update(observed_at=now, valid_until=now + 600_000)
        api.request("POST", "/internal/v1/nodes/register", json.dumps(node["registration"]),
                    {"Authorization": "Bearer " + node["token"], "Content-Type": "application/json"})
        answer = api.getresponse()
        print(answer.status, answer.read()[:300], flush=True)
    except OSError as error:
        print(error, flush=True)
    time.sleep(5)
"""

# Which of the addresses take a connection.
REACH = r"""
import json, socket, sys
def takes(address):
    host, port = address.rsplit(":", 1)
    try:
        socket.create_connection((host, int(port)), timeout=3).close()
        return True
    except OSError:
        return False
print(json.dumps({name: takes(address) for name, address in json.loads(sys.argv[1]).items()}))
"""

# How long each address takes to answer a path with a text, in seconds; none after half a minute.
FORWARDS = r"""
import http.client, json, sys, time
path, text, began, took = sys.argv[1], sys.argv[2], time.monotonic(), {}
for address in sys.argv[3:]:
    while address not in took and time.monotonic() - began < 30:
        try:
            asked = http.client.HTTPConnection(address, timeout=5)
            asked.request("GET", path)
            answer = asked.getresponse()
            if answer.status == 200 and text in answer.read().decode(errors="replace"):
                took[address] = round(time.monotonic() - began, 1)
                break
        except OSError:
            pass
        time.sleep(0.2)
print(json.dumps(took))
"""

# What a scrape of an address answers, without a token and with the one given.
SCRAPE = r"""
import http.client, json, sys
def scrape(headers):
    listener = http.client.HTTPConnection(sys.argv[1], timeout=10)
    listener.request("GET", "/metrics", headers=headers)
    return listener.getresponse().status
print(json.dumps([scrape({}), scrape({"Authorization": "Bearer " + sys.argv[2]})]))
"""

# What a browser does with the gateway: loads the page over HTTPS, and opens the WebSocket.
BROWSER = r"""
import json, socket, ssl, sys
address, name = sys.argv[1:]
context = ssl.create_default_context(cafile="/drill/ca.crt")
def ask(head):
    raw = socket.create_connection((address, 443), timeout=10)
    with context.wrap_socket(raw, server_hostname=name) as stream:
        stream.sendall(head.replace("\n", "\r\n").encode())
        answer = b""
        while b"\r\n\r\n" not in answer or (answer.startswith(b"HTTP/1.1 200 ") and b"</html>" not in answer):
            part = stream.recv(65536)
            if not part: break
            answer += part
        return answer.decode(errors="replace")
page = ask(f"GET / HTTP/1.1\nHost: {name}\nConnection: close\n\n")
upgrade = ask(f"GET /connect HTTP/1.1\nHost: {name}\nOrigin: https://{name}\nConnection: Upgrade\nUpgrade: websocket\n"
              "Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\nSec-WebSocket-Version: 13\n\n")
foreign = ask(f"GET /connect HTTP/1.1\nHost: {name}\nOrigin: https://elsewhere.example\nConnection: Upgrade\nUpgrade: websocket\n"
              "Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\nSec-WebSocket-Version: 13\n\n")
print(json.dumps({"page": page.split("\r\n")[0], "html": "<html" in page, "socket": upgrade.split("\r\n")[0],
                  "foreign": foreign.split("\r\n")[0]}))
"""


class Failed(Exception):
    """A step that did not hold, in a sentence."""


def run(*command, data=None, timeout=300, check=True):
    done = subprocess.run([str(c) for c in command], input=data, capture_output=True, timeout=timeout)
    if check and done.returncode != 0:
        said = (done.stderr or done.stdout).decode(errors="replace").strip()
        raise Failed(f"{' '.join(str(c) for c in command[:6])}: exit {done.returncode}: {said[-1500:]}")
    return done.stdout.decode(errors="replace")


def text64(data):
    return base64.urlsafe_b64encode(data).rstrip(b"=").decode()


def yaml_list(objects):
    return json.dumps({"apiVersion": "v1", "kind": "List", "items": objects}).encode()


class Drill:
    def __init__(self, options, work):
        self.options, self.work = options, work
        self.cluster = f"{options.name}-cluster"
        self.failed = 0
        self.report = open(options.report, "a", encoding="utf-8") if options.report else None
        self.tokens = {}

    # -- steps

    def step(self, name, act):
        began, held, said = time.monotonic(), True, None
        try:
            said = act()
        except (Failed, subprocess.TimeoutExpired) as error:
            held, said, self.failed = False, str(error), self.failed + 1
        line = {"step": name, "held": held, "seconds": round(time.monotonic() - began, 1), "found": said}
        print(f"{'ok  ' if held else 'FAIL'} {name} ({line['seconds']} s): {said}", flush=True)
        if self.report:
            self.report.write(json.dumps(line) + "\n")
            self.report.flush()
        return held

    # -- the cluster

    def inside(self, *command, **more):
        stdin = ["-i"] if more.get("data") is not None else []
        return run("docker", "exec", *stdin, self.cluster, *command, **more)

    def kubectl(self, *command, **more):
        return self.inside("kubectl", *command, **more)

    def get(self, *command):
        return json.loads(self.kubectl("get", *command, "-o", "json"))

    def python(self, namespace, script, *arguments, timeout=300):
        return self.kubectl("exec", "-n", namespace, "client", "--", "python3", "-c", script, *arguments,
                            timeout=timeout)

    def load_image(self, image, names):
        """Gives the cluster an image of this host under each of `names`, and answers its digest."""
        saved = subprocess.Popen(["docker", "save", image], stdout=subprocess.PIPE)
        subprocess.run(["docker", "exec", "-i", self.cluster, "ctr", "-n", "k8s.io", "images", "import",
                        "--index-name", "docker.io/drill/import:latest", "-"],
                       stdin=saved.stdout, capture_output=True, check=True, timeout=600)
        saved.wait()
        listed = self.inside("ctr", "-n", "k8s.io", "images", "ls").splitlines()
        rows = [row.split() for row in listed]
        digest = next(row[2] for row in rows if row and row[0] == "docker.io/drill/import:latest")
        for name in names:
            self.inside("ctr", "-n", "k8s.io", "images", "tag", "--force", "docker.io/drill/import:latest",
                        name.format(digest=digest))
        return digest

    def start_cluster(self):
        run("docker", "run", "-d", "--privileged", "--name", self.cluster, "--hostname", self.cluster,
            "--tmpfs", "/run", "--tmpfs", "/var/run", "--volume", f"{self.cluster}:/var/lib/rancher/k3s",
            self.options.k3s, "server", "--disable", "traefik,servicelb,metrics-server", timeout=900)
        deadline = time.monotonic() + 120
        while "True" not in self.inside("kubectl", "get", "nodes", "-o",
                                        "jsonpath={.items[*].status.conditions[?(@.type=='Ready')].status}",
                                        check=False):
            if time.monotonic() > deadline:
                raise Failed("the cluster's node is not ready within 120 s: "
                             + run("docker", "logs", "--tail", "5", self.cluster, check=False))
            time.sleep(1)
        # The cluster's own images come from this host, which may have them and reaches a registry.
        shipped = self.inside("sh", "-c", "cat /var/lib/rancher/k3s/server/manifests/*.yaml")
        own = set(re.findall(r'image:\s*"?([\w.-]+/[\w./-]+:[\w.-]+)"?\s', shipped)) | {"rancher/mirrored-pause:3.6"}
        own = {name.removeprefix("docker.io/") for name in own}
        for name in sorted(own):
            self.host_image(name)
            self.load_image(name, [f"docker.io/{name if '/' in name else 'library/' + name}"])
        # A pod of the cluster that began before its images were there waits for a registry.
        self.kubectl("delete", "pods", "-n", "kube-system", "--all", "--force", "--grace-period=0")
        self.kubectl("rollout", "status", "-n", "kube-system", "deployment/coredns", "--timeout=120s")
        return f"{self.options.k3s}, with {', '.join(sorted(own))}"

    def host_image(self, name):
        if subprocess.run(["docker", "image", "inspect", name], capture_output=True).returncode:
            run("docker", "pull", "-q", name, timeout=1800)

    # -- the deployment

    def build_images(self):
        self.digests = {}
        for name in IMAGES:
            image = f"{self.options.name}/agentrun-{name}:drill"
            run("docker", "build", "-q", "-f", TREE / "deploy/container/Containerfile", "--target",
                f"agentrun-{name}", "-t", image, self.options.binaries, timeout=600)
        return f"{len(IMAGES)} images of the container file"

    def fill_in(self):
        """The manifests as an operator leaves them: every placeholder replaced, every Secret made."""
        place = self.work / "cell"
        shutil.copytree(TREE / "deploy/kubernetes", place / "shipped")
        for name in IMAGES:
            image = f"agentrun/agentrun-{name}"
            self.digests[name] = self.load_image(f"{self.options.name}/agentrun-{name}:drill",
                                                 [f"docker.io/{image}@{{digest}}"])
        pinned = re.search(r"name: (nginxinc/\S+)\n\s+digest: (\S+)",
                           (place / "shipped/data-plane/kustomization.yaml").read_text())
        self.host_image("@".join(pinned.groups()))
        self.load_image("@".join(pinned.groups()), [f"docker.io/{pinned[1]}@{pinned[2]}"])
        for file in place.glob("shipped/*/kustomization.yaml"):
            def with_digest(match):
                return match[1] + self.digests[match[2]]
            text = re.sub(r"(name: agentrun/agentrun-(\S+)\n\s+digest: )\S+", with_digest, file.read_text())
            file.write_text(text)

        kit = self.work / "tls"
        names = [f"agentrun-{n}=agentrun-{n}.{NAMESPACE}.svc" for n in IMAGES]
        run(TREE / "scripts/tls-certs.sh", "--days", "2", kit, *names, "postgres=postgres.database",
            f"{NODE}={NODE}.nodes", DESKTOP)
        self.tls = lambda name: {"tls.crt": (kit / f"{name}.crt").read_bytes(),
                                 "tls.key": (kit / f"{name}.key").read_bytes(),
                                 "ca.crt": (kit / "ca.crt").read_bytes()}
        key = run("openssl", "genpkey", "-algorithm", "ed25519")
        (self.work / "ticket.pem").write_text(key)
        seed = subprocess.run(["openssl", "pkey", "-outform", "DER"], input=key.encode(), capture_output=True,
                              check=True).stdout[-32:]
        public = subprocess.run(["openssl", "pkey", "-pubout", "-outform", "DER"], input=key.encode(),
                                capture_output=True, check=True).stdout[-32:]
        self.instance = f"{int(time.time() * 1000):012x}7{secrets.token_hex(2)[1:]}8{secrets.token_hex(8)[1:]}"

        def fill(file, pairs):
            path = place / "shipped" / file
            text = path.read_text()
            for old, new in pairs:
                if text.count(old) != 1:
                    raise Failed(f"{file} holds {old!r} {text.count(old)} times")
                text = text.replace(old, new)
            if "REPLACE" in re.sub(r"(?m)^\s*#.*$", "", text):
                raise Failed(f"{file} has another placeholder")
            path.write_text(text)

        node_line = re.search(r"\n +# (\{ node_id = .*)", (place / "shipped/control-plane/api-server.yaml").read_text())
        fill("control-plane/api-server.yaml", [
            ("REPLACE: the https URL by which clients reach this API", "https://api.cell-a.example.net"),
            ("REPLACE: the https URL by which clients reach the public ingress", "https://ingress.cell-a.example.net"),
            ("# " + node_line[1], re.sub(r'instance_uid = "\w+"', f'instance_uid = "{self.instance}"', node_line[1])),
        ])
        fill("data-plane/ingress.yaml", [
            ("REPLACE: the pod network of the ingress controller", "10.42.0.0/16"),
            ("A" * 43, text64(public)),
        ])
        fill("data-plane/desktop-gateway.yaml", [
            (f"REPLACE: https://{DESKTOP}", f"https://{DESKTOP}"),
            (f"REPLACE: https://{NODE}.example.net:8443", f"https://{NODE}.nodes:8443"),
        ])

        token = lambda name: self.tokens.setdefault(name, text64(secrets.token_bytes(32)))
        password = secrets.token_hex(16)
        seal, forwarding = text64(secrets.token_bytes(32)), text64(secrets.token_bytes(32))
        as_node = f"{NODE}={token('control')}\n"
        held = {
            "store": {
                "postgres-url": f"postgres://agentrun:{password}@postgres.database:5432/agentrun",
                "postgres-ca.crt": (kit / "ca.crt").read_bytes(), "api-server.token": token("store-api"),
                "admin-worker.token": token("store-admin"), "collector.token": token("store-collector"),
                "scraper.token": token("store-scraper"), **self.tls("agentrun-store")},
            "api-server": {
                "store.token": token("store-api"), "ticket.seed": text64(seed), "data-plane.token": token("data-plane"),
                "warm-controller.token": token("warm"), "migrator.token": token("migrator"), "toolkit-seal.key": seal,
                "operator.token": token("operator"), "metrics-scraper.token": token("scraper"),
                "tenant-default.token": token("tenant"), f"{NODE}.identity": token("identity"),
                f"{NODE}.control": token("control"), **self.tls("agentrun-api-server")},
            "admin": {
                "store.token": token("store-admin"), "nodes.tokens": as_node, "warm-controller.token": token("warm"),
                "migrator.token": token("migrator"), "toolkit-seal.key": seal, "metrics-scraper.token": token("scraper"),
                **self.tls("agentrun-admin")},
            "collector": {
                "store.token": token("store-collector"), "nodes.tokens": as_node, "metrics-scraper.token": token("scraper"),
                "origin-credentials": json.dumps({"Version": 1, "AccessKeyId": "drill", "SecretAccessKey": "drill-secret"}),
                **self.tls("agentrun-collector")},
            "operator": {"tenant.token": token("tenant"), "metrics-scraper.token": token("scraper"), "ca.crt": (kit / "ca.crt").read_bytes()},
            "ingress": {
                "forwarding.key": forwarding, "service.token": token("data-plane"), "metrics-scraper.token": token("scraper"),
                **{k.replace("tls.", "ingress."): v for k, v in self.tls("agentrun-ingress").items()}},
        }
        encode = lambda data: {k: base64.b64encode(v if isinstance(v, bytes) else v.encode()).decode()
                               for k, v in data.items()}
        secret = lambda name, data, namespace=NAMESPACE, kind="Opaque": {
            "apiVersion": "v1", "kind": "Secret", "type": kind,
            "metadata": {"name": name, "namespace": namespace}, "data": encode(data)}
        for name, data in held.items():
            patch = secret(f"agentrun-{name}", data)
            (place / f"{name}.json").write_text(json.dumps(patch))
        (place / "kustomization.yaml").write_text(json.dumps({
            "apiVersion": "kustomize.config.k8s.io/v1beta1", "kind": "Kustomization", "resources": ["shipped"],
            "patches": [{"path": f"{name}.json"} for name in held]}))
        desktop = self.tls(DESKTOP)
        desktop.pop("ca.crt")
        beside = [
            {"apiVersion": "v1", "kind": "Namespace", "metadata": {"name": NAMESPACE}},
            secret("agentrun-desktop-tls", desktop, kind="kubernetes.io/tls"),
            {"apiVersion": "v1", "kind": "ConfigMap", "metadata": {"name": "agentrun-owner-ca", "namespace": NAMESPACE},
             "data": {"ca.pem": (kit / "ca.crt").read_text()}},
        ]
        self.around(secret, password)
        self.kubectl("apply", "--server-side", "-f", "-", data=yaml_list(beside))
        run("docker", "exec", self.cluster, "mkdir", "-p", "/drill")
        run("docker", "cp", place, f"{self.cluster}:/drill/")
        return "7 Secrets, 3 ConfigMaps, 8 image digests"

    def around(self, secret, password):
        """What a cell has around it: the database, a node, and who calls it."""
        python, postgres = self.options.python, self.options.postgres
        for image in (python, postgres):
            self.host_image(image)
            self.load_image(image, [f"docker.io/library/{image}"])
        spaces = ["database", "nodes", "clients", "monitoring"]
        registration = {
            "instance": {"node_id": NODE, "instance_uid": self.instance}, "node_tag": NODE_TAG,
            "control_address": f"https://{NODE}.nodes:8443", "data_plane_address": f"https://{NODE}.nodes:8443",
            "fact_address": None, "beat_interval_secs": 5, "catalog": {"revision": 1, "descriptors": []},
            "capabilities": [], "allocatable": {},
            "network": {"egress_connect_v4": False, "egress_connect_v6": False, "nat64": False,
                        "native_guest_families": [], "dns": False, "mtu": 1500, "probe_generation": 1},
            "cpu": {"vendor": "drill", "family": "0", "model": "0", "current_template": "drill",
                    "qualified_templates": []},
            "restore_format": None, "remote_memory": [], "rootfs": []}
        node = {"answer": ANSWER, "api": f"agentrun-api-server.{NAMESPACE}.svc", "token": self.tokens["identity"],
                "registration": registration}

        def pod(name, namespace, image, command, files, **more):
            return {"apiVersion": "v1", "kind": "Pod",
                    "metadata": {"name": name, "namespace": namespace, "labels": {"app": name}},
                    "spec": {"terminationGracePeriodSeconds": 1, "automountServiceAccountToken": False,
                             "securityContext": more.pop("security", {}),
                             "containers": [{"name": name, "image": f"docker.io/library/{image}",
                                             "imagePullPolicy": "Never", **command,
                                             "volumeMounts": [{"name": "files", "mountPath": "/drill"}], **more}],
                             "volumes": [{"name": "files", "secret": {"secretName": files, "defaultMode": 0o440}}]}}

        def service(name, namespace, port):
            return {"apiVersion": "v1", "kind": "Service", "metadata": {"name": name, "namespace": namespace},
                    "spec": {"selector": {"app": name}, "ports": [{"port": port}]}}

        trust = {"ca.crt": self.tls(NODE)["ca.crt"]}
        sleep = {"command": ["sleep", "infinity"]}
        objects = [{"apiVersion": "v1", "kind": "Namespace", "metadata": {"name": space}} for space in spaces] + [
            secret("postgres", self.tls("postgres"), "database"),
            pod("postgres", "database", postgres, {"args": [
                "-c", "ssl=on", "-c", "ssl_cert_file=/drill/tls.crt", "-c", "ssl_key_file=/drill/tls.key",
                "-c", "max_connections=300"]}, "postgres", security={"fsGroup": 70},
                env=[{"name": "POSTGRES_USER", "value": "agentrun"}, {"name": "POSTGRES_PASSWORD", "value": password}]),
            service("postgres", "database", 5432),
            secret(NODE, {**self.tls(NODE), "node.json": json.dumps(node)}, "nodes"),
            pod(NODE, "nodes", python, {"command": ["python3", "-c", STAND_IN]}, NODE),
            service(NODE, "nodes", 8443),
            secret("client", trust, "clients"), pod("client", "clients", python, sleep, "client"),
            secret("client", trust, "monitoring"), pod("client", "monitoring", python, sleep, "client"),
        ]
        self.kubectl("apply", "--server-side", "-f", "-", data=yaml_list(objects))
        self.kubectl("wait", "--for=condition=Ready", "pod/postgres", "-n", "database", "--timeout=120s")

    def apply(self):
        began = time.monotonic()
        self.kubectl("apply", "--server-side", "-k", "/drill/cell")
        waits, late = {}, []
        for name, replicas in DEPLOYMENTS.items():
            while True:
                ready = self.get("deployment", name, "-n", NAMESPACE)["status"].get("readyReplicas", 0)
                waits[name] = round(time.monotonic() - began, 1)
                if ready == replicas or waits[name] > 60:
                    break
                time.sleep(0.5)
            if ready != replicas:
                late.append(f"{name}: {ready} of {replicas} ({self.why(name)})")
        if late:
            raise Failed("not ready within 60 s: " + "; ".join(late))
        return waits

    def registered(self):
        """The first node of the cell: the replicas it registers with never had a live one."""
        deadline = time.monotonic() + 30
        while not (said := self.kubectl("logs", "-n", "nodes", NODE, "--tail=1", check=False).strip()).startswith("200 "):
            if time.monotonic() > deadline:
                raise Failed(f"the node is refused: {said[:400]}")
            time.sleep(1)
        # A public ingress whose node table is older asks an API server for the owner, and that one asks
        # the node. A real node answers it. The stand-in does not, so a load that starts at once would
        # count the requests that came before the ingress read its table again.
        sandbox, ticket = self.ticket()
        addresses = [f"{pod['status']['podIP']}:8080" for pod in self.pods("agentrun-ingress")]
        took = json.loads(self.python("clients", FORWARDS, f"/sandbox/{sandbox}/8080/?cap={ticket}", ANSWER, *addresses))
        if len(took) != len(addresses):
            raise Failed(f"{len(addresses) - len(took)} of {len(addresses)} ingress replicas do not forward to it within 30 s")
        return f"with no node live before it; {len(took)} ingress replicas forward to it within {max(took.values())} s"

    def why(self, name):
        """The last words of a Deployment's pods that are not ready."""
        said = []
        for pod in self.pods(name, ready=False):
            for status in pod["status"].get("initContainerStatuses", []) + pod["status"].get("containerStatuses", []):
                waiting = status["state"].get("waiting", {}).get("reason")
                logs = self.kubectl("logs", "-n", NAMESPACE, pod["metadata"]["name"], "-c", status["name"], "--tail=3",
                                    check=False).strip()
                if not status["ready"]:
                    said.append(f"{status['name']} {waiting or ''} {logs[-400:]}")
            said += [c["message"] for c in pod["status"].get("conditions", []) if c.get("reason") == "Unschedulable"]
        return " | ".join(said[:3])

    def pods(self, name, ready=True):
        found = self.get("pods", "-n", NAMESPACE, "-l", f"app.kubernetes.io/name={name}")["items"]
        is_ready = lambda pod: any(c["type"] == "Ready" and c["status"] == "True"
                                   for c in pod["status"].get("conditions", []))
        return [pod for pod in found if is_ready(pod) == ready and "deletionTimestamp" not in pod["metadata"]]

    def endpoints(self, name):
        """The ready addresses behind a Service."""
        slices = self.get("endpointslices", "-n", NAMESPACE, "-l", f"kubernetes.io/service-name={name}")["items"]
        return {address for piece in slices for endpoint in piece.get("endpoints") or []
                if endpoint["conditions"].get("ready") for address in endpoint["addresses"]}

    # -- what is asked

    def ticket(self):
        """An ingress ticket for a sandbox of the stand-in's, signed as the API servers sign."""
        now, sandbox = int(time.time()), f"ar1-{TENANT_TAG}-{'0' * 24}1-{NODE_TAG}"
        claims = {"exp": now + 7200, "iat": now, "kid": "cell-a-1", "port": 8080, "profile": "ingress",
                  "sandbox_id": sandbox, "tenant": TENANT_TAG, "ver": 1}
        payload = json.dumps(claims, separators=(",", ":"), sort_keys=True).encode()
        (self.work / "payload").write_bytes(payload)
        signature = subprocess.run(["openssl", "pkeyutl", "-sign", "-rawin", "-inkey", self.work / "ticket.pem", "-in",
                                    self.work / "payload"], capture_output=True, check=True).stdout
        return sandbox, f"atk1.{text64(payload)}.{text64(signature)}"

    def loads(self):
        sandbox, ticket = self.ticket()
        through_ingress = {"name": "ingress", "rate": 100, "holds": ANSWER,
                           "url": f"http://agentrun-ingress.{NAMESPACE}.svc/sandbox/{sandbox}/8080/?cap={ticket}"}
        # A list is read from the store, so it also says whether a store serves the API servers.
        through_api = {"name": "api", "rate": 50, "holds": "{", "ca": "/drill/ca.crt",
                       "url": f"https://agentrun-api-server.{NAMESPACE}.svc:8443/v1/snapshots",
                       "headers": {"Authorization": f"Bearer {self.tokens['tenant']}"}}
        return {"agentrun-ingress": through_ingress, "agentrun-api-server": through_api, "agentrun-store": through_api}

    def rollout(self, name):
        load = self.loads()[name]
        self.python("clients", "import os; os.path.exists('/tmp/stop') and os.remove('/tmp/stop')")
        command = ["docker", "exec", self.cluster, "kubectl", "exec", "-n", "clients", "client", "--", "python3", "-c",
                   LOAD, json.dumps([load]), "/tmp/stop"]
        client = subprocess.Popen(command, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        try:
            time.sleep(5)
            before = {pod["metadata"]["name"] for pod in self.pods(name)}
            began = time.monotonic()
            self.kubectl("rollout", "restart", "-n", NAMESPACE, f"deployment/{name}")
            self.kubectl("rollout", "status", "-n", NAMESPACE, f"deployment/{name}", "--timeout=300s", timeout=320)
            # Until the last old pod has gone, which serves on after it is no longer counted.
            while any(pod["metadata"]["name"] in before for pod in self.get(
                    "pods", "-n", NAMESPACE, "-l", f"app.kubernetes.io/name={name}")["items"]):
                if time.monotonic() - began > 400:
                    raise Failed("the old pods do not end")
                time.sleep(1)
            took = round(time.monotonic() - began, 1)
            time.sleep(3)
        finally:
            self.python("clients", "open('/tmp/stop', 'w').close()")
            out, error = client.communicate(timeout=60)
        if client.returncode:
            raise Failed(error.decode(errors="replace")[-600:])
        seen = json.loads(out)[load["name"]]
        if seen["failed"] or seen["served"] < load["rate"] * took * 0.8:
            raise Failed(f"in {took} s: {json.dumps(seen)}")
        return f"{seen['served']} requests in {took} s, 0 failed, the slowest {seen['slowest_ms']} ms"

    def policies(self):
        address = lambda name, port: f"{self.pods(name)[0]['status']['podIP']}:{port}"
        closed = {"the store": address("agentrun-store", 2671), "the admin worker's metrics": address("agentrun-admin", 2672),
                  "the collector's metrics": address("agentrun-collector", 2673),
                  "the ingress's metrics": address("agentrun-ingress", 2681),
                  "the gateway's metrics": address("agentrun-desktop-gateway", 2684)}
        opened = {"the API": address("agentrun-api-server", 8443), "the ingress": address("agentrun-ingress", 8080),
                  "the gateway": address("agentrun-desktop-gateway", 8443)}
        stranger = json.loads(self.python("clients", REACH, json.dumps({**closed, **opened})))
        scraper = json.loads(self.python("monitoring", REACH, json.dumps(closed)))
        wrong = [f"another namespace reaches {name}" for name in closed if stranger[name]]
        wrong += [f"another namespace does not reach {name}" for name in opened if not stranger[name]]
        wrong += [f"the monitoring namespace does not reach {name}" for name in closed if not scraper[name]]
        # The policy lets the scraper connect; the listener then asks for its token. The store's port is
        # no metrics listener, and the gateway holds no secret.
        listeners = {name: at for name, at in closed.items() if name.endswith("metrics") and "gateway" not in name}
        for name, at in listeners.items():
            without, shown = json.loads(self.python("monitoring", SCRAPE, at, self.tokens["scraper"]))
            if (without, shown) != (401, 200):
                wrong.append(f"{name} answer {without} without the token and {shown} with it")
        if wrong:
            raise Failed("; ".join(wrong))
        return f"closed to another namespace, open to monitoring: {', '.join(closed)}; {len(listeners)} ask for the token"

    def hung(self, name, container):
        """A process that stands still leaves its Service, and comes back when it goes on."""
        pod = self.pods(name)[0]
        address = pod["status"]["podIP"]
        status = next(s for s in pod["status"]["containerStatuses"] if s["name"] == container)
        inspected = json.loads(self.inside("crictl", "inspect", status["containerID"].split("//")[1]))
        pid = str(inspected["info"]["pid"])
        self.inside("kill", "-STOP", pid)
        began = time.monotonic()
        try:
            while address in self.endpoints(name):
                if time.monotonic() - began > 30:
                    raise Failed(f"still behind its Service after 30 s: {address}")
                time.sleep(0.5)
            left = round(time.monotonic() - began, 1)
        finally:
            self.inside("kill", "-CONT", pid)
        began = time.monotonic()
        while address not in self.endpoints(name):
            if time.monotonic() - began > 30:
                raise Failed(f"out of its Service after {left} s, and not back 30 s after it went on")
            time.sleep(0.5)
        return f"out after {left} s, back {round(time.monotonic() - began, 1)} s after it went on"

    def desktop(self):
        checked = subprocess.run(
            ["docker", "exec", self.cluster, "kubectl", "exec", "-n", NAMESPACE, "deployment/agentrun-desktop-gateway", "-c",
             "proxy", "--", "nginx", "-t", "-c", "/etc/agentrun-desktop-gateway/nginx.conf"], capture_output=True)
        said = checked.stderr.decode(errors="replace").strip()
        if checked.returncode or "test is successful" not in said:
            raise Failed(f"nginx -t: {said}")
        address = self.get("service", "agentrun-desktop-gateway", "-n", NAMESPACE)["spec"]["clusterIP"]
        seen = json.loads(self.python("clients", BROWSER, address, DESKTOP))
        if not (" 200 " in seen["page"] and seen["html"] and " 101 " in seen["socket"] and " 403" in seen["foreign"]):
            raise Failed(json.dumps(seen))
        return seen

    def maintenance(self):
        self.kubectl("create", "job", "-n", NAMESPACE, "--from=cronjob/agentrun-store-maintenance", "drill")
        self.kubectl("wait", "--for=condition=Complete", "job/drill", "-n", NAMESPACE, "--timeout=180s", timeout=200)
        logs = self.kubectl("logs", "-n", NAMESPACE, "job/drill", "-c", "drill").strip().splitlines()
        return logs[-1] if logs else "a copy, restored and checked"

    def remove(self):
        run("docker", "rm", "-f", "-v", self.cluster, check=False)
        run("docker", "volume", "rm", self.cluster, check=False)
        run("docker", "image", "rm", *(f"{self.options.name}/agentrun-{name}:drill" for name in IMAGES), check=False)


def main():
    parser = argparse.ArgumentParser(usage=__doc__.split("\n\n")[1].removeprefix("usage: "))
    parser.add_argument("--binaries", required=True, type=pathlib.Path)
    parser.add_argument("--report")
    parser.add_argument("--name", default="agentrun-k8s")
    parser.add_argument("--keep", action="store_true")
    parser.add_argument("--k3s", default="rancher/k3s:v1.36.2-k3s1")
    parser.add_argument("--postgres", default="postgres:17-alpine")
    parser.add_argument("--python", default="python:3.12-alpine")
    options = parser.parse_args()
    needed = [f"agentrun-{name}" for name in IMAGES]
    needed += ["agentrun-store-maintenance", "agentrun-desktop/index.html", "ca-certificates.crt"]
    missing = [name for name in needed if not (options.binaries / name).is_file()]
    if missing:
        parser.error(f"{options.binaries} lacks {', '.join(missing)}")
    with tempfile.TemporaryDirectory(prefix="agentrun-k8s.") as work:
        drill = Drill(options, pathlib.Path(work))
        if run("docker", "ps", "-aq", "--filter", f"name=^{drill.cluster}$").strip():
            parser.error(f"a container {drill.cluster} is there already")
        try:
            up = all(drill.step(name, act) for name, act in [
                ("the container file builds every image", drill.build_images),
                ("a cluster starts", drill.start_cluster),
                ("the manifests are filled in", drill.fill_in),
                ("every replica is ready within 60 s", drill.apply),
            ])
            if up:
                drill.step("a node registers through the Service", drill.registered)
                for name in ("agentrun-ingress", "agentrun-api-server", "agentrun-store"):
                    drill.step(f"a rollout of {name} under load", lambda name=name: drill.rollout(name))
                drill.step("the policies are enforced", drill.policies)
                for name, container in (("agentrun-ingress", "ingress"), ("agentrun-api-server", "api-server"),
                                        ("agentrun-store", "store")):
                    drill.step(f"a hung replica of {name} leaves its Service",
                               lambda name=name, container=container: drill.hung(name, container))
                drill.step("a browser reaches the desktop gateway", drill.desktop)
                drill.step("the store's copy is made and restored", drill.maintenance)
        finally:
            if not options.keep:
                drill.remove()
    print(f"RESULT {'FAIL' if drill.failed else 'PASS'}: {drill.failed} steps failed", flush=True)
    return 1 if drill.failed else 0


if __name__ == "__main__":
    sys.exit(main())
