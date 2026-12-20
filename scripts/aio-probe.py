#!/usr/bin/env python3
"""Probes the All-in-One image's services in a sandbox, as a client of the image and nothing else.

    aio-probe.py --ingress HOST:PORT --sandbox ID (--ticket T | --ticket-file F)
                 [--mode native|sentry | --kernel-is TEXT | --kernel-is-not TEXT]
                 [--wait-secs 300] [--stable-secs 30] [--only ping,shell,...] [--report FILE]
                 [--port 8080]
    aio-probe.py --direct HOST:PORT ...          the image run elsewhere, no node in between

--checks is taken for --only. --kernel-is TEXT asks that the guest's /proc/version start with
TEXT, --kernel-is-not TEXT that it does not; --mode sentry and --mode native ask the same of the
sentry's kernel line.

A call of the image's sandbox API passes only when it answers 200 with a body whose `success` is
true; any other answer that carries a `success` field must carry it true.

Every request opens a port stream of its own: a raw socket to the node's ingress, a
`GET /v1/sandboxes/<id>/ports/<port>` with `Connection: Upgrade`, `Upgrade: agentrun-vsock` and
the connect ticket as its bearer, answered 101; then HTTP/1.1 or WebSocket (masked frames, the
accept key checked, pings answered) over it, to the image's gateway.

The probe writes no file in the guest and runs no command of its own: what it learns of the guest
it asks the image's shell service, as an agent does. Each check is retried every 2 s until it
passes or --wait-secs from the probe's start runs out (a ready gateway does not mean that every
component behind it answers yet); the report records when each first passed.

Checks: ping sandbox kernel shell file jupyter nodejs browser_info devtools screenshot vnc
code_server jupyter_lab mcp pages programs. Exit status 0 when every check asked passed.
"""

import argparse
import base64
import hashlib
import json
import os
import socket
import struct
import sys
import time
import urllib.parse

CHECKS = [
    "ping",
    "sandbox",
    "kernel",
    "shell",
    "file",
    "jupyter",
    "nodejs",
    "browser_info",
    "devtools",
    "screenshot",
    "vnc",
    "code_server",
    "jupyter_lab",
    "mcp",
    "pages",
    "programs",
]
SENTRY_KERNEL = "Linux version 6.18.0-sentry (sentry) #1 SMP"
WS_GUID = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11"
MCP_PROTOCOL = "2025-03-26"
SUPERVISOR_SOCKET = "unix:///var/run/supervisor.sock"
RETRY_SECS = 2.0
PNG_SIGNATURE = b"\x89PNG\r\n\x1a\n"


class ProbeError(Exception):
    """A check's attempt that did not pass, and why."""


def excerpt(data, limit=200):
    if isinstance(data, bytes):
        data = data.decode("utf-8", "replace")
    data = " ".join(str(data).split())
    return data if len(data) <= limit else data[:limit] + "…"


class Conn:
    """A byte stream with a read buffer."""

    def __init__(self, sock, pending=b""):
        self.sock = sock
        self.buf = bytearray(pending)
        self.eof = False

    def fill(self):
        if self.eof:
            return False
        chunk = self.sock.recv(65536)
        if not chunk:
            self.eof = True
            return False
        self.buf += chunk
        return True

    def read_until(self, marker, limit=1 << 20):
        while True:
            at = self.buf.find(marker)
            if at >= 0:
                data = bytes(self.buf[: at + len(marker)])
                del self.buf[: at + len(marker)]
                return data
            if len(self.buf) > limit:
                raise ProbeError("a response head past 1 MiB")
            if not self.fill():
                raise ProbeError(f"the stream ended before {marker!r}: {excerpt(bytes(self.buf))}")

    def read_exact(self, count):
        while len(self.buf) < count:
            if not self.fill():
                raise ProbeError(f"the stream ended {count - len(self.buf)} bytes short")
        data = bytes(self.buf[:count])
        del self.buf[:count]
        return data

    def read_some(self):
        if not self.buf and not self.fill():
            return b""
        data = bytes(self.buf)
        self.buf.clear()
        return data

    def send(self, data):
        self.sock.sendall(data)

    def close(self):
        try:
            self.sock.close()
        except OSError:
            pass


def parse_head(head):
    lines = head.decode("iso-8859-1").split("\r\n")
    parts = lines[0].split(" ", 2)
    if len(parts) < 2 or not parts[1].isdigit():
        raise ProbeError(f"not an HTTP answer: {excerpt(lines[0])}")
    headers = {}
    for line in lines[1:]:
        if ":" in line:
            name, _, value = line.partition(":")
            headers[name.strip().lower()] = value.strip()
    return int(parts[1]), headers


