# census: compare=output
# Blocking writes to a stream socket that is full, which the sentry leaves to one send of the guest
# kernel and goes on from the bytes that moved. On a Unix pair and on TCP over the loopback: 64
# writes of 64 KiB to a slow reader, each of which answers its whole count while the reader gets
# every byte once, in order. On a small Unix pair, a write that blocks with a part sent while the
# reader closes answers the part with no SIGPIPE, and the next write answers EPIPE with one. On a
# small TCP pair, a write that blocks with a part sent while the peer resets the connection answers
# the part and leaves the reset to the next call (ECONNRESET with no SIGPIPE, or SO_ERROR once).
# Each line is an answer, never a time or the size of a part.
d=$(mktemp -d) || exit 1
trap 'rm -rf "$d"' EXIT
cat > "$d/sockwrite.c" <<'C'
#define _GNU_SOURCE
#include <arpa/inet.h>
#include <errno.h>
#include <netinet/in.h>
#include <pthread.h>
#include <signal.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <unistd.h>

#define PART_BYTES 524288

static atomic_int sigpipes;
static unsigned char part[PART_BYTES];

static void on_pipe(int s) {
    (void)s;
    atomic_fetch_add(&sigpipes, 1);
}

static const char *ename(int e) {
    const char *n = strerrorname_np(e);
    return n ? n : "EUNKNOWN";
}

/* W: a write's result. */
static const char *W(long r, int e) { return r >= 0 ? "a count" : ename(e); }

/* PART: the result of the blocked write of 524,288 bytes. */
static const char *PART(long r, int e) {
    if (r < 0) return ename(e);
    if (r == 0) return "nothing";
    return r < PART_BYTES ? "a part" : "all of it";
}

/* sv[0] is the writer's end, sv[1] the reader's. */
static int unix_pair(int sv[2], int small) {
    int v = 4096;
    if (socketpair(AF_UNIX, SOCK_STREAM, 0, sv) < 0) return -1;
    if (small && setsockopt(sv[0], SOL_SOCKET, SO_SNDBUF, &v, sizeof v) < 0) return -1;
    return 0;
}

/* A listener on 127.0.0.1 with a port the kernel picks; sv[0] connects, sv[1] is accepted. */
static int tcp_pair(int sv[2], int small) {
    int one = 1, v = 4096, l = socket(AF_INET, SOCK_STREAM, 0);
    struct sockaddr_in sa;
    socklen_t len = sizeof sa;
    memset(&sa, 0, sizeof sa);
    sa.sin_family = AF_INET;
    sa.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    if (l < 0 || setsockopt(l, SOL_SOCKET, SO_REUSEADDR, &one, sizeof one) < 0) return -1;
    if (small && setsockopt(l, SOL_SOCKET, SO_RCVBUF, &v, sizeof v) < 0) return -1;
    if (bind(l, (struct sockaddr *)&sa, sizeof sa) < 0 || listen(l, 1) < 0 ||
        getsockname(l, (struct sockaddr *)&sa, &len) < 0)
        return -1;
    sv[0] = socket(AF_INET, SOCK_STREAM, 0);
    if (sv[0] < 0) return -1;
    if (small && setsockopt(sv[0], SOL_SOCKET, SO_SNDBUF, &v, sizeof v) < 0) return -1;
    if (connect(sv[0], (struct sockaddr *)&sa, sizeof sa) < 0) return -1;
    sv[1] = accept(l, NULL, NULL);
    if (sv[1] < 0) return -1;
    close(l);
    return 0;
}

static unsigned char at(unsigned long o) { return (unsigned char)((o * 7) % 251); }

struct stream { int fd, shorts, fails; };

static void *stream_writer(void *arg) {
    struct stream *s = arg;
    unsigned char *chunk = malloc(65536);
    for (unsigned long i = 0; chunk && i < 64; i++) {
        for (unsigned long j = 0; j < 65536; j++) chunk[j] = at(i * 65536 + j);
        long r = write(s->fd, chunk, 65536);
        if (r < 0) s->fails++;
        else if (r != 65536) s->shorts++;
    }
    free(chunk);
    shutdown(s->fd, SHUT_WR);
    return NULL;
}

