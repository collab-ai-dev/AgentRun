# census: compare=output binds=overlay
# Reads of files of an overlay, the file system of a tenant's tree in a guest of the node. The guest mounts
# it at /srv/ovl for this workload: a lower layer on its root disk with `big` (16 MiB, byte o is
# o*7 mod 251) and `grow`, `gone`, `cut` (8 KiB of `a` each), and an empty upper layer on a tmpfs, so a
# copy-up copies bytes from one file system to another. The probe reads a file of the lower layer in every
# way that the switcher answers (2,048 sequential and 256 positioned reads, seeks, a stat), from four
# threads on one descriptor, then while the overlay changes the file under an open descriptor (a copy-up by
# another descriptor's open for appending, a removed name, a cut by path), then a file that it made in the
# upper layer, and last a descriptor number that another thread points at one of two files again and
# again. Each answer is the overlay's own, which the native run gives too.
#
# The harness's watcher answers each count request /tmp/nas-count-<tag> in /tmp/nas-count-<tag>.txt with
# the sentry's count of exits for system calls, or `native`; the counts go to /tmp/nas-observe, which the
# gate never compares.

if [ ! -e /tmp/ovl-ready ]; then
  echo "no overlay in this guest"
  exit 0
fi

d=$(mktemp -d /tmp/overlay-probe.XXXXXX) || exit 1
trap 'rm -rf "$d"' EXIT

cat > "$d/overlay-probe.c" <<'C'
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <sched.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/types.h>
#include <time.h>
#include <unistd.h>

#define PAGE 4096
#define BIG_SIZE 16777216LL

static unsigned char *buf; /* the first thread's buffer of 65,536 bytes */
static const char *dir;

static const char *ename(int e) {
    static char other[32];
    const char *n = strerrorname_np(e);
    if (n) return n;
    snprintf(other, sizeof other, "E%d", e);
    return other;
}

static const char *at(const char *name) {
    static char ring[4][4096];
    static int k;
    char *p = ring[k++ & 3];
    snprintf(p, 4096, "%s/%s", dir, name);
    return p;
}

/* Pattern P7: the byte at file offset o is (o * 7) mod 251. */
static int p7_ok(const unsigned char *b, long long off, long long n) {
    unsigned v = (unsigned)((off % 251) * 7 % 251);
    for (long long i = 0; i < n; i++, v = (v + 7) % 251)
        if (b[i] != v) return 0;
    return 1;
}

static void fill7(unsigned char *b, long long off, long long n) {
    for (long long i = 0; i < n; i++) b[i] = (unsigned char)((off + i) * 7 % 251);
}

static int all_of(const unsigned char *b, long long n, unsigned char c) {
    for (long long i = 0; i < n; i++)
        if (b[i] != c) return 0;
    return 1;
}

static int count_of(const unsigned char *b, long long n, unsigned char c) {
    int k = 0;
    for (long long i = 0; i < n; i++) k += b[i] == c;
    return k;
}

static long long next_offset(uint64_t *x, long long size) {
    *x = *x * 6364136223846793005ULL + 1442695040888963407ULL;
    return (long long)((*x >> 20) % (uint64_t)(size - PAGE));
}

static uint64_t fnv(uint64_t h, const unsigned char *b, size_t n) {
    for (size_t i = 0; i < n; i++) h = (h ^ b[i]) * 1099511628211ULL;
    return h;
}

static void sleep_ms(long ms) {
    struct timespec t = { ms / 1000, (ms % 1000) * 1000000L };
    while (nanosleep(&t, &t) != 0 && errno == EINTR) continue;
}

/* A count request to the watcher of the harness, then the first line of its answer, or `no answer`. */
static void count(const char *tag, char *out, size_t n) {
    char req[256], txt[256];
    snprintf(req, sizeof req, "/tmp/nas-count-%s", tag);
    snprintf(txt, sizeof txt, "/tmp/nas-count-%s.txt", tag);
    int f = open(req, O_CREAT | O_WRONLY, 0666);
    if (f >= 0) close(f);
    for (int i = 0; i < 1000; i++, sleep_ms(10)) {
        if ((f = open(txt, O_RDONLY)) < 0) continue;
        ssize_t r = read(f, out, n - 1);
        close(f);
        out[r > 0 ? r : 0] = 0;
        out[strcspn(out, "\n")] = 0;
        return;
    }
    snprintf(out, n, "no answer");
}

