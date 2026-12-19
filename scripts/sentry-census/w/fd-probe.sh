# census: compare=output
# The bytes and the answers that a descriptor gives while its number changes hands between threads.
# A kernel that keeps, beside its descriptor table, a record of which file each number names gets the
# stale case wrong first, so every check reads through numbers that other threads keep closing and
# reusing:
#   content: 5 waves of 8 threads, each running 0.4 s, make files whose every byte is a function of
#     the file's id and offset, close them, open them again to read and unlink them, then read each
#     back through reads of random sizes, pread at random offsets, lseek then read, and fstat. Files
#     of even id live on the tmpfs /tmp, of odd id on the home's ext4. A pool keeps up to 48 open
#     files that any later thread may take, read again and close.
#   replacement: 4 threads keep replacing the files of the numbers 40 to 43 by dup2 with new files
#     whose size and first 8 bytes are their id, while 6 readers pread, fstat and lseek those numbers
#     for 2 s. An answer from a file older than the one the number held when the call began is
#     stale; dup2 never leaves the number empty, so a racing EBADF never happens on Linux.
#   vfork: 200 rounds in which the child dup2s a new file onto 40 and checks it, and the parent
#     checks that its 40 still names its own file.
# Seven verdict lines; none depends on timing. The status is 1 when any check failed (an EBADF alone
# fails nothing) and 2 when the setup failed.
d=$(mktemp -d) || exit 2
e=
trap 'rm -rf "$d" ${e:+"$e"}' EXIT
e=$(mktemp -d -p "$HOME") || exit 2
mkdir "$d/a" || exit 2
cat > "$d/fd.c" <<'C'
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>
#include <sys/stat.h>
#include <sys/wait.h>

#define WAVES 5
#define THREADS 8
#define POOL 48
#define NUM 4
#define BASE 40
#define SWAPPERS 4
#define READERS 6
#define CHUNK 65536
#define MAXREAD 70000

static const char *dirs[2];
static atomic_long next_id = 1;
static atomic_long files_read, content_bad;
static atomic_long current[NUM], stale, other, ebadf, calls, replaced;
static atomic_int stop;
static pthread_mutex_t pool_lock = PTHREAD_MUTEX_INITIALIZER;
static struct { int fd; long id; } pool[POOL];
static int pooled;

static void die(const char *what) {
    perror(what);
    exit(2);
}
static unsigned char pat(long id, long off) {
    return (unsigned char)(id * 131 + off * 7 + (off >> 9));
}
static long fsize(long id) { return 1 + (id * 7919) % 200000; }
static double now(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (double)t.tv_sec + (double)t.tv_nsec / 1e9;
}
static void path(char *p, size_t n, const char *tag, long id) {
    snprintf(p, n, "%s/%s%ld", dirs[id & 1], tag, id);
}
static long cmp(long id, long off, const unsigned char *b, long n) {
    long bad = 0;
    for (long i = 0; i < n; i++) bad += b[i] != pat(id, off + i);
    return bad;
}

/* Writes file "c<id>", closes it, opens it again to read and unlinks it; -1 on any failure. */
static int make(long id, unsigned char *buf) {
    char p[4096];
    path(p, sizeof p, "c", id);
    int fd = open(p, O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0600);
    if (fd < 0) return -1;
    long n = fsize(id);
    for (long off = 0; off < n;) {
        long k = n - off < CHUNK ? n - off : CHUNK;
        for (long i = 0; i < k; i++) buf[i] = pat(id, off + i);
        ssize_t w = write(fd, buf, (size_t)k);
        if (w <= 0) { close(fd); unlink(p); return -1; }
        off += w;
    }
    if (close(fd) != 0) { unlink(p); return -1; }
    fd = open(p, O_RDONLY | O_CLOEXEC);
    unlink(p);
    return fd;
}