class Response:
    def __init__(self, status, headers, body):
        self.status = status
        self.headers = headers
        self.body = body

    def text(self):
        return self.body.decode("utf-8", "replace")

    def json(self):
        try:
            return json.loads(self.body)
        except ValueError as error:
            raise ProbeError(f"not JSON ({error}): {excerpt(self.body)}") from None


class Target:
    """How the probe reaches the image's gateway."""

    def __init__(self, args):
        self.args = args
        self.timeout = args.timeout_secs
        if args.direct:
            self.direct = split_address(args.direct)
            self.ingress = None
            self.ticket = None
        else:
            self.direct = None
            self.ingress = split_address(args.ingress)
            if args.ticket_file:
                with open(args.ticket_file) as handle:
                    self.ticket = handle.read().strip()
            else:
                self.ticket = args.ticket
            if not args.sandbox or not self.ticket:
                raise SystemExit("aio-probe: --sandbox and a ticket name the port stream")

    def open(self):
        """A stream to the guest port: through a port stream, or directly."""
        if self.direct:
            sock = socket.create_connection(self.direct, timeout=self.timeout)
            return Conn(sock)
        sock = socket.create_connection(self.ingress, timeout=self.timeout)
        conn = Conn(sock)
        host = f"{self.ingress[0]}:{self.ingress[1]}"
        conn.send(
            (
                f"GET /v1/sandboxes/{self.args.sandbox}/ports/{self.args.port} HTTP/1.1\r\n"
                f"Host: {host}\r\n"
                "Connection: Upgrade\r\n"
                "Upgrade: agentrun-vsock\r\n"
                f"Authorization: Bearer {self.ticket}\r\n"
                "\r\n"
            ).encode()
        )
        status, headers = parse_head(conn.read_until(b"\r\n\r\n"))
        if status != 101:
            body = conn.read_some()
            conn.close()
            raise ProbeError(f"the port stream answered {status}, not 101: {excerpt(body)}")
        return conn

    def host(self):
        return f"127.0.0.1:{self.args.port}"


def split_address(text):
    host, _, port = text.rpartition(":")
    host = host.strip("[]")
    if not host or not port.isdigit():
        raise SystemExit(f"aio-probe: {text} is not HOST:PORT")
    return host, int(port)


def read_body(conn, status, headers, method, stop=None):
    """The body of an answer: by length, chunked, or until the stream ends. `stop`, given the body
    so far, ends the read early (an event stream that stays open after the answer it carries)."""
    if method == "HEAD" or status in (204, 304) or 100 <= status < 200:
        return b""
    if headers.get("transfer-encoding", "").lower().endswith("chunked"):
        body = bytearray()
        while True:
            size_line = conn.read_until(b"\r\n").strip()
            size = int(size_line.split(b";")[0] or b"0", 16)
            if size == 0:
                conn.read_until(b"\r\n")
                return bytes(body)
            body += conn.read_exact(size)
            conn.read_exact(2)
            if stop and stop(bytes(body)):
                return bytes(body)
    if "content-length" in headers:
        return conn.read_exact(int(headers["content-length"]))
    body = bytearray()
    while True:
        chunk = conn.read_some()
        if not chunk:
            return bytes(body)
        body += chunk
        if stop and stop(bytes(body)):
            return bytes(body)


def request(target, method, path, body=None, headers=None, stop=None):
    conn = target.open()
    try:
        payload = b""
        lines = [f"{method} {path} HTTP/1.1", f"Host: {target.host()}", "Connection: close"]
        if body is not None:
            payload = body if isinstance(body, bytes) else json.dumps(body).encode()
            lines.append(f"Content-Length: {len(payload)}")
            if not any(k.lower() == "content-type" for k in (headers or {})):
                lines.append("Content-Type: application/json")
        for name, value in (headers or {}).items():
            lines.append(f"{name}: {value}")
        conn.send(("\r\n".join(lines) + "\r\n\r\n").encode() + payload)
        while True:
            status, answer_headers = parse_head(conn.read_until(b"\r\n\r\n"))
            if status == 100:
                continue
            break
        data = read_body(conn, status, answer_headers, method, stop)
        return Response(status, answer_headers, data)
    finally:
        conn.close()


def get(target, path, **kwargs):
    return request(target, "GET", path, **kwargs)


