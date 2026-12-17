# census: compare=output usage=steady
# A sandbox that lives long and serves the same work over and over, as an agent's sandbox serves
# thousands of commands. One process runs twelve cycles of the same work and releases everything it
# made before the cycle ends, so a kernel whose use stays level answers every cycle alike while one
# that keeps a descriptor, a thread, a zombie, a mapping or a byte of each ended process grows.
# Each cycle: 500 processes (fork, fork and exec, vfork and exec, posix_spawn, clone), threads that
# start and end (joined and detached), children killed while they block in each kind of call, a
# descriptor of every kind (file, directory, pipe, FIFO, the three Unix socket types, IPv4 and IPv6
# stream and datagram, netlink, eventfd, timerfd, signalfd, epoll, inotify, memfd, pidfd, O_PATH),
# files and directories, file locks of each kind, mappings, System V and POSIX IPC, queued and
# handled signals with a timer, a child it traces itself with ptrace, and orphans whose parent ends
# before them. After the work the cycle writes its number to the mark file and waits for the
# harness to answer it in the acknowledgement file, so that the sample is taken between two cycles;
# with no harness it goes on after a generous wait and prints the same lines. The lines are
# per-cycle verdicts: each cycle prints the same ones, so the native output is the expected one.
d=$(mktemp -d)
trap 'rm -rf "$d"' EXIT
cat > "$d/soak.c" <<'C'
#define _GNU_SOURCE
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <mqueue.h>
#include <poll.h>
#include <pthread.h>
#include <semaphore.h>
#include <signal.h>
#include <spawn.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>
#include <linux/futex.h>
#include <sys/epoll.h>
#include <sys/eventfd.h>
#include <sys/file.h>
#include <sys/inotify.h>
#include <sys/ipc.h>
#include <sys/mman.h>
#include <sys/msg.h>
#include <sys/ptrace.h>
#include <sys/sem.h>
#include <sys/shm.h>
#include <sys/signalfd.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/timerfd.h>
#include <sys/un.h>
#include <sys/wait.h>

#define CYCLES 12
#define EACH 100
#define THREADS 200
#define DETACHED 50
#define FILES 200
#define ORPHANS 20
#define KINDS 14
#define MAPPINGS 64
extern char **environ;
static const char *dir;
static char nm[64];
static struct shared { atomic_int ready, orphan_done, locked; } *sh;
static atomic_long joined, detached_n;

static void ms(int n) { struct timespec t = {n / 1000, (n % 1000) * 1000000L}; while (nanosleep(&t, &t) && errno == EINTR) {} }
static const char *vd(int ok) { return ok ? "yes" : "no"; }
static char *at(const char *tail) { static char p[512]; snprintf(p, sizeof p, "%s/%s", dir, tail); return p; }
static int fdcount(void) {
    DIR *dp = opendir("/proc/self/fd");
    int n = 0;
    if (!dp) return -1;
    for (struct dirent *e; (e = readdir(dp));) n += e->d_name[0] != '.';
    closedir(dp);
    return n - 1;
}
static int tasks(void) {
    DIR *dp = opendir("/proc/self/task");
    int n = 0;
    if (!dp) return -1;
    for (struct dirent *e; (e = readdir(dp));) n += e->d_name[0] != '.';
    closedir(dp);
    return n;
}
static int reaped(pid_t p, int bysignal) {
    int st;
    if (p < 0 || waitpid(p, &st, 0) != p) return 0;
    return bysignal ? WIFSIGNALED(st) && WTERMSIG(st) == SIGKILL : WIFEXITED(st) && WEXITSTATUS(st) == 0;
}

