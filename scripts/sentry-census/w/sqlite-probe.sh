# census: compare=output
# SQLite with writers in several processes at once, as a local service or a test suite keeps its
# state: the write-ahead log, whose index is a mapping shared between the processes and whose
# writers take record locks of the index and the database, and the rollback journal, which takes
# record locks alone. Each journal mode runs on the root file system (the home directory) and on a
# tmpfs (/tmp): writer processes insert rows, each holding bytes of its own, and count them in a
# total in the same transaction, while two reader processes check that the count of rows and the
# total agree in every snapshot. At the end every row is compared byte for byte with what it must
# hold, then the integrity check, a checkpoint of the log, a vacuum, and a child's connection that
# was open before the parent's commit. Each line is a count or a verdict. Python's sqlite3 module
# does the work; the command-line tool is not in the image.
export LC_ALL=C
set -e
for fs in "$HOME" /tmp; do
  d=$(mktemp -d "$fs/sqlite-probe.XXXXXX")
  echo "== $(stat -f -c %T "$d")"
  python3 -u - "$d" <<'PY'
import hashlib
import multiprocessing
import os
import sqlite3
import sys
import time

work = sys.argv[1]
mp = multiprocessing.get_context("fork")


def pad(w, i):
    return hashlib.sha256(("%d-%d" % (w, i)).encode()).digest() * 6


def connect(path):
    c = sqlite3.connect(path, timeout=60, isolation_level=None)
    c.execute("pragma busy_timeout = 60000")
    return c


def writer(path, w, rows):
    c = connect(path)
    for i in range(rows):
        while True:
            try:
                c.execute("BEGIN IMMEDIATE")
                c.execute("INSERT INTO t (writer, n, pad) VALUES (?, ?, ?)", (w, i, pad(w, i)))
                c.execute("UPDATE total SET v = v + 1")
                c.execute("COMMIT")
                break
            except sqlite3.OperationalError as e:
                if "locked" not in str(e) and "busy" not in str(e):
                    raise
                try:
                    c.execute("ROLLBACK")
                except sqlite3.OperationalError:
                    pass
                time.sleep(0.001)
    c.close()


def reader(path, done, torn):
    c = connect(path)
    while not done.is_set():
        try:
            c.execute("BEGIN")
            n = c.execute("SELECT count(*) FROM t").fetchone()[0]
            v = c.execute("SELECT v FROM total").fetchone()[0]
            c.execute("COMMIT")
            if n != v:
                with torn.get_lock():
                    torn.value += 1
        except sqlite3.OperationalError:
            try:
                c.execute("ROLLBACK")
            except sqlite3.OperationalError:
                pass
    c.close()


def run(mode, writers, rows):
    path = os.path.join(work, mode + ".db")
    c = connect(path)
    print("%s journal mode: %s" % (mode, c.execute("pragma journal_mode=" + mode).fetchone()[0]))
    c.execute("CREATE TABLE t (id integer primary key, writer int, n int, pad blob)")
    c.execute("CREATE TABLE total (v int)")
    c.execute("INSERT INTO total VALUES (0)")
    c.close()
    done = mp.Event()
    torn = mp.Value("i", 0)
    ws = [mp.Process(target=writer, args=(path, w, rows)) for w in range(writers)]
    rs = [mp.Process(target=reader, args=(path, done, torn)) for _ in range(2)]
    for p in ws + rs:
        p.start()
    for p in ws:
        p.join()
    done.set()
    for p in rs:
        p.join()
    c = connect(path)
    n = c.execute("SELECT count(*) FROM t").fetchone()[0]
    total = c.execute("SELECT v FROM total").fetchone()[0]
    per = dict(c.execute("SELECT writer, count(*) FROM t GROUP BY writer").fetchall())
    complete = sorted(per) == list(range(writers)) and all(v == rows for v in per.values())
    codes = sorted({p.exitcode for p in ws + rs})
    print("%s rows %d of %d total %d each writer complete %s readers saw a torn state %d exit codes %s"
          % (mode, n, writers * rows, total, complete, torn.value, codes))
    print("%s integrity: %s" % (mode, c.execute("pragma integrity_check").fetchone()[0]))
    got = c.execute("SELECT writer, n, pad FROM t").fetchall()
    right = len(got) == writers * rows and all(p == pad(w, i) for w, i, p in got)
    once = len({(w, i) for w, i, _ in got}) == writers * rows and all(
        0 <= w < writers and 0 <= i < rows for w, i, _ in got)
    print("%s every row reads back as written: %s each once: %s" % (mode, right, once))
    if mode == "wal":
        cp = c.execute("pragma wal_checkpoint(truncate)").fetchone()[0]
        print("wal checkpoint: %d wal file size after it %d" % (cp, os.path.getsize(path + "-wal")))
    c.execute("VACUUM")
    print("%s vacuum: integrity %s" % (mode, c.execute("pragma integrity_check").fetchone()[0]))
    c.close()


def shared():
    path = os.path.join(work, "shared.db")
    c = connect(path)
    c.execute("pragma journal_mode=wal")
    c.execute("CREATE TABLE kv (k text primary key, v text)")
    c.close()
    up_r, up_w = os.pipe()
    go_r, go_w = os.pipe()
    back_r, back_w = os.pipe()
    pid = os.fork()
    if pid == 0:
        code = 1
        try:
            k = connect(path)
            k.execute("SELECT count(*) FROM kv").fetchone()
            os.write(up_w, b"1")
            os.read(go_r, 1)
            row = k.execute("SELECT v FROM kv WHERE k = 'a'").fetchone()
            os.write(back_w, (row[0] if row else "nothing").encode())
            k.close()
            code = 0
        finally:
            os._exit(code)
    os.read(up_r, 1)
    c = connect(path)
    c.execute("INSERT INTO kv VALUES ('a', 'seen by the child')")
    c.close()
    os.write(go_w, b"1")
    os.close(back_w)
    value = b""
    while True:
        b = os.read(back_r, 256)
        if not b:
            break
        value += b
    os.waitpid(pid, 0)
    print("a child's open connection reads the parent's commit: %s" % value.decode())


run("wal", 8, 300)
run("delete", 4, 150)
shared()
PY
  rm -rf "$d"
done
