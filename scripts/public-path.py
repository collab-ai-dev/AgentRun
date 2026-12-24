#!/usr/bin/env python3
"""The two ends of a request through the public ingress, for the cell drill.

  public-path.py serve [--port 8080]            the guest's HTTP server
  public-path.py check URL [--client ADDRESS]   what a client of that server must see through URL,
                                                a capability URL; a line PASS or FAIL for each check
  public-path.py get URL                        the status, and `guest` when the guest answered
  public-path.py once URL                       a body of 1 MiB sent under one key until a 200, at
                                                most twice: `<tries> <times the guest took it>`

Standard library only, and nothing newer than Python 3.8: `serve` runs inside a guest.
"""
import argparse
import array
import base64
import hashlib
import http.client
import json
import os
import re
import socket
import struct
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs, urlsplit

MARK = "X-Bench-Guest"
MIB = 1 << 20
SOCKET_GUID = b"258EAFA5-E914-47DA-95CA-C5AB0DC85B11"


def pattern(at, size):
    """`size` bytes from the offset `at` of an endless count of 64-bit numbers."""
    words = array.array("Q", range(at // 8, (at + size) // 8))
    if sys.byteorder == "big":
        words.byteswap()
    return words.tobytes()


def accept_of(key):
    return base64.b64encode(hashlib.sha1(key.encode() + SOCKET_GUID).digest()).decode()


# --- the guest's end ---------------------------------------------------------------------------


class Guest(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    taken = {}
    lock = threading.Lock()

    def log_message(self, *_):
        pass

    def pieces(self):
        """The request's body, by its length or by its chunks."""
        if "chunked" in self.headers.get("Transfer-Encoding", ""):
            while True:
                size = int(self.rfile.readline().split(b";")[0], 16)
                piece = self.rfile.read(size)
                self.rfile.readline()
                if size == 0:
                    return
                yield piece
        left = int(self.headers.get("Content-Length") or 0)
        while left:
            piece = self.rfile.read(min(left, 256 * 1024))
            if not piece:
                raise ConnectionError("the body ended early")
            left -= len(piece)
            yield piece

    def answer(self, value, headers=()):
        body = json.dumps(value).encode()
        self.send_response(200)
        self.send_header(MARK, "1")
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        for name, text in headers:
            self.send_header(name, text)
        self.end_headers()
        if self.command != "HEAD":
            self.wfile.write(body)

    def handle_request(self):
        url = urlsplit(self.path)
        asked = {k: v[0] for k, v in parse_qs(url.query).items()}
        if url.path == "/ws":
            return self.sockets()
        digest, size = hashlib.sha256(), 0
        for piece in self.pieces():
            digest.update(piece)
            size += len(piece)
        if url.path == "/big":
            return self.big(int(asked["mib"]) * MIB)
        if url.path == "/slow":
            time.sleep(int(asked["ms"]) / 1000)
        if url.path == "/count":
            return self.answer({"count": self.taken.get(asked["key"], 0)})
        if "key" in asked:
            with self.lock:
                self.taken[asked["key"]] = self.taken.get(asked["key"], 0) + 1
        filler = [("X-Filler-%d" % i, "f" * 1000) for i in range(int(asked.get("kib", 0)))]
        self.answer(
            {
                "method": self.command,
                "target": self.path,
                "headers": [[k.lower(), v] for k, v in self.headers.items()],
                "bytes": size,
                "sha256": digest.hexdigest(),
            },
            filler,
        )

    do_GET = do_HEAD = do_POST = do_PUT = do_DELETE = handle_request

    def big(self, size):
        self.send_response(200)
        self.send_header(MARK, "1")
        self.send_header("Content-Length", str(size))
        self.end_headers()
        for at in range(0, size, MIB):
            self.wfile.write(pattern(at, MIB))

    def sockets(self):
        """A WebSocket that sends each message back."""
        self.send_response(101)
        self.send_header(MARK, "1")
        self.send_header("Upgrade", "websocket")
        self.send_header("Connection", "Upgrade")
        self.send_header("Sec-WebSocket-Accept", accept_of(self.headers["Sec-WebSocket-Key"]))
        self.end_headers()
        self.close_connection = True
        while True:
            message = read_message(self.rfile)
            if message is None:
                return
            self.wfile.write(frame(message, b""))


def serve(port):
    server = ThreadingHTTPServer(("0.0.0.0", port), Guest)
    server.daemon_threads = True
    print("ready", flush=True)
    server.serve_forever()


# --- WebSocket frames, as far as these two ends need them ---------------------------------------


def frame(payload, mask):
    """One binary message in one frame. A client's has a mask of four bytes."""
    masked = 0x80 if mask else 0
    size = len(payload)
    if size < 126:
        head = struct.pack("!BB", 0x82, masked | size)
    elif size < 1 << 16:
        head = struct.pack("!BBH", 0x82, masked | 126, size)
    else:
        head = struct.pack("!BBQ", 0x82, masked | 127, size)
    return head + mask + (unmask(payload, mask) if mask else payload)


def unmask(payload, mask):
    size = len(payload)
    key = (mask * (size // 4 + 1))[:size]
    return (int.from_bytes(payload, "big") ^ int.from_bytes(key, "big")).to_bytes(size, "big")


def read_message(stream):
    """The next message, or None at the close or the end."""
    head = stream.read(2)
    if len(head) < 2 or head[0] & 0x0F == 0x08:
        return None
    size = head[1] & 0x7F
    if size == 126:
        size = struct.unpack("!H", stream.read(2))[0]
    elif size == 127:
        size = struct.unpack("!Q", stream.read(8))[0]
    mask = stream.read(4) if head[1] & 0x80 else b""
    payload = stream.read(size)
    return unmask(payload, mask) if mask and size else payload


# --- the client's end --------------------------------------------------------------------------


class Failed(Exception):
    pass


def expect(holds, what):
    if not holds:
        raise Failed(what)


class Client:
    def __init__(self, url):
        self.url = urlsplit(url)
        self.base = self.url.path.rstrip("/")
        # The sandbox and port, which the ingress takes off before the guest sees the path.
        self.query = self.url.query

    def connection(self):
        kind = http.client.HTTPSConnection if self.url.scheme == "https" else http.client.HTTPConnection
        return kind(self.url.hostname, self.url.port, timeout=60)

    def target(self, path, ticket=True):
        path, _, query = path.partition("?")
        both = "&".join(part for part in (query, self.query if ticket else "") if part)
        return self.base + path + ("?" + both if both else "")

    def ask(self, path, method="GET", body=None, headers=None, ticket=True, chunked=False):
        connection = self.connection()
        connection.request(
            method, self.target(path, ticket), body, headers or {}, encode_chunked=chunked
        )
        answer = connection.getresponse()
        return answer, connection

    def guest(self, *args, **kwargs):
        """The guest's own account of a request."""
        answer, connection = self.ask(*args, **kwargs)
        body = answer.read()
        connection.close()
        expect(answer.status == 200, "answered %d: %r" % (answer.status, body[:200]))
        expect(answer.getheader(MARK) == "1", "the answer is not the guest's")
        return json.loads(body), answer


def checks(client, address):
    def headers_of(seen):
        return {name: value for name, value in seen["headers"]}

    def a_request():
        seen, answer = client.guest("/echo?a=1", headers={"Authorization": "Basic dTpw"})
        expect(seen["target"] == "/echo?a=1", "the guest saw %s" % seen["target"])
        headers = headers_of(seen)
        for name in ("authorization", "cookie", "x-agentrun-capability"):
            expect(name not in headers, "the guest saw the header %s" % name)
        expect(
            not any("cap=" in value for value in headers.values()), "the guest saw the ticket"
        )
        if address:
            forwarded = headers.get("x-forwarded-for")
            expect(forwarded == address, "X-Forwarded-For is %s, not %s" % (forwarded, address))
        expect(answer.getheader("X-AgentRun-Request-Id"), "the answer names no request")

    def the_cookie():
        _, answer = client.guest("/echo")
        cookie = answer.getheader("Set-Cookie")
        expect(cookie, "the first answer sets no cookie")
        sent = {"Cookie": cookie.split(";")[0]}
        seen, _ = client.guest("/echo", headers=sent, ticket=False)
        expect("cookie" not in headers_of(seen), "the guest saw the cookie")

    def an_upload():
        body = os.urandom(MIB) * 64
        seen, _ = client.guest("/echo", method="POST", body=body)
        expect(seen["bytes"] == len(body), "the guest read %d bytes" % seen["bytes"])
        expect(seen["sha256"] == hashlib.sha256(body).hexdigest(), "the digest differs")

    def an_upload_of_no_stated_length():
        pieces = [os.urandom(10_000) for _ in range(100)]
        body = b"".join(pieces)
        chunked = {"Transfer-Encoding": "chunked"}
        seen, _ = client.guest("/echo", method="POST", body=iter(pieces), headers=chunked, chunked=True)
        expect(seen["sha256"] == hashlib.sha256(body).hexdigest(), "the digest differs")

    def a_download():
        answer, connection = client.ask("/big?mib=256")
        expect(answer.status == 200, "answered %d" % answer.status)
        at = 0
        while True:
            piece = answer.read(MIB)
            if not piece:
                break
            expect(piece == pattern(at, len(piece)), "the bytes from %d differ" % at)
            at += len(piece)
        connection.close()
        expect(at == 256 * MIB, "%d bytes arrived" % at)

    def a_large_head():
        _, answer = client.guest("/echo?kib=32")
        fillers = [n for n, _ in answer.getheaders() if n.lower().startswith("x-filler-")]
        expect(len(fillers) == 32, "%d of 32 headers arrived" % len(fillers))

    def a_slow_answer():
        began = time.monotonic()
        client.guest("/slow?ms=8000")
        expect(time.monotonic() - began >= 8, "it came too early")

    def a_websocket():
        key = base64.b64encode(os.urandom(16)).decode()
        connection = client.connection()
        connection.connect()
        stream = connection.sock
        stream.sendall(
            (
                "GET %s HTTP/1.1\r\nHost: %s\r\nConnection: Upgrade\r\nUpgrade: websocket\r\n"
                "Sec-WebSocket-Key: %s\r\nSec-WebSocket-Version: 13\r\n\r\n"
                % (client.target("/ws"), client.url.netloc, key)
            ).encode()
        )
        reader = stream.makefile("rb")
        status = reader.readline()
        headers = {}
        for line in iter(reader.readline, b"\r\n"):
            name, _, value = line.decode().partition(":")
            headers[name.lower()] = value.strip()
        expect(b" 101 " in status, "answered %r" % status)
        expect(headers.get("sec-websocket-accept") == accept_of(key), "the accept key differs")
        sent = [os.urandom(1024) for _ in range(1000)]

        def send():
            for message in sent:
                stream.sendall(frame(message, os.urandom(4)))

        writer = threading.Thread(target=send)
        writer.start()
        for number, message in enumerate(sent):
            expect(read_message(reader) == message, "message %d differs" % number)
        writer.join()
        stream.sendall(b"\x88\x80" + os.urandom(4))
        connection.close()

    return [
        ("a request reaches the guest without its ticket and credentials", a_request),
        ("the cookie of the first answer carries the next request", the_cookie),
        ("a body of 64 MiB arrives whole", an_upload),
        ("a body of no stated length arrives whole", an_upload_of_no_stated_length),
        ("an answer of 256 MiB arrives whole", a_download),
        ("an answer with 32 KiB of headers arrives whole", a_large_head),
        ("1,000 WebSocket messages come back in order", a_websocket),
        ("an answer after eight seconds is waited for", a_slow_answer),
    ]


def check(url, address):
    failed = 0
    for name, run in checks(Client(url), address):
        try:
            run()
            print("PASS %s" % name, flush=True)
        except (Failed, OSError, ValueError, http.client.HTTPException) as error:
            failed += 1
            # A URL in an error would put the ticket into the log.
            print("FAIL %s: %s" % (name, re.sub(r"cap=[^&\s]*", "cap=...", str(error))), flush=True)
    return 1 if failed else 0


def get(url):
    answer, connection = Client(url).ask("/echo")
    answer.read()
    connection.close()
    print("%d%s" % (answer.status, " guest" if answer.getheader(MARK) == "1" else ""))
    return 0


def once(url):
    client, key, body = Client(url), os.urandom(8).hex(), os.urandom(MIB)
    for tries in (1, 2):
        answer, connection = client.ask("/echo?key=" + key, method="POST", body=body)
        text = answer.read()
        connection.close()
        if answer.status == 200:
            seen, _ = client.guest("/count?key=" + key)
            print("%d %d" % (tries, seen["count"]))
            return 0
        if answer.status != 503 or not json.loads(text).get("retryable"):
            break
        time.sleep(float(answer.getheader("Retry-After") or 1))
    print("answered %d: %r" % (answer.status, text[:200]))
    return 1


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("serve").add_argument("--port", type=int, default=8080)
    checking = commands.add_parser("check")
    checking.add_argument("url")
    checking.add_argument("--client")
    for name in ("get", "once"):
        commands.add_parser(name).add_argument("url")
    flags = parser.parse_args()
    if flags.command == "serve":
        return serve(flags.port)
    if flags.command == "check":
        return check(flags.url, flags.client)
    return {"get": get, "once": once}[flags.command](flags.url)


if __name__ == "__main__":
    sys.exit(main())
