# census: compare=output binds=nas
# Reads of one file on NFS and one on FUSE, the two kinds of remote file system that the guest serves itself
# for this workload (an `rclone serve nfs` mounted at /srv/nas, an `rclone mount` at /srv/fuse). For each:
# 2,048 sequential and 256 positioned reads of `big` (byte o is o*7 mod 251), its seeks and its stat; a
# file that grows by the write of another descriptor while the first reads it; a read that waits for its
# server, stopped meanwhile, while a SIGUSR1 comes (with and without SA_RESTART), which must return the
# file's bytes only after the server goes on; and whether a process whose read waits for the stopped
# server ends before the server goes on, at a SIGKILL, at the exit of its first thread and at an exec of
# it (NFS: at once; FUSE: only after the daemon answers the flush of the close).
#
# The harness's watcher serves the requests: an empty /tmp/nas-stop-<server> stops the server and is
# answered by /tmp/nas-stopped-<server>; /tmp/nas-cont-<server> lets it go on; /tmp/nas-count-<tag> is
# answered by /tmp/nas-count-<tag>.txt, whose first line is the sentry's count of exits for system calls,
# or `native`. The counts and the raw results of the waiting reads go to /tmp/nas-observe, which the gate
# never compares. Every output line is an answer of the kernel, never a time or an id.

if [ ! -e /tmp/nas-ready ]; then
  echo "no NAS server in this guest"
  exit 0
fi

d=$(mktemp -d /tmp/nas-probe.XXXXXX) || exit 1
trap 'rm -rf "$d"' EXIT

cat > "$d/nas-probe.c" <<'C'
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
#include <sys/stat.h>
#include <sys/types.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

#define PAGE 4096
#define BIG_SIZE 67108864LL

static unsigned char *buf; /* the one buffer of 65,536 bytes that takes every read */
static const char *dir, *server;
static int on_fuse;

static const char *ename(int e) {
    static char other[32];
    const char *n = strerrorname_np(e);
    if (n) return n;
    snprintf(other, sizeof other, "E%d", e);
    return other;
}

static void sleep_ms(long ms) {
    struct timespec t = { ms / 1000, (ms % 1000) * 1000000L };
    while (nanosleep(&t, &t) != 0 && errno == EINTR) continue;
}

static int open_in(const char *name, int flags) {
    char path[4096];
    snprintf(path, sizeof path, "%s/%s", dir, name);
    return open(path, flags);
}

/* Pattern P7: the byte at file offset o is (o * 7) mod 251. */
static int p7_ok(const unsigned char *b, long long off, long long n) {
    unsigned v = (unsigned)((off % 251) * 7 % 251);
    for (long long i = 0; i < n; i++, v = (v + 7) % 251)
        if (b[i] != v) return 0;
    return 1;
}

/* The generator: x starts at 1; each step gives an offset below size - 4096. */
static long long next_offset(uint64_t *x, long long size) {
    *x = *x * 6364136223846793005ULL + 1442695040888963407ULL;
    return (long long)((*x >> 20) % (uint64_t)(size - PAGE));
}

/* The hash: 64-bit FNV-1a. */
static uint64_t fnv(uint64_t h, const unsigned char *b, size_t n) {
    for (size_t i = 0; i < n; i++) h = (h ^ b[i]) * 1099511628211ULL;
    return h;
}

/* A request is an empty file in /tmp that the watcher of the harness serves. */
static void request(const char *kind, const char *what) {
    char path[256];
    snprintf(path, sizeof path, "/tmp/nas-%s-%s", kind, what);
    int f = open(path, O_CREAT | O_WRONLY, 0666);
    if (f >= 0) close(f);
}

static void cont_server(void) { request("cont", server); }

/* A stop request, then a look for its answer every 10 ms, at most 1,000 times. */
static int stop_server(void) {
    char ans[256];
    snprintf(ans, sizeof ans, "/tmp/nas-stopped-%s", server);
    /* The answer of an earlier stop goes with its continue; never take it for this one. */
    for (int i = 0; i < 1000 && access(ans, F_OK) == 0; i++) sleep_ms(10);
    request("stop", server);
    for (int i = 0; i < 1000; i++, sleep_ms(10))
        if (access(ans, F_OK) == 0) return 0;
    printf("the server did not stop\n");
    cont_server(); /* a stop that comes late must not keep the server stopped */
    return -1;
}

/* A count request, then the first line of its answer, or `no answer`. */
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

/* One open for appending, one line and one close for each line of the .observe file. */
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

/* The waiting read: a second thread reads a part of `cold` that the stopped server must send. */
static volatile sig_atomic_t handled;
static atomic_int continued;
static void on_usr1(int sig) { (void)sig; handled++; }

struct waiter { int fd; long long r; int e, continued; };

static void *waiting_read_thread(void *p) {
    struct waiter *w = p;
    w->r = read(w->fd, buf, PAGE);
    w->e = errno;
    w->continued = atomic_load(&continued);
    return NULL;
}

