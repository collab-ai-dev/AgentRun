# census: compare=output binds=nas
# Writes and reads of files on NFS (/srv/nas, an `rclone serve nfs` with a sync, hard, uncached mount)
# and on FUSE (/srv/fuse, an `rclone mount`), as a network volume of a sandbox takes an agent's output, a
# build's tree, a log and a database. A C program makes each call that such programs make on the mount
# and reads every byte back: sequential writes read again after the client dropped its pages, positioned
# writes that a second descriptor reads, appends of two descriptors, truncates, vectored writes, writes
# through a shared mapping, a file that another process wrote, a rename over a file, a removed file that
# stays open, the limit of a file's size, the sync and allocation calls, O_DIRECT, and a write that waits
# for its stopped server while a signal comes. Then the tools themselves work on the mount: tar, cp, diff,
# a shell's appends, `sed -i`, SQLite and git. The switcher answers no write of a file, so the sentry
# serves each of these calls, and each answer must be the guest kernel's (NFS gives ESTALE for a removed
# open file; FUSE does not).
#
# The harness's watcher serves the requests in /tmp: nas-stop-<server> (answered by
# nas-stopped-<server>), nas-cont-<server>, and nas-count-<tag> (answered by nas-count-<tag>.txt, whose
# first line is the sentry's count of exits for system calls, or `native`). The counts and the raw results
# of the waiting writes go to /tmp/nas-observe, which the gate never compares.
#
# The locale stays C.UTF-8 for sed, whose warning quotes a name with the locale's quotation marks; only
# the sort of the digest runs with LC_ALL=C.

if [ ! -e /tmp/nas-ready ]; then
  echo "no NAS server in this guest"
  exit 0
fi

d=$(mktemp -d /tmp/nas-rw.XXXXXX) || exit 1
trap 'rm -rf "$d"' EXIT

cat > "$d/nas-rw.c" <<'C'
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <signal.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/resource.h>
#include <sys/stat.h>
#include <sys/types.h>
#include <sys/uio.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

#define PAGE 4096
#define POS_SIZE 4194304LL

static unsigned char *buf; /* one buffer of 65,536 bytes, aligned to 4,096 */
static const char *dir, *server;
static int on_fuse;

static const char *ename(int e) {
    static char other[32];
    const char *n = strerrorname_np(e);
    if (n) return n;
    snprintf(other, sizeof other, "E%d", e);
    return other;
}

/* N: the result as a decimal when it is 0 or more, else the errno's name. */
static const char *N(long long r, int e) {
    static char ring[32][48];
    static int k;
    char *p = ring[k++ & 31];
    if (r >= 0) snprintf(p, 48, "%lld", r);
    else snprintf(p, 48, "%s", ename(e));
    return p;
}
#define T(v, call)              \
    long long v = (long long)(call); \
    int v##_e = errno
#define NV(v) N(v, v##_e)

static void sleep_ms(long ms) {
    struct timespec t = { ms / 1000, (ms % 1000) * 1000000L };
    while (nanosleep(&t, &t) != 0 && errno == EINTR) continue;
}

/* Every file name is below the server's mount. */
static const char *at(const char *name) {
    static char ring[8][4096];
    static int k;
    char *p = ring[k++ & 7];
    snprintf(p, 4096, "%s/%s", dir, name);
    return p;
}

/* "Makes": an open with O_CREAT, O_TRUNC and the access mode, with the mode 0644. */
static int make(const char *name, int flags) { return open(at(name), O_CREAT | O_TRUNC | flags, 0644); }

/* Pattern P13 at base b: byte i is ((b + i) * 13) mod 241. */
static unsigned char p13(uint64_t o) { return (unsigned char)(o * 13 % 241); }
static void fill13(unsigned char *b, uint64_t base, size_t n) {
    for (size_t i = 0; i < n; i++) b[i] = p13(base + i);
}
static long long diff13(const unsigned char *b, uint64_t base, long long n) {
    long long d = 0;
    for (long long i = 0; i < n; i++)
        if (b[i] != p13(base + (uint64_t)i)) d++;
    return d;
}