static void processes(void) {
    pid_t p;
    int ok = 0;
    char *av[] = {"true", NULL};
    for (int i = 0; i < EACH; i++) { if ((p = fork()) == 0) _exit(0); ok += reaped(p, 0); }
    for (int i = 0; i < EACH; i++) { if ((p = fork()) == 0) { execl("/bin/true", "true", (char *)NULL); _exit(9); } ok += reaped(p, 0); }
    for (int i = 0; i < EACH; i++) { if ((p = vfork()) == 0) { execl("/bin/true", "true", (char *)NULL); _exit(9); } ok += reaped(p, 0); }
    for (int i = 0; i < EACH; i++) { if (posix_spawn(&p, "/bin/true", NULL, NULL, av, environ)) p = -1; ok += reaped(p, 0); }
    for (int i = 0; i < EACH; i++) { p = (pid_t)syscall(SYS_clone, (unsigned long)SIGCHLD, 0, 0, 0, 0); if (p == 0) _exit(0); ok += reaped(p, 0); }
    printf("processes: %d in five ways, each ended 0 and was reaped: %s\n", 5 * EACH, vd(ok == 5 * EACH));
}

static void *worker(void *a) { int fd = open("/dev/null", O_RDONLY); if (fd >= 0) close(fd); joined++; return a; }
static void *leaver(void *a) { ms(1); detached_n++; return a; }
static void threads(void) {
    pthread_t t[32];
    pthread_attr_t da;
    joined = detached_n = 0;
    for (int i = 0; i < THREADS; i += 32) {
        int n = THREADS - i < 32 ? THREADS - i : 32;
        for (int j = 0; j < n; j++) if (pthread_create(&t[j], NULL, worker, NULL)) exit(2);
        for (int j = 0; j < n; j++) pthread_join(t[j], NULL);
    }
    pthread_attr_init(&da);
    pthread_attr_setdetachstate(&da, PTHREAD_CREATE_DETACHED);
    for (int i = 0; i < DETACHED; i++) { pthread_t x; if (pthread_create(&x, &da, leaver, NULL)) exit(2); }
    pthread_attr_destroy(&da);
    for (int i = 0; i < 5000 && (detached_n < DETACHED || tasks() != 1); i++) ms(2);
    printf("threads: %d joined, %d detached ended, threads left %d\n", (int)joined, (int)detached_n, tasks());
}

static void block_in(int kind) {
    int fds[2], a;
    struct sockaddr_un un = {.sun_family = AF_UNIX};
    snprintf(un.sun_path, sizeof un.sun_path, "%s", at("acc"));
    sh->ready = 1;
    switch (kind) {
    case 0: pipe(fds); { char c; read(fds[0], &c, 1); } break;
    case 1: pipe(fds); { struct pollfd p = {fds[0], POLLIN, 0}; poll(&p, 1, -1); } break;
    case 2: { int ep = epoll_create1(0); struct epoll_event e; epoll_wait(ep, &e, 1, -1); } break;
    case 3: { struct timespec t = {300, 0}; nanosleep(&t, NULL); } break;
    case 4: { int w = 0; syscall(SYS_futex, &w, FUTEX_WAIT_PRIVATE, 0, NULL, NULL, 0); } break;
    case 5: pause(); break;
    case 6: { sigset_t s; sigemptyset(&s); sigsuspend(&s); } break;
    case 7: { fd_set r; a = open("/dev/null", O_RDONLY); pipe(fds); FD_ZERO(&r); FD_SET(fds[0], &r); select(fds[0] + 1, &r, NULL, NULL, NULL); } break;
    case 8: { a = socket(AF_UNIX, SOCK_STREAM, 0); unlink(un.sun_path); bind(a, (void *)&un, sizeof un); listen(a, 1); accept(a, NULL, NULL); } break;
    case 9: { char c; socketpair(AF_UNIX, SOCK_DGRAM, 0, fds); recv(fds[0], &c, 1, 0); } break;
    case 10: { a = open(at("lockfile"), O_RDWR); flock(a, LOCK_EX); } break;
    case 11: { struct flock fl = {.l_type = F_WRLCK, .l_whence = SEEK_SET}; a = open(at("lockfile"), O_RDWR); fcntl(a, F_SETLKW, &fl); } break;
    case 12: { sem_t *s = sem_open(nm, 0); if (s != SEM_FAILED) sem_wait(s); else pause(); } break;
    default: { char c; a = open(at("fifo"), O_RDONLY); read(a, &c, 1); } break;
    }
    _exit(7);
}
static void kills(void) {
    int ok = 0;
    struct flock whole = {.l_type = F_WRLCK, .l_whence = SEEK_SET};
    int lf = open(at("lockfile"), O_RDWR | O_CREAT, 0600);
    sem_t *s = sem_open(nm, O_CREAT | O_EXCL, 0600, 0);
    mkfifo(at("fifo"), 0600);
    if (lf < 0 || flock(lf, LOCK_EX) || fcntl(lf, F_SETLK, &whole)) exit(2);
    for (int k = 0; k < KINDS; k++) {
        sh->ready = 0;
        pid_t p = fork();
        if (p == 0) block_in(k);
        for (int i = 0; i < 2500 && !sh->ready; i++) ms(2);
        ms(5);
        kill(p, SIGKILL);
        ok += reaped(p, 1);
    }
    whole.l_type = F_UNLCK;
    fcntl(lf, F_SETLK, &whole);
    flock(lf, LOCK_UN);
    close(lf);
    if (s != SEM_FAILED) sem_close(s);
    sem_unlink(nm);
    unlink(at("fifo"));
    unlink(at("lockfile"));
    unlink(at("acc"));
    printf("kills: children killed while blocked in %d kinds of call, each reaped as killed: %s\n", KINDS, vd(ok == KINDS));
}

