# census: compare=output
# The bytes and the answers that a descriptor gives while its number changes hands between threads.
# A kernel that keeps, beside its descriptor table, a record of which file each number names gets the
# stale case wrong first, so every check reads through numbers that other threads keep closing and
# reusing:
#   content: 5 waves of 8 threads each make 6 files whose every byte is a function of the file's id
#     and offset (unlinked as soon as they are open) and read each back through reads of uneven
#     sizes, pread at random offsets, lseek then read, and fstat. One file in five stays open past
#     its opener; a thread of the next wave reads it again and closes it.
#   replacement: one thread for each of the numbers 40 to 43 replaces its file by dup2 with a new file
#     whose size and first 8 bytes are its id, while 6 readers pread, fstat and lseek those numbers
#     for 2 s. An answer from a file older than the one the number held when the call began is
#     stale; dup2 never leaves the number empty, so a racing EBADF never happens on Linux.
#   vfork: 200 rounds in which the child dup2s its own file onto 40, checks it and _exits, and the
#     parent checks that 40 still names its own file.
# Seven verdict lines; none depends on timing.
d=$(mktemp -d)
trap 'rm -rf "$d"' EXIT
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
#define PER 6
#define NFILES (WAVES * THREADS * PER)
#define NUM 4
#define BASE 40
#define READERS 6

static const char *dir;
static atomic_int kept[NFILES];
static atomic_long bad_bytes, bad_size, kept_n, kept_done;
static atomic_long committed[NUM], stale, wrong, ebadf, calls, repl, other;
static atomic_int stop;

static unsigned char pat(unsigned id, unsigned long off) {
    return (unsigned char)(id * 131u + off * 7u + (off >> 9));
}
static size_t fsize(unsigned id) { return 1 + (id * 7919u) % 200000u; }
static uint64_t rng(uint64_t *s) {
    uint64_t x = *s;
    x ^= x << 13; x ^= x >> 7; x ^= x << 17;
    return *s = x;
}

static int scratch(const char *tag, long id) {
    char p[512];
    snprintf(p, sizeof p, "%s/%s%ld", dir, tag, id);
    int fd = open(p, O_RDWR | O_CREAT | O_EXCL | O_CLOEXEC, 0600);
    if (fd >= 0) unlink(p);
    return fd;
}

static int make(unsigned id) {
    int fd = scratch("f", id);
    if (fd < 0) return -1;
    static __thread unsigned char buf[65536];
    size_t n = fsize(id);
    for (size_t off = 0; off < n;) {
        size_t k = n - off < sizeof buf ? n - off : sizeof buf;
        for (size_t i = 0; i < k; i++) buf[i] = pat(id, off + i);
        ssize_t w = write(fd, buf, k);
        if (w <= 0) { close(fd); return -1; }
        off += (size_t)w;
    }
    return fd;
}

static long cmp(unsigned id, size_t off, const unsigned char *b, size_t n) {
    long bad = 0;
    for (size_t i = 0; i < n; i++) bad += b[i] != pat(id, off + i);
    return bad;
}

static void check(int fd, unsigned id) {
    static const size_t steps[] = {1, 7, 513, 4099, 65537, 3, 8192, 100003};
    size_t n = fsize(id);
    struct stat st;
    if (fstat(fd, &st) != 0 || (size_t)st.st_size != n) bad_size++;
    unsigned char *buf = malloc(100003);
    if (!buf) { bad_bytes++; return; }
    long bad = lseek(fd, 0, SEEK_SET) != 0;
    size_t off = 0;
    for (int k = 0;; k++) {
        ssize_t r = read(fd, buf, steps[k % 8]);
        if (r <= 0) { bad += r < 0; break; }
        bad += cmp(id, off, buf, (size_t)r);
        off += (size_t)r;
    }
    bad += off != n;
    uint64_t s = id * 0x9E3779B97F4A7C15ull + 1;
    for (int i = 0; i < 16; i++) {
        size_t o = rng(&s) % n, len = 1 + rng(&s) % 9000, want = len < n - o ? len : n - o;
        ssize_t r = pread(fd, buf, len, (off_t)o);
        if (r != (ssize_t)want) bad++;
        else bad += cmp(id, o, buf, want);
    }
    for (int i = 0; i < 8; i++) {
        size_t o = rng(&s) % (n + 1), want = 777 < n - o ? 777 : n - o;
        if (lseek(fd, (off_t)o, SEEK_SET) != (off_t)o) { bad++; continue; }
        ssize_t r = read(fd, buf, 777);
        if (r != (ssize_t)want) bad++;
        else bad += cmp(id, o, buf, want);
    }
    free(buf);
    if (bad) bad_bytes += bad;
}

struct job { int wave, t; };

static void take_kept(int wave, int t) {
    if (wave == 0) return;
    for (int id = (wave - 1) * THREADS * PER; id < wave * THREADS * PER; id++) {
        if (id % 5 || (id / 5) % THREADS != t) continue;
        int fd = atomic_exchange(&kept[id], 0) - 1;
        if (fd < 0) continue;
        check(fd, (unsigned)id);
        close(fd);
        kept_done++;
    }
}

static void *wave_thread(void *a) {
    struct job *j = a;
    for (int k = 0; k < PER; k++) {
        unsigned id = (unsigned)((j->wave * THREADS + j->t) * PER + k);
        int fd = make(id);
        if (fd < 0) { bad_bytes++; continue; }
        check(fd, id);
        if (id % 5 == 0) { atomic_store(&kept[id], fd + 1); kept_n++; }
        else close(fd);
        if (k == 2) take_kept(j->wave, j->t);
    }
    return NULL;
}