static long long next_offset(uint64_t *x, long long size) {
    *x = *x * 6364136223846793005ULL + 1442695040888963407ULL;
    return (long long)((*x >> 20) % (uint64_t)(size - PAGE));
}

/* Requests to the watcher of the harness: empty files in /tmp. */
static void request(const char *kind, const char *what) {
    char path[256];
    snprintf(path, sizeof path, "/tmp/nas-%s-%s", kind, what);
    int f = open(path, O_CREAT | O_WRONLY, 0666);
    if (f >= 0) close(f);
}

static void cont_server(void) { request("cont", server); }

static int stop_server(void) {
    char ans[256];
    snprintf(ans, sizeof ans, "/tmp/nas-stopped-%s", server);
    for (int i = 0; i < 1000 && access(ans, F_OK) == 0; i++) sleep_ms(10); /* an earlier stop's answer */
    request("stop", server);
    for (int i = 0; i < 1000; i++, sleep_ms(10))
        if (access(ans, F_OK) == 0) return 0;
    printf("the server did not stop\n");
    cont_server();
    return -1;
}

static void count(const char *what, char *out, size_t n) {
    char tag[128], txt[256];
    snprintf(tag, sizeof tag, "%s-%s", server, what);
    snprintf(txt, sizeof txt, "/tmp/nas-count-%s.txt", tag);
    request("count", tag);
    for (int i = 0; i < 1000; i++, sleep_ms(10)) {
        int f = open(txt, O_RDONLY);
        if (f < 0) continue;
        ssize_t r = read(f, out, n - 1);
        close(f);
        out[r > 0 ? r : 0] = 0;
        out[strcspn(out, "\n")] = 0;
        return;
    }
    snprintf(out, n, "no answer");
}

static void observe(const char *line) {
    int f = open("/tmp/nas-observe", O_WRONLY | O_CREAT | O_APPEND, 0666);
    if (f < 0) return;
    (void)!write(f, line, strlen(line));
    close(f);
}

static int decimal(const char *s) {
    if (!*s) return 0;
    for (; *s; s++)
        if (*s < '0' || *s > '9') return 0;
    return 1;
}

static void observe_count(const char *what, const char *first, const char *second) {
    char line[512];
    if (decimal(first) && decimal(second))
        snprintf(line, sizeof line, "%s, %s: %lld exits of system calls to the sentry\n", server, what,
                 (long long)(strtoull(second, NULL, 10) - strtoull(first, NULL, 10)));
    else
        snprintf(line, sizeof line, "%s, %s: %s, %s\n", server, what, first, second);
    observe(line);
}

/* The waiting write: a second thread writes a file while its server is stopped. */
static volatile sig_atomic_t handled;
static atomic_int continued;
static void on_usr1(int sig) { (void)sig; handled++; }
struct waiter { int fd; long long r; int e, continued; };

static void *waiting_write_thread(void *p) {
    struct waiter *w = p;
    w->r = write(w->fd, buf, PAGE);
    w->e = errno;
    w->continued = atomic_load(&continued);
    return NULL;
}

