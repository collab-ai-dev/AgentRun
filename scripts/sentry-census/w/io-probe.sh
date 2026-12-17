# census: compare=output
# File I/O as databases, builds and log writers rely on it, run once in a directory of the home (the
# root's ext4 in the guest) and once in /tmp (a tmpfs); each run starts with "== <file system type>".
# Every data path compares each byte it reads back with what it wrote: plain, positioned and vectored
# calls with buffers of uneven sizes, a shared mapping, direct I/O, the copy calls, splice and tee, a
# single call of 32 MiB each way, threads and processes sharing one file. Then appends, holes and
# preallocation, sizes past 4 GiB, an atomic rename under readers, links, extended attributes, record
# and whole-file locks between processes, a directory of 20,000 names, name and path limits,
# timestamps, inotify, Linux AIO, pipes and FIFOs. A line is a verdict or a count, never a time, an id
# or anything else that moves between two runs.
umask 022
d=$(mktemp -d) || exit 2
dirs=("$d")
trap 'rm -rf "${dirs[@]}"' EXIT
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
static uint64_t next(uint64_t *s) { *s ^= *s << 13; *s ^= *s >> 7; *s ^= *s << 17; return *s; }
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
static pid_t xfork(void) { fflush(stdout); return fork(); }
static int reap(pid_t p) { int s = 0; while (waitpid(p, &s, 0) < 0 && errno == EINTR) {} return s; }
static int waitall(int n) {
    int ok = 1, s;
    for (int i = 0; i < n; i++) if (wait(&s) < 0 || !WIFEXITED(s) || WEXITSTATUS(s)) ok = 0;
    return ok;
}
static int mkfile(const char *name) { return open(name, O_RDWR | O_CREAT | O_TRUNC, 0644); }
static long long size_of(int fd) { return fstat(fd, &st) == 0 ? (long long)st.st_size : -1; }
static int gather_eq(const struct iovec *v, int n, const unsigned char *src, size_t len) {
    size_t at = 0;
    for (int i = 0; i < n && at < len; i++) {
        size_t l = v[i].iov_len < len - at ? v[i].iov_len : len - at;
        if (memcmp(v[i].iov_base, src + at, l)) return 0;
        at += l;
    }
    return at == len;
}

