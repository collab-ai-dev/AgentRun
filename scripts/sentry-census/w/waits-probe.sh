# census: compare=output
# The arguments behind the pointers of select, pselect6, poll, ppoll, sendmsg and recvmsg, put where
# a kernel must read and write them with care: a set, a timeout and a message header in the last
# bytes of a mapping whose next page has no access, a set longer than FD_SETSIZE bits, three sets at
# once, a set and an array that the program may read and not write, the time left of a wait, and a
# poll and a select of 5 to 1,100 descriptors with a closed one and a negative one among them. The
# C library's select and pselect copy the timeout to their stack, so every wait is a raw call. Each
# line is a count, a set, an errno name or a verdict; the program runs once per section.
d=$(mktemp -d)
trap 'rm -rf "$d"' EXIT
cat > "$d/waits.c" <<'C'
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include <sys/mman.h>
#include <sys/socket.h>
#include <sys/syscall.h>
#include <sys/time.h>
#include <sys/uio.h>

static int err;
#define CALL(...) ({ long r_ = syscall(__VA_ARGS__); err = errno; r_; })
#define SELECT(n, r, w, e, t) CALL(SYS_select, (n), (r), (w), (e), (t))
#define PSELECT6(n, r, w, e, t) CALL(SYS_pselect6, (n), (r), (w), (e), (t), NULL)

static const char *ename(int e) {
    static char buf[16];
    const char *n = strerrorname_np(e);
    if (n) return n;
    snprintf(buf, sizeof buf, "E%d", e);
    return buf;
}
static const char *rp(long r) { return r >= 0 ? "ok" : ename(err); }