/* Reads the whole file of id through fd in every way; the count of wrong answers. */
static long verify(int fd, long id, unsigned *seed, unsigned char *buf) {
    long n = fsize(id), bad = 0, off = 0;
    struct stat st;
    atomic_fetch_add(&files_read, 1);
    if (fstat(fd, &st) != 0 || st.st_size != n) bad++;
    if (lseek(fd, 0, SEEK_SET) != 0) bad++;
    while (off < n) {
        ssize_t r = read(fd, buf, 1 + (size_t)(rand_r(seed) % MAXREAD));
        if (r <= 0) { bad++; break; }
        if (off + r > n) { bad++; break; }
        bad += cmp(id, off, buf, r);
        off += r;
    }
    if (read(fd, buf, 1) != 0) bad++;
    for (int i = 0; i < 16; i++) {
        long o = rand_r(seed) % n, len = 1 + rand_r(seed) % 4096, want = len < n - o ? len : n - o;
        ssize_t r = pread(fd, buf, (size_t)len, o);
        if (r != want) bad++;
        else bad += cmp(id, o, buf, want);
    }
    long o = rand_r(seed) % n, want = 512 < n - o ? 512 : n - o;
    if (lseek(fd, o, SEEK_SET) != o) bad++;
    else {
        ssize_t r = read(fd, buf, 512);
        if (r != want) bad++;
        else bad += cmp(id, o, buf, want);
    }
    if (lseek(fd, 0, SEEK_END) != n) bad++;
    return bad;
}

static void *content(void *arg) {
    unsigned seed = (unsigned)(uintptr_t)arg;
    unsigned char *buf = malloc(MAXREAD + CHUNK);
    if (!buf) die("malloc");
    double end = now() + 0.4;
    while (now() < end) {
        long id = atomic_fetch_add(&next_id, 1);
        int fd = make(id, buf);
        if (fd < 0) { atomic_fetch_add(&content_bad, 1); continue; }
        long bad = verify(fd, id, &seed, buf);
        int tfd = -1;
        long tid = 0;
        pthread_mutex_lock(&pool_lock);
        if (pooled > 0 && rand_r(&seed) % 2 == 0) {
            int k = rand_r(&seed) % pooled;
            tfd = pool[k].fd, tid = pool[k].id;
            pool[k] = pool[--pooled];
        }
        pthread_mutex_unlock(&pool_lock);
        if (tfd >= 0) {
            bad += verify(tfd, tid, &seed, buf);
            close(tfd);
        }
        int keep = 0;
        pthread_mutex_lock(&pool_lock);
        if (pooled < POOL && rand_r(&seed) % 3 == 0) {
            pool[pooled].fd = fd, pool[pooled].id = id, pooled++;
            keep = 1;
        }
        pthread_mutex_unlock(&pool_lock);
        if (!keep) close(fd);
        if (bad) atomic_fetch_add(&content_bad, bad);
    }
    free(buf);
    return NULL;
}

/* A new marked file: its size and its first 8 bytes are its id; unlinked once open. */
static int marked(long id) {
    char p[4096];
    snprintf(p, sizeof p, "%s/r%ld", dirs[0], id);
    int fd = open(p, O_RDWR | O_CREAT | O_TRUNC | O_CLOEXEC, 0600);
    if (fd < 0) return -1;
    uint64_t v = (uint64_t)id;
    int ok = ftruncate(fd, id) == 0 && pwrite(fd, &v, 8, 0) == 8;
    unlink(p);
    if (!ok) { close(fd); return -1; }
    return fd;
}

static void *swapper(void *arg) {
    int n = (int)(intptr_t)arg;
    while (!atomic_load(&stop)) {
        long id = atomic_fetch_add(&next_id, 1);
        int fd = marked(id);
        if (fd < 0) { atomic_fetch_add(&other, 1); break; }
        if (dup2(fd, BASE + n) != BASE + n) atomic_fetch_add(&other, 1);
        atomic_store(&current[n], id);
        close(fd);
        atomic_fetch_add(&replaced, 1);
    }
    return NULL;
}

static void *reader(void *arg) {
    unsigned seed = (unsigned)(uintptr_t)arg;
    while (!atomic_load(&stop)) {
        int n = rand_r(&seed) % NUM, kind = rand_r(&seed) % 3;
        long c = atomic_load(&current[n]), v;
        if (kind == 0) {
            uint64_t x = 0;
            ssize_t r = pread(BASE + n, &x, 8, 0);
            v = r == 8 ? (long)x : r < 0 ? -1 : 0;
        } else if (kind == 1) {
            struct stat st;
            v = fstat(BASE + n, &st) == 0 ? (long)st.st_size : -1;
        } else {
            v = (long)lseek(BASE + n, 0, SEEK_END);
        }
        if (v < 0) {
            if (errno == EBADF) atomic_fetch_add(&ebadf, 1);
            else atomic_fetch_add(&other, 1);
            continue;
        }
        atomic_fetch_add(&calls, 1);
        if (v < c) atomic_fetch_add(&stale, 1);
    }
    return NULL;
}