static int decimal(const char *s) {
    if (!*s) return 0;
    for (; *s; s++)
        if (*s < '0' || *s > '9') return 0;
    return 1;
}

/* One open for appending, one line and one close for each line of the .observe file. */
static void observe_count(const char *what, const char *first, const char *second) {
    char line[512];
    if (decimal(first) && decimal(second))
        snprintf(line, sizeof line, "overlay, %s: %lld exits of system calls to the sentry\n", what,
                 (long long)(strtoull(second, NULL, 10) - strtoull(first, NULL, 10)));
    else
        snprintf(line, sizeof line, "overlay, %s: %s, %s\n", what, first, second);
    int f = open("/tmp/nas-observe", O_WRONLY | O_CREAT | O_APPEND, 0666);
    if (f < 0) return;
    (void)!write(f, line, strlen(line));
    close(f);
}

/* Warms: 8 reads of 512 bytes on a new descriptor, which leave its position at 4,096. */
static void warm(int f) {
    unsigned char w[512];
    for (int i = 0; i < 8; i++)
        if (read(f, w, sizeof w) != 512) {
            printf("a read of 512 bytes: short\n");
            return;
        }
}

static void print_result(const char *what, long long r, int e) {
    if (r < 0) printf("%s: %lld %s\n", what, r, ename(e));
    else printf("%s: %lld\n", what, r);
}

/* Four threads on one descriptor. */
struct four { int fd, k; long long bad; };

static void *four_reads(void *p) {
    struct four *f = p;
    unsigned char *own = malloc(PAGE);
    uint64_t x = (uint64_t)f->k * 2654435761ULL + 1;
    for (int i = 0; i < 2000; i++) {
        long long at = next_offset(&x, BIG_SIZE);
        ssize_t r = own ? pread(f->fd, own, PAGE, at) : -1;
        if (r != PAGE || !p7_ok(own, at, PAGE)) f->bad++;
    }
    free(own);
    return NULL;
}

/* The changing number: a reader of one descriptor number, and a swapper that puts big or grow on it. */
static int number, file_big, file_grow;
static atomic_int swap_done;
static atomic_long reads_made;
static long long for_big, for_grow, for_neither;

static void *number_reader(void *p) {
    (void)p;
    unsigned char *own = malloc(PAGE);
    while (own && !atomic_load(&swap_done)) {
        ssize_t r = pread(number, own, PAGE, 0);
        if (r == PAGE && p7_ok(own, 0, PAGE)) for_big++;
        else if (r == PAGE && all_of(own, PAGE, 'a')) for_grow++;
        else for_neither++;
        atomic_fetch_add(&reads_made, 1);
    }
    free(own);
    return NULL;
}

static void *number_swapper(void *p) {
    (void)p;
    for (long i = 0; i < 50000000; i++) {
        dup2((i & 1) ? file_big : file_grow, number);
        if (i % 64 == 0) {
            if (atomic_load(&reads_made) >= 20000) break;
            sched_yield();
        }
    }
    atomic_store(&swap_done, 1);
    return NULL;
}