static int newfile(long id) {
    int fd = scratch("r", id);
    if (fd < 0) return -1;
    uint64_t v = (uint64_t)id;
    if (ftruncate(fd, id) != 0 || pwrite(fd, &v, 8, 0) != 8) { close(fd); return -1; }
    return fd;
}

static void *replacer(void *a) {
    int n = (int)(intptr_t)a;
    long id = atomic_load(&committed[n]);
    while (!atomic_load(&stop)) {
        id += NUM;
        int fd = newfile(id);
        if (fd < 0) { other++; break; }
        if (dup2(fd, BASE + n) != BASE + n) other++;
        atomic_store(&committed[n], id);
        close(fd);
        repl++;
    }
    return NULL;
}

static void *reader(void *a) {
    uint64_t s = (uint64_t)(intptr_t)a * 7777 + 1;
    while (!atomic_load(&stop)) {
        int n = (int)(rng(&s) % NUM), kind = (int)(rng(&s) % 3), fd = BASE + n;
        long before = atomic_load(&committed[n]), v;
        struct stat st;
        uint64_t x = 0;
        if (kind == 0) { ssize_t r = pread(fd, &x, 8, 0); v = r == 8 ? (long)x : r < 0 ? -1 : -2; }
        else if (kind == 1) v = fstat(fd, &st) == 0 ? (long)st.st_size : -1;
        else v = (long)lseek(fd, 0, SEEK_END);
        if (v == -1) { if (errno == EBADF) ebadf++; else other++; continue; }
        long after = atomic_load(&committed[n]);
        if (v < 8 || (v - 8 - n) % NUM != 0 || v > after + NUM) wrong++;
        else if (v < before) stale++;
        calls++;
    }
    return NULL;
}

int main(int argc, char **argv) {
    if (argc < 2) return 2;
    dir = argv[1];
    pthread_t th[THREADS + READERS];
    struct job jobs[THREADS];
    for (int w = 0; w < WAVES; w++) {
        for (int t = 0; t < THREADS; t++) {
            jobs[t] = (struct job){w, t};
            if (pthread_create(&th[t], NULL, wave_thread, &jobs[t])) return 2;
        }
        for (int t = 0; t < THREADS; t++) pthread_join(th[t], NULL);
    }
    for (int t = 0; t < THREADS; t++) take_kept(WAVES, t);
    printf("content: %d files of %d waves of %d threads, bytes read back wrong: %ld\n", NFILES, WAVES,
           THREADS, (long)bad_bytes);
    printf("content: sizes by fstat wrong: %ld\n", (long)bad_size);
    printf("content: files kept past their opener: %ld, read and closed by a later thread: %ld\n", (long)kept_n, (long)kept_done);

    for (int n = 0; n < NUM; n++) {
        int fd = newfile(8 + n);
        if (fd < 0 || dup2(fd, BASE + n) != BASE + n) return 2;
        close(fd);
        committed[n] = 8 + n;
    }
    for (int r = 0; r < READERS; r++)
        if (pthread_create(&th[r], NULL, reader, (void *)(intptr_t)r)) return 2;
    for (int n = 0; n < NUM; n++)
        if (pthread_create(&th[READERS + n], NULL, replacer, (void *)(intptr_t)n)) return 2;
    struct timespec two = {2, 0};
    nanosleep(&two, NULL);
    stop = 1;
    for (int i = 0; i < READERS + NUM; i++) pthread_join(th[i], NULL);
    for (int n = 0; n < NUM; n++) close(BASE + n);
    if (wrong || other) printf("replace: every answer came from a file the number held: no (%ld wrong, %ld other errors)\n", (long)wrong, (long)other);
    else if (calls < 1000 || repl < 100) printf("replace: every answer came from a file the number held: too few calls\n");
    else printf("replace: every answer came from a file the number held: yes\n");
    printf("replace: an answer older than the number's file at the call's start: %s\n", stale ? "sometimes" : "never");
    printf("replace: EBADF while the number changed hands: %s\n", ebadf ? "sometimes" : "never");

    char cpath[512];
    snprintf(cpath, sizeof cpath, "%s/child", dir);
    int cf = open(cpath, O_WRONLY | O_CREAT | O_TRUNC, 0600);
    if (cf < 0 || write(cf, "child!!!", 8) != 8) return 2;
    close(cf);
    int pf = scratch("p", 0);
    if (pf < 0 || pwrite(pf, "parent!!", 8, 0) != 8 || dup2(pf, BASE) != BASE) return 2;
    close(pf);
    int child_bad = 0, parent_bad = 0;
    for (int i = 0; i < 200; i++) {
        pid_t p = vfork();
        if (p == 0) {
            char b[8];
            int f = open(cpath, O_RDONLY);
            if (f < 0 || dup2(f, BASE) != BASE) _exit(2);
            if (pread(BASE, b, 8, 0) != 8 || memcmp(b, "child!!!", 8) != 0) _exit(3);
            close(f);
            _exit(0);
        }
        int st;
        if (p < 0 || waitpid(p, &st, 0) != p || !WIFEXITED(st) || WEXITSTATUS(st) != 0) child_bad++;
        char b[8];
        if (pread(BASE, b, 8, 0) != 8 || memcmp(b, "parent!!", 8) != 0) parent_bad++;
    }
    printf("vfork: 200 rounds, child saw its own file at 40: %s, parent kept its own: %s\n", child_bad ? "no" : "yes", parent_bad ? "no" : "yes");
    return 0;
}
C
gcc -w -O1 -pthread -o "$d/fd" "$d/fd.c" || exit 1
mkdir "$d/files" || exit 1
"$d/fd" "$d/files"
