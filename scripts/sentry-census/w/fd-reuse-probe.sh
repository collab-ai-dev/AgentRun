# census: compare=output
# The answers of a descriptor's number while numbers pass between files and pipes in 12 threads of
# one table for six seconds. A thread owns its number from the open to the close, so each answer of
# a call on it must be of the thread's own file; a record of each number's file kept beside the
# table (as the pages of numbers are) that a change of the number does not clear shows as another
# thread's content, size or kind, or as an answer where only EBADF is right. Four steps: a file
# read back, a pipe on a number that held a file, a dup of a shared file, and a number of the
# thread's own given a file, read and closed, then called again after an open took a number that
# closed. Each line is a verdict; the counts go to standard error only on a "no".
d=$(mktemp -d) || exit 1
e=$(mktemp -d -p "$HOME") || exit 1
trap 'rm -rf "$d" "$e"' EXIT
cat > "$d/reuse.c" <<'C'
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/stat.h>
#include <unistd.h>

static const char *dir;
static atomic_int stop;
static atomic_ulong next_id = 4096, calls;
static atomic_ulong w_read, w_pread, w_fstat, w_lseek, w_pipe, w_fifo, w_espipe, w_cpread, w_cother;
static atomic_ulong errs[4096];

static void fail(const char *what) {
    perror(what);
    exit(1);
}

static void note_error(int e) { atomic_fetch_add(&errs[e > 0 && e < 4096 ? e : 0], 1); }

/* The file checks of a descriptor and a value x, in order. */
static void file_checks(int fd, uint64_t x) {
    uint64_t got = 0;
    struct stat st;
    atomic_fetch_add(&calls, 4);
    long r = read(fd, &got, 8);
    if (r < 0) note_error(errno); else if (r != 8 || got != x) atomic_fetch_add(&w_read, 1);
    got = 0;
    r = pread(fd, &got, 8, 0);
    if (r < 0) note_error(errno); else if (r != 8 || got != x) atomic_fetch_add(&w_pread, 1);
    if (fstat(fd, &st) < 0) note_error(errno);
    else if (!S_ISREG(st.st_mode) || (uint64_t)st.st_size != x) atomic_fetch_add(&w_fstat, 1);
    off_t o = lseek(fd, 0, SEEK_END);
    if (o < 0) note_error(errno); else if ((uint64_t)o != x) atomic_fetch_add(&w_lseek, 1);
}

/* Creates <dir>/<c><id> with size id and first word id, unlinks the name, returns the number. */
static int made(char c, uint64_t id) {
    char path[4096];
    snprintf(path, sizeof path, "%s/%c%lu", dir, c, (unsigned long)id);
    int fd = open(path, O_RDWR | O_CREAT | O_TRUNC | O_CLOEXEC, 0600);
    if (fd < 0) fail("open");
    if (ftruncate(fd, (off_t)id) < 0) fail("ftruncate");
    if (pwrite(fd, &id, 8, 0) != 8) fail("write");
    unlink(path);
    return fd;
}