static long size_of(int fd) {
    struct stat st;
    return fstat(fd, &st) == 0 ? (long)st.st_size : -1;
}

int main(int argc, char **argv) {
    if (argc != 3) {
        fprintf(stderr, "usage: %s TMPFS-DIR EXT4-DIR\n", argv[0]);
        return 2;
    }
    dirs[0] = argv[1], dirs[1] = argv[2];
    setvbuf(stdout, NULL, _IOLBF, 0);
    pthread_t th[SWAPPERS + READERS];

    for (int w = 0; w < WAVES; w++) {
        for (int k = 0; k < THREADS; k++)
            if (pthread_create(&th[k], NULL, content, (void *)(uintptr_t)(w * THREADS + k + 1))) die("pthread_create");
        for (int k = 0; k < THREADS; k++) pthread_join(th[k], NULL);
    }
    unsigned seed = 7;
    unsigned char *buf = malloc(MAXREAD + CHUNK);
    if (!buf) die("malloc");
    for (int k = 0; k < pooled; k++) {
        long bad = verify(pool[k].fd, pool[k].id, &seed, buf);
        if (bad) atomic_fetch_add(&content_bad, bad);
        close(pool[k].fd);
    }
    pooled = 0;
    long cbad = atomic_load(&content_bad);
    printf("content: files read back through read, pread, lseek and fstat: %s\n", atomic_load(&files_read) > 100 ? "many" : "few");
    printf("content: every byte and size as written: %s\n", cbad ? "no" : "yes");

    for (int n = 0; n < NUM; n++) {
        long id = atomic_fetch_add(&next_id, 1);
        int fd = marked(id);
        if (fd < 0) die("open");
        if (dup2(fd, BASE + n) != BASE + n) die("dup2");
        close(fd);
        atomic_store(&current[n], id);
    }
    for (int k = 0; k < READERS; k++)
        if (pthread_create(&th[SWAPPERS + k], NULL, reader, (void *)(uintptr_t)(104 + k))) die("pthread_create");
    for (int n = 0; n < SWAPPERS; n++)
        if (pthread_create(&th[n], NULL, swapper, (void *)(intptr_t)n)) die("pthread_create");
    struct timespec two = {2, 0};
    while (nanosleep(&two, &two) != 0 && errno == EINTR) {}
    atomic_store(&stop, 1);
    for (int k = 0; k < SWAPPERS + READERS; k++) pthread_join(th[k], NULL);
    long st_ = atomic_load(&stale), ot = atomic_load(&other), eb = atomic_load(&ebadf);
    int few = atomic_load(&calls) < 1000 || atomic_load(&replaced) < 100;
    printf("replacement: a call answers the file that its number held when it began, or a later one: %s\n",
           st_ ? "no" : few ? "too few calls" : "yes");
    printf("replacement: a call answers an error other than EBADF: %s\n", ot ? "yes" : "no");
    printf("replacement: a call that races a dup2 of its number answers EBADF: %s\n", eb ? "sometimes" : "never");

    int child_bad = 0, parent_bad = 0;
    for (int i = 0; i < 200; i++) {
        long id = atomic_fetch_add(&next_id, 1);
        int t = marked(id);
        if (t < 0) die("open");
        for (int k = 0; k < 4; k++) {
            uint64_t x;
            if (pread(BASE, &x, 8, 0) != 8) parent_bad = 1;
            (void)size_of(BASE);
        }
        pid_t p = vfork();
        if (p == 0) {
            uint64_t x = 0;
            if (dup2(t, BASE) != BASE) _exit(1);
            if (size_of(BASE) != id) _exit(1);
            if (pread(BASE, &x, 8, 0) != 8 || (long)x != id) _exit(1);
            _exit(0);
        }
        if (p < 0) die("vfork");
        int ws = 0;
        if (waitpid(p, &ws, 0) != p || !WIFEXITED(ws) || WEXITSTATUS(ws) != 0) child_bad++;
        if (size_of(BASE) != atomic_load(&current[0])) parent_bad = 1;
        close(t);
    }
    printf("vfork: the child reads the file that it put on the number: %s\n", child_bad ? "no" : "yes");
    printf("vfork: the parent's number keeps its file: %s\n", parent_bad ? "no" : "yes");
    return cbad || st_ || ot || child_bad || parent_bad ? 1 : 0;
}
C
gcc -w -O1 -pthread -o "$d/fd" "$d/fd.c" || exit 2
"$d/fd" "$d/a" "$e"