/* Two pages to read and write, the second then set to no access: returns the second page. */
static char *edge(void) {
    char *p = mmap(NULL, 8192, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    if (p == MAP_FAILED || mprotect(p + 4096, 4096, PROT_NONE)) exit(2);
    return p + 4096;
}
/* A set is bytes: the bit of fd is bit fd % 8 of byte fd / 8. */
static void bit(unsigned char *s, int fd) { s[fd / 8] |= 1u << (fd % 8); }
static int has(const unsigned char *s, int fd) { return (s[fd / 8] >> (fd % 8)) & 1; }
static const char *left_tv(const struct timeval *t) {
    return t->tv_sec == 0 && t->tv_usec > 0 && t->tv_usec <= 50000 ? "in the timeout" : "not in it";
}

static void sets(void) {
    int p[2];
    unsigned char *rs = (unsigned char *)(edge() - 8);
    struct timeval *tv = (struct timeval *)(edge() - sizeof(struct timeval));
    struct timespec *ts = (struct timespec *)(edge() - sizeof(struct timespec));
    long r;
    if (pipe(p)) exit(2);

    memset(rs, 0, 8); bit(rs, p[0]); tv->tv_sec = 0; tv->tv_usec = 0;
    r = SELECT(p[0] + 1, rs, NULL, NULL, tv);
    printf("select, nothing to read: %ld, the set %d\n", r, has(rs, p[0]));
    if (write(p[1], "x", 1) != 1) exit(2);
    memset(rs, 0, 8); bit(rs, p[0]);
    r = SELECT(p[0] + 1, rs, NULL, NULL, tv);
    printf("select, a byte to read: %ld, the set %d\n", r, has(rs, p[0]));
    memset(rs, 0, 8); bit(rs, p[0]); ts->tv_sec = 0; ts->tv_nsec = 0;
    r = PSELECT6(p[0] + 1, rs, NULL, NULL, ts);
    printf("pselect6, a byte to read: %ld, the set %d\n", r, has(rs, p[0]));

    unsigned char rd[8] = {0}, wr[8] = {0}, ex[8] = {0};
    bit(rd, p[0]); bit(rd, p[1]); bit(wr, p[0]); bit(wr, p[1]); bit(ex, p[0]); bit(ex, p[1]);
    r = SELECT(p[1] + 1, rd, wr, ex, tv);
    printf("select, three sets: %ld, read %d%d write %d%d exceptional %d%d\n", r, has(rd, p[0]), has(rd, p[1]),
           has(wr, p[0]), has(wr, p[1]), has(ex, p[0]), has(ex, p[1]));
    unsigned char both[8] = {0};
    bit(both, p[0]); bit(both, p[1]);
    r = SELECT(p[1] + 1, both, both, NULL, tv);
    printf("select, one set twice: %ld\n", r);

    unsigned char *wide = (unsigned char *)(edge() - 128);
    memset(wide, 0, 128); bit(wide, p[0]);
    r = SELECT(1024, wide, NULL, NULL, tv);
    printf("select, 1,024 bits: %ld, the set %d\n", r, has(wide, p[0]));
    if (dup2(p[0], 1080) < 0) {
        printf("dup2 to 1080: %s\n", ename(errno));
        exit(1);
    }
    unsigned char *wider = (unsigned char *)(edge() - 136);
    memset(wider, 0, 136); bit(wider, p[0]); bit(wider, 1080);
    r = SELECT(1088, wider, NULL, NULL, tv);
    printf("select, 1,088 bits: %ld, the set %d%d\n", r, has(wider, p[0]), has(wider, 1080));

    memset(rs, 0, 8); bit(rs, p[0]); tv->tv_sec = 0; tv->tv_usec = 50000;
    r = SELECT(p[0] + 1, rs, NULL, NULL, tv);
    printf("select, 50 ms and a byte to read: %ld, time left %s\n", r, left_tv(tv));
    char c;
    if (read(p[0], &c, 1) != 1) exit(2);
    memset(rs, 0, 8); bit(rs, p[0]); ts->tv_sec = 0; ts->tv_nsec = 20000000;
    r = PSELECT6(p[0] + 1, rs, NULL, NULL, ts);
    printf("pselect6, 20 ms and nothing to read: %ld, the set %d, time left %ld.%09ld\n", r, has(rs, p[0]),
           (long)ts->tv_sec, (long)ts->tv_nsec);
}

static void readonly(void) {
    int p[2];
    long r;
    if (pipe(p) || write(p[1], "x", 1) != 1) exit(2);
    unsigned char *page = mmap(NULL, 4096, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    if (page == MAP_FAILED) exit(2);
    bit(page, p[0]);
    struct pollfd *array = (struct pollfd *)(page + 1024);
    array->fd = p[0]; array->events = POLLIN;
    if (mprotect(page, 4096, PROT_READ)) exit(2);
    struct timeval tv = {0, 0};
    struct timespec ts = {0, 0};

    r = SELECT(p[0] + 1, page, NULL, NULL, &tv);
    printf("select, a set it may not write: %s\n", rp(r));
    tv.tv_sec = 0; tv.tv_usec = 50000;
    r = SELECT(p[0] + 1, page, NULL, NULL, &tv);
    printf("select, the same with 50 ms: %s, time left %s\n", rp(r), left_tv(&tv));
    ts.tv_sec = 0; ts.tv_nsec = 0;
    r = PSELECT6(p[0] + 1, page, NULL, NULL, &ts);
    printf("pselect6, a set it may not write: %s\n", rp(r));
    r = CALL(SYS_poll, array, 1, 0);
    printf("poll, an array it may not write: %s\n", rp(r));
    r = CALL(SYS_poll, array, 1, 50);
    printf("poll, the same with 50 ms: %s\n", rp(r));
    ts.tv_sec = 0; ts.tv_nsec = 50000000;
    r = CALL(SYS_ppoll, array, 1, &ts, NULL, 8);
    printf("ppoll, the same with 50 ms: %s, time left %s\n", rp(r),
           ts.tv_sec == 0 && ts.tv_nsec > 0 && ts.tv_nsec <= 50000000 ? "in the timeout" : "not in it");
    char c;
    r = CALL(SYS_read, p[0], &c, 1);
    printf("the byte is still to read: %ld\n", r);
}

static void many(void) {
    static const int counts[] = {4, 5, 256, 257, 1100};
    int p[2];
    if (pipe(p)) exit(2);
    for (unsigned k = 0; k < sizeof counts / sizeof counts[0]; k++) {
        int n = counts[k], first = 20, closed = first + n / 2;
        for (int fd = first; fd < first + n; fd++) {
            if (fd != closed && dup2(p[1], fd) < 0) {
                printf("dup2 to %d: %s\n", fd, ename(errno));
                exit(1);
            }
        }
        struct pollfd *array = calloc(n + 1, sizeof *array);
        if (!array) exit(2);
        for (int i = 0; i < n; i++) array[i] = (struct pollfd){ first + i, POLLOUT, -1 };
        array[n] = (struct pollfd){ -1, POLLOUT, -1 };
        long r = CALL(SYS_poll, array, n + 1, 0);
        int writable = 0, nval = 0, none = 0, other = 0;
        for (int i = 0; i <= n; i++) {
            if (array[i].revents == POLLOUT) writable++;
            else if (array[i].revents == POLLNVAL) nval++;
            else if (array[i].revents == 0) none++;
            else other++;
        }
        printf("poll of %d: %ld, writable %d, not open %d, no event %d, other %d, the closed one %s\n", n + 1, r,
               writable, nval, none, other, array[n / 2].revents == POLLNVAL ? "not open" : "other");
        free(array);

        unsigned char set[160] = {0};
        for (int fd = first; fd < first + n; fd++)
            if (fd != closed) bit(set, fd);
        struct timeval tv = {0, 0};
        r = SELECT(first + n, NULL, set, NULL, &tv);
        int bits = 0;
        for (int fd = 0; fd < first + n; fd++) bits += has(set, fd);
        printf("select of %d: %ld, bits %d\n", n - 1, r, bits);
        bit(set, closed);
        r = SELECT(first + n, NULL, set, NULL, &tv);
        printf("select with the closed one: %s\n", rp(r));
        for (int fd = first; fd < first + n; fd++)
            if (fd != closed) close(fd);
    }
}

static void messages(void) {
    int s[2], q[2];
    char out[8] = "abcdefg", in[8];
    long r;
    if (socketpair(AF_UNIX, SOCK_STREAM, 0, s)) exit(2);

    struct iovec two[2] = { { out, 3 }, { out + 3, 4 } };
    struct msghdr h = { .msg_iov = two, .msg_iovlen = 2 };
    printf("sendmsg, two buffers: %ld\n", (long)sendmsg(s[0], &h, 0));
    memset(in, 0, sizeof in);
    struct iovec back[2] = { { in, 2 }, { in + 2, 5 } };
    struct msghdr g = { .msg_iov = back, .msg_iovlen = 2 };
    r = recvmsg(s[1], &g, 0);
    printf("recvmsg, two buffers: %ld, %.7s, flags %d\n", r, in, g.msg_flags);

    struct msghdr *eh = (struct msghdr *)(edge() - sizeof(struct msghdr));
    struct iovec one = { out, 7 };
    memset(eh, 0, sizeof *eh); eh->msg_iov = &one; eh->msg_iovlen = 1;
    r = CALL(SYS_sendmsg, s[0], eh, 0);
    printf("sendmsg, a header at the end of a mapping: %ld\n", r);
    memset(in, 0, sizeof in);
    one.iov_base = in; one.iov_len = 7;
    memset(eh, 0, sizeof *eh); eh->msg_iov = &one; eh->msg_iovlen = 1;
    r = CALL(SYS_recvmsg, s[1], eh, 0);
    printf("recvmsg, a header at the end of a mapping: %ld, %.7s\n", r, in);

    /* A descriptor in a control message; the read end never blocks, so a lost descriptor shows as -1. */
    if (pipe(q)) exit(2);
    fcntl(q[0], F_SETFL, O_NONBLOCK);
    union { char buf[CMSG_SPACE(sizeof(int))]; struct cmsghdr align; } ctl, ctl2;
    char byte = 'm';
    struct iovec b1 = { &byte, 1 };
    struct msghdr m = { .msg_iov = &b1, .msg_iovlen = 1, .msg_control = ctl.buf, .msg_controllen = sizeof ctl.buf };
    struct cmsghdr *c = CMSG_FIRSTHDR(&m);
    c->cmsg_level = SOL_SOCKET; c->cmsg_type = SCM_RIGHTS; c->cmsg_len = CMSG_LEN(sizeof(int));
    memcpy(CMSG_DATA(c), &q[1], sizeof(int));
    printf("sendmsg, a descriptor: %ld\n", (long)sendmsg(s[0], &m, 0));
    char got1;
    struct iovec b2 = { &got1, 1 };
    memset(&ctl2, 0, sizeof ctl2);
    struct msghdr m2 = { .msg_iov = &b2, .msg_iovlen = 1, .msg_control = ctl2.buf, .msg_controllen = sizeof ctl2.buf };
    r = recvmsg(s[1], &m2, 0);
    long wrote = -1, rd;
    struct cmsghdr *c2 = CMSG_FIRSTHDR(&m2);
    if (r >= 0 && c2 && c2->cmsg_level == SOL_SOCKET && c2->cmsg_type == SCM_RIGHTS) {
        int fd;
        memcpy(&fd, CMSG_DATA(c2), sizeof fd);
        wrote = write(fd, "z", 1);
    }
    char z = 0;
    rd = read(q[0], &z, 1);
    printf("recvmsg, a descriptor: %ld, control %zu bytes, a write through it %ld, read back %ld %c\n", r,
           (size_t)m2.msg_controllen, wrote, rd, rd == 1 ? z : '-');

    r = CALL(SYS_sendmsg, s[0], NULL, 0);
    printf("sendmsg, no header: %s\n", rp(r));
    r = CALL(SYS_recvmsg, s[1], edge(), MSG_DONTWAIT);
    printf("recvmsg, a header past the mapping: %s\n", rp(r));
}

int main(int argc, char **argv) {
    setvbuf(stdout, NULL, _IONBF, 0);
    if (argc != 2) return 2;
    if (!strcmp(argv[1], "sets")) sets();
    else if (!strcmp(argv[1], "readonly")) readonly();
    else if (!strcmp(argv[1], "many")) many();
    else if (!strcmp(argv[1], "messages")) messages();
    else return 2;
    return 0;
}
C
gcc -w -O0 -o "$d/waits" "$d/waits.c" || exit 1

run() {
    echo "$1"
    { ( eval "$2" ); } 2>/dev/null
    echo "status $?"
}
run "== sets and timeouts" 'ulimit -n 4096; "$d/waits" sets'
run "== a set and an array that the program may not write" '"$d/waits" readonly'
run "== many descriptors" 'ulimit -n 4096; "$d/waits" many'
run "== messages" '"$d/waits" messages'