static void data_paths(void) {
    size_t n = 64 * MiB, tot = 0, lens[8] = {1, 7, 100, 4095, 4097, 33, 65536, 3};
    int fd = mkfile("big"), ok = 1, wrong = 0;
    uint64_t s = 88172645463325252ULL, off = 12345;
    fill(A, n, 0, 1);
    for (size_t o = 0; o < n; o += MiB) ok &= pwrite(fd, A + o, MiB, o) == MiB;
    for (size_t o = 0; o < n; o += MiB) ok &= pread(fd, B + o, MiB, o) == MiB;
    printf("write and read back 64 MiB: %s\n", S(ok && !memcmp(A, B, n)));
    for (int i = 0; i < 2000; i++) {
        uint64_t o = next(&s) % (n - 8192);
        size_t len = 1 + next(&s) % 8192;
        wrong += pread(fd, B, len, o) != (ssize_t)len || !check(B, len, o, 1);
    }
    printf("2000 scattered preads: %d wrong\n", wrong);
    struct iovec iov[8], one = {B, 1000};
    unsigned char *q = B;
    for (int i = 0; i < 8; i++) iov[i] = (struct iovec){q, lens[i]}, q += lens[i] + 13, tot += lens[i];
    int same = preadv(fd, iov, 8, off) == (ssize_t)tot;
    for (int i = 0; i < 8; off += lens[i++]) same &= check(iov[i].iov_base, lens[i], off, 1);
    printf("preadv of 8 buffers: %s\n", S(same));
    printf("preadv2 RWF_HIPRI: %s\n", R(preadv2(fd, &one, 1, 0, RWF_HIPRI)));
    printf("preadv2 RWF_NOWAIT: %s\n", R(preadv2(fd, &one, 1, 0, RWF_NOWAIT)));
    printf("preadv2 of an unknown flag: %s\n", R(preadv2(fd, &one, 1, 0, 0x10000000)));

    /* 8 processes write their own stripes of 4113 bytes, interleaved. */
    int sf = mkfile("stripes");
    const size_t SL = 4113, NS = 512;
    for (int k = 0; k < 8; k++)
        if (xfork() == 0) {
            unsigned char *b = malloc(SL);
            for (size_t j = k; j < NS; j += 8) {
                fill(b, SL, j * SL, 2);
                if (pwrite(sf, b, SL, j * SL) != (ssize_t)SL) _exit(1);
            }
            _exit(0);
        }
    ok = waitall(8);
    printf("8 processes write interleaved stripes: %s\n",
           S(ok && pread(sf, B, SL * NS, 0) == (ssize_t)(SL * NS) && check(B, SL * NS, 0, 2)));
    close(sf);

    int mf = mkfile("mapped");
    ftruncate(mf, MiB);
    unsigned char *m = mmap(NULL, MiB, PROT_READ | PROT_WRITE, MAP_SHARED, mf, 0);
    if (m == MAP_FAILED) {
        printf("shared mapping: %s\n", R(-1));
    } else {
        fill(m, MiB, 0, 3);
        int s1 = pread(mf, B, MiB, 0) == MiB && check(B, MiB, 0, 3);
        fill(B, MiB, 0, 4);
        int s2 = pwrite(mf, B, MiB, 0) == MiB && check(m, MiB, 0, 4);
        printf("shared mapping then read: %s; write then the mapping: %s\n", S(s1), S(s2));
        pid_t c = xfork();
        if (c == 0) memcpy(m + 100, "child", 5), _exit(0);
        reap(c);
        printf("a child's write through an inherited shared mapping: %s\n", memcmp(m + 100, "child", 5) ? "lost" : "seen");
        munmap(m, MiB);
    }
    close(mf);

    int df = open("direct", O_RDWR | O_CREAT | O_TRUNC | O_DIRECT, 0644);
    if (df < 0) {
        printf("O_DIRECT: %s\n", R(df));
    } else {
        unsigned char *a = NULL, *b = NULL;
        posix_memalign((void **)&a, 4096, 65536 + 4096);
        posix_memalign((void **)&b, 4096, 65536);
        fill(a, 65536 + 4096, 0, 5);
        const char *wr = R(pwrite(df, a, 65536, 0)), *rd = R(pread(df, b, 65536, 0));
        int sm = check(b, 65536, 0, 5);
        printf("O_DIRECT: write %s, read %s, %s; an unaligned buffer: %s\n", wr, rd, S(sm), R(pwrite(df, a + 1, 4096, 0)));
        close(df);
    }

    int cf = mkfile("copy"), of = mkfile("sent");
    loff_t in = 1000, out = 0;
    long total = 0, want = 5 * MiB + 123;
    for (ssize_t k; total < want && (k = copy_file_range(fd, &in, cf, &out, want - total, 0)) > 0;) total += k;
    printf("copy_file_range: %ld bytes, %s\n", total, S(pread(cf, B, want, 0) == want && check(B, want, 1000, 1)));
    off_t so = 77;
    total = 0, want = 3 * MiB + 77;
    for (ssize_t k; total < want && (k = sendfile(of, fd, &so, want - total)) > 0;) total += k;
    printf("sendfile file to file: %ld bytes, %s\n", total, S(pread(of, B, want, 0) == want && check(B, want, 77, 1)));
    close(cf), close(of);

    int p1[2], p2[2], sp = mkfile("spliced");
    pipe(p1), pipe(p2);
    loff_t ioff = 0, ooff = 0;
    long spl = 0, teed = 0;
    while (spl < MiB) {
        ssize_t k = splice(fd, &ioff, p1[1], NULL, 32768, 0), moved = 0, m2;
        if (k <= 0) break;
        ssize_t t = tee(p1[0], p2[1], k, 0);
        if (t > 0 && rall(p2[0], B + teed, t) == t) teed += t;
        while (moved < k && (m2 = splice(p1[0], NULL, sp, &ooff, k - moved, 0)) > 0) moved += m2;
        spl += moved;
        if (moved < k) break;
    }
    unsigned char *C2 = B + 2 * MiB;
    printf("splice through a pipe, with tee: %ld bytes, teed %ld, %s\n", spl, teed,
           S(teed == spl && check(B, teed, 0, 1) && pread(sp, C2, spl, 0) == spl && check(C2, spl, 0, 1)));
    const char *y1 = R(fdatasync(sp)), *y2 = R(sync_file_range(sp, 0, 0, SYNC_FILE_RANGE_WRITE)), *y3 = R(syncfs(sp));
    printf("fdatasync %s, sync_file_range %s, syncfs %s\n", y1, y2, y3);
    close(sp), close(p1[0]), close(p1[1]), close(p2[0]), close(p2[1]), close(fd);
    unlink("big"), unlink("copy"), unlink("sent"), unlink("spliced");
}