def post(target, path, body, **kwargs):
    return request(target, "POST", path, body=body, **kwargs)


def ok(response, what):
    """A 200 answer; one whose JSON body carries `success` must carry it true."""
    if response.status != 200:
        raise ProbeError(f"{what} answered {response.status}: {excerpt(response.body)}")
    if "json" in response.headers.get("content-type", ""):
        try:
            document = response.json()
        except (ProbeError, ValueError):
            document = None
        if isinstance(document, dict) and "success" in document and document["success"] is not True:
            raise ProbeError(f"{what} did not succeed: {excerpt(response.body, 300)}")
    return response


def api(response, what):
    """A call of the image's sandbox API: 200, and a JSON body whose `success` is true."""
    ok(response, what)
    try:
        document = response.json()
    except (ProbeError, ValueError):
        raise ProbeError(f"{what} answered no JSON: {excerpt(response.body, 300)}") from None
    if not isinstance(document, dict) or document.get("success") is not True:
        raise ProbeError(f"{what} did not succeed: {excerpt(response.body, 300)}")
    return response


def find(value, key):
    """The first value of `key` anywhere in a JSON document, depth first."""
    if isinstance(value, dict):
        if key in value:
            return value[key]
        for item in value.values():
            found = find(item, key)
            if found is not None:
                return found
    elif isinstance(value, list):
        for item in value:
            found = find(item, key)
            if found is not None:
                return found
    return None


def strings(value):
    """Every string in a JSON document."""
    if isinstance(value, str):
        yield value
    elif isinstance(value, dict):
        for item in value.values():
            yield from strings(item)
    elif isinstance(value, list):
        for item in value:
            yield from strings(item)


# --- the image's shell service ----------------------------------------------------------------


def shell(target, command, timeout=60):
    """Runs a command through the image's shell service; answers (exit code, output)."""
    answer = api(post(target, "/v1/shell/exec", {"command": command, "timeout": timeout}), "/v1/shell/exec")
    document = answer.json()
    data = document.get("data", document)
    output = find(data, "output")
    if output is None:
        output = find(data, "stdout") or ""
    code = find(data, "exit_code")
    if code is None:
        status = find(data, "status")
        code = 0 if status in ("completed", "success", "ok") else -1
    return int(code), str(output)


# --- WebSocket over a stream (RFC 6455) --------------------------------------------------------


class WebSocket:
    def __init__(self, conn):
        self.conn = conn

    @classmethod
    def open(cls, target, path, protocol=None, headers=None):
        conn = target.open()
        key = base64.b64encode(os.urandom(16)).decode()
        lines = [
            f"GET {path} HTTP/1.1",
            f"Host: {target.host()}",
            "Upgrade: websocket",
            "Connection: Upgrade",
            f"Sec-WebSocket-Key: {key}",
            "Sec-WebSocket-Version: 13",
        ]
        if protocol:
            lines.append(f"Sec-WebSocket-Protocol: {protocol}")
        for name, value in (headers or {}).items():
            lines.append(f"{name}: {value}")
        conn.send(("\r\n".join(lines) + "\r\n\r\n").encode())
        status, answer = parse_head(conn.read_until(b"\r\n\r\n"))
        if status != 101:
            body = conn.read_some()
            conn.close()
            raise ProbeError(f"{path} answered {status}, not 101: {excerpt(body)}")
        expected = base64.b64encode(hashlib.sha1((key + WS_GUID).encode()).digest()).decode()
        if answer.get("sec-websocket-accept") != expected:
            conn.close()
            raise ProbeError(f"{path}'s accept key is {answer.get('sec-websocket-accept')!r}, not {expected!r}")
        return cls(conn)

    def send(self, payload, opcode=1):
        if isinstance(payload, str):
            payload = payload.encode()
        header = bytearray([0x80 | opcode])
        length = len(payload)
        if length < 126:
            header.append(0x80 | length)
        elif length < 1 << 16:
            header.append(0x80 | 126)
            header += struct.pack("!H", length)
        else:
            header.append(0x80 | 127)
            header += struct.pack("!Q", length)
        mask = os.urandom(4)
        masked = bytes(b ^ mask[i % 4] for i, b in enumerate(payload))
        self.conn.send(bytes(header) + mask + masked)

    def frame(self):
        first, second = self.conn.read_exact(2)
        opcode = first & 0x0F
        fin = bool(first & 0x80)
        length = second & 0x7F
        if length == 126:
            (length,) = struct.unpack("!H", self.conn.read_exact(2))
        elif length == 127:
            (length,) = struct.unpack("!Q", self.conn.read_exact(8))
        mask = self.conn.read_exact(4) if second & 0x80 else None
        payload = self.conn.read_exact(length)
        if mask:
            payload = bytes(b ^ mask[i % 4] for i, b in enumerate(payload))
        return fin, opcode, payload

    def recv(self):
        """The next message: (opcode, payload); pings are answered, a close ends the socket."""
        message = bytearray()
        message_opcode = None
        while True:
            fin, opcode, payload = self.frame()
            if opcode == 9:
                self.send(payload, opcode=10)
                continue
            if opcode == 10:
                continue
            if opcode == 8:
                raise ProbeError(f"the WebSocket closed: {excerpt(payload[2:])}")
            if opcode != 0:
                message_opcode = opcode
            message += payload
            if fin:
                return message_opcode, bytes(message)

    def close(self):
        try:
            self.send(struct.pack("!H", 1000), opcode=8)
        except OSError:
            pass
        self.conn.close()


