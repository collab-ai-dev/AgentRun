#!/usr/bin/env python3
"""Runs a command in a guest through its agent, for the drills that need one.

usage: agent-exec.py --sandbox ID (--ingress HOST:PORT (--ticket T | --ticket-file F |
                     --endpoint URL --token-file F) | --vsock-socket PATH [--port 1024])
                     [--cwd DIR] [--env NAME=VALUE]... [--user NAME] [--stdin]
                     [--timeout SECS] [--json] -- PROGRAM [ARGUMENT...]

Two ways to the agent:
  - through the node's ingress: a connect ticket (given, or minted with the tenant's token by
    POST <endpoint>/v1/sandboxes/<id>/connect, read from `.ticket`) upgrades
    GET /v1/sandboxes/<id>/agent with `Upgrade: agentrun-vsock` to the agent's stream (101);
  - on the host, as root: the VMM's hybrid vsock socket (<data>/vms/<id>/vsock.sock), where a
    `CONNECT <port>` line is answered `OK <host port>`.

Then the guest wire: each frame a 4-byte big-endian length and one protobuf envelope whose control
frames are canonical JSON (keys sorted, no whitespace). The client says hello at wire 1.3, waits
for the agent's hello_ack and ready, sends one `execute` request, and streams the execution's
output (the envelope's protobuf variant, or a JSON stdout/stderr frame) to its own until the
`exit` frame. Standard input is sent with --stdin and otherwise closed at once.

Exit status: the command's own (0 to 255; a larger one is reported and exits 1), 124 on
--timeout, 125 when the agent refused or the connection failed, 2 on a usage error. With --json
the output is one object instead: {execution_id, exit_code, stdout, stderr, oom_killed,
setup_error}, and the status is still the command's.
"""

import argparse
import base64
import json
import os
import select
import socket
import struct
import sys
import time
import urllib.request
import uuid

WIRE = "1.3"
AGENT_PORT = 1024
KEEPALIVE_AFTER = 15.0
MAX_FRAME = 1 << 20


class Refused(Exception):
    pass


def canonical(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=False).encode()


def varint(n):
    out = bytearray()
    while True:
        byte = n & 0x7F
        n >>= 7
        out.append(byte | (0x80 if n else 0))
        if not n:
            return bytes(out)


def field(number, kind, payload):
    if kind == 0:
        return varint(number << 3) + varint(payload)
    return varint(number << 3 | 2) + varint(len(payload)) + payload


def fields(data):
    """Each (number, value) of a protobuf message; a length-delimited value is bytes."""
    i = 0
    while i < len(data):
        key, i = read_varint(data, i)
        number, kind = key >> 3, key & 7
        if kind == 0:
            value, i = read_varint(data, i)
        elif kind == 2:
            length, i = read_varint(data, i)
            value, i = data[i : i + length], i + length
        elif kind == 1:
            value, i = data[i : i + 8], i + 8
        elif kind == 5:
            value, i = data[i : i + 4], i + 4
        else:
            raise Refused(f"a frame holds protobuf wire type {kind}")
        yield number, value


def read_varint(data, i):
    shift = value = 0
    while True:
        if i >= len(data):
            raise Refused("a frame ends inside a varint")
        byte = data[i]
        i += 1
        value |= (byte & 0x7F) << shift
        if not byte & 0x80:
            return value, i
        shift += 7


class Wire:
    def __init__(self, sock, leftover=b""):
        self.sock, self.buffer, self.last_sent = sock, bytearray(leftover), time.monotonic()

    def send(self, envelope):
        self.sock.sendall(struct.pack(">I", len(envelope)) + envelope)
        self.last_sent = time.monotonic()

    def control(self, frame):
        self.send(field(1, 2, canonical(frame)))

    def frame(self, deadline):
        """The next envelope as (control frame or None, protobuf fields); keepalives sent on time."""
        while True:
            if len(self.buffer) >= 4:
                length = struct.unpack(">I", self.buffer[:4])[0]
                if not 1 <= length <= MAX_FRAME:
                    raise Refused(f"a frame of {length} bytes")
                if len(self.buffer) >= 4 + length:
                    data = bytes(self.buffer[4 : 4 + length])
                    del self.buffer[: 4 + length]
                    parts = list(fields(data))
                    for number, value in parts:
                        if number == 1:
                            return json.loads(value), parts
                    return None, parts
            now = time.monotonic()
            if deadline is not None and now >= deadline:
                raise TimeoutError
            if now - self.last_sent >= KEEPALIVE_AFTER:
                self.control({"op": "keepalive"})
            ready, _, _ = select.select([self.sock], [], [], 1.0)
            if ready:
                chunk = self.sock.recv(1 << 16)
                if not chunk:
                    raise Refused("the agent closed the stream")
                self.buffer += chunk


