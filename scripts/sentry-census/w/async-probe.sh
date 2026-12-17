# census: compare=output
# The signal of O_ASYNC, which the process owns and keeps blocked, so that a queued one stays
# pending: is it pending when the call that moved the I/O returns? A write to a pipe or a send to a
# Unix socket whose peer has the flag, the close of the other end, a write to a file that an inotify
# instance with the flag watches, and a dup2 onto the peer of such a socket each queue it inside the
# call; a read of the end with the flag, I/O on TCP while only other kinds have the flag, and the
# close of a regular file queue none. On TCP with the flag the signal arrives within a second.
# Each line is an answer, never a time, a count or an id.
d=$(mktemp -d) || exit 1
trap 'rm -rf "$d"' EXIT
cat > "$d/async.c" <<'C'
#define _GNU_SOURCE
#include <arpa/inet.h>
#include <errno.h>
#include <fcntl.h>
#include <netinet/in.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/inotify.h>
#include <sys/socket.h>
#include <time.h>
#include <unistd.h>

static sigset_t io;
static char c = 'x';

static const char *ename(int e) {
    const char *n = strerrorname_np(e);
    return n ? n : "EUNKNOWN";
}

static void arm(int fd) {
    int fl;
    if (fcntl(fd, F_SETOWN, getpid()) < 0 || (fl = fcntl(fd, F_GETFL)) < 0 ||
        fcntl(fd, F_SETFL, fl | O_ASYNC) < 0)
        printf("arm: %s\n", ename(errno));
}

/* P: whether SIGIO is pending now. */
static const char *P(void) {
    sigset_t s;
    sigemptyset(&s);
    sigpending(&s);
    return sigismember(&s, SIGIO) ? "pending" : "not pending";
}

/* A: whether SIGIO comes within a second. */
static const char *A(void) {
    struct timespec ts = {1, 0};
    return sigtimedwait(&io, NULL, &ts) == SIGIO ? "arrives" : "does not arrive";
}

/* Takes every pending SIGIO, so the next check starts with none. */
static void drain(void) {
    struct timespec z = {0, 0};
    while (sigtimedwait(&io, NULL, &z) == SIGIO) {
    }
}

/* A listener on 127.0.0.1 with a port the kernel picks, a socket that connects to it (t[0]) and
 * the accepted one (t[1]); the listener is closed. */
static int tcp_pair(int t[2]) {
    struct sockaddr_in sa;
    socklen_t len = sizeof sa;
    memset(&sa, 0, sizeof sa);
    sa.sin_family = AF_INET;
    sa.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    int l = socket(AF_INET, SOCK_STREAM, 0);
    if (l < 0 || bind(l, (struct sockaddr *)&sa, sizeof sa) < 0 || listen(l, 1) < 0 ||
        getsockname(l, (struct sockaddr *)&sa, &len) < 0)
        return -1;
    t[0] = socket(AF_INET, SOCK_STREAM, 0);
    if (t[0] < 0 || connect(t[0], (struct sockaddr *)&sa, sizeof sa) < 0) return -1;
    t[1] = accept(l, NULL, NULL);
    if (t[1] < 0) return -1;
    close(l);
    return 0;
}

int main(void) {
    setvbuf(stdout, NULL, _IOLBF, 0);
    sigemptyset(&io);
    sigaddset(&io, SIGIO);
    sigprocmask(SIG_BLOCK, &io, NULL);

    int p[2], u[2], v[2], t[2] = {-1, -1};
    pipe(p);
    arm(p[0]);
    write(p[1], &c, 1);
    printf("pipe, a write: SIGIO %s when it returns\n", P());
    drain();

    read(p[0], &c, 1);
    printf("pipe, a read of the end with the flag: SIGIO %s\n", P());

    socketpair(AF_UNIX, SOCK_STREAM, 0, u);
    arm(u[0]);
    send(u[1], &c, 1, 0);
    printf("unix, a send to the peer with the flag: SIGIO %s when it returns\n", P());
    drain();
    recv(u[0], &c, 1, 0);

    if (tcp_pair(t) < 0) printf("tcp: %s\n", ename(errno));
    for (int i = 0; i < 64; i++) {
        write(t[0], &c, 1);
        read(t[1], &c, 1);
    }
    printf("tcp, 64 writes and reads while a pipe and a Unix socket have the flag: SIGIO %s\n", P());

    arm(t[1]);
    write(t[0], &c, 1);
    printf("tcp, a write to the peer with the flag: SIGIO %s\n", A());
    drain();
    read(t[1], &c, 1);

    int r = open("/proc/self/stat", O_RDONLY);
    close(r);
    printf("a close of a regular file while a pipe and a Unix socket have the flag: SIGIO %s\n", P());

    socketpair(AF_UNIX, SOCK_STREAM, 0, v);
    arm(v[0]);
    r = open("/proc/self/stat", O_RDONLY);
    dup2(r, v[1]);
    printf("unix, a dup2 onto the peer with the flag: SIGIO %s when it returns\n", P());
    drain();
    close(r);
    close(v[1]);
    close(v[0]);

    close(p[1]);
    printf("pipe, the close of the other end: SIGIO %s when it returns\n", P());
    drain();

    close(u[1]);
    printf("unix, the close of the peer: SIGIO %s when it returns\n", P());
    drain();

    char dir[] = "/tmp/async-probe-dir.XXXXXX", file[64];
    if (!mkdtemp(dir)) {
        printf("mkdtemp: %s\n", ename(errno));
        return 1;
    }
    snprintf(file, sizeof file, "%s/f", dir);
    int f = open(file, O_CREAT | O_WRONLY, 0600);
    int in = inotify_init1(IN_NONBLOCK);
    if (inotify_add_watch(in, file, IN_MODIFY) < 0) printf("inotify_add_watch: %s\n", ename(errno));
    arm(in);
    write(f, &c, 1);
    printf("inotify, a write to the watched file: SIGIO %s when it returns\n", P());
    drain();
    close(f);
    close(in);
    unlink(file);
    rmdir(dir);

    close(p[0]);
    close(u[0]);
    close(t[1]);
    for (int i = 0; i < 8; i++) send(t[0], &c, 1, MSG_NOSIGNAL);
    printf("tcp, writes after the ends with the flag closed: SIGIO %s\n", P());
    close(t[0]);
    return 0;
}
C
if ! gcc -w -O1 -o "$d/async" "$d/async.c" 2>"$d/gcc.txt"; then
    printf 'gcc: %s\n' "$(head -c 300 "$d/gcc.txt")"
    exit 1
fi
"$d/async"