# --- the checks --------------------------------------------------------------------------------


def check_ping(target, state):
    ok(get(target, "/v1/ping"), "/v1/ping")
    return "GET /v1/ping 200"


def check_sandbox(target, state):
    answer = api(get(target, "/v1/sandbox"), "/v1/sandbox")
    if "Home directory:" not in answer.text():
        raise ProbeError(f"/v1/sandbox names no home directory: {excerpt(answer.body)}")
    return "names its home directory"


def check_kernel(target, state):
    code, output = shell(target, "cat /proc/version")
    if code != 0:
        raise ProbeError(f"cat /proc/version exited {code}: {excerpt(output)}")
    version = output.strip()
    if state.kernel_is is not None and not version.startswith(state.kernel_is):
        raise ProbeError(f"the kernel is not {state.kernel_is!r}: {excerpt(version)}")
    if state.kernel_is_not is not None and version.startswith(state.kernel_is_not):
        raise ProbeError(f"the kernel is {state.kernel_is_not!r}: {excerpt(version)}")
    return excerpt(version, 80)


def check_shell(target, state):
    token = state.token
    code, output = shell(target, f"echo shell-{token} $((6*7)); id -un")
    if code != 0:
        raise ProbeError(f"the shell command exited {code}: {excerpt(output)}")
    if f"shell-{token} 42" not in output:
        raise ProbeError(f"the shell printed {excerpt(output)}")
    lines = [line for line in output.splitlines() if line.strip()]
    return f"shell-{token} 42 as {lines[-1].strip() if lines else '?'}"


def check_file(target, state):
    answer = api(post(target, "/v1/file/read", {"file": "/etc/os-release"}), "/v1/file/read")
    if "PRETTY_NAME" not in answer.text():
        raise ProbeError(f"/etc/os-release reads {excerpt(answer.body)}")
    listing = api(post(target, "/v1/file/list", {"path": "/opt/gem"}), "/v1/file/list")
    names = [s for s in strings(listing.json()) if s == "run.sh" or s.endswith("/run.sh")]
    if not names:
        raise ProbeError(f"/opt/gem lists no run.sh: {excerpt(listing.body)}")
    return "reads /etc/os-release and lists /opt/gem/run.sh"


def check_jupyter(target, state):
    answer = api(
        post(target, "/v1/jupyter/execute", {"code": "import sys\nprint(6*7, sys.version_info[0])"}),
        "/v1/jupyter/execute",
    )
    document = answer.json()
    status = find(document.get("data", document), "status")
    if status != "ok":
        raise ProbeError(f"the cell's status is {status!r}: {excerpt(answer.body)}")
    if not any("42 3" in s for s in strings(document)):
        raise ProbeError(f"the cell printed no `42 3`: {excerpt(answer.body)}")
    return "status ok, 42 3"


def check_nodejs(target, state):
    answer = api(
        post(target, "/v1/nodejs/execute", {"code": "console.log(6*7, typeof process.version)"}),
        "/v1/nodejs/execute",
    )
    if not any("42 string" in s for s in strings(answer.json())):
        raise ProbeError(f"node printed no `42 string`: {excerpt(answer.body)}")
    return "42 string"