int main(int argc, char **argv) {
    dir = argc > 1 ? argv[1] : "/srv/ovl";
    setvbuf(stdout, NULL, _IOLBF, 0);
    if (!(buf = aligned_alloc(PAGE, 65536))) return 2;
    struct stat st;

    printf("== overlay\n");
    int fd = open(at("big"), O_RDONLY);
    if (fd < 0) {
        printf("open big: %s\n", ename(errno));
        return 1;
    }

    char seq0[128], seq1[128], pos1[128], new0[128], new1[128];
    count("ovl-seq0", seq0, sizeof seq0);
    long long bytes = 0;
    int bad = 0;
    for (int i = 0; i < 2048; i++) {
        ssize_t r = read(fd, buf, PAGE);
        if (r != PAGE) {
            int e = errno;
            printf("read %d: %zd%s%s\n", i, r, r < 0 ? " " : "", r < 0 ? ename(e) : "");
            if (r > 0) bytes += r;
            break;
        }
        if (!p7_ok(buf, bytes, PAGE)) bad++;
        bytes += r;
    }
    count("ovl-seq1", seq1, sizeof seq1);
    printf("sequential reads: %lld bytes, %d pages differ\n", bytes, bad);
    observe_count("2,048 sequential reads of a file of the lower layer", seq0, seq1);

    uint64_t x = 1, h = 14695981039346656037ULL;
    for (int i = 0; i < 256; i++) {
        long long off = next_offset(&x, BIG_SIZE);
        ssize_t r = pread(fd, buf, PAGE, off);
        if (r != PAGE) {
            int e = errno;
            printf("pread at %lld: %zd%s%s\n", off, r, r < 0 ? " " : "", r < 0 ? ename(e) : "");
            break;
        }
        if (!p7_ok(buf, off, PAGE)) bad++;
        h = fnv(h, buf, PAGE);
    }
    count("ovl-pos1", pos1, sizeof pos1);
    printf("positioned reads: %d pages differ, hash %016llx\n", bad, (unsigned long long)h);
    observe_count("256 positioned reads of a file of the lower layer", seq1, pos1);

    printf("pread past the end: %zd\n", pread(fd, buf, PAGE, BIG_SIZE));
    long long r = pread(fd, buf, PAGE, -1);
    print_result("pread at -1", r, errno);

    long long se = lseek(fd, 0, SEEK_END);
    long long sc = lseek(fd, 0, SEEK_CUR);
    long long sd = lseek(fd, 4096, SEEK_DATA);
    long long sh = lseek(fd, 0, SEEK_HOLE);
    long long ss = lseek(fd, 100, SEEK_SET);
    printf("seek: end %lld, current %lld, data %lld, hole %lld, set %lld\n", se, sc, sd, sh, ss);
    r = lseek(fd, -1, SEEK_SET);
    print_result("seek to -1", r, errno);

    r = read(fd, buf, 10);
    printf("read after a seek to 100: %lld bytes, %s\n", r, r == 10 && p7_ok(buf, 100, 10) ? "the file's" : "WRONG");
    lseek(fd, 0, SEEK_END);
    printf("read at the end: %zd\n", read(fd, buf, PAGE));

    struct stat ps;
    int fs = fstat(fd, &st), fe = errno;
    int ps_rc = stat(at("big"), &ps);
    printf("fstat: %s, size %lld, regular %d, links %lld, the device and the inode of the path's stat: %s\n",
           fs == 0 ? "ok" : ename(fe), fs == 0 ? (long long)st.st_size : -1LL, fs == 0 && S_ISREG(st.st_mode) ? 1 : 0,
           fs == 0 ? (long long)st.st_nlink : -1LL,
           fs == 0 && ps_rc == 0 && st.st_dev == ps.st_dev && st.st_ino == ps.st_ino ? "yes" : "no");

    struct four four[4];
    pthread_t threads[4];
    int made[4];
    for (int k = 0; k < 4; k++) {
        four[k] = (struct four){ fd, k + 1, 0 };
        made[k] = pthread_create(&threads[k], NULL, four_reads, &four[k]) == 0;
    }
    long long differ = 0;
    for (int k = 0; k < 4; k++) {
        if (made[k]) pthread_join(threads[k], NULL);
        else four[k].bad = 2000;
        differ += four[k].bad;
    }
    printf("8,000 positioned reads of four threads on one descriptor: %lld differ\n", differ);
    close(fd);

    /* A copy-up under an open descriptor. */
    int first = open(at("grow"), O_RDONLY);
    warm(first);
    int writer = open(at("grow"), O_WRONLY | O_APPEND);
    memset(buf, 'g', PAGE);
    printf("append of 4096 bytes to a file of the lower layer: %zd\n", write(writer, buf, PAGE));
    printf("the first reader's fstat: size %lld\n", fstat(first, &st) == 0 ? (long long)st.st_size : -1LL);
    memset(buf, 0, 16384);
    r = read(first, buf, 16384);
    printf("the first reader's next read: %lld bytes, %d of them the appended\n", r, r > 0 ? count_of(buf, r, 'g') : 0);
    printf("the first reader's position: %lld\n", (long long)lseek(first, 0, SEEK_CUR));
    int second = open(at("grow"), O_RDONLY);
    warm(second);
    memset(buf, 0, 16384);
    r = pread(second, buf, 16384, 0);
    printf("a reader that opened after the append: %lld bytes, %d of them the appended\n", r,
           r > 0 ? count_of(buf, r, 'g') : 0);
    close(first), close(writer), close(second);

    /* A removed name under an open descriptor. */
    int gone = open(at("gone"), O_RDONLY);
    warm(gone);
    int ul = unlink(at("gone")), ul_e = errno;
    printf("unlink of the open file: %s\n", ul == 0 ? "ok" : ename(ul_e));
    fs = fstat(gone, &st);
    fe = errno;
    printf("its fstat: %s, size %lld\n", fs == 0 ? "ok" : ename(fe), fs == 0 ? (long long)st.st_size : -1LL);
    memset(buf, 0, 8192);
    r = read(gone, buf, 8192);
    printf("its next read: %lld bytes, %s\n", r, r > 0 && all_of(buf, r, 'a') ? "the file's" : "WRONG");
    printf("its end: %lld\n", (long long)lseek(gone, 0, SEEK_END));
    int again = open(at("gone"), O_RDONLY), again_e = errno;
    printf("an open of the name: %s\n", again >= 0 ? "a file" : ename(again_e));
    if (again >= 0) close(again);
    close(gone);

    /* A cut by path under an open descriptor. */
    int cut = open(at("cut"), O_RDONLY);
    warm(cut);
    int tr = truncate(at("cut"), 1024), tr_e = errno;
    printf("truncate to 1024 bytes: %s\n", tr == 0 ? "ok" : ename(tr_e));
    printf("the reader's fstat: size %lld\n", fstat(cut, &st) == 0 ? (long long)st.st_size : -1LL);
    printf("the reader's next read, at 4096: %zd\n", read(cut, buf, 8192));
    printf("the reader's read at 0: %zd\n", pread(cut, buf, 8192, 0));
    close(cut);

    /* A file of the upper layer alone. */
    int nw = open(at("new"), O_CREAT | O_WRONLY | O_TRUNC, 0644);
    for (int i = 0; i < 512; i++) {
        fill7(buf, (long long)i * PAGE, PAGE);
        ssize_t w = write(nw, buf, PAGE);
        if (w != PAGE) {
            if (w < 0) printf("write new: %s\n", ename(errno));
            else printf("write new: %zd\n", w);
            break;
        }
    }
    close(nw);
    int nr = open(at("new"), O_RDONLY);
    count("ovl-new0", new0, sizeof new0);
    bytes = 0;
    bad = 0;
    for (int i = 0; i < 512; i++) {
        ssize_t rr = read(nr, buf, PAGE);
        if (rr != PAGE) {
            int e = errno;
            printf("read new %d: %zd%s%s\n", i, rr, rr < 0 ? " " : "", rr < 0 ? ename(e) : "");
            if (rr > 0) bytes += rr;
            break;
        }
        if (!p7_ok(buf, bytes, PAGE)) bad++;
        bytes += rr;
    }
    count("ovl-new1", new1, sizeof new1);
    printf("sequential reads of a new file: %lld bytes, %d pages differ\n", bytes, bad);
    observe_count("512 sequential reads of a file of the upper layer", new0, new1);
    close(nr);

    /* The changing number. The first 4,096 bytes of grow are still `a`. */
    file_big = open(at("big"), O_RDONLY);
    file_grow = open(at("grow"), O_RDONLY);
    number = dup(file_big);
    int descs[3] = { file_big, file_grow, number };
    for (int k = 0; k < 3; k++)
        for (int i = 0; i < 8; i++) (void)!pread(descs[k], buf, PAGE, 0);
    pthread_t reader, swapper;
    int reader_made = pthread_create(&reader, NULL, number_reader, NULL) == 0;
    int swapper_made = pthread_create(&swapper, NULL, number_swapper, NULL) == 0;
    if (!swapper_made) atomic_store(&swap_done, 1);
    if (reader_made) pthread_join(reader, NULL);
    if (swapper_made) pthread_join(swapper, NULL);
    printf("reads of a number that changes its file: %s, %lld of neither file\n",
           for_big + for_grow + for_neither >= 20000 ? "20,000 or more" : "too few", for_neither);
    close(number), close(file_big), close(file_grow);
    return 0;
}
C

if ! gcc -w -O1 -pthread -o "$d/overlay-probe" "$d/overlay-probe.c" 2>"$d/gcc.err"; then
  echo "gcc: $(head -c 300 "$d/gcc.err")"
  exit 1
fi

"$d/overlay-probe" /srv/ovl || exit 1
exit 0
