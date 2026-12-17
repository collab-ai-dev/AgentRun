# census: compare=output
# The small arguments behind the pointers of getsockopt, getsockname, getpeername, rt_sigtimedwait,
# capget, sendmmsg, recvmmsg and getrusage, put where a kernel must read and write them with care: a
# length, a set, a timeout or a header in the last bytes of a mapping whose next page has no access,
# a length that is negative or shorter than the answer, an answer's range that the program may read
# and not write, and a capability header whose second word cannot be read. Each check is a raw call;
# each line is a count, an errno name or a verdict that the kernel fixes, so the native run's lines
# are the expected ones. The program runs once per section, each in a subshell with stderr dropped.
d=$(mktemp -d)
trap 'rm -rf "$d"' EXIT
cat > "$d/callargs.c" <<'C'
#define _GNU_SOURCE
#include <errno.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stddef.h>
#include <unistd.h>
#include <sys/mman.h>
#include <sys/resource.h>
#include <sys/socket.h>
#include <sys/syscall.h>
#include <sys/un.h>

static int err;
#define CALL(...) ({ long r_ = syscall(__VA_ARGS__); err = errno; r_; })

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
/* One page that holds n bytes of src at its start, then set to read only. */
static void *ro(const void *src, size_t n) {
    char *p = mmap(NULL, 4096, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    if (p == MAP_FAILED) exit(2);
    memcpy(p, src, n);
    if (mprotect(p, 4096, PROT_READ)) exit(2);
    return p;
}

static void sockets(void) {
    int s[2], p[2], v, e;
    socklen_t four = 4;
    socklen_t *len = (socklen_t *)(edge() - sizeof(socklen_t));
    if (socketpair(AF_UNIX, SOCK_STREAM, 0, s)) exit(2);
    long r;

    v = -1; *len = 4;
    r = CALL(SYS_getsockopt, s[0], SOL_SOCKET, SO_TYPE, &v, len);
    printf("getsockopt, the length at the end of a mapping: %s, type %d, length %u\n", rp(r), v, *len);
    *len = 2; v = -1;
    r = CALL(SYS_getsockopt, s[0], SOL_SOCKET, SO_TYPE, &v, len);
    printf("getsockopt, room for two bytes: %s, length %u, the other bytes %s\n", rp(r), *len,
           ((unsigned)v >> 16) == 0xffff ? "kept" : "written");
    *len = 0xffffffffu;
    r = CALL(SYS_getsockopt, s[0], SOL_SOCKET, SO_TYPE, &v, len);
    printf("getsockopt, a negative length: %s\n", rp(r));
    r = CALL(SYS_getsockopt, s[0], SOL_SOCKET, SO_TYPE, &v, NULL);
    printf("getsockopt, no length: %s\n", rp(r));
    socklen_t four4 = 4;
    r = CALL(SYS_getsockopt, s[0], SOL_SOCKET, SO_TYPE, &v, ro(&four4, sizeof four4));
    printf("getsockopt, a length it may not write: %s\n", rp(r));
    four = 4;
    r = CALL(SYS_getsockopt, s[0], SOL_SOCKET, SO_TYPE, ro(&v, sizeof v), &four);
    printf("getsockopt, a value it may not write: %s\n", rp(r));
    close(s[1]);
    signal(SIGPIPE, SIG_IGN);
    if (write(s[0], "x", 1) < 0) { /* the result is dropped */ }
    e = -1; four = 4;
    r = CALL(SYS_getsockopt, s[0], SOL_SOCKET, SO_ERROR, &e, &four);
    printf("getsockopt, the error after a write to a closed peer: %s, %s\n", rp(r), e == 0 ? "none" : ename(e));

    /* A stream socket bound to the abstract name of a NUL byte and "callargs". */
    int b = socket(AF_UNIX, SOCK_STREAM, 0);
    struct sockaddr_un a, got;
    memset(&a, 0, sizeof a);
    a.sun_family = AF_UNIX;
    memcpy(a.sun_path + 1, "callargs", 8);
    if (b < 0 || bind(b, (struct sockaddr *)&a, offsetof(struct sockaddr_un, sun_path) + 9)) exit(2);

    memset(&got, 0xff, sizeof got); *len = sizeof got;
    r = CALL(SYS_getsockname, b, &got, len);
    printf("getsockname, the length at the end of a mapping: %s, length %u, family %d, name %.8s\n", rp(r), *len,
           got.sun_family, got.sun_path + 1);
    memset(&got, 0xff, sizeof got); *len = 4;
    r = CALL(SYS_getsockname, b, &got, len);
    printf("getsockname, room for four bytes: %s, length %u, the fifth byte %s\n", rp(r), *len,
           ((unsigned char *)&got)[4] == 0xff ? "kept" : "written");
    *len = 0xffffffffu;
    r = CALL(SYS_getsockname, b, &got, len);
    printf("getsockname, a negative length: %s\n", rp(r));
    four = sizeof got;
    r = CALL(SYS_getsockname, b, &got, ro(&four, sizeof four));
    printf("getsockname, a length it may not write: %s\n", rp(r));
    r = CALL(SYS_getsockname, b, ro(&got, 8), &four);
    printf("getsockname, a name it may not write: %s\n", rp(r));
    r = CALL(SYS_getsockname, b, &got, NULL);
    printf("getsockname, no length: %s\n", rp(r));
    *len = sizeof got;
    r = CALL(SYS_getpeername, b, &got, len);
    printf("getpeername, no peer: %s\n", rp(r));
    if (socketpair(AF_UNIX, SOCK_STREAM, 0, p)) exit(2);
    *len = sizeof got;
    r = CALL(SYS_getpeername, p[0], &got, len);
    printf("getpeername, a pair: %s, length %u\n", rp(r), *len);
}

static void signals(void) {
    uint64_t *set = (uint64_t *)(edge() - 8);
    struct timespec *ts = (struct timespec *)(edge() - sizeof(struct timespec));
    sigset_t block;
    siginfo_t info;
    long r;
    sigemptyset(&block);
    sigaddset(&block, SIGUSR1);
    sigaddset(&block, SIGUSR2);
    if (sigprocmask(SIG_BLOCK, &block, NULL)) exit(2);
    *set = 1ull << (SIGUSR1 - 1);
    ts->tv_sec = 0; ts->tv_nsec = 0;

    r = CALL(SYS_rt_sigtimedwait, set, NULL, ts, 8);
    printf("rt_sigtimedwait, nothing pending: %s\n", rp(r));
    kill(getpid(), SIGUSR1);
    memset(&info, 0, sizeof info);
    r = CALL(SYS_rt_sigtimedwait, set, &info, ts, 8);
    printf("rt_sigtimedwait, one pending: %s, the signal %s, from this process %s\n", rp(r),
           r == SIGUSR1 ? "SIGUSR1" : "another", info.si_pid == getpid() ? "yes" : "no");
    ts->tv_sec = 0; ts->tv_nsec = 2000000000;
    r = CALL(SYS_rt_sigtimedwait, set, NULL, ts, 8);
    printf("rt_sigtimedwait, a timeout that is no time: %s\n", rp(r));
    ts->tv_sec = 0; ts->tv_nsec = 20000000;
    r = CALL(SYS_rt_sigtimedwait, set, NULL, ts, 8);
    printf("rt_sigtimedwait, 20 ms and nothing pending: %s\n", rp(r));
    r = CALL(SYS_rt_sigtimedwait, set, NULL, ts, 4);
    printf("rt_sigtimedwait, a set of another size: %s\n", rp(r));
    r = CALL(SYS_rt_sigtimedwait, NULL, NULL, ts, 8);
    printf("rt_sigtimedwait, no set: %s\n", rp(r));
    kill(getpid(), SIGUSR2);
    *set = 1ull << (SIGUSR2 - 1);
    ts->tv_sec = 0; ts->tv_nsec = 0;
    r = CALL(SYS_rt_sigtimedwait, set, ro(&info, 8), ts, 8);
    printf("rt_sigtimedwait, a record it may not write: %s\n", rp(r));
    /* The wait took the signal before the record failed, so nothing is left. */
    r = CALL(SYS_rt_sigtimedwait, set, NULL, ts, 8);
    printf("rt_sigtimedwait, after it: %s\n", rp(r));
}

static void capabilities(void) {
    uint32_t data[6];
    uint32_t *h = (uint32_t *)(edge() - 8);
    uint32_t *v = (uint32_t *)(edge() - 4); /* the pid word of a header here cannot be read */
    long r;

    h[0] = 0x20080522; h[1] = 0; memset(data, 0xff, sizeof data);
    r = CALL(SYS_capget, h, data);
    printf("capget, the header at the end of a mapping: %s, the sixth word %s\n", rp(r),
           data[5] == 0xffffffffu ? "kept" : "written");
    h[0] = 0x19980330; h[1] = 0; memset(data, 0xff, sizeof data);
    r = CALL(SYS_capget, h, data);
    printf("capget, the first version: %s, the fourth word %s\n", rp(r), data[3] == 0xffffffffu ? "kept" : "written");
    *v = 0x20080522;
    r = CALL(SYS_capget, v, data);
    printf("capget, a version with no thread behind it: %s\n", rp(r));
    *v = 0x1234;
    r = CALL(SYS_capget, v, data);
    printf("capget, an unknown version with no thread behind it: %s, the version back %x\n", rp(r), *v);
    *v = 0x1234;
    r = CALL(SYS_capget, v, NULL);
    printf("capget, the same with no sets: %s, the version back %x\n", rp(r), *v);
    h[0] = 0x20080522; h[1] = (uint32_t)-1;
    r = CALL(SYS_capget, h, data);
    printf("capget, a negative thread: %s\n", rp(r));
    h[0] = 0x20080522; h[1] = 0x3fffff;
    r = CALL(SYS_capget, h, data);
    printf("capget, a thread that is none: %s\n", rp(r));
    h[0] = 0x20080522; h[1] = 0;
    r = CALL(SYS_capget, h, ro(data, sizeof data));
    printf("capget, sets it may not write: %s\n", rp(r));
    r = CALL(SYS_capget, NULL, data);
    printf("capget, no header: %s\n", rp(r));
}

static void vectors(void) {
    int s[2];
    char out[4] = "abc", in[2][4], one;
    struct iovec iov[2];
    struct mmsghdr *m = (struct mmsghdr *)(edge() - 2 * sizeof(struct mmsghdr));
    struct timespec *ts = (struct timespec *)(edge() - sizeof(struct timespec));
    long r;
    if (socketpair(AF_UNIX, SOCK_DGRAM, 0, s)) exit(2);

    memset(m, 0, 2 * sizeof *m);
    iov[0].iov_base = out; iov[0].iov_len = 1;
    iov[1].iov_base = out + 1; iov[1].iov_len = 2;
    m[0].msg_hdr.msg_iov = &iov[0]; m[0].msg_hdr.msg_iovlen = 1;
    m[1].msg_hdr.msg_iov = &iov[1]; m[1].msg_hdr.msg_iovlen = 1;
    r = CALL(SYS_sendmmsg, s[0], m, 2, 0);
    printf("sendmmsg, two messages: %ld, lengths %u %u\n", r, m[0].msg_len, m[1].msg_len);
    memset(m, 0, 2 * sizeof *m); memset(in, 0, sizeof in);
    for (int i = 0; i < 2; i++) {
        iov[i].iov_base = in[i]; iov[i].iov_len = 4;
        m[i].msg_hdr.msg_iov = &iov[i]; m[i].msg_hdr.msg_iovlen = 1;
    }
    ts->tv_sec = 1; ts->tv_nsec = 0;
    r = CALL(SYS_recvmmsg, s[1], m, 2, MSG_DONTWAIT, ts);
    printf("recvmmsg, two messages: %ld, lengths %u %u, %.1s %.2s\n", r, m[0].msg_len, m[1].msg_len, in[0], in[1]);

    /* One header whose msg_len field lies past the mapping: the message goes, its length cannot land. */
    struct msghdr *last = (struct msghdr *)(edge() - sizeof(struct msghdr));
    struct iovec a = { out, 1 };
    memset(last, 0, sizeof *last);
    last->msg_iov = &a; last->msg_iovlen = 1;
    r = CALL(SYS_sendmmsg, s[0], last, 1, 0);
    printf("sendmmsg, a header with no room for its length: %s\n", rp(r));
    r = CALL(SYS_recvfrom, s[1], &one, 1, MSG_DONTWAIT, NULL, NULL);
    printf("the message went all the same: %ld\n", r);
    ts->tv_sec = 0; ts->tv_nsec = 2000000000;
    r = CALL(SYS_recvmmsg, s[1], m, 1, MSG_DONTWAIT, ts);
    printf("recvmmsg, a timeout that is no time: %s\n", rp(r));
    r = CALL(SYS_recvmmsg, s[1], m, 1, MSG_DONTWAIT, NULL);
    printf("recvmmsg, nothing to receive: %s\n", rp(r));
    r = CALL(SYS_sendmmsg, s[0], NULL, 1, 0);
    printf("sendmmsg, no vector: %s\n", rp(r));
}

static void usage(void) {
    struct rusage *u = (struct rusage *)(edge() - sizeof(struct rusage));
    volatile long sum = 0;
    long r;
    for (long i = 0; i < 20000000; i++) sum += i; /* so the user time is not zero */

    r = CALL(SYS_getrusage, RUSAGE_THREAD, u);
    printf("getrusage of the thread, at the end of a mapping: %s, time %s, memory %s\n", rp(r),
           u->ru_utime.tv_sec + u->ru_utime.tv_usec > 0 ? "counted" : "none", u->ru_maxrss > 0 ? "counted" : "none");
    r = CALL(SYS_getrusage, RUSAGE_SELF, u);
    printf("getrusage of the process: %s, time %s\n", rp(r),
           u->ru_utime.tv_sec + u->ru_utime.tv_usec > 0 ? "counted" : "none");
    r = CALL(SYS_getrusage, RUSAGE_THREAD, ro(u, 8));
    printf("getrusage, a record it may not write: %s\n", rp(r));
    r = CALL(SYS_getrusage, RUSAGE_THREAD, (char *)u + 8);
    printf("getrusage, a record with too little room: %s\n", rp(r));
    r = CALL(SYS_getrusage, 7, u);
    printf("getrusage, of nobody: %s\n", rp(r));
}

int main(int argc, char **argv) {
    setvbuf(stdout, NULL, _IONBF, 0);
    if (argc != 2) return 2;
    if (!strcmp(argv[1], "sockets")) sockets();
    else if (!strcmp(argv[1], "signals")) signals();
    else if (!strcmp(argv[1], "capabilities")) capabilities();
    else if (!strcmp(argv[1], "vectors")) vectors();
    else if (!strcmp(argv[1], "usage")) usage();
    else return 2;
    return 0;
}
C
gcc -w -O0 -o "$d/callargs" "$d/callargs.c" || exit 1

run() {
    echo "$1"
    { ( "$d/callargs" "$2" ); } 2>/dev/null
    echo "status $?"
}
run "== the lengths of an option and of a name" sockets
run "== the set and the timeout of a wait for a signal" signals
run "== the header of a read of capabilities" capabilities
run "== a vector of messages" vectors
run "== the usage of a thread" usage