static int waiting_write(int restart, const char *name) {
    struct sigaction sa;
    memset(&sa, 0, sizeof sa);
    sa.sa_handler = on_usr1;
    sigemptyset(&sa.sa_mask);
    sa.sa_flags = restart ? SA_RESTART : 0;
    sigaction(SIGUSR1, &sa, NULL);
    handled = 0;
    atomic_store(&continued, 0);

    int f = make(name, O_WRONLY);
    fill13(buf, 17, PAGE);
    if (stop_server() != 0) { close(f); return -1; }
    struct waiter w = { f, -1, 0, 0 };
    pthread_t t;
    int rc = pthread_create(&t, NULL, waiting_write_thread, &w);
    if (rc != 0) {
        w.e = rc;
        cont_server();
    } else {
        sleep_ms(300);
        pthread_kill(t, SIGUSR1);
        sleep_ms(300);
        atomic_store(&continued, 1);
        cont_server();
        pthread_join(t, NULL);
    }
    char raw[64], answer[128], line[512];
    if (w.r < 0) snprintf(raw, sizeof raw, "%lld %s", w.r, ename(w.e));
    else snprintf(raw, sizeof raw, "%lld", w.r);
    if (w.r == PAGE || (on_fuse && w.r < 0 && w.e == EINTR)) snprintf(answer, sizeof answer, "the write's 4096 bytes");
    else snprintf(answer, sizeof answer, "%s", raw);
    printf("a write that waits for the stopped server (SA_RESTART %d): %s, the handler ran %d time(s), "
           "it returned after the server went on: %s\n",
           restart, answer, (int)handled, w.continued == 1 ? "yes" : "no");
    snprintf(line, sizeof line, "%s, a write that waits for the stopped server (SA_RESTART %d): it returned %s\n",
             server, restart, raw);
    observe(line);
    close(f);
    return 0;
}