static void descriptors(void) {
    int fd[24], n = 0, kinds = 0, base = fdcount();
    pid_t p = fork();
    if (p == 0) { pause(); _exit(0); }
    sigset_t s;
    struct itimerspec it = {{0, 0}, {60, 0}};
    sigemptyset(&s); sigaddset(&s, SIGCHLD);
    mkfifo(at("dfifo"), 0600);
    int pair[2], pipefd[2], tfd, ifd, mfd;
    fd[n] = open(at("dfile"), O_RDWR | O_CREAT, 0600); kinds += fd[n++] >= 0;
    fd[n] = open(dir, O_RDONLY | O_DIRECTORY); kinds += fd[n++] >= 0;
    fd[n] = open(dir, O_PATH); kinds += fd[n++] >= 0;
    fd[n] = open(at("dfifo"), O_RDWR); kinds += fd[n++] >= 0;
    fd[n] = open("/dev/null", O_RDWR); kinds += fd[n++] >= 0;
    kinds += pipe(pipefd) == 0; fd[n++] = pipefd[0]; fd[n++] = pipefd[1];
    kinds += socketpair(AF_UNIX, SOCK_STREAM, 0, pair) == 0; fd[n++] = pair[0]; close(pair[1]);
    kinds += socketpair(AF_UNIX, SOCK_DGRAM, 0, pair) == 0; fd[n++] = pair[0]; close(pair[1]);
    kinds += socketpair(AF_UNIX, SOCK_SEQPACKET, 0, pair) == 0; fd[n++] = pair[0]; close(pair[1]);
    fd[n] = socket(AF_INET, SOCK_STREAM, 0); kinds += fd[n++] >= 0;
    fd[n] = socket(AF_INET, SOCK_DGRAM, 0); kinds += fd[n++] >= 0;
    fd[n] = socket(AF_INET6, SOCK_STREAM, 0); kinds += fd[n++] >= 0;
    fd[n] = socket(AF_INET6, SOCK_DGRAM, 0); kinds += fd[n++] >= 0;
    fd[n] = socket(AF_NETLINK, SOCK_RAW, 0); kinds += fd[n++] >= 0;
    fd[n] = eventfd(0, 0); kinds += fd[n++] >= 0;
    tfd = fd[n] = timerfd_create(CLOCK_MONOTONIC, 0); kinds += fd[n++] >= 0;
    fd[n] = signalfd(-1, &s, 0); kinds += fd[n++] >= 0;
    fd[n] = epoll_create1(0); kinds += fd[n++] >= 0;
    ifd = fd[n] = inotify_init1(0); kinds += fd[n++] >= 0;
    mfd = fd[n] = memfd_create("soak", 0); kinds += fd[n++] >= 0;
    fd[n] = (int)syscall(SYS_pidfd_open, p, 0); kinds += fd[n++] >= 0;
    int used = 0, watched = 0, armed = 0;
    for (int i = 0; i < n; i++) used += fd[i] >= 0;
    if (ifd >= 0) watched = inotify_add_watch(ifd, dir, IN_CREATE) >= 0;
    if (tfd >= 0) armed = timerfd_settime(tfd, 0, &it, NULL) == 0;
    if (mfd >= 0) armed += ftruncate(mfd, 4096) == 0;
    for (int i = 0; i < n; i++) if (fd[i] >= 0) close(fd[i]);
    kill(p, SIGKILL);
    reaped(p, 1);
    unlink(at("dfifo"));
    unlink(at("dfile"));
    printf("descriptors: %d kinds opened, %d used, all closed and the table back to its size: %s\n", kinds, watched + armed, vd(used == n && fdcount() == base));
}