static void slow_reader(const char *kind, int tcp) {
    int sv[2];
    if ((tcp ? tcp_pair(sv, 0) : unix_pair(sv, 0)) < 0) {
        printf("pair: %s\n", ename(errno));
        return;
    }
    struct stream s = {sv[0], 0, 0};
    pthread_t t;
    pthread_create(&t, NULL, stream_writer, &s);
    static unsigned char buf[32768];
    unsigned long total = 0, wrong = 0;
    for (;;) {
        long r = read(sv[1], buf, sizeof buf);
        if (r <= 0) break;
        for (long j = 0; j < r; j++)
            if (buf[j] != at(total + (unsigned long)j)) wrong++;
        total += (unsigned long)r;
        if (total < 2097152) usleep(1000);
    }
    pthread_join(t, NULL);
    printf("%s, 64 writes of 64 KiB to a slow reader: %lu bytes read, %lu wrong, %d short writes, %d failed writes\n",
           kind, total, wrong, s.shorts, s.fails);
    close(sv[0]);
    close(sv[1]);
}

struct blocked { int fd; long r; int e; };

static void *blocked_writer(void *arg) {
    struct blocked *b = arg;
    b->r = write(b->fd, part, PART_BYTES);
    b->e = errno;
    return NULL;
}

static void unix_close(void) {
    int sv[2];
    atomic_store(&sigpipes, 0);
    if (unix_pair(sv, 1) < 0) {
        printf("pair: %s\n", ename(errno));
        return;
    }
    struct blocked b = {sv[0], 0, 0};
    pthread_t t;
    pthread_create(&t, NULL, blocked_writer, &b);
    usleep(300000);
    static char buf[8192];
    long got = read(sv[1], buf, sizeof buf);
    usleep(200000);
    close(sv[1]);
    pthread_join(t, NULL);
    printf("unix, a write that blocks while its reader reads %s and closes: %s, %d SIGPIPE\n",
           got > 0 ? "some" : "nothing", PART(b.r, b.e), atomic_load(&sigpipes));
    long r = write(sv[0], "x", 1);
    int e = errno;
    printf("unix, the next write: %s, %d SIGPIPE\n", W(r, e), atomic_load(&sigpipes));
    close(sv[0]);
}

static void tcp_reset(int so_error) {
    int sv[2];
    atomic_store(&sigpipes, 0);
    if (tcp_pair(sv, 1) < 0) {
        printf("pair: %s\n", ename(errno));
        return;
    }
    struct blocked b = {sv[0], 0, 0};
    pthread_t t;
    pthread_create(&t, NULL, blocked_writer, &b);
    usleep(300000);
    struct linger lg = {1, 0};
    setsockopt(sv[1], SOL_SOCKET, SO_LINGER, &lg, sizeof lg);
    close(sv[1]);
    pthread_join(t, NULL);
    printf("tcp, a write that blocks while its peer resets the connection: %s, %d SIGPIPE\n",
           PART(b.r, b.e), atomic_load(&sigpipes));
    for (int i = 0; so_error && i < 2; i++) {
        int err = 0;
        socklen_t len = sizeof err;
        int g = getsockopt(sv[0], SOL_SOCKET, SO_ERROR, &err, &len);
        printf("tcp, SO_ERROR %s: %s\n", i ? "again" : "after it", g < 0 ? ename(errno) : err ? ename(err) : "0");
    }
    for (int i = 1; i <= 2; i++) {
        long r = write(sv[0], "x", 1);
        int e = errno;
        printf("tcp, write %d after it: %s, %d SIGPIPE\n", i, W(r, e), atomic_load(&sigpipes));
    }
    close(sv[0]);
}

int main(void) {
    setvbuf(stdout, NULL, _IOLBF, 0);
    struct sigaction sa;
    memset(&sa, 0, sizeof sa);
    sa.sa_handler = on_pipe;
    sigemptyset(&sa.sa_mask);
    sigaction(SIGPIPE, &sa, NULL);
    slow_reader("unix", 0);
    slow_reader("tcp", 1);
    unix_close();
    tcp_reset(0);
    tcp_reset(1);
    return 0;
}
C
if ! gcc -w -O1 -pthread -o "$d/sockwrite" "$d/sockwrite.c" 2>"$d/gcc.txt"; then
    printf 'gcc: %s\n' "$(head -c 300 "$d/gcc.txt")"
    exit 1
fi
"$d/sockwrite"