int main(int argc, char **argv) {
    if (argc < 3) return 2;
    dir = argv[1];
    server = argv[2];
    on_fuse = strcmp(server, "fuse") == 0;
    setvbuf(stdout, NULL, _IOLBF, 0);
    signal(SIGPIPE, SIG_IGN);
    if (!(buf = aligned_alloc(PAGE, 65536))) return 2;
    struct stat st;

    printf("== %s\n", server);

    /* Sequential writes, counted. */
    int fd = make("w-seq", O_WRONLY);
    if (fd < 0) {
        printf("open w-seq: %s\n", ename(errno));
        return 1;
    }
    char c0[128], c1[128];
    count("wseq0", c0, sizeof c0);
    long long bytes = 0;
    for (int i = 0; i < 2048; i++) {
        fill13(buf, (uint64_t)bytes, PAGE);
        T(r, write(fd, buf, PAGE));
        if (r != PAGE) {
            printf("write %d: %s\n", i, NV(r));
            if (r > 0) bytes += r;
            break;
        }
        bytes += r;
    }
    count("wseq1", c1, sizeof c1);
    printf("sequential writes: %lld bytes, fstat size %lld\n", bytes,
           fstat(fd, &st) == 0 ? (long long)st.st_size : -1LL);
    observe_count("2,048 sequential writes", c0, c1);
    T(fsy, fsync(fd));
    T(clo, close(fd));
    printf("fsync: %s, close: %s\n", NV(fsy), NV(clo));

    /* The same bytes again after the client dropped its pages. */
    {
        int rd = open(at("w-seq"), O_RDONLY);
        int adv = posix_fadvise(rd, 0, 0, POSIX_FADV_DONTNEED);
        long long total = 0, d = 0;
        long long last;
        int last_e;
        for (;;) { /* reads of 65,536 bytes until one returns 0 or fails */
            last = read(rd, buf, 65536);
            last_e = errno;
            if (last <= 0) break;
            d += diff13(buf, (uint64_t)total, last);
            total += last;
        }
        printf("a read after fadvise DONTNEED (%s): %lld bytes, %lld differ, the last read %s\n",
               adv == 0 ? "0" : ename(adv), total, d, N(last, last_e));
        close(rd);
    }

    /* Positioned writes into a cut file; a second descriptor reads every byte. */
    {
        int a = make("w-pos", O_RDWR);
        T(tr, ftruncate(a, POS_SIZE));
        int b = open(at("w-pos"), O_RDONLY);
        unsigned char *cov = calloc(POS_SIZE, 1);
        if (!cov) return 2;
        uint64_t x = 1;
        for (int i = 0; i < 256; i++) {
            long long off = next_offset(&x, POS_SIZE);
            fill13(buf, (uint64_t)off, PAGE);
            T(r, pwrite(a, buf, PAGE, off));
            if (r > 0) memset(cov + off, 1, (size_t)r);
            if (r != PAGE) {
                printf("pwrite at %lld: %s\n", off, NV(r));
                break;
            }
        }
        long long m = 0, w = 0;
        for (long long off = 0; off < POS_SIZE; off += 65536) {
            T(r, pread(b, buf, 65536, off));
            if (r != 65536) {
                printf("pread at %lld: %s\n", off, NV(r));
                break;
            }
            for (long long j = 0; j < 65536; j++)
                if (cov[off + j] ? buf[j] != p13((uint64_t)(off + j)) : buf[j] != 0) w++;
        }
        for (long long i = 0; i < POS_SIZE; i++) m += cov[i];
        printf("ftruncate to 4 MiB: %s; 256 positioned writes: %lld bytes written, "
               "%lld bytes that the other descriptor reads wrong\n", NV(tr), m, w);
        free(cov);
        close(a), close(b);
    }

    /* Appends of two descriptors, and a pwrite at 0 of an O_APPEND descriptor. */
    {
        int f1 = make("w-app", O_WRONLY | O_APPEND);
        int f2 = open(at("w-app"), O_WRONLY | O_APPEND);
        int k = 0;
        char rec[16];
        for (int i = 0; i < 100; i++) {
            snprintf(rec, sizeof rec, "A%03d\n", i);
            if (write(f1, rec, 5) != 5) k++;
            snprintf(rec, sizeof rec, "B%03d\n", i);
            if (write(f2, rec, 5) != 5) k++;
        }
        T(pw, pwrite(f1, "Z0000", 5, 0));
        long long s = fstat(f1, &st) == 0 ? (long long)st.st_size : -1LL;
        int f3 = open(at("w-app"), O_RDONLY);
        memset(buf, 0, 65536);
        ssize_t r = read(f3, buf, 65536);
        int good = r == 1005;
        for (int i = 0; good && i < 100; i++) {
            char want[16];
            snprintf(want, sizeof want, "A%03d\nB%03d\n", i, i);
            good = memcmp(buf + 10 * i, want, 10) == 0;
        }
        good = good && memcmp(buf + 1000, "Z0000", 5) == 0;
        printf("appends of two descriptors: %d short, pwrite at 0 of one: %s, size %lld, "
               "the records in order and the pwrite last: %s\n", k, NV(pw), s, good ? "yes" : "no");
        close(f1), close(f2), close(f3);
    }

    /* Truncates down and up. */
    {
        int t = open(at("w-app"), O_RDWR);
        T(t1, ftruncate(t, 100));
        T(r1, pread(t, buf, 4096, 0));
        T(t2, ftruncate(t, 10000));
        memset(buf, 1, 10000);
        long long n = pread(t, buf, 10000, 0);
        long long z = 0;
        for (long long i = 100; i < n; i++) z += buf[i] == 0;
        long long s = fstat(t, &st) == 0 ? (long long)st.st_size : -1LL;
        printf("ftruncate to 100: %s, a read %s; ftruncate to 10,000 bytes: %s, a read %lld bytes, "
               "%lld zeros past the first 100, size %lld\n", NV(t1), NV(r1), NV(t2), n, z, s);
        close(t);
    }

    /* Vectored writes and a vectored read. */
    {
        int v = make("w-vec", O_RDWR);
        unsigned char p0[400], p1[500];
        fill13(p0, 0, 400);
        fill13(p1, 1000, 500);
        struct iovec wv[3] = { { p0, 100 }, { p0 + 100, 0 }, { p0 + 100, 300 } };
        T(wr, writev(v, wv, 3));
        struct iovec pv[2] = { { p1, 250 }, { p1 + 250, 250 } };
        T(pw, pwritev(v, pv, 2, 1000));
        memset(buf, 1, 1500);
        struct iovec rv[2] = { { buf, 700 }, { buf + 700, 800 } };
        T(rr, preadv(v, rv, 2, 0));
        long long d = diff13(buf, 0, 400) + diff13(buf + 1000, 1000, 500);
        for (int i = 400; i < 1000; i++) d += buf[i] != 0;
        printf("writev of 100, 0 and 300 bytes: %s; pwritev of 500 bytes at 1,000 bytes: %s; "
               "preadv of 1,500 at 0: %s, %lld bytes differ\n", NV(wr), NV(pw), NV(rr), d);
        close(v);
    }

    /* Writes through a shared mapping, and a pwrite that a mapping shows. */
    {
        int m = make("w-map", O_RDWR);
        T(tr, ftruncate(m, 65536));
        unsigned char *map = tr == 0 ? mmap(NULL, 65536, PROT_READ | PROT_WRITE, MAP_SHARED, m, 0) : MAP_FAILED;
        int map_e = errno;
        if (map == MAP_FAILED) {
            printf("ftruncate to 64 KiB: %s; a shared mapping: %s\n", NV(tr), tr == 0 ? ename(map_e) : "not tried");
        } else {
            fill13(map, 7, 65536);
            T(ms, msync(map, 65536, MS_SYNC));
            munmap(map, 65536);
            int m2 = open(at("w-map"), O_RDONLY);
            T(r, pread(m2, buf, 65536, 0));
            long long d = r > 0 ? diff13(buf, 7, r) : -1;
            fill13(buf, 99, PAGE);
            T(pw, pwrite(m, buf, PAGE, 8192));
            unsigned char *view = mmap(NULL, 65536, PROT_READ, MAP_SHARED, m2, 0);
            long long e = view == MAP_FAILED ? -1 : diff13(view + 8192, 99, PAGE);
            if (view != MAP_FAILED) munmap(view, 65536);
            printf("ftruncate to 64 KiB: %s; msync of a mapping's writes: %s, a read of them %lld bytes, "
                   "%lld differ; a pwrite: %s, a mapping of it %lld differ\n", NV(tr), NV(ms), r, d, NV(pw), e);
            close(m2);
        }
        close(m);
    }

    /* A file that another process wrote and closed. */
    {
        fflush(stdout);
        pid_t p = fork();
        if (p == 0) {
            int c = make("w-cto", O_WRONLY);
            fill13(buf, 3, 65536);
            ssize_t r = write(c, buf, 65536);
            int cl = close(c);
            _exit(r == 65536 && cl == 0 ? 0 : 1);
        }
        int ws = 0, x = -1;
        if (p < 0) printf("fork: %s\n", ename(errno));
        else if (waitpid(p, &ws, 0) == p) x = WIFEXITED(ws) ? WEXITSTATUS(ws) : 128 + WTERMSIG(ws);
        int c = open(at("w-cto"), O_RDONLY);
        memset(buf, 0, 65536);
        T(r, read(c, buf, 65536));
        printf("a file that another process wrote and closed: its exit %d, a read %s, %lld differ\n", x, NV(r),
               r > 0 ? diff13(buf, 3, r) : -1LL);
        close(c);
    }

    /* A rename over a file. */
    {
        int o = make("w-old", O_WRONLY);
        memset(buf, 'o', 100);
        T(wo, write(o, buf, 100));
        if (wo != 100) printf("write of w-old: %s\n", NV(wo));
        close(o);
        int n = make("w-new", O_WRONLY);
        memset(buf, 'n', 50);
        T(wn, write(n, buf, 50));
        if (wn != 50) printf("write of w-new: %s\n", NV(wn));
        close(n);
        T(rn, rename(at("w-old"), at("w-new")));
        struct stat so, sn;
        T(s1, stat(at("w-old"), &so));
        T(s2, stat(at("w-new"), &sn));
        printf("rename over a file: %s; the old name: %s; the new name: %s, size %lld\n", NV(rn), NV(s1), NV(s2),
               s2 == 0 ? (long long)sn.st_size : -1LL);
    }

    /* An open file whose name goes. */
    {
        int u = make("w-del", O_RDWR);
        fill13(buf, 11, PAGE);
        (void)!write(u, buf, PAGE);
        T(ul, unlink(at("w-del")));
        memset(buf, 0, PAGE);
        T(r, pread(u, buf, PAGE, 0));
        long long d = r > 0 ? diff13(buf, 11, r) : -1;
        T(w, pwrite(u, "tail", 4, 4096));
        int ac = access(at("w-del"), F_OK), ac_e = errno;
        printf("unlink of an open file: %s; then a read %s, %lld differ, a write %s; its name: %s\n", NV(ul), NV(r), d,
               NV(w), ac == 0 ? "there" : ename(ac_e));
        close(u);
    }

    /* The limit of a file's size, in a child. */
    {
        fflush(stdout);
        pid_t p = fork();
        if (p == 0) {
            signal(SIGXFSZ, SIG_IGN);
            struct rlimit rl = { 1048576, 1048576 };
            setrlimit(RLIMIT_FSIZE, &rl);
            int f = make("w-limit", O_WRONLY);
            fill13(buf, 0, PAGE);
            T(a1, pwrite(f, buf, PAGE, 1048476));
            T(a2, pwrite(f, buf, PAGE, 1048576));
            long long s = fstat(f, &st) == 0 ? (long long)st.st_size : -1LL;
            printf("RLIMIT_FSIZE of 1 MiB: a write across it %s, one past it %s, size %lld\n", NV(a1), NV(a2), s);
            fflush(stdout);
            close(f);
            _exit(0);
        }
        if (p < 0) printf("fork: %s\n", ename(errno));
        else waitpid(p, NULL, 0);
    }

    /* The sync and allocation calls. */
    {
        int s = open(at("w-seq"), O_RDWR);
        T(fds, fdatasync(s));
        T(sfr, sync_file_range(s, 0, 0, SYNC_FILE_RANGE_WRITE));
        T(fal, fallocate(s, 0, 0, 4096));
        printf("fdatasync: %s, sync_file_range: %s, fallocate: %s\n", NV(fds), NV(sfr), NV(fal));
        close(s);
    }

    /* O_DIRECT. */
    {
        int dfd = open(at("w-direct"), O_CREAT | O_TRUNC | O_RDWR | O_DIRECT, 0644);
        if (dfd < 0) {
            printf("open with O_DIRECT: %s\n", ename(errno));
        } else {
            fill13(buf, 5, PAGE);
            T(w, pwrite(dfd, buf, PAGE, 0));
            memset(buf, 0, PAGE);
            T(r, pread(dfd, buf, PAGE, 0));
            printf("O_DIRECT: a write %s, a read %s, %lld differ\n", NV(w), NV(r), r > 0 ? diff13(buf, 5, r) : -1LL);
            close(dfd);
        }
    }

    if (waiting_write(1, "w-wait1") != 0) return 1;
    if (waiting_write(0, "w-wait0") != 0) return 1;
    return 0;
}
C

