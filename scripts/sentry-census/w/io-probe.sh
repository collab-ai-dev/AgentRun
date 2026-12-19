# census: compare=output
# File I/O as databases, builds and log writers rely on it, run once in a directory of the home (the
# root's ext4 in the guest) and once in /tmp (a tmpfs); each run starts with "== <file system type>"
# and the program builds every path absolutely from that directory. Every data path compares each
# byte it reads back with what it wrote: a 64 MiB file written, synced and read back through a fresh
# open, positioned and vectored calls with buffers of uneven sizes, processes writing stripes, a
# shared mapping synced with msync, direct I/O, the copy calls, splice and tee over the whole file,
# a single call of 32 MiB each way, threads sharing one descriptor. Then appends of processes that
# share one open file, holes and preallocation, sizes past 4 GiB, an atomic rename under readers,
# links, a walk of absolute paths to near PATH_MAX, extended attributes, record and whole-file locks
# between processes, a directory of 20,000 names, timestamps, inotify, Linux AIO, pipes and FIFOs. A
# line is a verdict or a count, never a time, an id or anything else that moves between two runs.
set -e
d=$(mktemp -d)
w=
trap 'rm -rf "$d" ${w:+"$w"}' EXIT
cat > "$d/io.c" <<'C'
#define _GNU_SOURCE
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <linux/aio_abi.h>
#include <poll.h>
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/eventfd.h>
#include <sys/file.h>
#include <sys/inotify.h>
#include <sys/mman.h>
#include <sys/sendfile.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/timerfd.h>
#include <sys/uio.h>
#include <sys/wait.h>
#include <sys/xattr.h>
#include <time.h>
#include <unistd.h>

#define MiB (1L << 20)
#define KiB64 (64L * 1024)
#define BIG (64 * MiB)
#define S(c) ((c) ? "same" : "DIFFERENT")
#define YN(c) ((c) ? "yes" : "no")
/* R: ok for 0, the decimal of a positive result, else the errno's name. */
static char rbuf[32][64];
static int rnext;
static const char *rv(long r, int e) {
    char *b = rbuf[rnext++ & 31];
    if (r == 0) return "ok";
    if (r > 0) snprintf(b, 64, "%ld", r);
    else snprintf(b, 64, "%s", strerrorname_np(e) ? strerrorname_np(e) : "E?");
    return b;
}
#define R(x) ({ long r_ = (long)(x); rv(r_ < 0 ? -1 : r_, errno); })
#define LK(t, s, l) ((struct flock){.l_type = (t), .l_whence = SEEK_SET, .l_start = (s), .l_len = (l)})

static const char *W;
static char pbuf[16][4200];
static int pnext;
/* The absolute path of a name in the run's directory. */
static const char *P(const char *name) {
    char *b = pbuf[pnext++ & 15];
    snprintf(b, sizeof pbuf[0], "%s/%s", W, name);
    return b;
}

static unsigned char *A, *B;
static struct stat st;
static unsigned char pat(uint64_t i, unsigned salt) {
    return (unsigned char)(((i + salt * 0x100000001b3ULL) * 0x9E3779B97F4A7C15ULL) >> 56);
}
static void fill(unsigned char *b, size_t n, uint64_t off, unsigned salt) {
    for (size_t i = 0; i < n; i++) b[i] = pat(off + i, salt);
}
static int check(const unsigned char *b, size_t n, uint64_t off, unsigned salt) {
    for (size_t i = 0; i < n; i++) if (b[i] != pat(off + i, salt)) return 0;
    return 1;
}
static ssize_t wall(int fd, const void *b, size_t n) {
    size_t d = 0;
    while (d < n) {
        ssize_t k = write(fd, (const char *)b + d, n - d);
        if (k < 0 && errno == EINTR) continue;
        if (k <= 0) return d ? (ssize_t)d : k;
        d += k;
    }
    return d;
}
static ssize_t rall(int fd, void *b, size_t n) {
    size_t d = 0;
    while (d < n) {
        ssize_t k = read(fd, (char *)b + d, n - d);
        if (k < 0 && errno == EINTR) continue;
        if (k <= 0) return d ? (ssize_t)d : k;
        d += k;
    }
    return d;
}
static ssize_t prall(int fd, void *b, size_t n, off_t off) {
    size_t d = 0;
    while (d < n) {
        ssize_t k = pread(fd, (char *)b + d, n - d, off + d);
        if (k < 0 && errno == EINTR) continue;
        if (k <= 0) return d ? (ssize_t)d : k;
        d += k;
    }
    return d;
}
static pid_t xfork(void) { fflush(stdout); return fork(); }
static int reap(pid_t p) { int s = 0; while (waitpid(p, &s, 0) < 0 && errno == EINTR) {} return s; }
static int waitall(int n) {
    int ok = 1, s;
    for (int i = 0; i < n; i++) if (wait(&s) < 0 || !WIFEXITED(s) || WEXITSTATUS(s)) ok = 0;
    return ok;
}
static int mkfile(const char *name) { return open(P(name), O_RDWR | O_CREAT | O_TRUNC, 0644); }
static long long size_of(int fd) { return fstat(fd, &st) == 0 ? (long long)st.st_size : -1; }
/* Whether the buffers of v, in order, hold the first len bytes of src. */
static int gather_eq(const struct iovec *v, int n, const unsigned char *src, size_t len) {
    size_t at = 0;
    for (int i = 0; i < n && at < len; i++) {
        size_t l = v[i].iov_len < len - at ? v[i].iov_len : len - at;
        if (memcmp(v[i].iov_base, src + at, l)) return 0;
        at += l;
    }
    return at == len;
}
/* Whether the whole file of fd holds the n bytes of want. */
static int file_is(int fd, const unsigned char *want, size_t n, unsigned char *scratch) {
    return prall(fd, scratch, n, 0) == (ssize_t)n && !memcmp(scratch, want, n);
}

