# census: compare=output
# The calls that the switcher answers inside the guest kernel, with no exit to the sentry, must
# answer as the kernel does. Reads of a regular file and writes of /dev/null count in /proc/self/io
# as served calls do (a count is "at least" the calls made: its own reads of /proc/self/io add a
# few). A write of /dev/null checks its arguments as the device does: no bytes, a count past the
# largest of one call, a buffer in the kernel's half or running past the user half, a descriptor
# that may only read, vectored and positioned writes. A number that stops being /dev/null stops at
# once: after its close, after a dup2 of a pipe onto it, and while another thread writes it.
d=$(mktemp -d /tmp/answer-probe.XXXXXX) || exit 1
trap 'rm -rf "$d"' EXIT
cat > "$d/answer.c" <<'C'
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <sched.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/uio.h>
#include <unistd.h>

static char buf[65536];
static unsigned char seen[65536];

static const char *ename(int e) {
    const char *n = strerrorname_np(e);
    return n ? n : "EUNKNOWN";
}

/* RC: the decimal result of a call that succeeds, else the errno's name. */
static char *rc(char *out, long r, int e) {
    if (r < 0) snprintf(out, 32, "%s", ename(e));
    else snprintf(out, 32, "%ld", r);
    return out;
}

struct io { unsigned long long rchar, wchar, syscr, syscw; };

/* The four counters of /proc/self/io; a file that does not open reads as four zeros. */
static struct io counters(void) {
    struct io c = {0, 0, 0, 0};
    FILE *f = fopen("/proc/self/io", "r");
    if (!f) return c;
    char line[128];
    unsigned long long v;
    while (fgets(line, sizeof line, f)) {
        if (sscanf(line, "rchar: %llu", &v) == 1) c.rchar = v;
        else if (sscanf(line, "wchar: %llu", &v) == 1) c.wchar = v;
        else if (sscanf(line, "syscr: %llu", &v) == 1) c.syscr = v;
        else if (sscanf(line, "syscw: %llu", &v) == 1) c.syscw = v;
    }
    fclose(f);
    return c;
}

/* C(want): "at least <want>" where the difference reaches it, else the difference. */
static char *C(char *out, unsigned long long diff, unsigned long long want) {
    if (diff >= want) snprintf(out, 48, "at least %llu", want);
    else snprintf(out, 48, "%llu", diff);
    return out;
}

static atomic_ullong seq;
static atomic_int stop, done;
static int race_fd;

static void *writer(void *arg) {
    (void)arg;
    while (!atomic_load(&stop)) {
        unsigned long long s = atomic_load(&seq);
        if (write(race_fd, &s, 8) != 8) break;
        atomic_store(&seq, s + 1);
    }
    atomic_store(&done, 1);
    return NULL;
}

/* Reads 8-byte words until a read gives no whole word, and marks each one seen. */
static void drain(int fd) {
    unsigned long long w;
    while (read(fd, &w, 8) == 8)
        if (w < 65536) seen[w] = 1;
}