if ! gcc -w -O1 -pthread -o "$d/nas-rw" "$d/nas-rw.c" 2>"$d/gcc.err"; then
  echo "gcc: $(head -c 300 "$d/gcc.err")"
  exit 1
fi

# The tree that the tools carry: d0..d9, each with f0.txt..f19.txt; file d<d>/f<f>.txt holds the 32 bytes
# of the SHA-256 digest of the text "<d>-<f>", repeated 16 * (f + 1) times. Its archive lies beside it.
mkdir "$d/tree" || exit 1
python3 - "$d/tree" <<'PY' || exit 1
import hashlib
import os
import sys

root = sys.argv[1]
for d in range(10):
    os.mkdir(os.path.join(root, "d%d" % d))
    for f in range(20):
        digest = hashlib.sha256(("%d-%d" % (d, f)).encode()).digest()
        with open(os.path.join(root, "d%d" % d, "f%d.txt" % f), "wb") as out:
            out.write(digest * (16 * (f + 1)))
PY
tar -cf "$d/tree.tar" -C "$d/tree" . || exit 1

# The git steps run in the tools' directory; a failed step prints `git: failed` and ends them.
git_steps() {
  local w=$1 c f s i
  local -a g=(git -c safe.directory='*' -c user.name=census -c user.email=census@localhost)
  "${g[@]}" -C "$w" init -q repo >/dev/null 2>&1 || { echo "git: failed"; return; }
  for i in 1 2 3 4 5 6 7 8 9 10; do
    echo "file $i" > "$w/repo/f$i" 2>/dev/null || { echo "git: failed"; return; }
  done
  "${g[@]}" -C "$w/repo" add . >/dev/null 2>&1 || { echo "git: failed"; return; }
  "${g[@]}" -C "$w/repo" commit -q -m one >/dev/null 2>&1 || { echo "git: failed"; return; }
  c=$("${g[@]}" -C "$w/repo" rev-list --count HEAD 2>/dev/null) || { echo "git: failed"; return; }
  "${g[@]}" -C "$w/repo" ls-files >"$d/git.out" 2>/dev/null || { echo "git: failed"; return; }
  f=$(wc -l <"$d/git.out")
  "${g[@]}" -C "$w/repo" status --porcelain >"$d/git.out" 2>/dev/null || { echo "git: failed"; return; }
  s=$(wc -l <"$d/git.out")
  echo "git: $c commit, $f files, $s lines of status"
  "${g[@]}" -C "$w/repo" fsck --no-progress 2>&1 | head -n 3
  echo "git fsck: done"
}