def connect_ingress(args):
    ticket = args.ticket
    if args.ticket_file:
        with open(args.ticket_file, encoding="utf-8") as handle:
            ticket = handle.read().strip()
    if not ticket:
        with open(args.token_file, encoding="utf-8") as handle:
            token = handle.read().strip()
        request = urllib.request.Request(
            f"{args.endpoint.rstrip('/')}/v1/sandboxes/{args.sandbox}/connect",
            method="POST",
            headers={"Authorization": f"Bearer {token}"},
        )
        opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
        with opener.open(request, timeout=30) as answer:
            ticket = json.load(answer)["ticket"]
    host, _, port = args.ingress.rpartition(":")
    sock = socket.create_connection((host.strip("[]"), int(port)), timeout=30)
    sock.sendall(
        (
            f"GET /v1/sandboxes/{args.sandbox}/agent HTTP/1.1\r\nHost: {args.ingress}\r\n"
            f"Authorization: Bearer {ticket}\r\nConnection: Upgrade\r\nUpgrade: agentrun-vsock\r\n\r\n"
        ).encode()
    )
    head = b""
    while b"\r\n\r\n" not in head:
        chunk = sock.recv(4096)
        if not chunk:
            raise Refused("the ingress closed the connection before answering")
        head += chunk
    head, _, leftover = head.partition(b"\r\n\r\n")
    status = head.split(b"\r\n", 1)[0].decode(errors="replace")
    if " 101" not in status:
        raise Refused(f"the ingress answered {status!r}, not 101: {refusal_body(sock, head, leftover)}")
    return sock, leftover


def refusal_body(sock, head, body):
    """The body of a refusal, at most 2 KiB of it: the code and message say which refusal."""
    length = 0
    for line in head.split(b"\r\n")[1:]:
        name, _, value = line.partition(b":")
        if name.strip().lower() == b"content-length" and value.strip().isdigit():
            length = min(int(value.strip()), 2048)
    sock.settimeout(5)
    try:
        while len(body) < length:
            chunk = sock.recv(length - len(body))
            if not chunk:
                break
            body += chunk
    except OSError:
        pass
    return body[:2048].decode(errors="replace").strip() or "no body"


def connect_vsock(args):
    sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    sock.settimeout(30)
    sock.connect(args.vsock_socket)
    sock.sendall(f"CONNECT {args.port}\n".encode())
    line = b""
    while not line.endswith(b"\n"):
        chunk = sock.recv(1)
        if not chunk or len(line) > 32:
            raise Refused(f"the VMM did not answer the CONNECT line ({line!r})")
        line += chunk
    if not line.startswith(b"OK "):
        raise Refused(f"the VMM answered {line!r}")
    return sock, b""


def run(args, argv):
    sock, leftover = connect_vsock(args) if args.vsock_socket else connect_ingress(args)
    sock.setblocking(True)
    sock.settimeout(None)
    wire = Wire(sock, leftover)
    deadline = time.monotonic() + args.timeout if args.timeout else None
    wire.control({"op": "hello", "wire": WIRE})
    ready = False
    while not ready:
        frame, _ = wire.frame(deadline)
        op = (frame or {}).get("op")
        if op == "hello_ack" and not str(frame.get("wire", "")).startswith("1."):
            raise Refused(f"the agent speaks wire {frame.get('wire')}")
        if op == "error":
            raise Refused(f"the agent refused the hello: {frame.get('error')}")
        ready = op == "ready"
    payload = {"argv": argv}
    if args.cwd:
        payload["cwd"] = args.cwd
    if args.env:
        payload["env"] = dict(item.split("=", 1) for item in args.env)
    if args.user:
        payload["run_as"] = {"kind": "user", "name": args.user}
    wire.control({"op": "request", "request_id": 1, "idempotency_key": uuid.uuid4().hex,
                  "request": {"operation": "execute", "payload": payload}})
    execution = None
    out = {1: bytearray(), 2: bytearray()}
    while True:
        frame, parts = wire.frame(deadline)
        if frame is None:
            for number, value in parts:
                if number == 2:  # ExecutionOutput: execution_id, stream, data, offset
                    message = dict(fields(value))
                    stream = message.get(2, 1)
                    data = message.get(3, b"")
                    emit(args, out, 2 if stream == 2 else 1, data)
            continue
        op = frame.get("op")
        if op == "response" and frame.get("request_id") == 1:
            answer = frame.get("response", {})
            if answer.get("operation") != "exec_accepted":
                raise Refused(f"the execute was answered {answer}")
            execution = answer["payload"]["execution_id"]
            send_input(args, wire, execution)
        elif op == "error" and frame.get("request_id") in (1, None):
            raise Refused(f"the agent refused the execute: {frame.get('error')}")
        elif op in ("stdout", "stderr"):
            emit(args, out, 1 if op == "stdout" else 2, base64.b64decode(frame.get("data") or ""))
        elif op == "exit":
            result = frame["result"]
            if execution is not None and result.get("execution_id") not in (None, execution):
                continue
            return result, out