static void files(void) {
    char p[512], q[512];
    int ok = 0, back = 0;
    if (mkdir(at("tree"), 0700) && errno != EEXIST) exit(2);
    for (int i = 0; i < FILES; i++) {
        snprintf(p, sizeof p, "%s/tree/f%d", dir, i);
        int fd = open(p, O_RDWR | O_CREAT | O_TRUNC, 0600);
        char buf[64];
        int len = snprintf(buf, sizeof buf, "file %d of the cycle\n", i);
        if (fd < 0 || write(fd, buf, len) != len) exit(2);
        if (lseek(fd, 0, SEEK_SET) == 0) { char r[64]; ok += read(fd, r, len) == len && !memcmp(r, buf, len); }
        close(fd);
        snprintf(q, sizeof q, "%s/tree/g%d", dir, i);
        if (rename(p, q) == 0) { ok += link(q, p) == 0; ok += unlink(q) == 0; }
        snprintf(q, sizeof q, "%s/tree/l%d", dir, i);
        ok += symlink(p, q) == 0;
        struct stat st;
        ok += lstat(q, &st) == 0 && S_ISLNK(st.st_mode);
        unlink(q);
        unlink(p);
    }
    if (mkdir(at("tree/a"), 0700) == 0 && mkdir(at("tree/a/b"), 0700) == 0) {
        ok += rmdir(at("tree/a/b")) == 0;
        ok += rmdir(at("tree/a")) == 0;
    }
    DIR *dp = opendir(at("tree"));
    if (dp) { for (struct dirent *e; (e = readdir(dp));) back += e->d_name[0] != '.'; closedir(dp); }
    rmdir(at("tree"));
    printf("files: %d made, read back, renamed, linked and removed: %d checks, the directory empty: %s\n", FILES, ok, vd(back == 0));
}