static void vectors(void) {
    int vf = mkfile("vec");
    struct iovec wv[64], rv_[37], pw[16], pr[5];
    size_t wt = 0, rt = 0, pt = 0, prt = 0;
    unsigned char *q = B;
    fill(A, 4 * MiB, 0, 6);
    for (int i = 0; i < 64; i++) wv[i] = (struct iovec){A + wt, 1 + (i * 7919u) % 5000}, wt += wv[i].iov_len;
    ssize_t wn = writev(vf, wv, 64);
    for (int i = 0; i < 36; i++) rv_[i] = (struct iovec){q, 1 + (i * 104729u) % 3000}, q += rv_[i].iov_len + 5, rt += rv_[i].iov_len;
    rv_[36] = (struct iovec){q, wt - rt};
    lseek(vf, 0, SEEK_SET);
    ssize_t rn = readv(vf, rv_, 37);
    printf("writev of 64 uneven buffers, readv through 37 others: %s\n",
           S(wn == (ssize_t)wt && rn == (ssize_t)wt && gather_eq(rv_, 37, A, wt)));
    for (int i = 0; i < 16; i++) pw[i] = (struct iovec){A + 300000 + pt, 3 + (i * 31337u) % 9000}, pt += pw[i].iov_len;
    ssize_t pwn = pwritev(vf, pw, 16, 1000003);
    q = B;
    for (int i = 0; i < 5; i++) pr[i] = (struct iovec){q, i < 4 ? pt / 7 + i * 101 : pt - prt}, q += pr[i].iov_len + 11, prt += pr[i].iov_len;
    ssize_t prn = preadv(vf, pr, 5, 1000003);
    printf("pwritev of 16 at an odd offset, preadv of 5: %s\n",
           S(pwn == (ssize_t)pt && prn == (ssize_t)pt && gather_eq(pr, 5, A + 300000, pt)));
    close(vf);

    int ef = mkfile("short"), pp[2];
    struct iovec e3[3] = {{B, 4000}, {B + 5000, 4000}, {B + 10000, 7000}};
    fill(A, 10000, 0, 7);
    wall(ef, A, 10000);
    lseek(ef, 0, SEEK_SET);
    memset(B, 0, 20000);
    ssize_t en = readv(ef, e3, 3);
    const char *er = R(en);
    printf("readv past the end: %s bytes, the last 100 %s\n", er, S(en == 10000 && !memcmp(B + 11900, A + 9900, 100)));
    pipe(pp);
    wall(pp[1], A, 10000);
    close(pp[1]);
    memset(B, 0, 20000);
    ssize_t pn = readv(pp[0], e3, 3);
    printf("the same through a pipe: %s\n", S(pn == 10000 && gather_eq(e3, 3, A, 10000)));
    close(pp[0]), close(ef);

    struct iovec *iv = malloc(1025 * sizeof *iv);
    size_t it = 0;
    fill(A, 16384, 0, 8);
    for (int i = 0; i < 1025; i++) iv[i] = (struct iovec){A + (i < 1024 ? it : 0), 1 + i % 13}, it += i < 1024 ? iv[i].iov_len : 0;
    int xf = mkfile("iovmax");
    ssize_t xn = writev(xf, iv, 1024);
    const char *xr = R(xn);
    int xs = xn == (ssize_t)it && pread(xf, B, it, 0) == (ssize_t)it && !memcmp(A, B, it);
    printf("writev of IOV_MAX buffers: %s, %s; one more: %s\n", xr, S(xs), R(writev(xf, iv, 1025)));
    close(xf), free(iv);

    size_t big = 32 * MiB;
    unsigned char *m1 = mmap(NULL, big + 8192, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    unsigned char *m2 = mmap(NULL, big + 8192, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    unsigned char *b1 = m1 + 4096 - 100, *b2 = m2 + 4096 - 37;
    int bf = mkfile("one");
    fill(b1, big, 0, 9);
    ssize_t bw = write(bf, b1, big);
    lseek(bf, 0, SEEK_SET);
    ssize_t br = read(bf, b2, big);
    printf("one write and one read of 32 MiB, buffers off a page's edge: %s\n",
           S(bw == (ssize_t)big && br == (ssize_t)big && check(b2, big, 0, 9)));
    close(bf), unlink("one"), munmap(m1, big + 8192), munmap(m2, big + 8192);
}

#define TSL 8197
#define TNS 1024
static pthread_barrier_t bar;
static long twrong;
static int tfd;
static void *thr(void *p) {
    int k = (int)(intptr_t)p;
    unsigned char *b = malloc(TSL), *r = malloc(4096);
    for (int j = k; j < TNS; j += 8) {
        fill(b, TSL, (uint64_t)j * TSL, 10);
        if (pwrite(tfd, b, TSL, (off_t)j * TSL) != TSL) __atomic_add_fetch(&twrong, 1, __ATOMIC_RELAXED);
    }
    pthread_barrier_wait(&bar);
    uint64_t s = 1234567 + k * 7919ULL;
    for (int i = 0; i < 500; i++) {
        uint64_t off = next(&s) % ((uint64_t)TNS * TSL - 4096);
        size_t len = 1 + (s >> 40) % 4096;
        if (pread(tfd, r, len, off) != (ssize_t)len || !check(r, len, off, 10)) __atomic_add_fetch(&twrong, 1, __ATOMIC_RELAXED);
    }
    free(r), free(b);
    return NULL;
}

static void sharing(void) {
    pthread_t th[8];
    size_t sz = (size_t)TNS * TSL;
    tfd = mkfile("threads");
    pthread_barrier_init(&bar, NULL, 8);
    for (int k = 0; k < 8; k++) pthread_create(&th[k], NULL, thr, (void *)(intptr_t)k);
    for (int k = 0; k < 8; k++) pthread_join(th[k], NULL);
    printf("8 threads on one descriptor, their stripes then 4000 scattered reads: %ld wrong, the whole %s\n", twrong,
           S(pread(tfd, B, sz, 0) == (ssize_t)sz && check(B, sz, 0, 10)));
    close(tfd);

    /* Records of "<writer> <seq> <length> " and the writer's letter up to the newline. */
    for (int k = 0; k < 8; k++)
        if (xfork() == 0) {
            int af = open("log", O_WRONLY | O_APPEND | O_CREAT, 0644);
            char rec[256];
            for (int seq = 0; seq < 500; seq++) {
                int len = 20 + (k * 131 + seq * 17) % 180, h = snprintf(rec, sizeof rec, "%d %05d %03d ", k, seq, len);
                memset(rec + h, 'a' + k, len - h - 1);
                rec[len - 1] = '\n';
                if (write(af, rec, len) != len) _exit(1);
            }
            _exit(0);
        }
    waitall(8);
    int lf = open("log", O_RDONLY), records = 0, torn = 0, order = 1, nexts[8] = {0};
    ssize_t ln = rall(lf, A, 8 * MiB);
    close(lf);
    for (char *p = (char *)A, *end = p + (ln > 0 ? ln : 0), *nl; p < end; p = nl + 1) {
        if (!(nl = memchr(p, '\n', end - p))) nl = end;
        int k, seq, len, h = 0, good;
        records++;
        good = sscanf(p, "%d %d %d %n", &k, &seq, &len, &h) == 3 && h == 12 && k >= 0 && k < 8 && nl - p + 1 == len;
        for (char *c = p + 12; good && c < nl; c++) good = *c == 'a' + k;
        if (!good) torn++;
        else if (seq != nexts[k]++) order = 0;
    }
    printf("O_APPEND of 8 processes: %d records, %d torn, each writer in order %s\n", records, torn, YN(order));
    int sf = mkfile("setfl");
    write(sf, "0123456789", 10);
    lseek(sf, 0, SEEK_SET);
    fcntl(sf, F_SETFL, O_APPEND);
    write(sf, "abcde", 5);
    printf("F_SETFL O_APPEND then a write: size %lld\n", size_of(sf));
    close(sf), unlink("log");
}

static void sizes(void) {
    int gf = mkfile("sparse");
    off_t at = 5LL << 30;
    char t[8] = {0};
    pwrite(gf, "five", 4, at);
    fstat(gf, &st);
    printf("a write at 5 GiB: size %lld, under 1 MiB on disk %s\n", (long long)st.st_size, YN((long long)st.st_blocks * 512 < MiB));
    pread(gf, t, 4, at);
    long long se = lseek(gf, 0, SEEK_END), sd = lseek(gf, 0, SEEK_DATA), sh = lseek(gf, 0, SEEK_HOLE);
    printf("read back past 4 GiB: %s; SEEK_END %lld; SEEK_DATA from 0 %lld; SEEK_HOLE from 0 %lld\n", t, se, sd, sh);
    close(gf), unlink("sparse");

    int ff = mkfile("falloc");
    const char *f1 = R(fallocate(ff, 0, 0, 8 * MiB));
    printf("fallocate 8 MiB: %s, size %lld\n", f1, size_of(ff));
    fill(A, 8 * MiB, 0, 12);
    pwrite(ff, A, 8 * MiB, 0);
    const char *f2 = R(fallocate(ff, FALLOC_FL_KEEP_SIZE, 8 * MiB, MiB));
    printf("fallocate KEEP_SIZE past the end: %s, size %lld\n", f2, size_of(ff));
    const char *f3 = R(fallocate(ff, FALLOC_FL_PUNCH_HOLE | FALLOC_FL_KEEP_SIZE, MiB, MiB));
    memset(B, 1, MiB);
    int zero = pread(ff, B, MiB, MiB) == MiB;
    for (long i = 0; zero && i < MiB; i++) zero = B[i] == 0;
    printf("punch a hole: %s, reads zero %s, SEEK_HOLE from 0 %lld\n", f3, YN(zero), (long long)lseek(ff, 0, SEEK_HOLE));
    const char *z = R(fallocate(ff, FALLOC_FL_ZERO_RANGE, 2 * MiB, MiB));
    const char *co = R(fallocate(ff, FALLOC_FL_COLLAPSE_RANGE, 3 * MiB, MiB));
    long long s1 = size_of(ff);
    const char *ins = R(fallocate(ff, FALLOC_FL_INSERT_RANGE, 3 * MiB, MiB));
    printf("zero range: %s; collapse range: %s, size %lld; insert range: %s, size %lld\n", z, co, s1, ins, size_of(ff));
    int fa = posix_fadvise(ff, 0, 0, POSIX_FADV_SEQUENTIAL);
    printf("posix_fadvise: %d; readahead: %s\n", fa, R(readahead(ff, 0, MiB)));
    const char *t1 = R(ftruncate(ff, 3));
    long long s3 = size_of(ff);
    const char *t2 = R(truncate("falloc", 10));
    printf("ftruncate to 3: %s, size %lld; truncate by path to 10: %s, size %lld\n", t1, s3, t2, size_of(ff));
    close(ff);
}

#define VL 8192
static void put_version(int i) {
    int f = open("tmp", O_WRONLY | O_CREAT | O_TRUNC, 0644);
    memset(A, 'A' + i % 26, VL);
    wall(f, A, VL);
    close(f);
    rename("tmp", "target");
}

static void names(void) {
    int *sh = mmap(NULL, 4096, PROT_READ | PROT_WRITE, MAP_SHARED | MAP_ANONYMOUS, -1, 0);
    put_version(0);
    for (int k = 0; k < 4; k++)
        if (xfork() == 0) {
            unsigned char *b = malloc(VL * 2);
            int bad = 0, f, good;
            while (!__atomic_load_n(&sh[0], __ATOMIC_ACQUIRE)) {
                if ((f = open("target", O_RDONLY)) < 0) { bad++; continue; }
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
    printf("RENAME_NOREPLACE onto a file: %s\n", R(renameat2(AT_FDCWD, "other", AT_FDCWD, "target", RENAME_NOREPLACE)));

    int x = mkfile("x"), y = mkfile("y");
    write(x, "abc", 3), write(y, "eleven byte", 11), close(x), close(y);
    const char *ex = R(renameat2(AT_FDCWD, "x", AT_FDCWD, "y", RENAME_EXCHANGE));
    printf("RENAME_EXCHANGE: %s, the other now holds %lld bytes\n", ex, stat("x", &st) == 0 ? (long long)st.st_size : -1LL);
    mkdir("d1", 0755), mkdir("d2", 0755);
    printf("rename of a directory into itself: %s\n", R(rename("d1", "d1/sub")));
    printf("rename of a file over a directory: %s\n", R(rename("x", "d2")));

    int lf = mkfile("l1");
    char rd[16] = {0};
    write(lf, "still here", 10);
    link("l1", "l2");
    fstat(lf, &st);
    printf("link: nlink %lu\n", (unsigned long)st.st_nlink);
    unlink("l1"), unlink("l2");
    fstat(lf, &st);
    pread(lf, rd, 10, 0);
    printf("an open file after both names went: nlink %lu, reads %s\n", (unsigned long)st.st_nlink, rd);
    close(lf);

    int tf = open(".", O_TMPFILE | O_RDWR, 0600);
    if (tf < 0) {
        printf("O_TMPFILE: %s\n", R(tf));
    } else {
        char pp[64];
        write(tf, "tmpfile", 7);
        snprintf(pp, sizeof pp, "/proc/self/fd/%d", tf);
        const char *lr = R(linkat(AT_FDCWD, pp, AT_FDCWD, "linked", AT_SYMLINK_FOLLOW));
        printf("O_TMPFILE then linkat through /proc: %s, size %lld\n", lr, stat("linked", &st) == 0 ? (long long)st.st_size : -1LL);
        close(tf);
    }

    symlink("loop2", "loop1"), symlink("loop1", "loop2"), close(mkfile("plain")), symlink("plain", "sl");
    int lo = open("loop1", O_RDONLY);
    printf("a loop of links: %s\n", R(lo));
    int nf = open("sl", O_RDONLY | O_NOFOLLOW);
    printf("O_NOFOLLOW of a link: %s\n", R(nf));
    int op = open("sl", O_PATH | O_NOFOLLOW);
    char ch;
    const char *kind = op >= 0 && fstat(op, &st) == 0 && S_ISLNK(st.st_mode) ? "a link" : "other";
    printf("O_PATH of a link: %s, read %s\n", kind, R(read(op, &ch, 1)));
    if (lo >= 0) close(lo);
    if (nf >= 0) close(nf);
    if (op >= 0) close(op);

    char nm[400], dn[101], *path = malloc(8192), *w = path;
    memset(nm, 'n', 255), nm[255] = 0;
    int a = open(nm, O_CREAT | O_WRONLY, 0644);
    printf("a name of 255 bytes: %s\n", a >= 0 ? "ok" : R(a));
    if (a >= 0) close(a);
    memset(nm, 'n', 256), nm[256] = 0;
    printf("a name of 256 bytes: %s\n", R(open(nm, O_CREAT | O_WRONLY, 0644)));
    /* Names of 100 bytes, nested by descriptor while the relative path stays under 4000 bytes. */
    memset(dn, 'd', 100), dn[100] = 0;
    mkdir("deep", 0755);
    int dfd = open("deep", O_DIRECTORY), levels = 0;
    for (size_t plen = 4; dfd >= 0 && plen + 101 < 4000 && mkdirat(dfd, dn, 0755) == 0; plen += 101, levels++) {
        int nd = openat(dfd, dn, O_DIRECTORY);
        close(dfd);
        dfd = nd;
    }
    if (dfd >= 0) close(dfd);
    w += sprintf(w, "deep");
    for (int i = 0; i < levels; i++) w += sprintf(w, "/%s", dn);
    memset(w, 'p', 201), w[0] = '/', w[201] = 0;
    printf("directories to near PATH_MAX: %s; a path past it: %s\n", levels > 30 ? "over 30" : "30 or fewer",
           R(open(path, O_CREAT | O_WRONLY, 0644)));
    free(path);

    close(mkfile("xa"));
    char v[64] = {0}, lb[1024];
    const char *s1 = R(setxattr("xa", "user.census", "value", 5, 0));
    const char *s2 = R(setxattr("xa", "user.census", "value", 5, XATTR_CREATE));
    ssize_t gn = getxattr("xa", "user.census", v, sizeof v - 1);
    const char *s3 = R(gn);
    printf("user xattr: set %s, create again %s, get %s %s\n", s1, s2, s3, gn > 0 ? v : "-");
    const char *s4 = R(listxattr("xa", lb, sizeof lb)), *s5 = R(removexattr("xa", "user.census"));
    const char *s6 = R(getxattr("xa", "user.census", v, sizeof v));
    printf("list %s bytes, remove %s, get after %s\n", s4, s5, s6);
    const char *s7 = R(setxattr("xa", "trusted.census", "v", 1, 0)), *s8 = R(setxattr("xa", "security.census", "v", 1, 0));
    printf("a trusted xattr as a user: %s; a security xattr as a user: %s\n", s7, s8);
}

static void locks(void) {
    int lk = mkfile("locks"), sync[2];
    char ch, two[2];
    ftruncate(lk, 4096);
    pipe(sync);
    /* The child holds a flock and bytes 100 to 199, tells the parent, sleeps 1 s and ends. */
    pid_t c = xfork();
    if (c == 0) {
        int f = open("locks", O_RDWR);
        struct flock fl = LK(F_WRLCK, 100, 100);
        flock(f, LOCK_EX), fcntl(f, F_SETLK, &fl), write(sync[1], "x", 1), sleep(1), _exit(0);
    }
    read(sync[0], &ch, 1);
    int pf = open("locks", O_RDWR);
    const char *f1 = R(flock(pf, LOCK_EX | LOCK_NB));
    struct flock q = LK(F_WRLCK, 120, 10), b1 = LK(F_WRLCK, 200, 10), b2 = LK(F_WRLCK, 150, 10);
    fcntl(lk, F_GETLK, &q);
    printf("flock held by a child: LOCK_NB %s\n", f1);
    printf("F_GETLK over its record: %s, the child's pid %s\n", q.l_type == F_WRLCK ? "F_WRLCK" : "free",
           YN(q.l_type != F_UNLCK && q.l_pid == c));
    const char *g1 = R(fcntl(lk, F_SETLK, &b1)), *g2 = R(fcntl(lk, F_SETLK, &b2)), *g3 = R(fcntl(lk, F_SETLKW, &b2));
    reap(c); /* the wait comes before the flock: the child's flock goes at the file's last release */
    const char *g4 = R(flock(pf, LOCK_EX | LOCK_NB));
    printf("F_SETLK beside it: %s\n", g1);
    printf("F_SETLK over it: %s\n", g2);
    printf("F_SETLKW waits for the child's end: %s; flock after: %s\n", g3, g4);
    close(pf), close(lk), close(sync[0]), close(sync[1]);

    /* Each of two processes holds one byte and asks for the other's: one of them gets the error. */
    int dl = mkfile("dead"), res[2], go[2], rdy[2], e[2] = {-1, -1};
    ftruncate(dl, 16);
    pipe(res), pipe(go), pipe(rdy);
    for (int k = 0; k < 2; k++)
        if (xfork() == 0) {
            int f = open("dead", O_RDWR);
            struct flock mine = LK(F_WRLCK, k, 1), other = LK(F_WRLCK, 1 - k, 1), un = LK(F_UNLCK, k, 1);
            fcntl(f, F_SETLKW, &mine), write(rdy[1], "r", 1), read(go[0], &ch, 1);
            if (k == 1) usleep(100000);
            int err = fcntl(f, F_SETLKW, &other) == 0 ? 0 : errno;
            write(res[1], &err, sizeof err);
            if (err) fcntl(f, F_SETLK, &un);
            _exit(0);
        }
    rall(rdy[0], two, 2), write(go[1], "gg", 2), rall(res[0], e, sizeof e), waitall(2);
    int failed = e[0] ? e[0] : e[1], other = e[0] ? e[1] : e[0];
    printf("a deadlock of two processes: %s\n", failed > 0 ? strerrorname_np(failed) : "ok");
    printf("the other process then took its lock: %s\n", YN(failed > 0 && other == 0));
    close(dl);

    int o1 = mkfile("ofd"), o2 = open("ofd", O_RDWR);
    struct flock z1 = LK(F_WRLCK, 0, 10), z2 = z1, z3 = z1;
    const char *u1 = R(fcntl(o1, F_OFD_SETLK, &z1)), *u2 = R(fcntl(o2, F_OFD_SETLK, &z2));
    close(o1);
    printf("OFD locks of one process: first %s, second %s, after the first closes %s\n", u1, u2, R(fcntl(o2, F_OFD_SETLK, &z3)));
    close(o2);

    int c1 = mkfile("rec");
    struct flock w = LK(F_WRLCK, 0, 10);
    ftruncate(c1, 100), fcntl(c1, F_SETLK, &w), close(open("rec", O_RDONLY));
    if ((c = xfork()) == 0) {
        int f = open("rec", O_RDWR);
        struct flock t = LK(F_WRLCK, 0, 10);
        fcntl(f, F_GETLK, &t);
        _exit(t.l_type == F_UNLCK ? 0 : 1);
    }
    int s = reap(c);
    printf("a record lock after another descriptor of the file closed: %s\n", WIFEXITED(s) && !WEXITSTATUS(s) ? "released" : "kept");
    close(c1);

    int cn = mkfile("counter");
    char text[64] = {0};
    write(cn, "0\n", 2), close(cn);
    for (int k = 0; k < 8; k++)
        if (xfork() == 0) {
            int f = open("counter", O_RDWR);
            for (int i = 0; i < 100; i++) {
                char b[32] = {0};
                flock(f, LOCK_EX), pread(f, b, sizeof b - 1, 0);
                pwrite(f, b, snprintf(b, sizeof b, "%d\n", atoi(b) + 1), 0), flock(f, LOCK_UN);
            }
            _exit(0);
        }
    waitall(8);
    cn = open("counter", O_RDONLY);
    read(cn, text, sizeof text - 1), close(cn);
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
    char nm[32], a[256] = "", b[256] = "";
    int dfd, listed = 0, seen = 0, l2 = 0, rm = 0;
    struct dirent *de;
    mkdir("many", 0755);
    dfd = open("many", O_DIRECTORY);
    for (int i = 0; i < 20000; i++) {
        snprintf(nm, sizeof nm, "f%05d", i);
        int f = openat(dfd, nm, O_CREAT | O_WRONLY, 0644);
        if (f >= 0) close(f);
    }
    close(dfd);
    DIR *d = opendir("many");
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
    d = opendir("many");
    while ((de = readdir(d))) if (!dots(de->d_name)) l2++, rm += unlinkat(dirfd(d), de->d_name, 0) == 0;
    closedir(d);
    printf("unlink while listing: %d listed, %d removed; rmdir %s\n", l2, rm, R(rmdir("many")));

    int tf = mkfile("times");
    struct timespec ts[2] = {{1000000000, 123456789}, {1234567890, 987654321}}, t2[2] = {{0, UTIME_OMIT}, {1500000000, 0}},
                    t3[2] = {{0, UTIME_OMIT}, {0, UTIME_NOW}};
    if (futimens(tf, ts) != 0) printf("futimens: %s\n", R(-1));
    else fstat(tf, &st), printf("futimens: atime %lld.%09ld mtime %lld.%09ld\n", (long long)st.st_atim.tv_sec, st.st_atim.tv_nsec,
                                (long long)st.st_mtim.tv_sec, st.st_mtim.tv_nsec);
    futimens(tf, t2), fstat(tf, &st);
    int kept = st.st_atim.tv_sec == 1000000000 && st.st_atim.tv_nsec == 123456789;
    futimens(tf, t3), fstat(tf, &st);
    printf("UTIME_OMIT keeps atime: %s; UTIME_NOW moves mtime: %s\n", YN(kept), YN(st.st_mtim.tv_sec != 1500000000));
    close(tf);
    struct statx sx;
    if (statx(AT_FDCWD, "times", 0, STATX_BASIC_STATS | STATX_BTIME, &sx) != 0) printf("statx: %s\n", R(-1));
    else printf("statx: type and mode %s, size %s, birth time %s\n", YN((sx.stx_mask & (STATX_TYPE | STATX_MODE)) == (STATX_TYPE | STATX_MODE)),
                YN(sx.stx_mask & STATX_SIZE), sx.stx_mask & STATX_BTIME ? "given" : "not given");
    mode_t old = umask(027);
    int uf = open("um", O_CREAT | O_WRONLY, 0777);
    umask(old), fstat(uf, &st), close(uf);
    printf("umask 027 on 0777: %o\n", (unsigned)(st.st_mode & 07777));

    mkdir("w", 0755);
    int in = inotify_init1(IN_NONBLOCK);
    if (in < 0 || inotify_add_watch(in, "w", IN_CREATE | IN_MODIFY | IN_CLOSE_WRITE | IN_ATTRIB | IN_MOVED_FROM | IN_MOVED_TO |
                                                 IN_DELETE | IN_DELETE_SELF) < 0) {
        printf("inotify: %s\n", R(-1));
        return;
    }
    int f = open("w/a", O_WRONLY | O_CREAT | O_EXCL, 0644);
    write(f, "x", 1), close(f), chmod("w/a", 0600), rename("w/a", "w/b"), unlink("w/b"), rmdir("w");
    char buf[8192] __attribute__((aligned(8))), out[1024] = "";
    uint32_t cf = 0, ct = 0;
    for (ssize_t n; (n = read(in, buf, sizeof buf)) > 0;)
        for (char *p = buf; p < buf + n;) {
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
    long sr = syscall(SYS_io_setup, 8, &ctx);
    if (sr < 0) {
        printf("io_setup: %s\n", R(sr));
    } else {
        int af = mkfile("aio"), ef = eventfd(0, 0);
        struct iocb cb[4], *cbs[4];
        struct io_event ev[4];
        fill(A, 16384, 0, 11);
        for (int i = 0; i < 4; i++)
            cb[i] = (struct iocb){.aio_lio_opcode = IOCB_CMD_PWRITE, .aio_fildes = af, .aio_buf = (uint64_t)(uintptr_t)(A + i * 4096),
                                  .aio_nbytes = 4096, .aio_offset = i * 4096, .aio_flags = IOCB_FLAG_RESFD, .aio_resfd = ef},
            cbs[i] = &cb[i];
        long sub = syscall(SYS_io_submit, ctx, 4, cbs), got = 0, written = 0, k;
        while (sub > 0 && got < sub && (k = syscall(SYS_io_getevents, ctx, sub - got, sub - got, ev, NULL)) > 0)
            for (long j = 0; j < k; j++, got++) written += ev[j].res;
        unsigned long long cnt = 0, v;
        while (cnt < (unsigned long long)got && read(ef, &v, 8) == 8) cnt += v; /* blocks until each completion counted */
        printf("Linux AIO: submitted %ld, written %ld, the eventfd counted %llu, read back %s\n", sub, written, cnt,
               S(pread(af, B, 16384, 0) == 16384 && !memcmp(A, B, 16384)));
        syscall(SYS_io_destroy, ctx), close(af), close(ef);
    }

    int pp[2], q[2], dp[2], msgs = 0, torn = 0;
    pipe(pp);
    int sz0 = fcntl(pp[0], F_GETPIPE_SZ), sz1 = fcntl(pp[1], F_SETPIPE_SZ, 1048576);
    long filled = 0;
    ssize_t k;
    fcntl(pp[1], F_SETFL, O_NONBLOCK);
    while ((k = write(pp[1], A, 4096)) > 0) filled += k;
    printf("pipe: size %d, set 1 MiB %d, filled %ld then %s\n", sz0, sz1, filled, R(k));
    close(pp[0]), close(pp[1]), pipe(q);
    for (int w = 0; w < 8; w++)
        if (xfork() == 0) {
            char m[4096];
            close(q[0]), memset(m, 'A' + w, sizeof m);
            for (int i = 0; i < 256; i++) wall(q[1], m, sizeof m);
            _exit(0);
        }
    close(q[1]);
    for (char m[4096]; rall(q[0], m, sizeof m) == sizeof m; msgs++)
        for (int j = 1; j < 4096; j++) if (m[j] != m[0]) { torn++; break; }
    close(q[0]), waitall(8);
    printf("8 writers of 4096-byte messages to one pipe: %d messages, %d torn\n", msgs, torn);

    int pr = pipe2(dp, O_DIRECT);
    if (pr == 0) write(dp[1], A, 100), write(dp[1], A, 200), pr = read(dp[0], B, 4096), close(dp[0]), close(dp[1]);
    printf("a packet pipe keeps the first message alone: %s bytes\n", R(pr));
    mkfifo("fifo", 0600);
    printf("FIFO: a writer with no reader, O_NONBLOCK: %s\n", R(open("fifo", O_WRONLY | O_NONBLOCK)));
    /* The reader opens first, so the writer's later open and close make its hang-up. */
    int rf = open("fifo", O_RDONLY | O_NONBLOCK);
    pid_t c = xfork();
    if (c == 0) {
        int wf = open("fifo", O_WRONLY);
        write(wf, "hello", 5), close(wf), _exit(0);
    }
    char got[64] = {0};
    size_t gl = 0;
    for (ssize_t r;;) {
        struct pollfd p = {rf, POLLIN, 0};
        poll(&p, 1, 10000);
        if ((r = read(rf, got + gl, sizeof got - 1 - gl)) > 0) gl += r;
        else if (r == 0 || errno != EAGAIN) break;
    }
    reap(c);
    struct pollfd p2 = {rf, POLLIN, 0};
    poll(&p2, 1, 0);
    printf("FIFO: the reader got %s, then POLLHUP %s\n", got, YN(p2.revents & POLLHUP));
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
    read(tfd2, &ex, 8), close(tfd2);
    printf("timerfd of 10 ms after 55 ms: at least 4 expirations %s\n", YN(ex >= 4));
    int full = open("/dev/full", O_WRONLY);
    printf("/dev/full: %s\n", R(write(full, "x", 1)));
}

int main(void) {
    A = malloc(64 * MiB), B = malloc(64 * MiB);
    if (!A || !B) return 2;
    data_paths(), vectors(), sharing(), sizes(), names(), locks(), directories(), aio_pipes();
    fflush(stdout);
    return 0;
}
C
gcc -w -O1 -o "$d/io" "$d/io.c" -lpthread || exit 1
for base in "$HOME" /tmp; do
    w=$(mktemp -d "$base/io-probe.XXXXXX") || exit 2
    dirs+=("$w")
    echo "== $(stat -f -c %T "$w")"
    (cd "$w" && "$d/io") || echo "io: status $?"
    rm -rf "$w"
done
exit 0
