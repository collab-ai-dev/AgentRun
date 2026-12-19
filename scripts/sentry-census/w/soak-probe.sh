# census: compare=output usage=steady
# A sandbox that lives long and serves the same work over and over, as an agent's sandbox serves
# thousands of commands. One process, a child subreaper, runs twelve cycles of the same work, chosen
# to leave residue in a kernel that leaks: 500 processes (fork and exec, posix_spawn, vfork); threads
# that start and end, idle, detached and running; multi-threaded processes killed or ended by
# exit_group while their twelve threads block in a dozen kinds of call; descriptors with traffic
# (pipes, the three Unix socket types, IPv6 TCP connections, some reset, UDP), an edge-triggered
# epoll, one descriptor of each kind used, descriptors passed to a child that dies holding 900 more,
# descriptors left in flight; files, an 8 MiB shared mapping, a record lock of a killed child,
# O_TMPFILE, a directory tree; large touched mappings in the process and in a child; System V and
# POSIX IPC; signals, a stop and a continue, a dead process with a full queue, a traced child killed
# in a syscall stop, a timer; orphans, half of which the sandbox's init must reap. Each cycle prints
# one line and then marks its end in /tmp/census-mark, and waits until the harness acknowledges the
# mark in /tmp/census-ack, so the harness samples the sentry's use between two cycles; the gate
# holds that use to no growth from the third cycle on.
d=$(mktemp -d)
trap 'rm -rf "$d"' EXIT
cat > "$d/soak.c" <<'C'
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <linux/futex.h>
#include <mqueue.h>
#include <netinet/in.h>
#include <poll.h>
#include <pthread.h>
#include <sched.h>
#include <signal.h>
#include <spawn.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/epoll.h>
#include <sys/eventfd.h>
#include <sys/file.h>
#include <sys/inotify.h>
#include <sys/ipc.h>
#include <sys/mman.h>
#include <sys/msg.h>
#include <sys/prctl.h>
#include <sys/ptrace.h>
#include <sys/select.h>
#include <sys/sem.h>
#include <sys/shm.h>
#include <sys/signalfd.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/timerfd.h>
#include <sys/un.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

extern char **environ;
static const char *work;
static char path_buf[4096];
static const char *at(const char *name) {
  snprintf(path_buf, sizeof path_buf, "%s/%s", work, name);
  return path_buf;
}
static void msleep(int ms) {
  struct timespec t = {ms / 1000, (ms % 1000) * 1000000L};
  while (nanosleep(&t, &t) < 0 && errno == EINTR) {
  }
}
static double mono(void) {
  struct timespec t;
  clock_gettime(CLOCK_MONOTONIC, &t);
  return t.tv_sec + t.tv_nsec / 1e9;
}
static int reap(pid_t p) {
  int st = 0;
  if (p <= 0) return -1;
  while (waitpid(p, &st, 0) < 0)
    if (errno != EINTR) return -1;
  return st;
}
static int exited0(int st) { return st != -1 && WIFEXITED(st) && WEXITSTATUS(st) == 0; }
static int killed_by(int st, int s) { return st != -1 && WIFSIGNALED(st) && WTERMSIG(st) == s; }

/* processes */
static int processes(void) {
  volatile int ok = 0;
  for (int i = 0; i < 300; i++) {
    pid_t k = fork();
    if (k == 0) {
      execle("/bin/true", "true", (char *)NULL, environ);
      _exit(127);
    }
    ok += exited0(reap(k));
  }
  for (int i = 0; i < 100; i++) {
    pid_t k;
    char *argv[] = {"true", NULL};
    if (posix_spawn(&k, "/bin/true", NULL, NULL, argv, environ) == 0) ok += exited0(reap(k));
  }
  for (int i = 0; i < 100; i++) {
    pid_t k = vfork();
    if (k == 0) _exit(0);
    ok += exited0(reap(k));
  }
  return ok;
}