def check_browser_info(target, state):
    answer = api(get(target, "/v1/browser/info"), "/v1/browser/info")
    cdp = find(answer.json(), "cdp_url")
    if not cdp:
        raise ProbeError(f"/v1/browser/info names no cdp_url: {excerpt(answer.body)}")
    state.cdp_url = cdp
    version = ok(get(target, "/cdp/json/version"), "/cdp/json/version")
    if "Chrome" not in version.text():
        raise ProbeError(f"/cdp/json/version names no Chrome: {excerpt(version.body)}")
    state.cdp_version = version.json()
    return f"cdp_url {cdp}"


def devtools_paths(target, state):
    """The DevTools WebSocket's paths at the gateway, most likely first."""
    paths = []
    for url in (state.cdp_url, (state.cdp_version or {}).get("webSocketDebuggerUrl")):
        if not url:
            continue
        path = urllib.parse.urlsplit(url).path or "/"
        if "/devtools/" in path:
            paths.append(path)
            if not path.startswith("/cdp/"):
                paths.append("/cdp" + path)
    return [p for i, p in enumerate(paths) if p not in paths[:i]]


def cdp_call(ws, state, method, params=None, session=None, timeout=20.0):
    state.cdp_id += 1
    message = {"id": state.cdp_id, "method": method, "params": params or {}}
    if session:
        message["sessionId"] = session
    ws.send(json.dumps(message))
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        _opcode, payload = ws.recv()
        answer = json.loads(payload)
        if answer.get("id") == state.cdp_id:
            if "error" in answer:
                raise ProbeError(f"{method}: {excerpt(json.dumps(answer['error']))}")
            return answer.get("result", {})
    raise ProbeError(f"{method} had no answer in {timeout:.0f} s")


def check_devtools(target, state):
    if state.cdp_url is None:
        check_browser_info(target, state)
    paths = devtools_paths(target, state)
    if not paths:
        raise ProbeError(f"no DevTools WebSocket path in {state.cdp_url!r}")
    errors = []
    for path in paths:
        try:
            ws = WebSocket.open(target, path)
        except (ProbeError, OSError) as error:
            errors.append(f"{path}: {error}")
            continue
        try:
            title = f"probe-{state.token}"
            page = f"<title>{title}</title><script>document.title += '-42'</script>"
            url = "data:text/html," + urllib.parse.quote(page)
            created = cdp_call(ws, state, "Target.createTarget", {"url": url})
            target_id = created["targetId"]
            attached = cdp_call(ws, state, "Target.attachToTarget", {"targetId": target_id, "flatten": True})
            session = attached["sessionId"]
            deadline = time.monotonic() + 20.0
            value = None
            while time.monotonic() < deadline:
                result = cdp_call(
                    ws, state, "Runtime.evaluate", {"expression": "document.title", "returnByValue": True}, session
                )
                value = (result.get("result") or {}).get("value")
                if value == f"{title}-42":
                    break
                time.sleep(0.2)
            cdp_call(ws, state, "Target.closeTarget", {"targetId": target_id})
            if value != f"{title}-42":
                raise ProbeError(f"the page's title read {value!r}, not {title}-42, within 20 s")
            return f"{path}: the page's script ran ({value})"
        finally:
            ws.close()
    raise ProbeError("; ".join(errors))


def png_size(data):
    if not data.startswith(PNG_SIGNATURE) or data[12:16] != b"IHDR":
        return None
    return struct.unpack("!II", data[16:24])


def check_screenshot(target, state):
    answer = ok(get(target, "/v1/browser/screenshot"), "/v1/browser/screenshot")
    image = answer.body
    if not image.startswith(PNG_SIGNATURE):
        image = b""
        try:
            for text in strings(answer.json()):
                candidate = base64.b64decode(text.split(",")[-1], validate=False)
                if candidate.startswith(PNG_SIGNATURE):
                    image = candidate
                    break
        except (ProbeError, ValueError):
            pass
    size = png_size(image)
    if size is None:
        raise ProbeError(f"the screenshot is not a PNG: {excerpt(answer.body[:64])}")
    if size[0] < 100 or size[1] < 100:
        raise ProbeError(f"the screenshot is {size[0]}x{size[1]}")
    return f"a {size[0]}x{size[1]} PNG"


def check_vnc(target, state):
    page = ok(get(target, "/vnc/index.html"), "/vnc/index.html")
    if "noVNC" not in page.text():
        raise ProbeError(f"/vnc/index.html is not noVNC: {excerpt(page.body)}")
    ws = WebSocket.open(target, "/websockify", protocol="binary")
    try:
        _opcode, greeting = ws.recv()
    finally:
        ws.close()
    if not greeting.startswith(b"RFB 003."):
        raise ProbeError(f"/websockify greets with {greeting[:16]!r}")
    return f"noVNC, {greeting.strip().decode('ascii', 'replace')}"