static void locks(void) {
    int ok = 0;
    int fd = open(at("lk"), O_RDWR | O_CREAT | O_TRUNC, 0600);
    struct flock fl = {.l_type = F_WRLCK, .l_whence = SEEK_SET, .l_start = 0, .l_len = 1};
    if (fd < 0 || ftruncate(fd, 4096)) exit(2);
    ok += flock(fd, LOCK_EX) == 0;
    sh->locked = 0;
    pid_t p = fork();
    if (p == 0) { int f = open(at("lk"), O_RDWR); _exit(flock(f, LOCK_EX | LOCK_NB) < 0 && errno == EWOULDBLOCK ? 0 : 1); }
    ok += reaped(p, 0);
    ok += flock(fd, LOCK_UN) == 0;
    ok += fcntl(fd, F_SETLK, &fl) == 0;
    if ((p = fork()) == 0) {
        int f = open(at("lk"), O_RDWR);
        struct flock q = {.l_type = F_WRLCK, .l_whence = SEEK_SET, .l_start = 0, .l_len = 1};
        int blocked = fcntl(f, F_SETLK, &q) < 0 && (errno == EACCES || errno == EAGAIN);
        sh->locked = 1;
        _exit(blocked && fcntl(f, F_SETLKW, &q) == 0 ? 0 : 1);
    }
    for (int i = 0; i < 2500 && !sh->locked; i++) ms(2);
    fl.l_type = F_UNLCK;
    ok += fcntl(fd, F_SETLK, &fl) == 0;
    ok += reaped(p, 0);
    struct flock ofd = {.l_type = F_WRLCK, .l_whence = SEEK_SET, .l_start = 8, .l_len = 8, .l_pid = 0};
    ok += fcntl(fd, F_OFD_SETLK, &ofd) == 0;
    ofd.l_type = F_UNLCK;
    ok += fcntl(fd, F_OFD_SETLK, &ofd) == 0;
    close(fd);
    unlink(at("lk"));
    printf("locks: flock, record locks of two processes, a wait for one, and open-file locks: %d of 8\n", ok);
}

