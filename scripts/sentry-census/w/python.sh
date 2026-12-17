# census: net=yes
# python3: a script that touches the common modules and checks each result, then pip in a new venv
# through the proxy, then a fetch of a site past the proxy with three tries 5 s apart, so an error
# of the network outside decides no run. A try ends the loop when its status is below 500; a proxy
# or connection error starts the next one; the third try decides.
d=$(mktemp -d) && cd "$d" || exit 2; trap 'cd /; rm -rf "$d"' EXIT
python3 - <<'PY' || exit 1
import asyncio, bz2, concurrent.futures, csv, datetime, decimal, fractions, gzip, hashlib, io, json, lzma
import multiprocessing, os, pathlib, random, re, shutil, socket, sqlite3, ssl, statistics, struct
import subprocess, tarfile, threading, unicodedata, urllib.parse, uuid, zipfile, zlib

assert hashlib.sha256(b"abc").hexdigest() == "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
data = {"a": [1, 2.5, None, True], "b": "\u00fc"}
assert json.loads(json.dumps(data)) == data
blob = os.urandom(1 << 16) * 4
for m in (zlib, gzip, bz2, lzma):
    assert m.decompress(m.compress(blob)) == blob
db = sqlite3.connect("t.db")
db.execute("create table t(x)")
db.executemany("insert into t values (?)", [(i,) for i in range(1000)])
db.commit()
assert db.execute("select sum(x) from t").fetchone()[0] == 499500
with concurrent.futures.ThreadPoolExecutor(8) as ex:
    assert sum(ex.map(lambda x: x * x, range(100))) == 328350
with multiprocessing.get_context("fork").Pool(4) as pool:
    assert pool.map(abs, range(-50, 50)) == [abs(i) for i in range(-50, 50)]
assert subprocess.run(["echo", "hi"], capture_output=True, text=True).stdout == "hi\n"
async def gathered():
    return sum(await asyncio.gather(*(asyncio.sleep(0.01, result=i) for i in range(10))))
assert asyncio.run(gathered()) == 45
a, b = socket.socketpair()
a.sendall(b"ping")
assert b.recv(4) == b"ping"
assert ssl.create_default_context().verify_mode == ssl.CERT_REQUIRED
assert re.sub(r"(\w+)@(\w+)", r"\2 at \1", "user@host") == "host at user"
assert decimal.Decimal("0.1") + decimal.Decimal("0.2") == decimal.Decimal("0.3")
assert str(fractions.Fraction(1, 3) + fractions.Fraction(1, 6)) == "1/2"
assert datetime.date(2024, 2, 28) + datetime.timedelta(days=1) == datetime.date(2024, 2, 29)
assert statistics.mean([1, 2, 3, 4]) == 2.5 and unicodedata.name("\u00e9") == "LATIN SMALL LETTER E WITH ACUTE"
assert urllib.parse.urlparse("https://example.com:8443/a?b=1").port == 8443 and uuid.uuid4().version == 4
assert struct.unpack("<IH", struct.pack("<IH", 7, 9)) == (7, 9)
out = io.StringIO()
csv.writer(out).writerows([["a", "b,c"], ["1", "2"]])
assert list(csv.reader(io.StringIO(out.getvalue()))) == [["a", "b,c"], ["1", "2"]]
src = pathlib.Path("tree/sub")
src.mkdir(parents=True)
(src / "f.txt").write_text("census\n")
shutil.copytree("tree", "copy")
with zipfile.ZipFile("t.zip", "w") as z:
    z.write("copy/sub/f.txt")
with tarfile.open("t.tgz", "w:gz") as t:
    t.add("tree")
assert zipfile.ZipFile("t.zip").read("copy/sub/f.txt") == b"census\n"
assert sorted(m.name for m in tarfile.open("t.tgz").getmembers()) == ["tree", "tree/sub", "tree/sub/f.txt"]
count, lock = [0], threading.Lock()
def bump():
    for _ in range(1000):
        with lock:
            count[0] += 1
with concurrent.futures.ThreadPoolExecutor(8) as ex:
    [ex.submit(bump) for _ in range(8)]
random.seed(7)
first = [random.randint(0, 100) for _ in range(5)]
random.seed(7)
assert count[0] == 8000 and first == [random.randint(0, 100) for _ in range(5)]
print("the common modules: ok")
PY
python3 -m venv "$d/venv" && "$d/venv/bin/pip" install --quiet --disable-pip-version-check requests || exit 1
"$d/venv/bin/python" - <<'PY'
import sys
import time

import requests

for i in (1, 2, 3):
    try:
        status = requests.get("https://example.com", timeout=20).status_code
    except requests.RequestException as e:
        if i == 3:
            sys.exit(f"the fetch failed three times: {type(e).__name__}")
        time.sleep(5)
        continue
    if status < 500 or i == 3:
        print("example.com:", status)
        break
    time.sleep(5)
PY