def check_code_server(target, state):
    ok(get(target, "/code-server/healthz"), "/code-server/healthz")
    path = "/code-server/"
    for _ in range(5):
        answer = get(target, path)
        if answer.status in (301, 302, 303, 307, 308) and answer.headers.get("location"):
            path = urllib.parse.urljoin(path, answer.headers["location"])
            path = urllib.parse.urlsplit(path).path + (
                "?" + urllib.parse.urlsplit(path).query if urllib.parse.urlsplit(path).query else ""
            )
            continue
        ok(answer, path)
        if "vscode" not in answer.text():
            raise ProbeError(f"the workbench at {path} names no vscode: {excerpt(answer.body)}")
        return f"healthz 200; workbench at {path}"
    raise ProbeError("the workbench redirects more than five times")


def check_jupyter_lab(target, state):
    answer = ok(get(target, "/jupyter/api/status"), "/jupyter/api/status")
    if "started" not in answer.json():
        raise ProbeError(f"/jupyter/api/status has no `started`: {excerpt(answer.body)}")
    return "started"


def sse_or_json(body, content_type, request_id):
    """The JSON-RPC answer to `request_id` in a JSON or event-stream body, else None."""
    if "text/event-stream" in content_type:
        text = body.decode("utf-8", "replace").replace("\r\n", "\n")
        for event in text.split("\n\n"):
            data = "\n".join(line[5:].lstrip() for line in event.split("\n") if line.startswith("data:"))
            if not data:
                continue
            try:
                message = json.loads(data)
            except ValueError:
                continue
            if isinstance(message, dict) and message.get("id") == request_id:
                return message
        return None
    try:
        message = json.loads(body)
    except ValueError:
        return None
    if isinstance(message, list):
        message = next((m for m in message if isinstance(m, dict) and m.get("id") == request_id), None)
    return message


def mcp_call(target, state, method, params, request_id=None):
    headers = {"Accept": "application/json, text/event-stream", "Content-Type": "application/json"}
    if state.mcp_session:
        headers["Mcp-Session-Id"] = state.mcp_session
        headers["MCP-Protocol-Version"] = MCP_PROTOCOL
    message = {"jsonrpc": "2.0", "method": method, "params": params}
    if request_id is not None:
        message["id"] = request_id
    content_type = {"value": ""}

    def stop(body):
        return request_id is not None and sse_or_json(body, content_type["value"], request_id) is not None

    # An event stream may stay open after the answer it carries: the read stops at the answer,
    # which needs the answer's content type, known once its head is read.
    conn_answer = request_with_type(target, "/mcp", message, headers, stop, content_type)
    if conn_answer.headers.get("mcp-session-id"):
        state.mcp_session = conn_answer.headers["mcp-session-id"]
    if request_id is None:
        if conn_answer.status not in (200, 202, 204):
            raise ProbeError(f"{method} answered {conn_answer.status}: {excerpt(conn_answer.body)}")
        return None
    ok(conn_answer, f"MCP {method}")
    answer = sse_or_json(conn_answer.body, conn_answer.headers.get("content-type", ""), request_id)
    if answer is None:
        raise ProbeError(f"MCP {method} answered nothing for id {request_id}: {excerpt(conn_answer.body)}")
    if "error" in answer:
        raise ProbeError(f"MCP {method}: {excerpt(json.dumps(answer['error']))}")
    return answer.get("result", {})


def request_with_type(target, path, message, headers, stop, content_type):
    """A POST whose early stop knows the answer's content type."""
    conn = target.open()
    try:
        payload = json.dumps(message).encode()
        lines = [f"POST {path} HTTP/1.1", f"Host: {target.host()}", "Connection: close"]
        lines.append(f"Content-Length: {len(payload)}")
        for name, value in headers.items():
            lines.append(f"{name}: {value}")
        conn.send(("\r\n".join(lines) + "\r\n\r\n").encode() + payload)
        while True:
            status, answer_headers = parse_head(conn.read_until(b"\r\n\r\n"))
            if status != 100:
                break
        content_type["value"] = answer_headers.get("content-type", "")
        data = read_body(conn, status, answer_headers, "POST", stop)
        return Response(status, answer_headers, data)
    finally:
        conn.close()