static void memory(void) {
    void *m[MAPPINGS];
    int ok = 0;
    for (int i = 0; i < MAPPINGS; i++) {
        size_t len = (size_t)(i + 1) * 4096;
        m[i] = mmap(NULL, len, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
        if (m[i] == MAP_FAILED) { m[i] = NULL; continue; }
        memset(m[i], i & 0xff, len);
        ok += ((unsigned char *)m[i])[len - 1] == (i & 0xff);
        if (i % 4 == 0) ok += madvise(m[i], 4096, MADV_DONTNEED) == 0;
        if (i % 4 == 1) ok += mprotect(m[i], 4096, PROT_READ) == 0 && mprotect(m[i], 4096, PROT_READ | PROT_WRITE) == 0;
    }
    for (int i = 0; i < MAPPINGS; i++) if (m[i]) munmap(m[i], (size_t)(i + 1) * 4096);
    void *s = mmap(NULL, 1 << 20, PROT_READ | PROT_WRITE, MAP_SHARED | MAP_ANONYMOUS, -1, 0);
    ok += s != MAP_FAILED;
    if (s != MAP_FAILED) { memset(s, 1, 1 << 20); ok += munmap(s, 1 << 20) == 0; }
    int fd = memfd_create("soak-map", 0);
    if (fd >= 0 && ftruncate(fd, 1 << 20) == 0) {
        void *f = mmap(NULL, 1 << 20, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
        if (f != MAP_FAILED) { memset(f, 2, 1 << 20); void *g = mremap(f, 1 << 20, 2 << 20, MREMAP_MAYMOVE); ok += g != MAP_FAILED; munmap(g == MAP_FAILED ? f : g, g == MAP_FAILED ? 1 << 20 : 2 << 20); }
    }
    if (fd >= 0) close(fd);
    printf("memory: %d mappings made, written, changed and released: %d checks\n", MAPPINGS, ok);
}

static void ipc(void) {
    int ok = 0;
    struct { long t; char b[32]; } msg = {1, "a message of the cycle"};
    int shmid = shmget(IPC_PRIVATE, 65536, IPC_CREAT | 0600);
    if (shmid >= 0) {
        char *p = shmat(shmid, NULL, 0);
        if (p != (char *)-1) { memset(p, 3, 65536); ok += p[65535] == 3; ok += shmdt(p) == 0; }
        ok += shmctl(shmid, IPC_RMID, NULL) == 0;
    }
    int semid = semget(IPC_PRIVATE, 2, IPC_CREAT | 0600);
    if (semid >= 0) {
        struct sembuf up = {0, 1, 0}, down = {0, -1, IPC_NOWAIT};
        ok += semop(semid, &up, 1) == 0;
        ok += semop(semid, &down, 1) == 0;
        ok += semctl(semid, 0, IPC_RMID) == 0;
    }
    int msgid = msgget(IPC_PRIVATE, IPC_CREAT | 0600);
    if (msgid >= 0) {
        ok += msgsnd(msgid, &msg, sizeof msg.b, 0) == 0;
        ok += msgrcv(msgid, &msg, sizeof msg.b, 0, 0) == (ssize_t)sizeof msg.b;
        ok += msgctl(msgid, IPC_RMID, NULL) == 0;
    }
    int fd = shm_open(nm, O_RDWR | O_CREAT | O_EXCL, 0600);
    if (fd >= 0) {
        ok += ftruncate(fd, 65536) == 0;
        void *p = mmap(NULL, 65536, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
        if (p != MAP_FAILED) { memset(p, 4, 65536); ok += munmap(p, 65536) == 0; }
        close(fd);
        ok += shm_unlink(nm) == 0;
    }
    struct mq_attr at2 = {.mq_maxmsg = 4, .mq_msgsize = 32};
    mqd_t q = mq_open(nm, O_RDWR | O_CREAT | O_EXCL, 0600, &at2);
    if (q != (mqd_t)-1) {
        char b[32] = "queued";
        ok += mq_send(q, b, sizeof b, 1) == 0;
        ok += mq_receive(q, b, sizeof b, NULL) == (ssize_t)sizeof b;
        ok += mq_close(q) == 0;
        ok += mq_unlink(nm) == 0;
    }
    sem_t *s = sem_open(nm, O_CREAT | O_EXCL, 0600, 0);
    if (s != SEM_FAILED) {
        ok += sem_post(s) == 0;
        ok += sem_wait(s) == 0;
        ok += sem_close(s) == 0;
        ok += sem_unlink(nm) == 0;
    }
    printf("ipc: System V memory, semaphores and messages, POSIX memory, a queue and a semaphore, each made, used and removed: %d of 20\n", ok);
}

static atomic_int handled;
static void onsig(int s) { (void)s; handled++; }
static void signals(void) {
    sigset_t s, old;
    int ok = 0, drained = 0;
    timer_t tm;
    struct sigevent ev = {.sigev_notify = SIGEV_SIGNAL, .sigev_signo = SIGALRM};
    struct itimerspec it = {{0, 0}, {30, 0}};
    handled = 0;
    signal(SIGUSR1, onsig);
    for (int i = 0; i < 50; i++) raise(SIGUSR1);
    ok += handled == 50;
    sigemptyset(&s);
    for (int i = 0; i < 4; i++) sigaddset(&s, SIGRTMIN + i);
    sigprocmask(SIG_BLOCK, &s, &old);
    for (int i = 0; i < 100; i++) {
        union sigval v = {.sival_int = i};
        ok += sigqueue(getpid(), SIGRTMIN + (i % 4), v) == 0;
    }
    struct timespec zero = {0, 0};
    siginfo_t si;
    while (sigtimedwait(&s, &si, &zero) > 0) drained++;
    sigprocmask(SIG_SETMASK, &old, NULL);
    ok += timer_create(CLOCK_MONOTONIC, &ev, &tm) == 0;
    ok += timer_settime(tm, 0, &it, NULL) == 0;
    ok += timer_delete(tm) == 0;
    ok += alarm(60) == 0;
    alarm(0);
    stack_t ss = {.ss_sp = malloc(SIGSTKSZ), .ss_size = SIGSTKSZ}, oss;
    ok += sigaltstack(&ss, &oss) == 0;
    ss.ss_flags = SS_DISABLE;
    ok += sigaltstack(&ss, NULL) == 0;
    free(ss.ss_sp);
    signal(SIGUSR1, SIG_DFL);
    printf("signals: 50 handled, 100 queued and %d drained in order, a timer made and deleted: %d of 107\n", drained, ok);
}

static void traced(void) {
    int st, stops = 0, ok = 0;
    pid_t p = fork();
    if (p == 0) {
        if (ptrace(PTRACE_TRACEME, 0, 0, 0)) _exit(9);
        raise(SIGSTOP);
        execl("/bin/true", "true", (char *)NULL);
        _exit(9);
    }
    if (waitpid(p, &st, 0) == p && WIFSTOPPED(st) && WSTOPSIG(st) == SIGSTOP) {
        stops++;
        ok += ptrace(PTRACE_SETOPTIONS, p, 0, (void *)(long)PTRACE_O_TRACEEXEC) == 0;
        ok += ptrace(PTRACE_CONT, p, 0, 0) == 0;
        while (waitpid(p, &st, 0) == p && WIFSTOPPED(st)) {
            stops++;
            if (stops == 2) ok += (st >> 8) == (SIGTRAP | (PTRACE_EVENT_EXEC << 8));
            if (ptrace(stops == 2 ? PTRACE_DETACH : PTRACE_CONT, p, 0, 0)) break;
            if (stops == 2) break;
        }
    }
    ok += reaped(p, 0);
    printf("ptrace: a child stopped at its own SIGSTOP and at its exec, then detached and reaped: %d of 5\n", ok + (stops == 2));
}

static void orphans(void) {
    sh->orphan_done = 0;
    for (int i = 0; i < ORPHANS; i++) {
        pid_t p = fork();
        if (p == 0) {
            pid_t g = fork();
            if (g == 0) { ms(5); sh->orphan_done++; _exit(0); }
            _exit(0);
        }
        reaped(p, 0);
    }
    int done = 0;
    for (int i = 0; i < 5000 && !done; i++) { done = sh->orphan_done == ORPHANS; if (!done) ms(2); }
    printf("orphans: %d children whose parent ended first, each finished its work: %s\n", ORPHANS, vd(done));
}

static int ack_is(int c) {
    char b[32] = {0};
    int fd = open("/tmp/census-ack", O_RDONLY), n = 0;
    if (fd < 0) return 0;
    n = (int)read(fd, b, sizeof b - 1);
    close(fd);
    return n > 0 && atoi(b) == c;
}
static void put(const char *path, const char *b, int n) {
    int fd = open(path, O_WRONLY | O_CREAT | O_TRUNC, 0644);
    if (fd >= 0) { if (write(fd, b, n) != n) {} close(fd); }
}
/* The number goes into place by a rename, so the harness never reads a half-written mark; where the
   work directory is on another file system the write is direct. The wait ends after 30 s so that a
   run by hand, with nobody to answer, prints the same lines and goes on. */
static void mark(int c) {
    char b[32], tmp[512];
    int n = snprintf(b, sizeof b, "%d\n", c);
    snprintf(tmp, sizeof tmp, "%s/mark", dir);
    put(tmp, b, n);
    if (rename(tmp, "/tmp/census-mark")) put("/tmp/census-mark", b, n);
    for (int i = 0; i < 1500 && !ack_is(c); i++) ms(20);
}

int main(int argc, char **argv) {
    if (argc < 2) return 2;
    dir = argv[1];
    snprintf(nm, sizeof nm, "/soak-probe-%d", (int)getpid());
    setvbuf(stdout, NULL, _IOLBF, 0);
    sh = mmap(NULL, 4096, PROT_READ | PROT_WRITE, MAP_SHARED | MAP_ANONYMOUS, -1, 0);
    if (sh == MAP_FAILED) return 2;
    signal(SIGALRM, SIG_IGN);
    for (int c = 1; c <= CYCLES; c++) {
        processes();
        threads();
        kills();
        descriptors();
        files();
        locks();
        memory();
        ipc();
        signals();
        traced();
        orphans();
        mark(c);
    }
    return 0;
}
C
gcc -w -O1 -pthread -o "$d/soak" "$d/soak.c" -lrt || exit 1
mkdir "$d/work" || exit 1
"$d/soak" "$d/work"
