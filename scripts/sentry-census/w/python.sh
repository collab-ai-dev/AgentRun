# census: net=yes
# python3: a script that touches the common modules and checks each result (50 small files written
# and read back, sqlite3, a child process, four threads hashing at once, a pool of the interpreter's
# default start method, asyncio, a listening socket, re), then pip in a new venv through the proxy,
# then a fetch of a site past the proxy with three tries 5 s apart, so an error of the network
# outside decides no run. A try ends the loop when its status is below 500; a proxy or connection
# error starts the next one; the third try decides. Status only (set -e).
export LC_ALL=C
set -e
cat > /tmp/t.py <<'PY'
import asyncio
import hashlib
import json
import multiprocessing
import os
import re
import socket
import sqlite3
import subprocess
import tempfile
import threading
import time


def main():
    d = tempfile.mkdtemp()
    for i in range(50):
        with open(os.path.join(d, f"f{i}"), "w") as f:
            f.write(json.dumps({"i": i}))
    print(sum(1 for _ in os.walk(d)), len(os.listdir(d)))
    for i in range(50):
        with open(os.path.join(d, f"f{i}")) as f:
            assert json.load(f) == {"i": i}

    db = sqlite3.connect(os.path.join(d, "x.db"))
    db.execute("create table t(a)")
    db.executemany("insert into t values (?)", [(i,) for i in range(100)])
    db.commit()
    row = db.execute("select count(*), sum(a) from t").fetchone()
    assert row == (100, 4950)
    print(row)

    print(subprocess.run(["ls", d], capture_output=True).returncode)

    # hashlib lets go of the GIL for a large input, so the four threads hash at once.
    data = b"x" * 1000000
    want = hashlib.sha256(data).hexdigest()
    got = [None] * 4

    def work(k):
        got[k] = hashlib.sha256(data).hexdigest()

    threads = [threading.Thread(target=work, args=(k,)) for k in range(4)]
    for t in threads:
        t.start()
    for t in threads:
        t.join()
    assert got == [want] * 4

    with multiprocessing.Pool(2) as pool:
        total = sum(pool.map(abs, range(100)))
    assert total == 4950
    print(total)

    asyncio.run(asyncio.sleep(0.01))

    s = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    s.bind(("127.0.0.1", 0))
    s.listen()
    s.close()

    print(re.sub(r"\d", "#", "a1b2c3"), time.monotonic() > 0)


if __name__ == "__main__":
    main()
PY
python3 /tmp/t.py
python3 -m venv /tmp/venv
/tmp/venv/bin/pip install -q --disable-pip-version-check requests
/tmp/venv/bin/python - <<'PY'
import time

import requests

for attempt in (1, 2, 3):
    try:
        r = requests.get("https://example.com", timeout=20)
    except (requests.exceptions.ProxyError, requests.exceptions.ConnectionError):
        if attempt == 3:
            raise
        time.sleep(5)
        continue
    if r.status_code < 500 or attempt == 3:
        break
    time.sleep(5)
print(r.status_code)
PY