/* threads */
static void *idle(void *a) { return a; }
static void *yielder(void *a) {
  double t0 = mono();
  while (mono() - t0 < 0.02) sched_yield();
  return a;
}
static int threads(void) {
  int ok = 0;
  for (int r = 0; r < 8; r++) {
    pthread_t t[16];
    int n = 0;
    for (int i = 0; i < 16; i++) n += pthread_create(&t[n], NULL, idle, NULL) == 0;
    for (int i = 0; i < n; i++) pthread_join(t[i], NULL);
    ok += n;
  }
  pthread_attr_t at;
  pthread_attr_init(&at);
  pthread_attr_setdetachstate(&at, PTHREAD_CREATE_DETACHED);
  for (int i = 0; i < 16; i++) {
    pthread_t t;
    ok += pthread_create(&t, &at, idle, NULL) == 0;
  }
  pthread_attr_destroy(&at);
  pthread_t y[8];
  int n = 0;
  for (int i = 0; i < 8; i++) n += pthread_create(&y[n], NULL, yielder, NULL) == 0;
  for (int i = 0; i < n; i++) pthread_join(y[i], NULL);
  ok += n;
  msleep(50);
  return ok;
}

/* ended while blocked: a child of 12 threads, each blocked in one call */
static int bp_a[2], bp_b[2], b_listen, b_epoll, b_unix[2], b_lockfd;
static volatile int b_word;
static void *b_thread(void *arg) {
  long kind = (long)arg;
  char buf[65536];
  memset(buf, 'x', sizeof buf);
  struct timespec sixty = {60, 0};
  switch (kind) {
  case 0:
    if (read(bp_a[0], buf, 1) < 0) {
    }
    break;
  case 1:
    accept(b_listen, NULL, NULL);
    break;
  case 2: {
    struct epoll_event ev;
    epoll_wait(b_epoll, &ev, 1, -1);
    break;
  }
  case 3: {
    struct pollfd p = {.fd = bp_a[0], .events = POLLIN};
    poll(&p, 1, -1);
    break;
  }
  case 4: {
    fd_set rs;
    FD_ZERO(&rs);
    FD_SET(bp_a[0], &rs);
    select(bp_a[0] + 1, &rs, NULL, NULL, NULL);
    break;
  }
  case 5:
    syscall(SYS_futex, &b_word, FUTEX_WAIT_PRIVATE, 0, NULL, NULL, 0);
    break;
  case 6:
    nanosleep(&sixty, NULL);
    break;
  case 7: {
    sigset_t m;
    sigemptyset(&m);
    sigaddset(&m, SIGRTMIN + 3);
    pthread_sigmask(SIG_BLOCK, &m, NULL);
    sigtimedwait(&m, NULL, &sixty);
    break;
  }
  case 8:
    recv(b_unix[1], buf, 1, 0);
    break;
  case 9: {
    int fd = open(at("lock"), O_RDWR);
    if (fd >= 0) flock(fd, LOCK_EX);
    break;
  }
  case 10:
    pause();
    break;
  case 11:
    for (;;)
      if (write(bp_b[1], buf, sizeof buf) < 0) break;
    break;
  }
  for (;;) pause();
  return NULL;
}
static int ended_while_blocked(void) {
  int ok = 0;
  for (int round = 0; round < 4; round++) {
    int exit_variant = round % 2;
    int ready[2];
    if (pipe(bp_a) < 0 || pipe(bp_b) < 0 || pipe(ready) < 0) continue;
    b_listen = socket(AF_INET, SOCK_STREAM, 0);
    struct sockaddr_in a = {.sin_family = AF_INET, .sin_addr.s_addr = htonl(INADDR_LOOPBACK)};
    bind(b_listen, (struct sockaddr *)&a, sizeof a);
    listen(b_listen, 8);
    b_epoll = epoll_create1(0);
    struct epoll_event ev = {.events = EPOLLIN};
    epoll_ctl(b_epoll, EPOLL_CTL_ADD, bp_a[0], &ev);
    socketpair(AF_UNIX, SOCK_STREAM, 0, b_unix);
    b_lockfd = open(at("lock"), O_RDWR | O_CREAT, 0600);
    flock(b_lockfd, LOCK_EX);
    pid_t k = fork();
    if (k == 0) {
      pthread_t t;
      for (long i = 0; i < 12; i++) pthread_create(&t, NULL, b_thread, (void *)i);
      msleep(100);
      if (write(ready[1], "r", 1) < 0) _exit(2);
      if (exit_variant) {
        msleep(100);
        _exit(3);
      }
      for (;;) pause();
    }
    char c;
    if (k > 0 && read(ready[0], &c, 1) == 1) {
      msleep(50);
      if (!exit_variant) kill(k, SIGKILL);
    } else if (k > 0) {
      kill(k, SIGKILL);
    }
    int st = reap(k);
    ok += exit_variant ? (st != -1 && WIFEXITED(st) && WEXITSTATUS(st) == 3) : killed_by(st, SIGKILL);
    close(bp_a[0]);
    close(bp_a[1]);
    close(bp_b[0]);
    close(bp_b[1]);
    close(ready[0]);
    close(ready[1]);
    close(b_listen);
    close(b_epoll);
    close(b_unix[0]);
    close(b_unix[1]);
    close(b_lockfd);
  }
  unlink(at("lock"));
  return ok;
}