static int waiting_read(int restart, long long at) {
    struct sigaction sa;
    memset(&sa, 0, sizeof sa);
    sa.sa_handler = on_usr1;
    sigemptyset(&sa.sa_mask);
    sa.sa_flags = restart ? SA_RESTART : 0;
    sigaction(SIGUSR1, &sa, NULL);
    handled = 0;
    atomic_store(&continued, 0);

    int c = open_in("cold", O_RDONLY);
    for (int i = 0; i < 8; i++) (void)!read(c, buf, PAGE);
    lseek(c, at, SEEK_SET);
    if (stop_server() != 0) { close(c); return -1; }
    struct waiter w = { c, -1, 0, 0 };
    pthread_t t;
    int rc = pthread_create(&t, NULL, waiting_read_thread, &w);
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

    char answer[128], raw[64], line[512];
    if (w.r < 0) snprintf(raw, sizeof raw, "%lld %s", w.r, ename(w.e));
    else snprintf(raw, sizeof raw, "%lld", w.r);
    if ((w.r == PAGE && p7_ok(buf, at, PAGE)) || (on_fuse && w.r < 0 && w.e == EINTR))
        snprintf(answer, sizeof answer, "the file's 4096 bytes");
    else
        snprintf(answer, sizeof answer, "%s", raw);
    printf("a read that waits for the stopped server (SA_RESTART %d): %s, the handler ran %d time(s), "
           "it returned after the server went on: %s\n",
           restart, answer, (int)handled, w.continued == 1 ? "yes" : "no");
    snprintf(line, sizeof line, "%s, a read that waits for the stopped server (SA_RESTART %d): it returned %s\n",
             server, restart, raw);
    observe(line);
    close(c);
    return 0;
}

/* The end check: a child whose read waits for the stopped server, ended in one of three ways. */
enum { BY_KILL, BY_EXIT, BY_EXEC };
struct child_arg { long long at; int ready, go; };

static void *child_waiting_thread(void *p) {
    struct child_arg *a = p;
    char b = 1;
    int c = open_in("cold", O_RDONLY);
    for (int i = 0; i < 8; i++) (void)!read(c, buf, PAGE);
    lseek(c, a->at, SEEK_SET);
    (void)!write(a->ready, &b, 1);
    (void)!read(a->go, &b, 1);
    (void)!read(c, buf, PAGE);
    return NULL;
}

static int end_check(int how, long long at, const char **end) {
    int ready[2], go[2], act[2];
    char b = 1;
    if (pipe(ready) != 0 || pipe(go) != 0 || pipe(act) != 0) {
        printf("pipe: %s\n", ename(errno));
        fflush(stdout);
        exit(1);
    }
    fflush(stdout);
    pid_t child = fork();
    if (child < 0) {
        printf("fork: %s\n", ename(errno));
        fflush(stdout);
        exit(1);
    }
    if (child == 0) {
        close(ready[0]); close(go[1]); close(act[1]);
        struct child_arg a = { at, ready[1], go[0] };
        if (how == BY_KILL) {
            child_waiting_thread(&a); /* the child's one thread is the waiting thread */
            _exit(0);
        }
        pthread_t t;
        if (pthread_create(&t, NULL, child_waiting_thread, &a) != 0) _exit(2);
        (void)!read(act[0], &b, 1);
        if (how == BY_EXIT) _exit(0);
        execl("/bin/true", "true", (char *)NULL);
        _exit(127);
    }
    /* The child's ends close here too, so a child that dies early never blocks the parent. */
    close(ready[1]); close(go[0]); close(act[0]);
    (void)!read(ready[0], &b, 1);
    if (stop_server() != 0) {
        kill(child, SIGKILL);
        waitpid(child, NULL, 0);
        close(ready[0]); close(go[1]); close(act[1]);
        return -1;
    }
    (void)!write(go[1], &b, 1);
    sleep_ms(300);
    if (how == BY_KILL) kill(child, SIGKILL);
    else (void)!write(act[1], &b, 1);

    *end = NULL;
    for (int i = 0; i < 200 && !*end; i++, sleep_ms(10))
        if (waitpid(child, NULL, WNOHANG) == child) *end = "it ended while the server stayed stopped";
    cont_server();
    for (int i = 0; i < 1000 && !*end; i++, sleep_ms(10))
        if (waitpid(child, NULL, WNOHANG) == child) *end = "it ended only after the server went on";
    if (!*end) {
        *end = "it did not end within 10 s after the server went on";
        kill(child, SIGKILL);
        waitpid(child, NULL, WNOHANG);
    }
    close(ready[0]); close(go[1]); close(act[1]);
    return 0;
}