# The tools on one mount, in <mount>/rw-tools.
tools() {
  local m=$1 w="$1/rw-tools" n h st warn i
  rm -rf "$w" 2>/dev/null
  if ! mkdir "$w" 2>/dev/null; then
    echo "mkdir: failed"
    return
  fi

  tar -xf "$d/tree.tar" -C "$w" 2>/dev/null
  echo "tar x of 200 files: $?"
  n=$(cd "$w" && find . -type f 2>/dev/null | wc -l)
  h=$(cd "$w" && find . -type f -print0 2>/dev/null | LC_ALL=C sort -z | xargs -0 -r sha256sum | sha256sum | cut -c1-16)
  echo "files: $n, their digest $h"

  cp -r "$w" "$d/copy" 2>/dev/null
  echo "cp -r back: $?"
  diff -r "$d/tree" "$d/copy" >/dev/null 2>&1
  echo "diff of the copy: $?"
  rm -rf "$d/copy"

  # An open, a write and a close for each line.
  for ((i = 1; i <= 100; i++)); do
    echo "line $i" >>"$w/log"
  done
  echo "a log of 100 appends of a shell: $(wc -l <"$w/log") lines, the last \"$(tail -n 1 "$w/log")\""

  # sed names its temporary file at random: the name prints as sedXXXXXX.
  sed -i 's/^line 5$/line five/' "$w/log" 2>"$d/sed.err"
  st=$?
  warn=$(sed -E 's/sed[A-Za-z0-9]{6}/sedXXXXXX/' "$d/sed.err" | tr '\n' ' ')
  echo "sed -i: $st, $(grep -c five "$w/log") line changed, $(wc -l <"$w/log") lines, its warnings: $warn"

  python3 - "$w/db.sqlite" <<'PY'
import sqlite3
import sys

try:
    con = sqlite3.connect(sys.argv[1])
    con.execute("create table t (k integer primary key, v text)")
    for tr in range(20):
        with con:
            for i in range(50):
                con.execute("insert into t (v) values (?)", ("v-%d-%d" % (tr, i),))
    rows = con.execute("select count(*) from t").fetchone()[0]
    mode = con.execute("pragma journal_mode").fetchone()[0]
    check = con.execute("pragma integrity_check").fetchone()[0]
    con.close()
    print("sqlite, 20 transactions: %d rows, journal %s, integrity %s" % (rows, mode, check))
except Exception as e:
    print("sqlite, 20 transactions: %s: %s" % (type(e).__name__, e))
PY

  git_steps "$w"

  rm -rf "$w" 2>/dev/null
  echo "rm -rf: $?"
}

# For NFS and then for FUSE: the program on the mount, then the tools on it.
rc=0
for s in nfs fuse; do
  if [ "$s" = nfs ]; then m=/srv/nas; else m=/srv/fuse; fi
  "$d/nas-rw" "$m" "$s" || rc=1
  tools "$m"
done
exit $rc