/* descriptors */
static int send_fds(int s, int *fds, int n) {
  char data = 'f';
  struct iovec iov = {.iov_base = &data, .iov_len = 1};
  union {
    char buf[CMSG_SPACE(8 * sizeof(int))];
    struct cmsghdr align;
  } u;
  memset(&u, 0, sizeof u);
  struct msghdr mh = {.msg_iov = &iov, .msg_iovlen = 1, .msg_control = u.buf, .msg_controllen = CMSG_SPACE(n * sizeof(int))};
  struct cmsghdr *cm = CMSG_FIRSTHDR(&mh);
  cm->cmsg_level = SOL_SOCKET;
  cm->cmsg_type = SCM_RIGHTS;
  cm->cmsg_len = CMSG_LEN(n * sizeof(int));
  memcpy(CMSG_DATA(cm), fds, n * sizeof(int));
  return sendmsg(s, &mh, 0) == 1;
}
static int traffic(void) {
  int ok = 1;
  char c;
  for (int i = 0; i < 100; i++) {
    int p[2];
    if (pipe2(p, O_CLOEXEC) < 0) {
      ok = 0;
      continue;
    }
    if (write(p[1], "x", 1) != 1 || read(p[0], &c, 1) != 1) ok = 0;
    close(p[0]);
    close(p[1]);
  }
  int types[] = {SOCK_STREAM, SOCK_DGRAM, SOCK_SEQPACKET};
  for (int i = 0; i < 99; i++) {
    int sv[2];
    if (socketpair(AF_UNIX, types[i % 3], 0, sv) < 0) {
      ok = 0;
      continue;
    }
    if (send(sv[0], "x", 1, 0) != 1 || recv(sv[1], &c, 1, 0) != 1) ok = 0;
    close(sv[0]);
    close(sv[1]);
  }
  int l = socket(AF_INET6, SOCK_STREAM, 0);
  struct sockaddr_in6 a6 = {.sin6_family = AF_INET6, .sin6_addr = IN6ADDR_LOOPBACK_INIT};
  socklen_t al = sizeof a6;
  if (l < 0 || bind(l, (struct sockaddr *)&a6, sizeof a6) < 0 || listen(l, 64) < 0 ||
      getsockname(l, (struct sockaddr *)&a6, &al) < 0)
    ok = 0;
  else
    for (int i = 0; i < 50; i++) {
      int cl = socket(AF_INET6, SOCK_STREAM, 0), sv = -1;
      char b[4];
      if (cl < 0 || connect(cl, (struct sockaddr *)&a6, sizeof a6) < 0 || (sv = accept(l, NULL, NULL)) < 0 ||
          write(cl, "ping", 4) != 4 || recv(sv, b, 4, MSG_WAITALL) != 4 || write(sv, "ping", 4) != 4 ||
          recv(cl, b, 4, MSG_WAITALL) != 4)
        ok = 0;
      if (i % 2 == 1 && cl >= 0) {
        struct linger lg = {1, 0};
        setsockopt(cl, SOL_SOCKET, SO_LINGER, &lg, sizeof lg);
      }
      if (cl >= 0) close(cl);
      if (sv >= 0) close(sv);
    }
  if (l >= 0) close(l);
  for (int i = 0; i < 20; i++) {
    int u = socket(AF_INET, SOCK_DGRAM, 0);
    struct sockaddr_in a = {.sin_family = AF_INET, .sin_addr.s_addr = htonl(INADDR_LOOPBACK)};
    socklen_t sl = sizeof a;
    char b[8];
    if (u < 0 || bind(u, (struct sockaddr *)&a, sizeof a) < 0 || getsockname(u, (struct sockaddr *)&a, &sl) < 0 ||
        sendto(u, "dgram", 5, 0, (struct sockaddr *)&a, sizeof a) != 5 || recv(u, b, sizeof b, 0) != 5)
      ok = 0;
    if (u >= 0) close(u);
  }
  return ok;
}
static int edge_epoll(void) {
  int ep = epoll_create1(EPOLL_CLOEXEC), p[50][2], ok = ep >= 0;
  for (int i = 0; i < 50; i++) {
    if (pipe(p[i]) < 0) {
      p[i][0] = p[i][1] = -1;
      ok = 0;
      continue;
    }
    struct epoll_event ev = {.events = EPOLLIN | EPOLLET, .data.u32 = (uint32_t)i};
    if (epoll_ctl(ep, EPOLL_CTL_ADD, p[i][0], &ev) < 0 || write(p[i][1], "x", 1) != 1) ok = 0;
  }
  struct epoll_event evs[64];
  if (ep < 0 || epoll_wait(ep, evs, 64, 1000) != 50) ok = 0;
  for (int i = 0; i < 50; i++)
    if (p[i][0] >= 0) {
      close(p[i][0]);
      close(p[i][1]);
    }
  if (ep >= 0) close(ep);
  return ok;
}
static int each_kind(void) {
  int ok = 1;
  uint64_t v = 1;
  int e = eventfd(0, 0);
  if (e < 0 || write(e, &v, 8) != 8 || read(e, &v, 8) != 8) ok = 0;
  if (e >= 0) close(e);
  int t = timerfd_create(CLOCK_MONOTONIC, 0);
  struct itimerspec its = {{0, 1000000}, {0, 1000000}};
  if (t < 0 || timerfd_settime(t, 0, &its, NULL) < 0 || read(t, &v, 8) != 8) ok = 0;
  if (t >= 0) close(t);
  sigset_t m;
  sigemptyset(&m);
  sigaddset(&m, SIGRTMIN + 4);
  sigprocmask(SIG_BLOCK, &m, NULL);
  int s = signalfd(-1, &m, 0);
  struct signalfd_siginfo si;
  if (s < 0 || raise(SIGRTMIN + 4) != 0 || read(s, &si, sizeof si) != sizeof si) ok = 0;
  if (s >= 0) close(s);
  int in = inotify_init1(0);
  char ib[4096];
  if (in < 0 || inotify_add_watch(in, work, IN_CREATE) < 0) {
    ok = 0;
  } else {
    int f = open(at("watched"), O_WRONLY | O_CREAT | O_TRUNC, 0600);
    if (f < 0 || read(in, ib, sizeof ib) <= 0) ok = 0;
    if (f >= 0) close(f);
    unlink(at("watched"));
  }
  if (in >= 0) close(in);
  int mf = memfd_create("soak", 0);
  char *mp = MAP_FAILED;
  if (mf < 0 || ftruncate(mf, 1 << 20) < 0 ||
      (mp = mmap(NULL, 1 << 20, PROT_READ | PROT_WRITE, MAP_SHARED, mf, 0)) == MAP_FAILED)
    ok = 0;
  else {
    memset(mp, 5, 1 << 20);
    munmap(mp, 1 << 20);
  }
  if (mf >= 0) close(mf);
  int pm = posix_openpt(O_RDWR | O_NOCTTY);
  char *name = NULL;
  if (pm < 0 || grantpt(pm) < 0 || unlockpt(pm) < 0 || !(name = ptsname(pm))) {
    ok = 0;
  } else {
    int sl = open(name, O_RDWR | O_NOCTTY);
    if (sl < 0 || write(sl, "tty\n", 4) != 4 || read(pm, ib, sizeof ib) <= 0) ok = 0;
    if (sl >= 0) close(sl);
  }
  if (pm >= 0) close(pm);
  return ok;
}
static int passed(void) {
  int ok = 1, sv[2];
  if (socketpair(AF_UNIX, SOCK_DGRAM, 0, sv) < 0) return 0;
  pid_t k = fork();
  if (k == 0) {
    close(sv[0]);
    char data;
    struct iovec iov = {.iov_base = &data, .iov_len = 1};
    union {
      char buf[CMSG_SPACE(8 * sizeof(int))];
      struct cmsghdr align;
    } u;
    struct msghdr mh = {.msg_iov = &iov, .msg_iovlen = 1, .msg_control = u.buf, .msg_controllen = sizeof u.buf};
    if (recvmsg(sv[1], &mh, 0) != 1) _exit(1);
    struct cmsghdr *cm = CMSG_FIRSTHDR(&mh);
    if (!cm || cm->cmsg_type != SCM_RIGHTS || cm->cmsg_len != CMSG_LEN(8 * sizeof(int))) _exit(2);
    for (int i = 0; i < 900; i++)
      if (dup(0) < 0) _exit(3);
    _exit(0);
  }
  int fds[8];
  for (int i = 0; i < 8; i++) fds[i] = open("/dev/null", O_RDONLY);
  if (k < 0 || !send_fds(sv[0], fds, 8)) ok = 0;
  for (int i = 0; i < 8; i++)
    if (fds[i] >= 0) close(fds[i]);
  if (!exited0(reap(k))) ok = 0;
  close(sv[0]);
  close(sv[1]);

  /* in flight: sent where nobody reads, then both ends closed */
  int n = open("/dev/null", O_RDONLY), st[2];
  if (n >= 0 && socketpair(AF_UNIX, SOCK_STREAM, 0, st) == 0) {
    int same[8];
    for (int i = 0; i < 8; i++) same[i] = n;
    send_fds(st[0], same, 8);
    close(st[0]);
    close(st[1]);
  }
  if (n >= 0) close(n);
  return ok;
}