int main(int argc, char **argv) {
    if (argc < 3) return 2;
    dir = argv[1];
    server = argv[2];
    on_fuse = strcmp(server, "fuse") == 0;
    setvbuf(stdout, NULL, _IOLBF, 0); /* a buffer that is flushed again before each fork */
    signal(SIGPIPE, SIG_IGN);
    if (!(buf = aligned_alloc(PAGE, 65536))) return 2;
    struct stat st;

    printf("== %s\n", server);
    int fd = open_in("big", O_RDONLY);
    if (fd < 0) {
        printf("open big: %s\n", ename(errno));
        return 1;
    }

    char seq0[128], seq1[128], pos1[128];
    count("seq0", seq0, sizeof seq0);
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
    count("seq1", seq1, sizeof seq1);
    printf("sequential reads: %lld bytes, %d pages differ\n", bytes, bad);
    observe_count("2,048 sequential reads", seq0, seq1);

    uint64_t x = 1, h = 14695981039346656037ULL;
    for (int i = 0; i < 256; i++) {
        long long at = next_offset(&x, BIG_SIZE);
        ssize_t r = pread(fd, buf, PAGE, at);
        if (r != PAGE) {
            int e = errno;
            printf("pread at %lld: %zd%s%s\n", at, r, r < 0 ? " " : "", r < 0 ? ename(e) : "");
            break;
        }
        if (!p7_ok(buf, at, PAGE)) bad++;
        h = fnv(h, buf, PAGE);
    }
    count("pos1", pos1, sizeof pos1);
    printf("positioned reads: %d pages differ, hash %016llx\n", bad, (unsigned long long)h);
    observe_count("256 positioned reads", seq1, pos1);

    printf("pread past the end: %zd\n", pread(fd, buf, PAGE, BIG_SIZE));

    long long se = lseek(fd, 0, SEEK_END);
    long long sc = lseek(fd, 0, SEEK_CUR);
    long long sd = lseek(fd, 4096, SEEK_DATA);
    long long sh = lseek(fd, 0, SEEK_HOLE);
    long long ss = lseek(fd, 100, SEEK_SET);
    printf("seek: end %lld, current %lld, data %lld, hole %lld, set %lld\n", se, sc, sd, sh, ss);

    ssize_t r10 = read(fd, buf, 10);
    printf("read after a seek to 100: %zd bytes, %s\n", r10, r10 == 10 && p7_ok(buf, 100, 10) ? "the file's" : "WRONG");
    lseek(fd, 0, SEEK_END);
    printf("read at the end: %zd\n", read(fd, buf, PAGE));

    int fs = fstat(fd, &st), fe = errno;
    printf("fstat: %s, size %lld, regular %d\n", fs == 0 ? "ok" : ename(fe), fs == 0 ? (long long)st.st_size : -1LL,
           fs == 0 && S_ISREG(st.st_mode) ? 1 : 0);
    close(fd);

    /* A file that grows by another descriptor's write while the first reads it. */
    int reader = open_in("grow", O_RDONLY);
    int writer = open_in("grow", O_WRONLY | O_APPEND);
    for (int i = 0; i < 8; i++) (void)!read(reader, buf, 1024);
    memset(buf, 'g', PAGE);
    printf("append of 4096 bytes: %zd\n", write(writer, buf, PAGE));
    printf("the reader's fstat: size %lld\n", fstat(reader, &st) == 0 ? (long long)st.st_size : -1LL);
    memset(buf, 0, 8192);
    ssize_t nr = read(reader, buf, 8192);
    int g = 0;
    for (ssize_t i = 0; i < nr; i++) g += buf[i] == 'g';
    printf("the reader's next read: %zd bytes, %d of them the appended\n", nr, g);
    close(reader);
    close(writer);

    if (waiting_read(1, 41943040LL) != 0) return 1; /* at 40 MiB */
    if (waiting_read(0, 54525952LL) != 0) return 1; /* at 52 MiB */

    const char *end;
    if (end_check(BY_KILL, 60817408LL, &end) != 0) return 1; /* at 58 MiB */
    printf("a process whose read waits for the stopped server, at a SIGKILL: %s\n", end);
    if (end_check(BY_EXIT, 62914560LL, &end) != 0) return 1; /* at 60 MiB */
    printf("a process whose other thread's read waits for the stopped server, at the exit of its first thread: %s\n",
           end);
    if (end_check(BY_EXEC, 65011712LL, &end) != 0) return 1; /* at 62 MiB */
    printf("a process whose other thread's read waits for the stopped server, at an exec of its first thread: %s\n",
           end);
    return 0;
}
C

if ! gcc -w -O1 -pthread -o "$d/nas-probe" "$d/nas-probe.c" 2>"$d/gcc.err"; then
  echo "gcc: $(head -c 300 "$d/gcc.err")"
  exit 1
fi

# NFS first, then FUSE; both run even when the first ends early, and the script then exits with 1.
rc=0
"$d/nas-probe" /srv/nas nfs || rc=1
"$d/nas-probe" /srv/fuse fuse || rc=1
exit $rc
