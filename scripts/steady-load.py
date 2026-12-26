#!/usr/bin/env python3
"""A steady load of GET requests, as clients that keep a connection and clients that make a new one
for each request, until a file is there. Prints one line of JSON: what was served, what was not, and
the first faults with their times.

usage: scripts/steady-load.py CALLS STOP

  CALLS   a JSON list of {"name", "url", "rate", "holds"[, "headers", "ca", "cert", "key"]}: `rate`
          requests a second, each of which must be answered 200 with a body that holds `holds`. The
          certificate files are read for each new connection, so a renewed one is taken
  STOP    the file that ends the load
"""

import http.client
import json
import os
import ssl
import sys
import threading
import time
import urllib.parse

WORKERS = 10


class Call:
    def __init__(self, call):
        self.name, self.rate, self.holds = call["name"], call["rate"], call["holds"]
        self.headers, self.call = call.get("headers", {}), call
        self.url = urllib.parse.urlsplit(call["url"])
        self.path = self.url.path + (f"?{self.url.query}" if self.url.query else "")
        self.lock, self.served, self.slowest, self.faults, self.failed = threading.Lock(), 0, 0.0, [], 0

    def connect(self):
        host, port = self.url.hostname, self.url.port
        if self.url.scheme == "http":
            return http.client.HTTPConnection(host, port or 80, timeout=20)
        context = ssl.create_default_context(cafile=self.call.get("ca"))
        if "cert" in self.call:
            context.load_cert_chain(self.call["cert"], self.call["key"])
        return http.client.HTTPSConnection(host, port or 443, context=context, timeout=20)

    def work(self, number, stop):
        """One worker: a request at each of its ticks, however long the one before took."""
        kept, held = number % 2 == 0, None
        headers = self.headers if kept else {**self.headers, "Connection": "close"}
        at = time.monotonic() + number / self.rate
        while not os.path.exists(stop):
            wait = at - time.monotonic()
            if wait > 0:
                time.sleep(min(wait, 0.5))
                if wait > 0.5:
                    continue
            at += WORKERS / self.rate
            began, fault = time.monotonic(), None
            try:
                held = held or self.connect()
                held.request("GET", self.path, headers=headers)
                answer = held.getresponse()
                body = answer.read().decode(errors="replace")
                if answer.status != 200 or self.holds not in body:
                    fault = f"{answer.status} {body[:200]}"
                if not kept or answer.will_close:
                    held.close()
                    held = None
            except (OSError, http.client.HTTPException) as error:
                fault, held = f"{type(error).__name__}: {error}", None
            with self.lock:
                self.slowest = max(self.slowest, time.monotonic() - began)
                if fault is None:
                    self.served += 1
                else:
                    self.failed += 1
                    if len(self.faults) < 5:
                        self.faults.append([time.strftime("%H:%M:%S"), "kept" if kept else "new", fault])

    def result(self):
        return {"served": self.served, "failed": self.failed, "slowest_ms": round(self.slowest * 1000),
                "faults": self.faults}


def main():
    if len(sys.argv) != 3:
        print(__doc__, file=sys.stderr)
        return 2
    calls, stop = [Call(call) for call in json.loads(sys.argv[1])], sys.argv[2]
    workers = [threading.Thread(target=call.work, args=(n, stop)) for call in calls for n in range(WORKERS)]
    for worker in workers:
        worker.start()
    for worker in workers:
        worker.join()
    print(json.dumps({call.name: call.result() for call in calls}))
    return 0


if __name__ == "__main__":
    sys.exit(main())