/* files */
static int files(void) {
  int ok = 1;
  char buf[4096], name[4200], name2[4200];
  for (int i = 0; i < 200; i++) {
    memset(buf, i & 255, sizeof buf);
    snprintf(name, sizeof name, "%s/f%d", work, i);
    snprintf(name2, sizeof name2, "%s/g%d", work, i);
    int f = open(name, O_WRONLY | O_CREAT | O_TRUNC, 0600);
    if (f < 0 || write(f, buf, sizeof buf) != (long)sizeof buf) ok = 0;
    if (f >= 0) close(f);
    if (rename(name, name2) < 0) ok = 0;
    f = open(name2, O_RDONLY);
    memset(buf, 0, sizeof buf);
    if (f < 0 || read(f, buf, sizeof buf) != (long)sizeof buf || (unsigned char)buf[100] != (i & 255)) ok = 0;
    if (f >= 0) close(f);
    unlink(name2);
  }
  char big[4096];
  snprintf(big, sizeof big, "%s", at("big"));
  int b = open(big, O_RDWR | O_CREAT | O_TRUNC, 0600);
  if (b >= 0 && ftruncate(b, 8 << 20) == 0) {
    char *m = mmap(NULL, 8 << 20, PROT_READ | PROT_WRITE, MAP_SHARED, b, 0);
    if (m != MAP_FAILED) {
      memset(m, 1, 8 << 20);
      msync(m, 8 << 20, MS_SYNC);
      munmap(m, 8 << 20);
    }
  }
  if (b >= 0) close(b);
  pid_t k = fork();
  if (k == 0) {
    int f = open(big, O_RDWR);
    struct flock fl = {.l_type = F_WRLCK, .l_whence = SEEK_SET, .l_start = 0, .l_len = 4096};
    if (f >= 0) fcntl(f, F_SETLKW, &fl);
    for (;;) pause();
  }
  msleep(30);
  if (k > 0) kill(k, SIGKILL);
  reap(k);
  int f = open(big, O_RDWR);
  struct flock fl = {.l_type = F_WRLCK, .l_whence = SEEK_SET, .l_start = 0, .l_len = 4096};
  if (f < 0 || fcntl(f, F_SETLK, &fl) < 0) ok = 0;
  if (f >= 0) {
    fl.l_type = F_UNLCK;
    fcntl(f, F_SETLK, &fl);
    close(f);
  }
  unlink(big);
  int tf = open(work, O_TMPFILE | O_RDWR, 0600);
  if (tf >= 0) {
    char proc[64];
    snprintf(proc, sizeof proc, "/proc/self/fd/%d", tf);
    if (write(tf, "t", 1) == 1 && linkat(AT_FDCWD, proc, AT_FDCWD, at("linked"), AT_SYMLINK_FOLLOW) == 0)
      unlink(at("linked"));
    close(tf);
  }
  char tree[4096];
  snprintf(tree, sizeof tree, "%s", at("tree"));
  if (mkdir(tree, 0700) < 0) ok = 0;
  for (int i = 0; i < 50; i++) {
    snprintf(name, sizeof name, "%s/d%d", tree, i);
    if (mkdir(name, 0700) < 0) ok = 0;
  }
  for (int i = 0; i < 50; i++) {
    snprintf(name, sizeof name, "%s/d%d", tree, i);
    if (rmdir(name) < 0) ok = 0;
  }
  if (rmdir(tree) < 0) ok = 0;
  return ok;
}