def tool_text(result):
    if result.get("isError"):
        raise ProbeError(f"the tool failed: {excerpt(json.dumps(result))}")
    return " ".join(strings(result.get("content", [])))


def check_mcp(target, state):
    state.mcp_session = None
    initialized = mcp_call(
        target,
        state,
        "initialize",
        {"protocolVersion": MCP_PROTOCOL, "capabilities": {}, "clientInfo": {"name": "aio-probe", "version": "1"}},
        request_id=1,
    )
    mcp_call(target, state, "notifications/initialized", {})
    listed = mcp_call(target, state, "tools/list", {}, request_id=2)
    names = {tool.get("name") for tool in listed.get("tools", [])}
    missing = {"browser_navigate", "browser_get_text"} - names
    if missing:
        raise ProbeError(f"tools/list lacks {sorted(missing)} among {len(names)} tools")
    marker = f"mcp-{state.token}"
    page = "data:text/html," + urllib.parse.quote(f"<title>{marker}</title><p>{marker}</p>")
    tool_text(mcp_call(target, state, "tools/call", {"name": "browser_navigate", "arguments": {"url": page}}, 3))
    text = tool_text(mcp_call(target, state, "tools/call", {"name": "browser_get_text", "arguments": {}}, 4))
    if marker not in text:
        raise ProbeError(f"browser_get_text read {excerpt(text)}, not {marker}")
    server = (initialized.get("serverInfo") or {}).get("name", "?")
    return f"{server}: {len(names)} tools; navigated and read back {marker}"


def check_pages(target, state):
    for path in ("/terminal", "/v1/docs"):
        ok(get(target, path), path)
    return "/terminal and /v1/docs 200"


# Runs in the guest through the shell service, under the interpreter of the image's supervisord,
# with the image's own `supervisor` package: every program's state, as JSON on one line. The
# command runs in a subshell, so its exit leaves the service's session alone.
PROGRAMS = f"""
import json, xmlrpc.client
from supervisor.xmlrpc import SupervisorTransport
transport = SupervisorTransport(None, None, "{SUPERVISOR_SOCKET}")
proxy = xmlrpc.client.ServerProxy("http://127.0.0.1", transport=transport)
print("PROGRAMS " + json.dumps([
    {{"name": i["group"] + ":" + i["name"], "state": i["statename"], "pid": i["pid"],
      "exitstatus": i["exitstatus"]}}
    for i in proxy.supervisor.getAllProcessInfo()]))
"""


def programs(target):
    encoded = base64.b64encode(PROGRAMS.encode()).decode()
    code = f"import base64; exec(base64.b64decode('{encoded}'))"
    command = (
        '( py="$(sed -n "1s/^#! *//p" "$(command -v supervisord)" 2>/dev/null)"; '
        f'for p in "$py" python3; do [ -n "$p" ] && $p -c "{code}" && exit 0; done; exit 1 )'
    )
    status, output = shell(target, command)
    line = next((l for l in output.splitlines() if l.startswith("PROGRAMS ")), None)
    if status != 0 or line is None:
        raise ProbeError(f"supervisord's programs did not read ({status}): {excerpt(output)}")
    return json.loads(line[len("PROGRAMS ") :])


def check_programs(target, state):
    listed = programs(target)
    bad = [
        f"{p['name']} {p['state']}" + (f" {p['exitstatus']}" if p["state"] == "EXITED" else "")
        for p in listed
        if not (p["state"] in ("RUNNING", "STOPPED") or (p["state"] == "EXITED" and p["exitstatus"] == 0))
    ]
    if bad:
        raise ProbeError("programs not running: " + ", ".join(bad))
    state.running = sorted((p["name"], p["pid"]) for p in listed if p["state"] == "RUNNING")
    return f"{len(state.running)} running of {len(listed)}"


def stable_programs(target, state):
    """After --stable-secs, the set of running (name, pid) is unchanged: a program that crashed
    and started again has a new pid."""
    time.sleep(state.stable_secs)
    again = sorted((p["name"], p["pid"]) for p in programs(target) if p["state"] == "RUNNING")
    if again != state.running:
        before, after = set(state.running), set(again)
        raise ProbeError(
            f"the running programs changed over {state.stable_secs} s: gone {sorted(before - after)}, "
            f"new {sorted(after - before)}"
        )
    return f"{len(again)} programs kept their pids over {state.stable_secs} s"


CHECK_FUNCTIONS = {name: globals()[f"check_{name}"] for name in CHECKS}


