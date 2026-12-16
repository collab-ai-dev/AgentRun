#!/usr/bin/env python3
"""A TLS front for a conformance run: terminates TLS for `*.<domain>` on a port and forwards each
connection's bytes, unchanged, to a plain-HTTP upstream port.

The E2B SDK reaches every guest port as `https://<port>-<sandbox>.<domain>` on 443, and a test cell's ingress
serves plain HTTP: the front stands where a deployment's TLS terminator stands. It offers HTTP/1.1 alone by
ALPN, the protocol the ingress speaks, and each request reaches the ingress with the Host its client wrote.

    tls_front.py --upstream <port> --port 443 --cert <pem> --key <pem> [--listen <addr>]... [--upstream-host <addr>]

Listens on 127.0.0.1 and ::1 unless --listen names addresses (an address the host lacks is passed over, as
long as one is bound). Ends on SIGTERM or SIGINT.
"""

import argparse
import asyncio
import signal
import ssl
import sys

CHUNK = 1 << 16
CONNECT_SECS = 10


def log(message):
    print(f"tls front: {message}", file=sys.stderr, flush=True)


async def pump(reader, writer):
    """Copies one direction until its end; a TLS side cannot half-close, so its end closes the connection."""
    try:
        while data := await reader.read(CHUNK):
            writer.write(data)
            await writer.drain()
    except (OSError, ssl.SSLError, asyncio.IncompleteReadError):
        pass
    finally:
        try:
            if writer.can_write_eof():
                writer.write_eof()
            else:
                writer.close()
        except (OSError, RuntimeError):
            pass


async def forward(client_reader, client_writer, upstream):
    try:
        up_reader, up_writer = await asyncio.wait_for(asyncio.open_connection(*upstream), CONNECT_SECS)
    except (OSError, asyncio.TimeoutError) as error:
        log(f"the upstream {upstream[0]}:{upstream[1]} refused a connection: {error}")
        client_writer.close()
        return
    await asyncio.gather(pump(client_reader, up_writer), pump(up_reader, client_writer))
    for writer in (up_writer, client_writer):
        writer.close()


async def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("--upstream", type=int, required=True, help="the plain-HTTP port forwarded to")
    parser.add_argument("--upstream-host", default="127.0.0.1")
    parser.add_argument("--port", type=int, default=443)
    parser.add_argument("--cert", required=True, help="the PEM chain served for *.<domain>")
    parser.add_argument("--key", required=True)
    parser.add_argument("--listen", action="append", help="an address to listen on (repeatable)")
    args = parser.parse_args()

    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.minimum_version = ssl.TLSVersion.TLSv1_2
    context.load_cert_chain(args.cert, args.key)
    context.set_alpn_protocols(["http/1.1"])
    upstream = (args.upstream_host, args.upstream)

    async def serve(reader, writer):
        await forward(reader, writer, upstream)

    servers = []
    for address in args.listen or ["127.0.0.1", "::1"]:
        try:
            servers.append(
                await asyncio.start_server(serve, address, args.port, ssl=context, ssl_handshake_timeout=CONNECT_SECS)
            )
        except OSError as error:
            log(f"cannot listen on [{address}]:{args.port}: {error}")
    if not servers:
        log("listens nowhere")
        return 1
    bound = ", ".join(str(s.getsockname()[:2]) for server in servers for s in server.sockets)
    log(f"listening on {bound}, forwarding to {upstream[0]}:{upstream[1]}")

    stop = asyncio.Event()
    loop = asyncio.get_running_loop()
    for signum in (signal.SIGTERM, signal.SIGINT):
        loop.add_signal_handler(signum, stop.set)
    await stop.wait()
    # Open connections end with the loop: a keep-alive client never holds the front up.
    for server in servers:
        server.close()
    log("stopped")
    return 0


if __name__ == "__main__":
    sys.exit(asyncio.run(main()))