/* memory */
static int memory(void) {
  int ok = 1;
  long pg = sysconf(_SC_PAGESIZE);
  size_t m64 = 64UL << 20, m96 = 96UL << 20;
  char *p = mmap(NULL, m64, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
  if (p == MAP_FAILED) {
    ok = 0;
  } else {
    memset(p, 3, m64);
    char *q = mremap(p, m64, m96, MREMAP_MAYMOVE);
    if (q == MAP_FAILED) {
      ok = 0;
      munmap(p, m64);
    } else {
      for (int i = 0; i < 256; i += 2)
        if (mprotect(q + i * pg, pg, PROT_READ) < 0) ok = 0;
      if (munmap(q, m96) < 0) ok = 0;
    }
  }
  volatile int *shared = mmap(NULL, pg, PROT_READ | PROT_WRITE, MAP_SHARED | MAP_ANONYMOUS, -1, 0);
  if (shared == MAP_FAILED) return 0;
  *shared = 0;
  pid_t k = fork();
  if (k == 0) {
    size_t big = 128UL << 20;
    char *b = mmap(NULL, big, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    if (b == MAP_FAILED) _exit(1);
    memset(b, 9, big);
    *shared = 42;
    _exit(0);
  }
  if (!exited0(reap(k)) || *shared != 42) ok = 0;
  munmap((void *)shared, pg);

  int id = shmget(IPC_PRIVATE, 1 << 20, IPC_CREAT | 0600);
  void *sp = id < 0 ? (void *)-1 : shmat(id, NULL, 0);
  if (sp == (void *)-1) {
    ok = 0;
  } else {
    memset(sp, 4, 1 << 20);
    if (shmdt(sp) < 0) ok = 0;
  }
  if (id < 0 || shmctl(id, IPC_RMID, NULL) < 0) ok = 0;
  int sid = semget(IPC_PRIVATE, 4, IPC_CREAT | 0600);
  struct sembuf op = {0, 1, SEM_UNDO};
  if (sid < 0 || semop(sid, &op, 1) < 0) ok = 0;
  if (sid < 0 || semctl(sid, 0, IPC_RMID) < 0) ok = 0;
  int qid = msgget(IPC_PRIVATE, IPC_CREAT | 0600);
  struct {
    long type;
    char text[8];
  } msg = {1, "message"}, back;
  if (qid < 0 || msgsnd(qid, &msg, 8, 0) < 0 || msgrcv(qid, &back, 8, 0, 0) != 8) ok = 0;
  if (qid < 0 || msgctl(qid, IPC_RMID, NULL) < 0) ok = 0;

  char name[64];
  snprintf(name, sizeof name, "/soak-%d", getpid());
  mqd_t q = mq_open(name, O_CREAT | O_RDWR, 0600, NULL);
  if (q != (mqd_t)-1) {
    mq_send(q, "m", 1, 0);
    mq_close(q);
    mq_unlink(name);
  }
  int so = shm_open(name, O_CREAT | O_RDWR, 0600);
  if (so >= 0) {
    if (ftruncate(so, 65536) < 0) {
    }
    close(so);
    shm_unlink(name);
  }
  return ok;
}

/* signals */
static volatile int usr1;
static void h_usr1(int s) { (void)s; usr1++; }
static int signals(void) {
  int ok = 1;
  struct sigaction sa;
  memset(&sa, 0, sizeof sa);
  sa.sa_handler = h_usr1;
  sigaction(SIGUSR1, &sa, NULL);
  usr1 = 0;
  for (int i = 0; i < 200; i++) raise(SIGUSR1);
  if (usr1 != 200) ok = 0;

  pid_t k = fork();
  if (k == 0)
    for (;;) pause();
  int st = 0;
  kill(k, SIGSTOP);
  if (waitpid(k, &st, WUNTRACED) != k || !WIFSTOPPED(st)) ok = 0;
  kill(k, SIGCONT);
  if (waitpid(k, &st, WCONTINUED) != k || !WIFCONTINUED(st)) ok = 0;
  kill(k, SIGKILL);
  if (!killed_by(reap(k), SIGKILL)) ok = 0;

  sigset_t m;
  sigemptyset(&m);
  sigaddset(&m, SIGRTMIN + 1);
  sigprocmask(SIG_BLOCK, &m, NULL);
  k = fork();
  if (k == 0)
    for (;;) pause();
  sigprocmask(SIG_UNBLOCK, &m, NULL);
  msleep(20);
  for (int i = 0; i < 100; i++) {
    union sigval v = {.sival_int = i};
    sigqueue(k, SIGRTMIN + 1, v);
  }
  kill(k, SIGKILL);
  reap(k);

  k = fork();
  if (k == 0) {
    ptrace(PTRACE_TRACEME, 0, NULL, NULL);
    raise(SIGSTOP);
    for (;;) getppid();
  }
  if (waitpid(k, &st, 0) != k || !WIFSTOPPED(st) || WSTOPSIG(st) != SIGSTOP) ok = 0;
  if (ptrace(PTRACE_SETOPTIONS, k, NULL, (void *)(long)(PTRACE_O_TRACESYSGOOD | PTRACE_O_EXITKILL)) < 0 ||
      ptrace(PTRACE_SYSCALL, k, NULL, NULL) < 0)
    ok = 0;
  if (waitpid(k, &st, 0) != k || !WIFSTOPPED(st) || WSTOPSIG(st) != (SIGTRAP | 0x80)) ok = 0;
  kill(k, SIGKILL);
  if (!killed_by(reap(k), SIGKILL)) ok = 0;

  timer_t t;
  struct sigevent ev;
  memset(&ev, 0, sizeof ev);
  ev.sigev_notify = SIGEV_NONE;
  struct itimerspec its = {{0, 0}, {10, 0}};
  if (timer_create(CLOCK_MONOTONIC, &ev, &t) < 0) {
    ok = 0;
  } else {
    if (timer_settime(t, 0, &its, NULL) < 0) ok = 0;
    if (timer_delete(t) < 0) ok = 0;
  }
  return ok;
}

/* orphans */
static int orphans(void) {
  for (int i = 0; i < 50; i++) {
    int reaper = i < 25;
    prctl(PR_SET_CHILD_SUBREAPER, reaper ? 1 : 0);
    pid_t k = fork();
    if (k == 0) {
      if (fork() == 0) {
        prctl(PR_SET_NAME, reaper ? "soak-reaped" : "soak-orphan");
        msleep(20);
        _exit(0);
      }
      _exit(0);
    }
    reap(k);
  }
  prctl(PR_SET_CHILD_SUBREAPER, 1);
  msleep(100);
  while (wait(NULL) > 0 || errno == EINTR) {
  }
  msleep(900);
  int left = -1;
  FILE *f = popen("grep -s '^Name:.soak-orphan$' /proc/[0-9]*/status | wc -l", "r");
  if (f) {
    if (fscanf(f, "%d", &left) != 1) left = -1;
    pclose(f);
  }
  return left;
}

static void mark(int n) {
  char tmp[64], want[32];
  snprintf(tmp, sizeof tmp, "/tmp/census-mark.%d", getpid());
  int len = snprintf(want, sizeof want, "%d\n", n);
  int f = open(tmp, O_WRONLY | O_CREAT | O_TRUNC, 0644);
  if (f < 0) return;
  if (write(f, want, len) != len) {
  }
  close(f);
  rename(tmp, "/tmp/census-mark");
  for (int i = 0; i < 400; i++) {
    char got[32];
    int a = open("/tmp/census-ack", O_RDONLY), g = 0;
    if (a >= 0) {
      g = (int)read(a, got, sizeof got);
      close(a);
    }
    if (g == len && memcmp(got, want, len) == 0) return;
    msleep(50);
  }
}

int main(int argc, char **argv) {
  setvbuf(stdout, NULL, _IONBF, 0);
  if (argc < 3) return 2;
  work = argv[1];
  int cycles = atoi(argv[2]), failures = 0;
  for (int c = 1; c <= cycles; c++) {
    prctl(PR_SET_CHILD_SUBREAPER, 1);
    int procs = processes();
    int thr = threads();
    int ended = ended_while_blocked();
    int desc = traffic();
    desc &= edge_epoll();
    desc &= each_kind();
    desc &= passed();
    int fil = files();
    int mem = memory();
    int sig = signals();
    int orph = orphans();
    while (waitpid(-1, NULL, WNOHANG) > 0) {
    }
    failures += (procs != 500) + (thr != 152) + (ended != 4) + !desc + !fil + !mem + !sig + (orph != 0);
    printf("cycle %d: processes %d, threads %d, ended while blocked %d, descriptors %s, files %s, memory %s, signals %s, "
           "orphans left %d\n",
           c, procs, thr, ended, desc ? "ok" : "FAILED", fil ? "ok" : "FAILED", mem ? "ok" : "FAILED",
           sig ? "ok" : "FAILED", orph);
    mark(c);
  }
  printf("failures %d\n", failures);
  return failures ? 1 : 0;
}
C
gcc -w -O1 -pthread -o "$d/soak" "$d/soak.c" || exit 2
"$d/soak" "$d" 12
echo "== the next command runs"
id -u > /dev/null && echo alive