int main(int argc, char **argv) {
    if (argc != 2) return 2;
    setvbuf(stdout, NULL, _IOLBF, 0);
    char path[4096], a1[48], a2[48], r1[32], r2[32], r3[32], r4[32];
    snprintf(path, sizeof path, "%s/file", argv[1]);
    memset(buf, 'x', sizeof buf);
    int file = open(path, O_CREAT | O_TRUNC | O_RDWR, 0644);
    long w = write(file, buf, sizeof buf);
    if (w != (long)sizeof buf) {
        printf("write of the file: %s\n", rc(r1, w, errno));
        return 1;
    }

    struct io a = counters();
    for (int i = 0; i < 1000; i++) pread(file, buf, 64, 0);
    struct io b = counters();
    printf("1,000 preads of 64 bytes of a file: syscr %s, rchar %s\n",
           C(a1, b.syscr - a.syscr, 1000), C(a2, b.rchar - a.rchar, 64000));

    lseek(file, 0, SEEK_SET);
    a = counters();
    for (int i = 0; i < 1000; i++) read(file, buf, 64);
    b = counters();
    printf("1,000 reads of 64 bytes of a file: syscr %s, rchar %s\n",
           C(a1, b.syscr - a.syscr, 1000), C(a2, b.rchar - a.rchar, 64000));

    int nul = open("/dev/null", O_WRONLY);
    a = counters();
    for (int i = 0; i < 1000; i++) write(nul, buf, 64);
    b = counters();
    printf("1,000 writes of 64 bytes of /dev/null: syscw %s, wchar %s\n",
           C(a1, b.syscw - a.syscw, 1000), C(a2, b.wchar - a.wchar, 64000));

    a = counters();
    for (int i = 0; i < 1000; i++) pwrite(file, buf, 64, 0);
    b = counters();
    printf("1,000 pwrites of 64 bytes of a file: syscw %s, wchar %s\n",
           C(a1, b.syscw - a.syscw, 1000), C(a2, b.wchar - a.wchar, 64000));

    /* By now nul has taken 1,000 writes: in the sentry its number is a sink. */
    long x1 = write(nul, buf, 0); int e1 = errno;
    long x2 = write(nul, buf, 2147483648UL); int e2 = errno;
    long x3 = write(nul, (const void *)0xffff800000000000UL, 16); int e3 = errno;
    long x4 = write(nul, (const void *)0x7ffffffff000UL, 1048576); int e4 = errno;
    printf("/dev/null: a write of no bytes %s, of 2 GiB %s, from the kernel's half %s, past the user half %s\n",
           rc(r1, x1, e1), rc(r2, x2, e2), rc(r3, x3, e3), rc(r4, x4, e4));

    int ro = open("/dev/null", O_RDONLY);
    x1 = write(ro, buf, 16); e1 = errno;
    struct iovec iov[3] = {{buf, 100}, {buf, 0}, {buf, 50}};
    x2 = writev(nul, iov, 3); e2 = errno;
    x3 = pwrite(nul, buf, 16, -1); e3 = errno;
    x4 = pwrite(nul, buf, 16, 4096); e4 = errno;
    close(ro);
    printf("/dev/null: a write of a descriptor of reading %s, writev of 150 bytes %s, pwrite at -1 %s, at 4096 %s\n",
           rc(r1, x1, e1), rc(r2, x2, e2), rc(r3, x3, e3), rc(r4, x4, e4));

    int n = dup(nul);
    for (int i = 0; i < 16; i++) write(n, buf, 8);
    close(n);
    x1 = write(n, buf, 8); e1 = errno;
    int pipes[2];
    if (pipe(pipes) < 0) {
        printf("pipe: %s\n", ename(errno));
        return 1;
    }
    n = dup(nul);
    for (int i = 0; i < 16; i++) write(n, buf, 8);
    dup2(pipes[1], n);
    x2 = write(n, "abcdefgh", 8); e2 = errno;
    /* Not blocking, so a write that went elsewhere shows as an empty pipe rather than a hang. */
    fcntl(pipes[0], F_SETFL, fcntl(pipes[0], F_GETFL) | O_NONBLOCK);
    char got[17];
    memset(got, 0, sizeof got);
    x3 = read(pipes[0], got, 16); e3 = errno;
    printf("/dev/null: a write after the close of its number %s; after a dup2 of a pipe onto it %s, the pipe reads %s bytes \"%s\"\n",
           rc(r1, x1, e1), rc(r2, x2, e2), rc(r3, x3, e3), got);
    close(n);
    close(pipes[0]);
    close(pipes[1]);

    unsigned long missing = 0;
    for (int round = 0; round < 50; round++) {
        race_fd = dup(nul);
        for (int i = 0; i < 16; i++) write(race_fd, buf, 8);
        if (pipe(pipes) < 0) {
            printf("pipe: %s\n", ename(errno));
            return 1;
        }
        /* The read end does not block, so the main thread can empty the pipe while it waits for
         * the writer's end: a full pipe never holds the writer past the stop. */
        fcntl(pipes[0], F_SETFL, fcntl(pipes[0], F_GETFL) | O_NONBLOCK);
        memset(seen, 0, sizeof seen);
        atomic_store(&seq, 0);
        atomic_store(&stop, 0);
        atomic_store(&done, 0);
        pthread_t t;
        int pe = pthread_create(&t, NULL, writer, NULL);
        if (pe != 0) {
            printf("pthread_create: %s\n", ename(pe));
            return 1;
        }
        while (atomic_load(&seq) < 200 && !atomic_load(&done)) sched_yield();
        dup2(pipes[1], race_fd);
        unsigned long long v = atomic_load(&seq);
        while (atomic_load(&seq) < v + 100 && !atomic_load(&done)) sched_yield();
        atomic_store(&stop, 1);
        while (!atomic_load(&done)) {
            drain(pipes[0]);
            sched_yield();
        }
        pthread_join(t, NULL);
        unsigned long long end = atomic_load(&seq);
        drain(pipes[0]);
        for (unsigned long long s = v + 1; s < end && s < 65536; s++)
            if (!seen[s]) missing++;
        close(race_fd);
        close(pipes[0]);
        close(pipes[1]);
    }
    printf("a dup2 of a pipe onto a sink's number while another thread writes it, 50 rounds: %lu writes that began after it did not reach the pipe\n",
           missing);
    return 0;
}
C
if ! gcc -w -O1 -pthread -o "$d/answer" "$d/answer.c" 2>"$d/gcc.txt"; then
    printf 'gcc: %s\n' "$(head -c 300 "$d/gcc.txt")"
    exit 1
fi
"$d/answer" "$d"