def emit(args, out, stream, data):
    if args.json:
        out[stream] += data
    else:
        target = sys.stdout.buffer if stream == 1 else sys.stderr.buffer
        target.write(data)
        target.flush()


def send_input(args, wire, execution):
    offset = 0
    if args.stdin:
        while True:
            chunk = sys.stdin.buffer.read(256 * 1024)
            if not chunk:
                break
            message = field(1, 0, execution) + field(2, 2, chunk) + (field(4, 0, offset) if offset else b"")
            wire.send(field(2, 2, message))
            offset += len(chunk)
    message = field(1, 0, execution) + field(3, 0, 1) + (field(4, 0, offset) if offset else b"")
    wire.send(field(2, 2, message))


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("--sandbox", required=True)
    parser.add_argument("--ingress", help="the node's ingress, HOST:PORT")
    parser.add_argument("--ticket")
    parser.add_argument("--ticket-file")
    parser.add_argument("--endpoint", help="the node's API, to mint a connect ticket")
    parser.add_argument("--token-file", help="the tenant's token, to mint a connect ticket")
    parser.add_argument("--vsock-socket", help="the VMM's hybrid vsock socket")
    parser.add_argument("--port", type=int, default=AGENT_PORT)
    parser.add_argument("--cwd")
    parser.add_argument("--env", action="append", default=[])
    parser.add_argument("--user")
    parser.add_argument("--stdin", action="store_true")
    parser.add_argument("--timeout", type=float, default=0)
    parser.add_argument("--json", action="store_true")
    parser.add_argument("argv", nargs=argparse.REMAINDER)
    args = parser.parse_args()
    argv = args.argv[1:] if args.argv[:1] == ["--"] else args.argv
    if not argv:
        parser.error("name the program to run after --")
    if not args.vsock_socket:
        if not args.ingress:
            parser.error("name --ingress, or --vsock-socket")
        if not (args.ticket or args.ticket_file or (args.endpoint and args.token_file)):
            parser.error("give --ticket, --ticket-file, or --endpoint with --token-file")
    if any("=" not in item for item in args.env):
        parser.error("--env takes NAME=VALUE")
    try:
        result, out = run(args, argv)
    except TimeoutError:
        print(f"agent-exec: no exit within {args.timeout:g} s", file=sys.stderr)
        return 124
    except (Refused, OSError, ValueError, KeyError) as error:
        print(f"agent-exec: {error}", file=sys.stderr)
        return 125
    code = result.get("exit_code", -1)
    if args.json:
        print(json.dumps({
            "execution_id": result.get("execution_id"),
            "exit_code": code,
            "stdout": out[1].decode(errors="replace"),
            "stderr": out[2].decode(errors="replace"),
            "oom_killed": result.get("oom_killed", False),
            "setup_error": result.get("setup_error"),
        }))
    elif result.get("setup_error"):
        print(f"agent-exec: the command never ran: {result['setup_error']}", file=sys.stderr)
    if code == -1:
        return 125
    if not 0 <= code <= 255:
        print(f"agent-exec: the command exited {code}", file=sys.stderr)
        return 1
    return code


if __name__ == "__main__":
    os.environ.setdefault("PYTHONIOENCODING", "utf-8")
    sys.exit(main())