class State:
    def __init__(self, args):
        self.mode = args.mode
        # The kernel the guest must and must not run: --kernel-is and --kernel-is-not, else the
        # sentry's line by --mode.
        self.kernel_is = args.kernel_is
        self.kernel_is_not = args.kernel_is_not
        if self.kernel_is is None and self.kernel_is_not is None:
            if args.mode == "sentry":
                self.kernel_is = SENTRY_KERNEL
            else:
                self.kernel_is_not = SENTRY_KERNEL
        self.token = base64.b32encode(os.urandom(5)).decode().lower()
        self.stable_secs = args.stable_secs
        self.cdp_url = None
        self.cdp_version = None
        self.cdp_id = 0
        self.mcp_session = None
        self.running = []


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--ingress", help="the node's ingress, HOST:PORT")
    parser.add_argument("--sandbox", help="the sandbox's ID")
    parser.add_argument("--ticket", help="a connect ticket")
    parser.add_argument("--ticket-file", help="a file holding a connect ticket")
    parser.add_argument("--direct", help="the image's gateway run elsewhere, HOST:PORT")
    parser.add_argument("--port", type=int, default=8080, help="the gateway's guest port")
    parser.add_argument("--mode", choices=["native", "sentry"], default="native")
    parser.add_argument("--kernel-is", help="the guest's /proc/version starts with this")
    parser.add_argument("--kernel-is-not", help="the guest's /proc/version does not start with this")
    parser.add_argument("--wait-secs", type=float, default=300.0)
    parser.add_argument("--stable-secs", type=float, default=30.0)
    parser.add_argument("--timeout-secs", type=float, default=30.0, help="the bound of one request")
    parser.add_argument("--only", "--checks", dest="checks", default=",".join(CHECKS))
    parser.add_argument("--report", help="write the report here as JSON")
    args = parser.parse_args()
    if not args.direct and not args.ingress:
        parser.error("give --ingress (with --sandbox and a ticket) or --direct")
    if args.kernel_is is not None or args.kernel_is_not is not None:
        if "--mode" in sys.argv[1:] or any(a.startswith("--mode=") for a in sys.argv[1:]):
            parser.error("--mode and --kernel-is/--kernel-is-not exclude each other")
    wanted = [c.strip() for c in args.checks.split(",") if c.strip()]
    unknown = [c for c in wanted if c not in CHECK_FUNCTIONS]
    if unknown:
        parser.error(f"unknown checks: {', '.join(unknown)}")

    target = Target(args)
    state = State(args)
    started = time.monotonic()
    deadline = started + args.wait_secs
    report = {
        "sandbox": args.sandbox,
        "direct": args.direct,
        "mode": args.mode,
        "kernel_is": state.kernel_is,
        "kernel_is_not": state.kernel_is_not,
        "wait_secs": args.wait_secs,
        "stable_secs": args.stable_secs,
        "started_at_ms": int(time.time() * 1000),
        "checks": {},
    }
    for name in wanted:
        attempts = 0
        error = None
        detail = None
        first_passed_ms = None
        while True:
            attempts += 1
            try:
                detail = CHECK_FUNCTIONS[name](target, state)
                first_passed_ms = int((time.monotonic() - started) * 1000)
                error = None
                break
            except (ProbeError, OSError, ValueError, KeyError, TypeError) as failure:
                error = f"{type(failure).__name__}: {failure}" if not isinstance(failure, ProbeError) else str(failure)
            if time.monotonic() + RETRY_SECS > deadline:
                break
            time.sleep(RETRY_SECS)
        if name == "programs" and error is None:
            try:
                detail = f"{detail}; {stable_programs(target, state)}"
            except (ProbeError, OSError, ValueError, KeyError) as failure:
                error = str(failure)
        passed = error is None
        report["checks"][name] = {
            "passed": passed,
            "first_passed_ms": first_passed_ms,
            "attempts": attempts,
            "detail": detail,
            "error": error,
        }
        if passed:
            print(f"PASS {name} after {first_passed_ms} ms ({attempts} attempts): {detail}", flush=True)
        else:
            print(f"FAIL {name} after {attempts} attempts: {error}", flush=True)
    report["passed"] = all(c["passed"] for c in report["checks"].values())
    report["elapsed_ms"] = int((time.monotonic() - started) * 1000)
    if args.report:
        with open(args.report, "w") as handle:
            json.dump(report, handle, indent=2, sort_keys=True)
    sys.exit(0 if report["passed"] else 1)


if __name__ == "__main__":
    main()