static void data_paths(void) {
    /* 64 MiB from a linear congruential generator, written in 1 MiB calls, synced, read back. */
    uint64_t x = 20261113;
    for (long i = 0; i < BIG; i++) x = x * 6364136223846793005ULL + 1442695040888963407ULL, A[i] = (unsigned char)(x >> 56);
    int fd = mkfile("big"), ok = fd >= 0;
    for (long o = 0; ok && o < BIG; o += MiB) ok = write(fd, A + o, MiB) == MiB;
    ok = ok && fsync(fd) == 0;
    if (fd >= 0) close(fd);
    fd = open(P("big"), O_RDWR);
    for (long o = 0; ok && o < BIG; o += KiB64) ok = rall(fd, B + o, KiB64) == KiB64;
    printf("write and read back 64 MiB: %s\n", S(ok && !memcmp(A, B, BIG)));

    unsigned seed = 7;
    int wrong = 0;
    for (int i = 0; i < 2000; i++) {
        long o = rand_r(&seed) % (BIG - 4096);
        size_t len = 1 + rand_r(&seed) % 4096;
        wrong += pread(fd, B, len, o) != (ssize_t)len || memcmp(B, A + o, len);
    }
    printf("2000 scattered preads: %d wrong\n", wrong);
    struct iovec iov[8], one = {B + 100000, 1000};
    for (int i = 0; i < 8; i++) iov[i] = (struct iovec){B + i * 1013, 1000};
    memset(B, 0, 9000);
    int same = preadv(fd, iov, 8, 12345) == 8000 && gather_eq(iov, 8, A + 12345, 8000);
    printf("preadv of 8 buffers: %s\n", S(same));
    printf("preadv2 RWF_HIPRI: %s\n", R(preadv2(fd, iov, 8, 12345, RWF_HIPRI)));
    printf("preadv2 RWF_NOWAIT: %s\n", R(preadv2(fd, &one, 1, 12345, RWF_NOWAIT)));
    printf("preadv2 of an unknown flag: %s\n", R(preadv2(fd, &one, 1, 12345, 0x40000000)));

    /* 8 processes each write every eighth stripe of 64 KiB through pwritev. */
    fill(A, BIG, 0, 2);
    for (int k = 0; k < 8; k++)
        if (xfork() == 0) {
            for (long j = k; j < BIG / KiB64; j += 8) {
                struct iovec two[2] = {{A + j * KiB64, KiB64 / 2}, {A + j * KiB64 + KiB64 / 2, KiB64 / 2}};
                if (pwritev(fd, two, 2, j * KiB64) != KiB64) _exit(1);
            }
            _exit(0);
        }
    ok = waitall(8);
    printf("8 processes write interleaved stripes: %s\n", S(ok && file_is(fd, A, BIG, B)));

    unsigned char *m = mmap(NULL, BIG, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
    if (m == MAP_FAILED) {
        printf("shared mapping: %s\n", R(-1));
    } else {
        memset(m + 4096, 0xab, 4096);
        memset(A + 4096, 0xab, 4096);
        int s1 = msync(m, BIG, MS_SYNC) == 0 && file_is(fd, A, BIG, B);
        int s2 = pwrite(fd, "written", 7, 100) == 7 && !memcmp(m + 100, "written", 7);
        memcpy(A + 100, "written", 7);
        printf("shared mapping then read: %s; write then the mapping: %s\n", S(s1), S(s2));
        pid_t c = xfork();
        if (c == 0) memcpy(m + 200, "from the child", 14), _exit(0);
        reap(c);
        printf("a child's write through an inherited shared mapping: %s\n", memcmp(m + 200, "from the child", 14) ? "lost" : "seen");
        memcpy(A + 200, "from the child", 14);
        munmap(m, BIG);
    }

    int df = open(P("direct"), O_RDWR | O_CREAT | O_TRUNC | O_DIRECT, 0644);
    if (df < 0) {
        printf("O_DIRECT: %s\n", R(df));
    } else {
        unsigned char *a = NULL, *b = NULL;
        if (posix_memalign((void **)&a, 4096, MiB) || posix_memalign((void **)&b, 4096, MiB + 4096)) exit(2);
        fill(a, MiB, 0, 5);
        const char *wr = R(pwrite(df, a, MiB, 0)), *rd = R(pread(df, b, MiB, 0));
        int sm = check(b, MiB, 0, 5);
        printf("O_DIRECT: write %s, read %s, %s; an unaligned buffer: %s\n", wr, rd, S(sm), R(pread(df, b + 1, 512, 0)));
        close(df), free(a), free(b);
    }
    unlink(P("direct"));

    /* The copy calls over the whole file, each compared. */
    int cf = mkfile("copy");
    loff_t in = 0, out = 0;
    long total = 0;
    for (ssize_t k; total < BIG && (k = copy_file_range(fd, &in, cf, &out, BIG - total, 0)) > 0;) total += k;
    printf("copy_file_range: %ld bytes, %s\n", total, S(total == BIG && file_is(cf, A, BIG, B)));
    close(cf), unlink(P("copy"));
    int of = mkfile("sent");
    off_t so = 0;
    total = 0;
    for (ssize_t k; total < BIG && (k = sendfile(of, fd, &so, MiB)) > 0;) total += k;
    printf("sendfile file to file: %ld bytes, %s\n", total, S(total == BIG && file_is(of, A, BIG, B)));
    close(of), unlink(P("sent"));

    int p1[2], p2[2], sp = mkfile("spliced"), teed_ok = 1;
    if (pipe(p1) || pipe(p2)) exit(2);
    loff_t ioff = 0, ooff = 0;
    long spl = 0, teed = 0;
    unsigned char *tb = malloc(KiB64);
    while (spl < BIG) {
        ssize_t k = splice(fd, &ioff, p1[1], NULL, KiB64, SPLICE_F_MOVE), moved = 0, m2;
        if (k <= 0) break;
        ssize_t t = tee(p1[0], p2[1], k, 0);
        if (t > 0 && rall(p2[0], tb, t) == t) teed_ok &= !memcmp(tb, A + teed, t), teed += t;
        while (moved < k && (m2 = splice(p1[0], NULL, sp, &ooff, k - moved, SPLICE_F_MOVE)) > 0) moved += m2;
        spl += moved;
        if (moved < k) break;
    }
    printf("splice through a pipe, with tee: %ld bytes, teed %ld, %s\n", spl, teed,
           S(teed_ok && teed == spl && spl == BIG && file_is(sp, A, BIG, B)));
    const char *y1 = R(fdatasync(sp)), *y2 = R(sync_file_range(sp, 0, 0, SYNC_FILE_RANGE_WRITE)), *y3 = R(syncfs(sp));
    printf("fdatasync %s, sync_file_range %s, syncfs %s\n", y1, y2, y3);
    close(sp), close(p1[0]), close(p1[1]), close(p2[0]), close(p2[1]), close(fd), free(tb);
    unlink(P("spliced")), unlink(P("big"));
}

static void vectors(void) {
    unsigned seed = 11;
    struct iovec wv[64], rd[37], pw[16], pr[5];
    size_t wt = 0, rt = 0, pt = 0;
    unsigned char *X = A, *Y = A + 8 * MiB, *M = A + 16 * MiB, *q = B;
    for (int i = 0; i < 64; i++) {
        size_t l = i % 9 == 4 ? 0 : 1 + rand_r(&seed) % 8999;
        wv[i] = (struct iovec){X + wt, l}, wt += l;
    }
    fill(X, wt, 0, 4);
    int vf = mkfile("vec");
    ssize_t wn = writev(vf, wv, 64);
    for (int i = 0; i < 36; i++) {
        size_t l = 1 + rand_r(&seed) % 8999;
        if (l > wt - rt) l = wt - rt;
        rd[i] = (struct iovec){q, l}, q += l + 7, rt += l;
    }
    rd[36] = (struct iovec){q, wt - rt};
    memset(B, 0, 2 * MiB);
    lseek(vf, 0, SEEK_SET);
    ssize_t rn = readv(vf, rd, 37);
    printf("writev of 64 uneven buffers, readv through 37 others: %s\n",
           S(wn == (ssize_t)wt && rn == (ssize_t)wt && gather_eq(rd, 37, X, wt)));

    for (int i = 0; i < 16; i++) {
        size_t l = 1 + rand_r(&seed) % 8999;
        pw[i] = (struct iovec){Y + pt, l}, pt += l;
    }
    fill(Y, pt, 0, 5);
    ssize_t pwn = pwritev(vf, pw, 16, 4097);
    size_t part = pt / 5;
    q = B;
    for (int i = 0; i < 5; i++) pr[i] = (struct iovec){q, i < 4 ? part : pt - 4 * part}, q += pr[i].iov_len + 11;
    memset(B, 0, 2 * MiB);
    ssize_t prn = preadv(vf, pr, 5, 4097);
    printf("pwritev of 16 at an odd offset, preadv of 5: %s\n",
           S(pwn == (ssize_t)pt && prn == (ssize_t)pt && gather_eq(pr, 5, Y, pt)));

    size_t end = wt > 4097 + pt ? wt : 4097 + pt;
    memset(M, 0, end), memcpy(M, X, wt), memcpy(M + 4097, Y, pt);
    struct iovec e3[3] = {{B, 70}, {B + 1000, 70}, {B + 2000, 70}};
    memset(B, 0, 4096);
    lseek(vf, (off_t)end - 100, SEEK_SET);
    ssize_t en = readv(vf, e3, 3);
    const char *er = R(en);
    printf("readv past the end: %s bytes, the last 100 %s\n", er, S(en == 100 && gather_eq(e3, 3, M + end - 100, 100)));
    close(vf), unlink(P("vec"));

    int pp[2];
    if (pipe(pp)) exit(2);
    fcntl(pp[1], F_SETPIPE_SZ, 1048576);
    ssize_t pwt = writev(pp[1], wv, 64);
    close(pp[1]);
    size_t got = 0;
    unsigned char *pb = B + 4 * MiB;
    struct iovec seven[7];
    for (int i = 0; i < 7; i++) seven[i] = (struct iovec){B + i * 8192, (size_t)(i + 1) * 997};
    for (ssize_t n; got < wt && (n = readv(pp[0], seven, 7)) > 0;) {
        size_t left = (size_t)n;
        for (int i = 0; i < 7 && left; i++) {
            size_t l = seven[i].iov_len < left ? seven[i].iov_len : left;
            memcpy(pb + got, seven[i].iov_base, l), got += l, left -= l;
        }
    }
    close(pp[0]);
    printf("the same through a pipe: %s\n", S(pwt == (ssize_t)wt && got == wt && !memcmp(pb, X, wt)));

    struct iovec *iv = malloc(1025 * sizeof *iv);
    fill(A, 1025 * 3, 0, 6);
    for (int i = 0; i < 1025; i++) iv[i] = (struct iovec){A + i * 3, 3};
    int xf = mkfile("iovmax");
    ssize_t xn = writev(xf, iv, 1024);
    const char *xr = R(xn);
    int xs = xn == 3072 && prall(xf, B, 3072, 0) == 3072 && !memcmp(A, B, 3072);
    printf("writev of IOV_MAX buffers: %s, %s; one more: %s\n", xr, S(xs), R(writev(xf, iv, 1025)));
    close(xf), free(iv), unlink(P("iovmax"));

    size_t big = 32 * MiB;
    unsigned char *m1 = malloc(big + 8), *m2 = malloc(big + 8);
    if (!m1 || !m2) exit(2);
    unsigned char *b1 = m1 + 3, *b2 = m2 + 5;
    int bf = mkfile("one");
    fill(b1, big, 0, 9);
    ssize_t bw = write(bf, b1, big);
    lseek(bf, 0, SEEK_SET);
    ssize_t br = read(bf, b2, big);
    printf("one write and one read of 32 MiB, buffers off a page's edge: %s\n",
           S(bw == (ssize_t)big && br == (ssize_t)big && check(b2, big, 0, 9)));
    close(bf), unlink(P("one")), free(m1), free(m2);
}

#define TSIZE (16 * MiB)
static pthread_barrier_t bar;
static long twrong;
static int tfd;
static void *thr(void *p) {
    int k = (int)(intptr_t)p;
    unsigned char *b = malloc(KiB64);
    unsigned seed = 1000 + k;
    for (long j = k; j < TSIZE / KiB64; j += 8) {
        fill(b, KiB64, j * KiB64, 10);
        if (pwrite(tfd, b, KiB64, j * KiB64) != KiB64) __atomic_add_fetch(&twrong, 1, __ATOMIC_RELAXED);
    }
    pthread_barrier_wait(&bar);
    for (int i = 0; i < 500; i++) {
        size_t len = 1 + rand_r(&seed) % 65536;
        long off = rand_r(&seed) % (TSIZE - len + 1);
        if (pread(tfd, b, len, off) != (ssize_t)len || !check(b, len, off, 10)) __atomic_add_fetch(&twrong, 1, __ATOMIC_RELAXED);
    }
    free(b);
    return NULL;
}

static void sharing(void) {
    pthread_t th[8];
    tfd = mkfile("threads");
    pthread_barrier_init(&bar, NULL, 8);
    for (int k = 0; k < 8; k++)
        if (pthread_create(&th[k], NULL, thr, (void *)(intptr_t)k)) exit(2);
    for (int k = 0; k < 8; k++) pthread_join(th[k], NULL);
    printf("8 threads on one descriptor, their stripes then 4000 scattered reads: %ld wrong, the whole %s\n", twrong,
           S(prall(tfd, B, TSIZE, 0) == TSIZE && check(B, TSIZE, 0, 10)));
    close(tfd), unlink(P("threads"));

    /* 8 processes share the parent's one open file description of "log", opened O_APPEND. */
    int lf = open(P("log"), O_WRONLY | O_CREAT | O_APPEND | O_TRUNC, 0644);
    for (int k = 0; k < 8; k++)
        if (xfork() == 0) {
            char rec[65];
            for (int j = 0; j < 2000; j++) {
                int h = snprintf(rec, sizeof rec, "writer %d record %05d ", k, j);
                memset(rec + h, '.', 62 - h);
                rec[62] = '|', rec[63] = '\n';
                if (write(lf, rec, 64) != 64) _exit(1);
            }
            _exit(0);
        }
    waitall(8);
    close(lf);
    lf = open(P("log"), O_RDONLY);
    ssize_t ln = rall(lf, A, 8 * MiB);
    close(lf);
    int records = 0, torn = 0, order = 1, nexts[8] = {0};
    for (char *p = (char *)A, *e = p + (ln > 0 ? ln : 0), *nl; p < e; p = nl + 1) {
        if (!(nl = memchr(p, '\n', e - p))) nl = e - 1;
        int k = -1, j = -1, h = 0, good;
        records++;
        good = nl - p == 63 && p[62] == '|' && sscanf(p, "writer %d record %d %n", &k, &j, &h) == 2 && h > 0 && k >= 0 && k < 8;
        for (char *c = p + h; good && c < p + 62; c++) good = *c == '.';
        if (!good) torn++;
        else if (j != nexts[k]++) order = 0;
    }
    printf("O_APPEND of 8 processes: %d records, %d torn, each writer in order %s\n", records, torn, YN(order));
    int sf = open(P("log"), O_WRONLY);
    fcntl(sf, F_SETFL, O_APPEND);
    (void)!write(sf, "tail\n", 5);
    printf("F_SETFL O_APPEND then a write: size %lld\n", size_of(sf));
    close(sf), unlink(P("log"));
}

static void sizes(void) {
    int hf = mkfile("holes");
    off_t at = 5LL << 30;
    char t[8] = {0};
    (void)!pwrite(hf, "end", 3, at);
    fstat(hf, &st);
    printf("a write at 5 GiB: size %lld, under 1 MiB on disk %s\n", (long long)st.st_size, YN((long long)st.st_blocks * 512 < MiB));
    (void)!pread(hf, t, 3, at);
    long long se = lseek(hf, 0, SEEK_END), sd = lseek(hf, 0, SEEK_DATA), sh = lseek(hf, 0, SEEK_HOLE);
    printf("read back past 4 GiB: %s; SEEK_END %lld; SEEK_DATA from 0 %lld; SEEK_HOLE from 0 %lld\n", t, se, sd, sh);

    (void)!ftruncate(hf, 0);
    const char *f1 = R(fallocate(hf, 0, 0, 8 * MiB));
    printf("fallocate 8 MiB: %s, size %lld\n", f1, size_of(hf));
    const char *f2 = R(fallocate(hf, FALLOC_FL_KEEP_SIZE, 8 * MiB, MiB));
    printf("fallocate KEEP_SIZE past the end: %s, size %lld\n", f2, size_of(hf));
    memset(B, 1, KiB64);
    for (long i = 0; i < 128; i++) (void)!pwrite(hf, B, KiB64, i * KiB64);
    const char *f3 = R(fallocate(hf, FALLOC_FL_PUNCH_HOLE | FALLOC_FL_KEEP_SIZE, MiB, MiB));
    memset(B, 0xff, 4096);
    int zero = pread(hf, B, 4096, MiB + 4096) == 4096;
    for (long i = 0; zero && i < 4096; i++) zero = B[i] == 0;
    printf("punch a hole: %s, reads zero %s, SEEK_HOLE from 0 %lld\n", f3, YN(zero), (long long)lseek(hf, 0, SEEK_HOLE));
    const char *z = R(fallocate(hf, FALLOC_FL_ZERO_RANGE, 0, KiB64));
    const char *co = R(fallocate(hf, FALLOC_FL_COLLAPSE_RANGE, 0, MiB));
    long long s1 = size_of(hf);
    const char *ins = R(fallocate(hf, FALLOC_FL_INSERT_RANGE, 0, MiB));
    printf("zero range: %s; collapse range: %s, size %lld; insert range: %s, size %lld\n", z, co, s1, ins, size_of(hf));
    int fa = posix_fadvise(hf, 0, 0, POSIX_FADV_SEQUENTIAL);
    printf("posix_fadvise: %d; readahead: %s\n", fa, R(readahead(hf, 0, MiB)));
    const char *t1 = R(ftruncate(hf, 3));
    long long s3 = size_of(hf);
    const char *t2 = R(truncate(P("holes"), 10));
    printf("ftruncate to 3: %s, size %lld; truncate by path to 10: %s, size %lld\n", t1, s3, t2, size_of(hf));
    close(hf), unlink(P("holes"));
}

#define VL 8192
static void put_version(int i) {
    int f = open(P("target.tmp"), O_WRONLY | O_CREAT | O_TRUNC, 0644);
    memset(A, 'A' + i % 26, VL);
    wall(f, A, VL);
    close(f);
    rename(P("target.tmp"), P("target"));
}

static void names(void) {
    int *sh = mmap(NULL, 4096, PROT_READ | PROT_WRITE, MAP_SHARED | MAP_ANONYMOUS, -1, 0);
    if (sh == MAP_FAILED) exit(2);
    put_version(0);
    for (int k = 0; k < 4; k++)
        if (xfork() == 0) {
            unsigned char *b = malloc(VL * 2);
            int bad = 0, f, good;
            while (!__atomic_load_n(&sh[0], __ATOMIC_ACQUIRE)) {
                if ((f = open(P("target"), O_RDONLY)) < 0) { bad++; continue; }
                ssize_t n = rall(f, b, VL * 2);
                close(f);
                good = n == VL && b[0] >= 'A' && b[0] <= 'Z';
                for (int j = 1; good && j < VL; j++) good = b[j] == b[0];
                bad += !good;
            }
            sh[1 + k] = bad;
            _exit(0);
        }
    for (int i = 1; i <= 2000; i++) put_version(i);
    __atomic_store_n(&sh[0], 1, __ATOMIC_RELEASE);
    waitall(4);
    printf("2000 renames over a file under 4 readers: %d reads missed or torn\n", sh[1] + sh[2] + sh[3] + sh[4]);
    munmap(sh, 4096);
    close(mkfile("other"));
    printf("RENAME_NOREPLACE onto a file: %s\n", R(renameat2(AT_FDCWD, P("other"), AT_FDCWD, P("target"), RENAME_NOREPLACE)));
    const char *ex = R(renameat2(AT_FDCWD, P("other"), AT_FDCWD, P("target"), RENAME_EXCHANGE));
    printf("RENAME_EXCHANGE: %s, the other now holds %lld bytes\n", ex, stat(P("other"), &st) == 0 ? (long long)st.st_size : -1LL);
    mkdir(P("d1"), 0755), mkdir(P("d2"), 0755);
    printf("rename of a directory into itself: %s\n", R(rename(P("d1"), P("d1/sub"))));
    printf("rename of a file over a directory: %s\n", R(rename(P("other"), P("d2"))));

    int lf = mkfile("l1");
    char rd[16] = {0};
    (void)!write(lf, "data", 4);
    link(P("l1"), P("l2"));
    fstat(lf, &st);
    printf("link: nlink %lu\n", (unsigned long)st.st_nlink);
    unlink(P("l1")), unlink(P("l2"));
    fstat(lf, &st);
    (void)!pread(lf, rd, 4, 0);
    printf("an open file after both names went: nlink %lu, reads %s\n", (unsigned long)st.st_nlink, rd);
    close(lf);

    int tf = open(W, O_TMPFILE | O_RDWR, 0600);
    if (tf < 0) {
        printf("O_TMPFILE: %s\n", R(tf));
    } else {
        char pp[64];
        (void)!write(tf, "tmpfile", 7);
        snprintf(pp, sizeof pp, "/proc/self/fd/%d", tf);
        const char *lr = R(linkat(AT_FDCWD, pp, AT_FDCWD, P("linked"), AT_SYMLINK_FOLLOW));
        printf("O_TMPFILE then linkat through /proc: %s, size %lld\n", lr, stat(P("linked"), &st) == 0 ? (long long)st.st_size : -1LL);
        close(tf);
    }

    symlink("loop2", P("loop1")), symlink("loop1", P("loop2")), symlink("/etc/hostname", P("sl"));
    int lo = open(P("loop1"), O_RDONLY);
    printf("a loop of links: %s\n", R(lo));
    int nf = open(P("sl"), O_RDONLY | O_NOFOLLOW);
    printf("O_NOFOLLOW of a link: %s\n", R(nf));
    int op = open(P("sl"), O_PATH | O_NOFOLLOW);
    char ch;
    const char *kind = op >= 0 && fstat(op, &st) == 0 && S_ISLNK(st.st_mode) ? "a link" : "other";
    printf("O_PATH of a link: %s, read %s\n", kind, R(read(op, &ch, 1)));
    if (lo >= 0) close(lo);
    if (nf >= 0) close(nf);
    if (op >= 0) close(op);

    char nm[300];
    memset(nm, 'n', 255), nm[255] = 0;
    int a = open(P(nm), O_CREAT | O_WRONLY, 0644);
    printf("a name of 255 bytes: %s\n", a >= 0 ? "ok" : R(a));
    if (a >= 0) close(a);
    memset(nm, 'n', 256), nm[256] = 0;
    printf("a name of 256 bytes: %s\n", R(open(P(nm), O_CREAT | O_WRONLY, 0644)));
    /* Directories of 100-byte names, each made by its full absolute path, to near PATH_MAX. */
    char *path = malloc(8192), cmd[4300];
    int levels = 0;
    snprintf(path, 8192, "%s", P("deep"));
    mkdir(path, 0755);
    for (size_t len = strlen(path); len + 102 < 4095; len += 101) {
        path[len] = '/', memset(path + len + 1, 'd', 100), path[len + 101] = 0;
        if (mkdir(path, 0755) != 0) break;
        levels++;
    }
    size_t len = strlen(path);
    path[len] = '/', memset(path + len + 1, 'p', 200), path[len + 201] = 0;
    printf("directories to near PATH_MAX: %s; a path past it: %s\n", levels > 30 ? "over 30" : "30 or fewer",
           R(open(path, O_CREAT | O_WRONLY, 0644)));
    snprintf(cmd, sizeof cmd, "rm -rf '%s'", P("deep"));
    if (system(cmd)) {}
    free(path);

    int xf = mkfile("xa");
    char v[64] = {0}, lb[1024];
    const char *s1 = R(fsetxattr(xf, "user.alpha", "one", 3, 0));
    const char *s2 = R(fsetxattr(xf, "user.alpha", "one", 3, XATTR_CREATE));
    ssize_t gn = fgetxattr(xf, "user.alpha", v, sizeof v - 1);
    const char *s3 = R(gn);
    printf("user xattr: set %s, create again %s, get %s %s\n", s1, s2, s3, gn > 0 ? v : "-");
    setxattr(P("xa"), "user.beta", "two", 3, 0);
    const char *s4 = R(flistxattr(xf, lb, sizeof lb)), *s5 = R(fremovexattr(xf, "user.alpha"));
    const char *s6 = R(fgetxattr(xf, "user.alpha", v, sizeof v));
    printf("list %s bytes, remove %s, get after %s\n", s4, s5, s6);
    const char *s7 = R(fsetxattr(xf, "trusted.census", "v", 1, 0)), *s8 = R(fsetxattr(xf, "security.census", "v", 1, 0));
    printf("a trusted xattr as a user: %s; a security xattr as a user: %s\n", s7, s8);
    close(xf);
}

static void locks(void) {
    int lk = mkfile("locks"), sync[2];
    char ch;
    (void)!ftruncate(lk, 4096);
    if (pipe(sync)) exit(2);
    /* The child holds a flock and bytes 100 to 199, tells the parent, sleeps 1 s and ends. */
    pid_t c = xfork();
    if (c == 0) {
        int f = open(P("locks"), O_RDWR);
        struct flock fl = LK(F_WRLCK, 100, 100);
        flock(f, LOCK_EX), fcntl(f, F_SETLK, &fl), (void)!write(sync[1], "x", 1), sleep(1), _exit(0);
    }
    (void)!read(sync[0], &ch, 1);
    int pf = open(P("locks"), O_RDWR);
    const char *f1 = R(flock(pf, LOCK_EX | LOCK_NB));
    struct flock q = LK(F_WRLCK, 150, 10), b1 = LK(F_WRLCK, 300, 10), b2 = LK(F_WRLCK, 150, 10), b3 = b2;
    fcntl(lk, F_GETLK, &q);
    printf("flock held by a child: LOCK_NB %s\n", f1);
    printf("F_GETLK over its record: %s, the child's pid %s\n", q.l_type == F_WRLCK ? "F_WRLCK" : "free",
           YN(q.l_type != F_UNLCK && q.l_pid == c));
    printf("F_SETLK beside it: %s\n", R(fcntl(lk, F_SETLK, &b1)));
    printf("F_SETLK over it: %s\n", R(fcntl(lk, F_SETLK, &b2)));
    const char *g3 = R(fcntl(lk, F_SETLKW, &b3));
    reap(c); /* the wait comes before the flock: the child's flock goes at the file's last release */
    printf("F_SETLKW waits for the child's end: %s; flock after: %s\n", g3, R(flock(pf, LOCK_EX | LOCK_NB)));
    close(pf), close(lk), close(sync[0]), close(sync[1]);

    /* The parent holds bytes 0 to 9; a child holds from 1000 and waits for the parent's range; the
       parent then asks for the child's range. */
    int dl = mkfile("dead"), rdy[2];
    struct flock mine = LK(F_WRLCK, 0, 10), un = LK(F_UNLCK, 0, 0);
    (void)!ftruncate(dl, 2000);
    if (pipe(rdy)) exit(2);
    fcntl(dl, F_SETLK, &mine);
    if ((c = xfork()) == 0) {
        int f = open(P("dead"), O_RDWR);
        struct flock its = LK(F_WRLCK, 1000, 0), wants = LK(F_WRLCK, 0, 10);
        fcntl(f, F_SETLK, &its), (void)!write(rdy[1], "r", 1);
        _exit(fcntl(f, F_SETLKW, &wants) == 0 ? 0 : 1);
    }
    (void)!read(rdy[0], &ch, 1);
    usleep(200000);
    struct flock theirs = LK(F_WRLCK, 1000, 0);
    printf("a deadlock of two processes: %s\n", R(fcntl(dl, F_SETLKW, &theirs)));
    fcntl(dl, F_SETLK, &un);
    int s = reap(c);
    printf("the other process then took its lock: %s\n", YN(WIFEXITED(s) && !WEXITSTATUS(s)));
    close(dl), close(rdy[0]), close(rdy[1]);

    int o1 = mkfile("ofd"), o2 = open(P("ofd"), O_RDWR);
    struct flock z1 = LK(F_WRLCK, 0, 10), z2 = z1, z3 = z1;
    const char *u1 = R(fcntl(o1, F_OFD_SETLK, &z1)), *u2 = R(fcntl(o2, F_OFD_SETLK, &z2));
    close(o1);
    printf("OFD locks of one process: first %s, second %s, after the first closes %s\n", u1, u2, R(fcntl(o2, F_OFD_SETLK, &z3)));
    close(o2);

    int c1 = mkfile("rec");
    struct flock wl = LK(F_WRLCK, 0, 10);
    (void)!ftruncate(c1, 100), fcntl(c1, F_SETLK, &wl), close(open(P("rec"), O_RDONLY));
    if ((c = xfork()) == 0) {
        int f = open(P("rec"), O_RDWR);
        struct flock t = LK(F_WRLCK, 0, 10);
        fcntl(f, F_GETLK, &t);
        _exit(t.l_type == F_UNLCK ? 0 : 1);
    }
    s = reap(c);
    printf("a record lock after another descriptor of the file closed: %s\n", WIFEXITED(s) && !WEXITSTATUS(s) ? "released" : "kept");
    close(c1);

    int cn = mkfile("counter");
    char text[64] = {0};
    (void)!write(cn, "0\n", 2), close(cn);
    for (int k = 0; k < 8; k++)
        if (xfork() == 0) {
            for (int i = 0; i < 500; i++) {
                char b[32] = {0};
                int f = open(P("counter"), O_RDWR);
                if (f < 0) _exit(1);
                flock(f, LOCK_EX);
                (void)!pread(f, b, sizeof b - 1, 0);
                (void)!ftruncate(f, 0);
                (void)!pwrite(f, b, snprintf(b, sizeof b, "%d\n", atoi(b) + 1), 0);
                flock(f, LOCK_UN);
                close(f);
            }
            _exit(0);
        }
    waitall(8);
    cn = open(P("counter"), O_RDONLY);
    (void)!read(cn, text, sizeof text - 1), close(cn);
    printf("a counter of 8 processes under flock: %s", text);
}

static int dots(const char *n) { return !strcmp(n, ".") || !strcmp(n, ".."); }
static const char *kind_of(uint32_t m) {
    static const struct { uint32_t bit; const char *name; } k[] = {
        {IN_CREATE, "create"}, {IN_MODIFY, "modify"}, {IN_CLOSE_WRITE, "close_write"}, {IN_ATTRIB, "attrib"},
        {IN_MOVED_FROM, "moved_from"}, {IN_MOVED_TO, "moved_to"}, {IN_DELETE, "delete"},
        {IN_DELETE_SELF, "delete_self"}, {IN_IGNORED, "ignored"}};
    for (unsigned i = 0; i < sizeof k / sizeof k[0]; i++) if (m & k[i].bit) return k[i].name;
    return "other";
}

static void directories(void) {
    char nm[300], a[256] = "", b[256] = "";
    int listed = 0, seen = 0, l2 = 0, rm = 0;
    struct dirent *de;
    mkdir(P("many"), 0755);
    for (int i = 0; i < 20000; i++) {
        snprintf(nm, sizeof nm, "many/file-%05d", i);
        int f = open(P(nm), O_CREAT | O_WRONLY, 0644);
        if (f >= 0) close(f);
    }
    DIR *d = opendir(P("many"));
    if (!d) exit(2);
    while ((de = readdir(d))) listed += !dots(de->d_name);
    rewinddir(d);
    long mid = -1;
    while ((de = readdir(d))) if (++seen == 10000) { mid = telldir(d); break; }
    if ((de = readdir(d))) snprintf(a, sizeof a, "%s", de->d_name);
    for (int i = 0; i < 50; i++) readdir(d);
    seekdir(d, mid);
    if ((de = readdir(d))) snprintf(b, sizeof b, "%s", de->d_name);
    closedir(d);
    printf("a directory of 20000 names: %d listed, seekdir back to the middle: %s\n", listed, a[0] && !strcmp(a, b) ? "same name" : "other");
    d = opendir(P("many"));
    if (!d) exit(2);
    while ((de = readdir(d)))
        if (!dots(de->d_name)) {
            snprintf(nm, sizeof nm, "many/%s", de->d_name);
            l2++, rm += unlink(P(nm)) == 0;
        }
    closedir(d);
    printf("unlink while listing: %d listed, %d removed; rmdir %s\n", l2, rm, R(rmdir(P("many"))));

    int tf = mkfile("times");
    struct timespec ts[2] = {{1000000000, 123456789}, {1500000000, 987654321}}, t2[2] = {{0, UTIME_OMIT}, {0, UTIME_NOW}};
    if (futimens(tf, ts) != 0) printf("futimens: %s\n", R(-1));
    else fstat(tf, &st), printf("futimens: atime %lld.%09ld mtime %lld.%09ld\n", (long long)st.st_atim.tv_sec, st.st_atim.tv_nsec,
                                (long long)st.st_mtim.tv_sec, st.st_mtim.tv_nsec);
    utimensat(AT_FDCWD, P("times"), t2, 0), fstat(tf, &st);
    int kept = st.st_atim.tv_sec == 1000000000 && st.st_atim.tv_nsec == 123456789;
    int moved = st.st_mtim.tv_sec != 1500000000 || st.st_mtim.tv_nsec != 987654321;
    printf("UTIME_OMIT keeps atime: %s; UTIME_NOW moves mtime: %s\n", YN(kept), YN(moved));
    close(tf);
    struct statx sx;
    if (statx(AT_FDCWD, P("times"), 0, STATX_ALL, &sx) != 0) printf("statx: %s\n", R(-1));
    else printf("statx: type and mode %s, size %s, birth time %s\n", YN((sx.stx_mask & (STATX_TYPE | STATX_MODE)) == (STATX_TYPE | STATX_MODE)),
                YN(sx.stx_mask & STATX_SIZE), sx.stx_mask & STATX_BTIME ? "given" : "not given");
    mode_t old = umask(027);
    int uf = open(P("um"), O_CREAT | O_WRONLY, 0777);
    umask(old), fstat(uf, &st), close(uf);
    printf("umask 027 on 0777: %o\n", (unsigned)(st.st_mode & 07777));

    mkdir(P("watched"), 0755);
    int in = inotify_init1(IN_NONBLOCK | IN_CLOEXEC);
    if (in < 0 || inotify_add_watch(in, P("watched"), IN_CREATE | IN_MODIFY | IN_CLOSE_WRITE | IN_ATTRIB | IN_MOVED_FROM |
                                                           IN_MOVED_TO | IN_DELETE | IN_DELETE_SELF) < 0) {
        printf("inotify: %s\n", R(-1));
        return;
    }
    int f = open(P("watched/a"), O_WRONLY | O_CREAT | O_EXCL, 0644);
    (void)!write(f, "x", 1), close(f), chmod(P("watched/a"), 0600), rename(P("watched/a"), P("watched/b"));
    unlink(P("watched/b")), rmdir(P("watched"));
    struct pollfd pfd = {in, POLLIN, 0};
    poll(&pfd, 1, 1000);
    usleep(20000);
    char buf[8192] __attribute__((aligned(8))), out[1024] = "";
    uint32_t cf = 0, ct = 0;
    ssize_t n = read(in, buf, sizeof buf);
    for (char *p = buf; n > 0 && p < buf + n;) {
        struct inotify_event *ev = (struct inotify_event *)p;
        size_t o = strlen(out);
        snprintf(out + o, sizeof out - o, " %s%s%s", kind_of(ev->mask), ev->len && ev->name[0] ? ":" : "", ev->len ? ev->name : "");
        if (ev->mask & IN_MOVED_FROM) cf = ev->cookie;
        if (ev->mask & IN_MOVED_TO) ct = ev->cookie;
        p += sizeof *ev + ev->len;
    }
    printf("inotify:%s; the move's two events share a cookie: %s\n", out, YN(cf && cf == ct));
    close(in);
}

static void aio_pipes(void) {
    aio_context_t ctx = 0;
    long sr = syscall(SYS_io_setup, 32, &ctx);
    if (sr < 0) {
        printf("io_setup: %s\n", R(sr));
    } else {
        int af = mkfile("aio"), ef = eventfd(0, 0);
        struct iocb cb[16], *cbs[16];
        struct io_event ev[16];
        for (int i = 0; i < 16; i++) memset(A + i * 4096, 'a' + i, 4096);
        for (int i = 0; i < 16; i++)
            cb[i] = (struct iocb){.aio_lio_opcode = IOCB_CMD_PWRITE, .aio_fildes = af, .aio_buf = (uint64_t)(uintptr_t)(A + i * 4096),
                                  .aio_nbytes = 4096, .aio_offset = i * 4096},
            cbs[i] = &cb[i];
        long sub = syscall(SYS_io_submit, ctx, 16, cbs), got = 0, written = 0, k;
        while (sub > 0 && got < sub && (k = syscall(SYS_io_getevents, ctx, sub - got, sub - got, ev, NULL)) > 0)
            for (long j = 0; j < k; j++, got++) written += ev[j].res == 4096;
        memset(B, 0, 16 * 4096);
        for (int i = 0; i < 16; i++)
            cb[i] = (struct iocb){.aio_lio_opcode = IOCB_CMD_PREAD, .aio_fildes = af, .aio_buf = (uint64_t)(uintptr_t)(B + i * 4096),
                                  .aio_nbytes = 4096, .aio_offset = i * 4096, .aio_flags = IOCB_FLAG_RESFD, .aio_resfd = ef},
            cbs[i] = &cb[i];
        long rsub = syscall(SYS_io_submit, ctx, 16, cbs);
        unsigned long long cnt = 0, v;
        while (rsub > 0 && cnt < (unsigned long long)rsub && read(ef, &v, 8) == 8) cnt += v; /* blocks until each is counted */
        got = 0;
        int rok = rsub == 16;
        while (rsub > 0 && got < rsub && (k = syscall(SYS_io_getevents, ctx, rsub - got, rsub - got, ev, NULL)) > 0)
            for (long j = 0; j < k; j++, got++) rok &= ev[j].res == 4096;
        printf("Linux AIO: submitted %ld, written %ld, the eventfd counted %llu, read back %s\n", sub, written, cnt,
               S(rok && !memcmp(A, B, 16 * 4096)));
        syscall(SYS_io_destroy, ctx), close(af), close(ef), unlink(P("aio"));
    }

    int pp[2], q[2], dp[2], msgs = 0, torn = 0;
    if (pipe2(pp, O_NONBLOCK)) exit(2);
    int sz0 = fcntl(pp[0], F_GETPIPE_SZ), sz1 = fcntl(pp[1], F_SETPIPE_SZ, 1048576);
    long filled = 0;
    ssize_t k;
    while ((k = write(pp[1], A, KiB64)) > 0) filled += k;
    printf("pipe: size %d, set 1 MiB %d, filled %ld then %s\n", sz0, sz1, filled, R(k));
    close(pp[0]), close(pp[1]);
    if (pipe(q)) exit(2);
    for (int w = 0; w < 8; w++)
        if (xfork() == 0) {
            char m[4096];
            close(q[0]), memset(m, 'A' + w, sizeof m);
            for (int i = 0; i < 200; i++) wall(q[1], m, sizeof m);
            _exit(0);
        }
    close(q[1]);
    for (char m[4096]; rall(q[0], m, sizeof m) == sizeof m; msgs++)
        for (int j = 1; j < 4096; j++) if (m[j] != m[0]) { torn++; break; }
    close(q[0]), waitall(8);
    printf("8 writers of 4096-byte messages to one pipe: %d messages, %d torn\n", msgs, torn);

    long pr = pipe2(dp, O_DIRECT);
    if (pr == 0) (void)!write(dp[1], "abc", 3), (void)!write(dp[1], "defgh", 5), pr = read(dp[0], B, 4096), close(dp[0]), close(dp[1]);
    printf("a packet pipe keeps the first message alone: %s bytes\n", R(pr));
    mkfifo(P("fifo"), 0600);
    printf("FIFO: a writer with no reader, O_NONBLOCK: %s\n", R(open(P("fifo"), O_WRONLY | O_NONBLOCK)));
    int rf = open(P("fifo"), O_RDONLY | O_NONBLOCK), wf = open(P("fifo"), O_WRONLY | O_NONBLOCK);
    char got[64] = {0};
    if (wf >= 0) (void)!write(wf, "fifo", 4), close(wf);
    struct pollfd pf = {rf, POLLIN, 0};
    poll(&pf, 1, 100);
    if (read(rf, got, sizeof got - 1) < 0) got[0] = 0;
    printf("FIFO: the reader got %s, then POLLHUP %s\n", got, YN(pf.revents & POLLHUP));
    close(rf);
    int es = eventfd(3, EFD_SEMAPHORE | EFD_NONBLOCK), reads = 0;
    uint64_t v, ex = 0;
    while (read(es, &v, 8) == 8) reads++;
    printf("eventfd semaphore of 3: %d reads\n", reads);
    close(es);
    int tfd2 = timerfd_create(CLOCK_MONOTONIC, 0);
    struct itimerspec its = {{0, 10000000}, {0, 10000000}};
    struct timespec sl = {0, 55000000};
    timerfd_settime(tfd2, 0, &its, NULL);
    while (nanosleep(&sl, &sl) < 0 && errno == EINTR) {}
    (void)!read(tfd2, &ex, 8), close(tfd2);
    printf("timerfd of 10 ms after 55 ms: at least 4 expirations %s\n", YN(ex >= 4));
    int full = open("/dev/full", O_WRONLY);
    printf("/dev/full: %s\n", R(write(full, "x", 1)));
}

int main(int argc, char **argv) {
    if (argc != 2) {
        fprintf(stderr, "usage: %s DIR\n", argv[0]);
        return 2;
    }
    W = argv[1];
    setvbuf(stdout, NULL, _IOLBF, 0);
    A = malloc(BIG), B = malloc(BIG);
    if (!A || !B) return 2;
    data_paths(), vectors(), sharing(), sizes(), names(), locks(), directories(), aio_pipes();
    fflush(stdout);
    return 0;
}
C
gcc -w -O2 -pthread -o "$d/io" "$d/io.c"
for base in "$HOME" /tmp; do
  w=$(mktemp -d "$base/io-probe.XXXXXX")
  echo "== $(stat -f -c %T "$w")"
  "$d/io" "$w"
  rm -rf "$w"
  w=
done
