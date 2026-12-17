# census: compare=output
# SQLite with writers in several processes at once, as a local service or a test suite keeps its
# state: the write-ahead log, whose index is a mapping shared between the processes and whose
# writers take record locks of the index and the database, and the rollback journal, which takes
# record locks alone. Each of the two journal modes runs on the root file system and on a tmpfs,
# with four writer processes committing transactions that move one unit between two rows and rewrite
# the bytes of both, and two reader processes that check, while the writers commit, that the total
# of the column never changes and that no row's bytes are torn. At the end every row is compared
# byte for byte with what its id says it must hold. Each line is a count or a verdict.
# Python's sqlite3 module does the work; the command-line tool is not in the image.
export LC_ALL=C
d=$(mktemp -d)
h=$(mktemp -d -p "$HOME")
trap 'rm -rf "$d" "$h"' EXIT
cat > "$d/sq.py" <<'PY'
import errno, os, sqlite3, sys, time

ROWS, WRITERS, TXNS, READERS, START = 64, 4, 50, 2, 1000


def body(i):
    return bytes((i * 131 + j * 7) % 256 for j in range(64 + (i % 7) * 100))


def connect(path, mode):
    c = sqlite3.connect(path, timeout=60, isolation_level=None)
    c.execute("PRAGMA busy_timeout = 60000")
    c.execute("PRAGMA journal_mode = " + mode)
    c.execute("PRAGMA synchronous = FULL")
    return c


def writer(path, mode, w):
    c = connect(path, mode)
    for t in range(TXNS):
        a, b = (w * 7 + t * 3) % ROWS, (w * 11 + t * 5 + 1) % ROWS
        if a == b:
            b = (b + 1) % ROWS
        for attempt in range(200):
            try:
                c.execute("BEGIN IMMEDIATE")
                c.execute("UPDATE t SET v = v - 1, body = ? WHERE id = ?", (body(a), a))
                c.execute("UPDATE t SET v = v + 1, body = ? WHERE id = ?", (body(b), b))
                c.execute("UPDATE meta SET commits = commits + 1")
                c.execute("COMMIT")
                break
            except sqlite3.OperationalError:
                try:
                    c.execute("ROLLBACK")
                except sqlite3.OperationalError:
                    pass
                time.sleep(0.01)
        else:
            c.close()
            os._exit(1)
    c.close()
    os._exit(0)


def reader(path, mode, stop):
    c = connect(path, mode)
    bad = reads = 0
    while True:
        try:
            c.execute("BEGIN DEFERRED")
            total = c.execute("SELECT sum(v), count(*) FROM t").fetchone()
            rows = c.execute("SELECT id, body FROM t WHERE id % 8 = 0").fetchall()
            c.execute("COMMIT")
            reads += 1
            bad += total != (START * ROWS, ROWS)
            bad += sum(1 for i, b in rows if b != body(i))
        except sqlite3.OperationalError:
            pass
        if reads and os.path.exists(stop):
            break
    c.close()
    os._exit(1 if bad or reads == 0 else 0)


def run(label, path, mode):
    stop = path + ".stop"
    c = connect(path, mode)
    c.execute("CREATE TABLE t (id INTEGER PRIMARY KEY, v INTEGER, body BLOB)")
    c.execute("CREATE TABLE meta (commits INTEGER)")
    c.execute("INSERT INTO meta VALUES (0)")
    c.executemany("INSERT INTO t VALUES (?, ?, ?)", [(i, START, body(i)) for i in range(ROWS)])
    c.close()
    kids = []
    for n in range(READERS + WRITERS):
        pid = os.fork()
        if pid == 0:
            reader(path, mode, stop) if n < READERS else writer(path, mode, n - READERS)
        kids.append(pid)
    quiet = 0
    for pid in kids[READERS:]:
        quiet += os.waitpid(pid, 0)[1] == 0
    open(stop, "w").close()
    for pid in kids[:READERS]:
        quiet += os.waitpid(pid, 0)[1] == 0
    c = connect(path, mode)
    commits = c.execute("SELECT commits FROM meta").fetchone()[0]
    total, rows = c.execute("SELECT sum(v), count(*) FROM t").fetchone()
    same = sum(1 for i, b in c.execute("SELECT id, body FROM t") if b == body(i))
    journal = c.execute("PRAGMA journal_mode").fetchone()[0]
    c.close()
    print("%s %s: %d writers x %d transactions committed %d, rows %d, total %d" %
          (label, mode, WRITERS, TXNS, commits, rows, total))
    print("%s %s: bytes right in every row: %d of %d; readers that saw the total change or a torn "
          "row: %d; journal mode %s" % (label, mode, same, ROWS, READERS + WRITERS - quiet, journal))


for label, place in (("root", sys.argv[1]), ("tmpfs", sys.argv[2])):
    for mode in ("wal", "delete"):
        run(label, os.path.join(place, "db-" + mode), mode)
PY
python3 "$d/sq.py" "$h" "$d"