static void *thread(void *arg) {
    unsigned k = (unsigned)(uintptr_t)arg, state = k;
    int mine = 200 + 2 * (int)k;
    char shared[4096];
    snprintf(shared, sizeof shared, "%s/shared", dir);
    while (!atomic_load(&stop)) {
        uint64_t id = atomic_fetch_add(&next_id, 1), got;
        struct stat st;
        int fd, pp[2];
        switch (rand_r(&state) % 4) {
        case 0:
            fd = made('g', id);
            file_checks(fd, id);
            close(fd);
            break;
        case 1:
            if (pipe2(pp, O_NONBLOCK | O_CLOEXEC) < 0) fail("pipe2");
            if (write(pp[1], &id, 8) != 8) fail("write");
            atomic_fetch_add(&calls, 3);
            got = 0;
            long r = read(pp[0], &got, 8);
            if (r < 0) note_error(errno); else if (r != 8 || got != id) atomic_fetch_add(&w_pipe, 1);
            if (fstat(pp[0], &st) < 0) note_error(errno); else if (!S_ISFIFO(st.st_mode)) atomic_fetch_add(&w_fifo, 1);
            if (lseek(pp[0], 0, SEEK_CUR) != -1 || errno != ESPIPE) atomic_fetch_add(&w_espipe, 1);
            close(pp[0]);
            close(pp[1]);
            break;
        case 2:
            fd = open(shared, O_RDONLY | O_CLOEXEC);
            if (fd < 0) fail("open");
            int dd = dup(fd);
            if (dd < 0) fail("dup");
            close(fd);
            file_checks(dd, 777777);
            close(dd);
            break;
        default:
            fd = made('h', id);
            if (dup2(fd, mine) < 0) fail("dup2");
            close(fd);
            atomic_fetch_add(&calls, 13);
            for (int i = 0; i < 10; i++) {
                got = 0;
                long r = pread(mine, &got, 8, 0);
                if (r < 0) note_error(errno); else if (r != 8 || got != id) atomic_fetch_add(&w_pread, 1);
            }
            close(mine);
            int t = open(shared, O_RDONLY | O_CLOEXEC); /* takes a number that closed a moment ago */
            if (pread(mine, &got, 8, 0) != -1 || errno != EBADF) atomic_fetch_add(&w_cpread, 1);
            if (fstat(mine, &st) != -1 || errno != EBADF) atomic_fetch_add(&w_cother, 1);
            if (lseek(mine, 0, SEEK_CUR) != -1 || errno != EBADF) atomic_fetch_add(&w_cother, 1);
            if (t >= 0) close(t);
            break;
        }
    }
    return NULL;
}

int main(int argc, char **argv) {
    if (argc != 3) return 2;
    dir = argv[1];
    char path[4096];
    snprintf(path, sizeof path, "%s/shared", dir);
    uint64_t v = 777777;
    int fd = open(path, O_RDWR | O_CREAT | O_TRUNC, 0600);
    if (fd < 0 || ftruncate(fd, 777777) < 0 || pwrite(fd, &v, 8, 0) != 8) fail("shared");
    close(fd);
    pthread_t th[12];
    for (int k = 1; k <= 12; k++)
        if (pthread_create(&th[k - 1], NULL, thread, (void *)(uintptr_t)k) != 0) fail("pthread_create");
    sleep((unsigned)atoi(argv[2]));
    atomic_store(&stop, 1);
    for (int k = 0; k < 12; k++) pthread_join(th[k], NULL);

    unsigned long nerr = 0;
    for (int i = 0; i < 4096; i++) nerr += atomic_load(&errs[i]);
    int own = !(w_read || w_pread || w_fstat || w_lseek), pipes = !(w_pipe || w_fifo || w_espipe);
    int closed = !(w_cpread || w_cother), none = nerr == 0;
    printf("each answer of a number that a thread owns is of its own file: %s\n", own ? "yes" : "no");
    printf("a pipe at a number that held a file reads as a pipe: %s\n", pipes ? "yes" : "no");
    printf("a number that its thread closed answers EBADF: %s\n", closed ? "yes" : "no");
    printf("no call failed that may not fail: %s\n", none ? "yes" : "no");
    fflush(stdout);
    if (own && pipes && closed && none) return 0;
    fprintf(stderr, "calls %lu wrong: read %lu pread %lu fstat %lu lseek %lu pipe %lu fifo %lu espipe %lu closed-pread %lu closed-other %lu; errors:",
            (unsigned long)calls, (unsigned long)w_read, (unsigned long)w_pread, (unsigned long)w_fstat,
            (unsigned long)w_lseek, (unsigned long)w_pipe, (unsigned long)w_fifo, (unsigned long)w_espipe,
            (unsigned long)w_cpread, (unsigned long)w_cother);
    for (int i = 0; i < 4096; i++)
        if (errs[i]) fprintf(stderr, " errno%d=%lu", i, (unsigned long)errs[i]);
    fprintf(stderr, "\n");
    return 1;
}
C
gcc -w -O1 -pthread -o "$d/reuse" "$d/reuse.c" || exit 2
"$d/reuse" "$e" 6
