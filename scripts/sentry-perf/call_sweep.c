/*
 * The single-call sweep of the performance comparison (group `calls` of cases.toml).
 *
 *   call-sweep list              the case names, one a line, in the order of cases.toml
 *   call-sweep version           the version; a new case or a changed call raises it, and
 *                                every calls case's `needs` names its marker
 *   call-sweep <case> <turns>    SWEEP <case> <turns> <ns a turn, one decimal>
 *
 * A turn is one common system call, or a small pair that undoes itself, with arguments that
 * end it at once. Every call is a raw syscall() but sigaction, the mmap and munmap of
 * mmap_munmap, and getpid, which go through the C library. The fixtures are made once before any
 * turn; a warm run of min(turns, 1000) turns is not timed; then CLOCK_MONOTONIC brackets <turns>
 * turns.
 *
 * Build: cc -O2 -static -o call-sweep call_sweep.c
 */
#define _GNU_SOURCE
#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>
#include <poll.h>
#include <sched.h>
#include <sys/epoll.h>
#include <sys/eventfd.h>
#include <sys/file.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <sys/prctl.h>
#include <sys/resource.h>
#include <sys/select.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/statfs.h>
#include <sys/syscall.h>
#include <sys/time.h>
#include <sys/timerfd.h>
#include <sys/times.h>
#include <sys/uio.h>
#include <sys/un.h>
#include <sys/wait.h>
#include <linux/stat.h>

#define VERSION "2"
#define S(...) syscall(__VA_ARGS__)
#define CASE(name, ...) \
  static void c_##name(long n) { for (long i = 0; i < n; i++) { (void)i; __VA_ARGS__; } }

static char path[64], path2[64];
static int file, null_, zero, dirfd_, pfd[2], sp[2], ufd[2], ep, efd, tfd, lsock;
/* Page-aligned, so the calls that take a page (madvise, mincore) take a whole one. */
static char buf[8192] __attribute__((aligned(4096)));
static struct stat st;
static struct statx stx;
static struct statfs sfs;
static struct timespec ts0 = {0, 0};

static void nothing(int sig) { (void)sig; }

static void setup(void) {
  snprintf(path, sizeof path, "/tmp/sweep.%d", (int)getpid());
  snprintf(path2, sizeof path2, "/tmp/sweep.%d.b", (int)getpid());
  file = open(path, O_RDWR | O_CREAT | O_TRUNC, 0644);
  if (file < 0 || write(file, buf, 4096) != 4096) {
    perror("call-sweep: the file");
    exit(1);
  }
  null_ = open("/dev/null", O_RDWR);
  zero = open("/dev/zero", O_RDONLY);
  dirfd_ = open("/tmp", O_RDONLY | O_DIRECTORY);
  if (pipe(pfd) || socketpair(AF_UNIX, SOCK_STREAM, 0, sp) || socketpair(AF_UNIX, SOCK_DGRAM, 0, ufd)) {
    perror("call-sweep: a pipe or a socket pair");
    exit(1);
  }
  ep = epoll_create1(0);
  struct epoll_event ev = {.events = EPOLLIN, .data.fd = pfd[0]};
  epoll_ctl(ep, EPOLL_CTL_ADD, pfd[0], &ev);
  efd = eventfd(0, EFD_NONBLOCK);
  tfd = timerfd_create(CLOCK_MONOTONIC, TFD_NONBLOCK);
  lsock = socket(AF_UNIX, SOCK_STREAM | SOCK_NONBLOCK, 0);
  struct sockaddr_un a = {.sun_family = AF_UNIX};
  bind(lsock, (struct sockaddr *)&a, sizeof(sa_family_t)); /* the kernel picks an abstract name */
  listen(lsock, 8);
}

/* Descriptors */
CASE(dup_close, int d = S(SYS_dup, file); S(SYS_close, d))
CASE(dup2_same, S(SYS_dup2, file, 200))
CASE(dup3, S(SYS_dup3, file, 201, O_CLOEXEC))
CASE(fcntl_getfd, S(SYS_fcntl, file, F_GETFD))
CASE(fcntl_getfl, S(SYS_fcntl, file, F_GETFL))
CASE(fcntl_setfl, S(SYS_fcntl, pfd[0], F_SETFL, O_NONBLOCK))
CASE(fcntl_setfd, S(SYS_fcntl, file, F_SETFD, FD_CLOEXEC))
CASE(fcntl_dupfd_close, int d = S(SYS_fcntl, file, F_DUPFD_CLOEXEC, 100); S(SYS_close, d))
CASE(fcntl_getlk, struct flock l; memset(&l, 0, sizeof l); l.l_type = F_WRLCK; S(SYS_fcntl, file, F_GETLK, &l))
CASE(fcntl_setlk, struct flock l = {.l_type = F_RDLCK, .l_whence = SEEK_SET, .l_start = 0, .l_len = 1};
     S(SYS_fcntl, file, F_SETLK, &l))
CASE(flock_sh, S(SYS_flock, file, LOCK_SH | LOCK_NB))
CASE(ioctl_fionread_pipe, int v; S(SYS_ioctl, pfd[0], FIONREAD, &v))
CASE(ioctl_fionread_sock, int v; S(SYS_ioctl, sp[0], FIONREAD, &v))
CASE(ioctl_tcgets_notty, S(SYS_ioctl, file, 0x5401, buf))
CASE(ioctl_fionbio, int v = 1; S(SYS_ioctl, sp[0], FIONBIO, &v))
CASE(ioctl_fioclex, S(SYS_ioctl, file, FIOCLEX))

/* Files by descriptor */
CASE(read_file_1, S(SYS_pread64, file, buf, 1, 0))
CASE(read_seq_wrap, if (S(SYS_read, file, buf, 1) == 0) S(SYS_lseek, file, 0, SEEK_SET))
CASE(pwrite_file_1, S(SYS_pwrite64, file, buf, 1, 0))
CASE(write_null_1, S(SYS_write, null_, buf, 1))
CASE(read_zero_1, S(SYS_read, zero, buf, 1))
CASE(readv_file, struct iovec v = {buf, 1}; S(SYS_preadv, file, &v, 1, 0, 0))
CASE(writev_null, struct iovec v = {buf, 1}; S(SYS_writev, null_, &v, 1))
CASE(writev_file_2, struct iovec v[2] = {{buf, 1}, {buf + 1, 1}}; S(SYS_pwritev, file, v, 2, 0, 0))
CASE(lseek_cur, S(SYS_lseek, file, 0, SEEK_CUR))
CASE(fstat_file, S(SYS_fstat, file, &st))
CASE(fstat_pipe, S(SYS_fstat, pfd[0], &st))
CASE(fstat_sock, S(SYS_fstat, sp[0], &st))
CASE(statx_fd, S(SYS_statx, file, "", AT_EMPTY_PATH, 0x7ff, &stx))
CASE(fstatfs, S(SYS_fstatfs, file, &sfs))
CASE(ftruncate_same, S(SYS_ftruncate, file, 4096))
CASE(fdatasync_null, S(SYS_fdatasync, null_))
CASE(fadvise, S(SYS_fadvise64, file, 0, 0, POSIX_FADV_SEQUENTIAL))
CASE(fchmod, S(SYS_fchmod, file, 0644))
CASE(fgetxattr_none, S(SYS_fgetxattr, file, "user.none", buf, 64))
CASE(getdents_end, S(SYS_getdents64, dirfd_, buf, 8192); S(SYS_lseek, dirfd_, 0, SEEK_SET))

/* Paths */
CASE(stat_path, S(SYS_newfstatat, AT_FDCWD, path, &st, 0))
CASE(lstat_path, S(SYS_newfstatat, AT_FDCWD, path, &st, AT_SYMLINK_NOFOLLOW))
CASE(stat_missing, S(SYS_newfstatat, AT_FDCWD, "/tmp/sweep.none", &st, 0))
CASE(statx_path, S(SYS_statx, AT_FDCWD, path, 0, 0x7ff, &stx))
CASE(access_path, S(SYS_faccessat, AT_FDCWD, path, R_OK))
CASE(readlink_exe, S(SYS_readlinkat, AT_FDCWD, "/proc/self/exe", buf, 256))
CASE(readlink_notlink, S(SYS_readlinkat, AT_FDCWD, path, buf, 256))
CASE(open_close, int d = S(SYS_openat, AT_FDCWD, path, O_RDONLY); S(SYS_close, d))
CASE(open_missing, S(SYS_openat, AT_FDCWD, "/tmp/sweep.none", O_RDONLY))
CASE(openat_dir_close, int d = S(SYS_openat, dirfd_, path + 5, O_RDONLY); S(SYS_close, d))
CASE(getcwd, S(SYS_getcwd, buf, 256))
CASE(chdir_dot, S(SYS_chdir, "."))
CASE(mkdir_rmdir, S(SYS_mkdirat, AT_FDCWD, path2, 0755); S(SYS_unlinkat, AT_FDCWD, path2, AT_REMOVEDIR))
CASE(create_unlink, int d = S(SYS_openat, AT_FDCWD, path2, O_WRONLY | O_CREAT, 0644); S(SYS_close, d);
     S(SYS_unlinkat, AT_FDCWD, path2, 0))
CASE(rename_pair, S(SYS_renameat, AT_FDCWD, path, AT_FDCWD, path2); S(SYS_renameat, AT_FDCWD, path2, AT_FDCWD, path))
CASE(utimensat_now, S(SYS_utimensat, AT_FDCWD, path, NULL, 0))
CASE(chmod_path, S(SYS_fchmodat, AT_FDCWD, path, 0644))
CASE(getxattr_none, S(SYS_getxattr, path, "user.none", buf, 64))
CASE(statfs_path, S(SYS_statfs, "/tmp", &sfs))

/* Attributes */
CASE(lgetxattr_selinux, S(SYS_lgetxattr, path, "security.selinux", buf, 255))
CASE(getxattr_acl, S(SYS_getxattr, path, "system.posix_acl_access", buf, 255))
CASE(listxattr_path, S(SYS_listxattr, path, buf, 255))
CASE(llistxattr_path, S(SYS_llistxattr, path, buf, 255))
CASE(flistxattr, S(SYS_flistxattr, file, buf, 255))

/* Time */
CASE(clock_monotonic_call, struct timespec t; S(SYS_clock_gettime, CLOCK_MONOTONIC, &t))
CASE(clock_process_cpu, struct timespec t; S(SYS_clock_gettime, CLOCK_PROCESS_CPUTIME_ID, &t))
CASE(clock_thread_cpu, struct timespec t; S(SYS_clock_gettime, CLOCK_THREAD_CPUTIME_ID, &t))
CASE(gettimeofday_call, struct timeval t; S(SYS_gettimeofday, &t, 0))
CASE(nanosleep_0, S(SYS_nanosleep, &ts0, 0))
CASE(clock_nanosleep_0, S(SYS_clock_nanosleep, CLOCK_MONOTONIC, 0, &ts0, 0))
CASE(timerfd_settime, struct itimerspec v = {{0, 0}, {100, 0}}; S(SYS_timerfd_settime, tfd, 0, &v, 0))
CASE(timerfd_gettime, struct itimerspec v; S(SYS_timerfd_gettime, tfd, &v))
CASE(getitimer, struct itimerval v; S(SYS_getitimer, ITIMER_REAL, &v))
CASE(times_call, struct tms t; S(SYS_times, &t))

/* Process */
CASE(getppid, S(SYS_getppid))
CASE(getuid, S(SYS_getuid))
CASE(getpgid, S(SYS_getpgid, 0))
CASE(getrusage_self, struct rusage u; S(SYS_getrusage, RUSAGE_SELF, &u))
CASE(getrusage_thread, struct rusage u; S(SYS_getrusage, RUSAGE_THREAD, &u))
CASE(prlimit_get, struct rlimit r; S(SYS_prlimit64, 0, RLIMIT_NOFILE, 0, &r))
CASE(sched_getaffinity, S(SYS_sched_getaffinity, 0, 128, buf))
CASE(sched_yield, S(SYS_sched_yield))
CASE(getpriority, S(SYS_getpriority, PRIO_PROCESS, 0))
CASE(uname_call, S(SYS_uname, buf))
CASE(sysinfo_call, S(SYS_sysinfo, buf))
CASE(umask_call, S(SYS_umask, 022))
CASE(prctl_get_name, S(SYS_prctl, PR_GET_NAME, buf))
CASE(prctl_set_name, S(SYS_prctl, PR_SET_NAME, "sweep"))
CASE(getrandom_16, S(SYS_getrandom, buf, 16, 0))
CASE(capget, struct { unsigned version; int pid; } h = {0x20080522, 0}; S(SYS_capget, &h, buf))
CASE(getgroups, S(SYS_getgroups, 64, buf))
CASE(getcpu, unsigned cpu; S(SYS_getcpu, &cpu, 0, 0))
CASE(wait4_nochild, S(SYS_wait4, -1, 0, WNOHANG, 0))
CASE(waitid_nochild, S(SYS_waitid, P_ALL, 0, buf, WEXITED | WNOHANG, 0))

/* Signals */
CASE(sigprocmask_set, unsigned long none = 0, old; S(SYS_rt_sigprocmask, SIG_SETMASK, &none, &old, 8))
CASE(sigprocmask_get, unsigned long old; S(SYS_rt_sigprocmask, SIG_SETMASK, 0, &old, 8))
CASE(sigaction_install, struct sigaction a; memset(&a, 0, sizeof a); a.sa_handler = nothing;
     sigaction(SIGUSR1, &a, 0))
CASE(sigaction_get, char old[64]; S(SYS_rt_sigaction, SIGUSR1, 0, old, 8))
CASE(sigaltstack_get, stack_t old; S(SYS_sigaltstack, 0, &old))
CASE(sigpending, unsigned long set; S(SYS_rt_sigpending, &set, 8))
CASE(kill_self_0, S(SYS_kill, getpid(), 0))
CASE(tgkill_self_0, S(SYS_tgkill, getpid(), S(SYS_gettid), 0))
CASE(sigtimedwait_0, unsigned long set = 1UL << (SIGUSR2 - 1); S(SYS_rt_sigtimedwait, &set, 0, &ts0, 8))
CASE(signal_self_handled, S(SYS_tgkill, getpid(), S(SYS_gettid), SIGUSR1))

/* Memory */
CASE(mmap_munmap, void *p = mmap(0, 4096, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
     munmap(p, 4096))
CASE(mprotect_toggle, S(SYS_mprotect, buf + 4096 - ((unsigned long)buf & 4095), 4096,
                        (i & 1) ? PROT_READ : PROT_READ | PROT_WRITE))
CASE(madvise_normal, S(SYS_madvise, buf, 4096, MADV_NORMAL))
CASE(brk_0, S(SYS_brk, 0))
CASE(mincore_page, unsigned char v; S(SYS_mincore, (void *)((unsigned long)buf & ~4095UL), 4096, &v))
CASE(munmap_nothing, S(SYS_munmap, 0x700000000000UL, 4096))

/* Waits and events */
CASE(poll_1, struct pollfd p = {pfd[0], POLLIN, 0}; S(SYS_poll, &p, 1, 0))
CASE(poll_2, struct pollfd p[2] = {{pfd[0], POLLIN, 0}, {sp[0], POLLIN, 0}}; S(SYS_poll, p, 2, 0))
CASE(ppoll_1, struct pollfd p = {pfd[0], POLLIN, 0}; struct timespec t = {0, 0}; S(SYS_ppoll, &p, 1, &t, 0, 8))
CASE(poll_1_ready, struct pollfd p = {pfd[1], POLLOUT, 0}; S(SYS_poll, &p, 1, 0))
CASE(select_1, fd_set r; FD_ZERO(&r); FD_SET(pfd[0], &r); struct timeval t = {0, 0};
     S(SYS_select, pfd[0] + 1, &r, 0, 0, &t))
CASE(pselect_1, fd_set r; FD_ZERO(&r); FD_SET(pfd[0], &r); struct timespec t = {0, 0};
     S(SYS_pselect6, pfd[0] + 1, &r, 0, 0, &t, 0))
CASE(select_rw, fd_set r, w; FD_ZERO(&r); FD_ZERO(&w); FD_SET(pfd[0], &r); FD_SET(pfd[1], &w);
     struct timeval t = {0, 0}; S(SYS_select, pfd[1] + 1, &r, &w, 0, &t))
CASE(epoll_wait_0, struct epoll_event e[8]; S(SYS_epoll_wait, ep, e, 8, 0))
CASE(epoll_pwait_0, struct epoll_event e[8]; S(SYS_epoll_pwait, ep, e, 8, 0, 0, 8))
CASE(epoll_ctl_mod, struct epoll_event e = {.events = EPOLLIN, .data.fd = pfd[0]};
     S(SYS_epoll_ctl, ep, EPOLL_CTL_MOD, pfd[0], &e))
CASE(epoll_ctl_add_del, struct epoll_event e = {.events = EPOLLIN, .data.fd = sp[0]};
     S(SYS_epoll_ctl, ep, EPOLL_CTL_ADD, sp[0], &e); S(SYS_epoll_ctl, ep, EPOLL_CTL_DEL, sp[0], &e))
CASE(eventfd_write_read, unsigned long long v = 1; S(SYS_write, efd, &v, 8); S(SYS_read, efd, &v, 8))
CASE(futex_wake_none, static int w; S(SYS_futex, &w, 1 /* FUTEX_WAKE */, 1, 0, 0, 0))
CASE(futex_wait_changed, static int w; S(SYS_futex, &w, 0 /* FUTEX_WAIT */, 1, 0, 0, 0))

/* Pipes and sockets */
CASE(pipe_write_read, S(SYS_write, pfd[1], buf, 1); S(SYS_read, pfd[0], buf, 1))
CASE(pipe2_close, int p[2]; S(SYS_pipe2, p, O_CLOEXEC); S(SYS_close, p[0]); S(SYS_close, p[1]))
CASE(sock_write_read, S(SYS_write, sp[0], buf, 1); S(SYS_read, sp[1], buf, 1))
CASE(sock_sendto_recvfrom, S(SYS_sendto, sp[0], buf, 1, 0, 0, 0); S(SYS_recvfrom, sp[1], buf, 1, 0, 0, 0))
CASE(sock_sendmsg_recvmsg, struct iovec v = {buf, 1}; struct msghdr m = {.msg_iov = &v, .msg_iovlen = 1};
     S(SYS_sendmsg, sp[0], &m, 0); S(SYS_recvmsg, sp[1], &m, 0))
CASE(sock_sendmmsg_recvmmsg, struct iovec v = {buf, 1};
     struct mmsghdr m = {.msg_hdr = {.msg_iov = &v, .msg_iovlen = 1}};
     S(SYS_sendmmsg, sp[0], &m, 1, 0); S(SYS_recvmmsg, sp[1], &m, 1, 0, 0))
CASE(sock_writev_readv, struct iovec v = {buf, 1}; S(SYS_writev, sp[0], &v, 1); S(SYS_readv, sp[1], &v, 1))
CASE(dgram_sendto_recvfrom, S(SYS_sendto, ufd[0], buf, 1, 0, 0, 0); S(SYS_recvfrom, ufd[1], buf, 1, 0, 0, 0))
CASE(recv_nothing, S(SYS_recvfrom, sp[1], buf, 1, MSG_DONTWAIT, 0, 0))
CASE(recvfrom_addr_nothing, char a[128]; socklen_t l = 128; S(SYS_recvfrom, ufd[1], buf, 1, MSG_DONTWAIT, a, &l))
CASE(getsockopt_type, int v; socklen_t l = 4; S(SYS_getsockopt, sp[0], SOL_SOCKET, SO_TYPE, &v, &l))
CASE(getsockopt_error, int v; socklen_t l = 4; S(SYS_getsockopt, sp[0], SOL_SOCKET, SO_ERROR, &v, &l))
CASE(setsockopt_rcvbuf, int v = 65536; S(SYS_setsockopt, sp[0], SOL_SOCKET, SO_RCVBUF, &v, sizeof v))
CASE(getsockname, socklen_t l = 128; S(SYS_getsockname, sp[0], buf, &l))
CASE(getpeername, socklen_t l = 128; S(SYS_getpeername, sp[0], buf, &l))
CASE(accept_nothing, S(SYS_accept4, lsock, 0, 0, SOCK_CLOEXEC))
CASE(socket_close, int d = S(SYS_socket, AF_UNIX, SOCK_STREAM, 0); S(SYS_close, d))
CASE(socketpair_close, int p[2]; S(SYS_socketpair, AF_UNIX, SOCK_STREAM, 0, p); S(SYS_close, p[0]);
     S(SYS_close, p[1]))
CASE(shutdown_notconn, S(SYS_shutdown, lsock, SHUT_RD))

#define E(x) {#x, c_##x}
static const struct {
  const char *name;
  void (*run)(long);
} cases[] = {
    E(dup_close), E(dup2_same), E(dup3), E(fcntl_getfd), E(fcntl_getfl), E(fcntl_setfl), E(fcntl_setfd),
    E(fcntl_dupfd_close), E(fcntl_getlk), E(fcntl_setlk), E(flock_sh), E(ioctl_fionread_pipe),
    E(ioctl_fionread_sock), E(ioctl_tcgets_notty), E(ioctl_fionbio), E(ioctl_fioclex),
    E(read_file_1), E(read_seq_wrap), E(pwrite_file_1), E(write_null_1), E(read_zero_1), E(readv_file),
    E(writev_null), E(writev_file_2), E(lseek_cur), E(fstat_file), E(fstat_pipe), E(fstat_sock),
    E(statx_fd), E(fstatfs), E(ftruncate_same), E(fdatasync_null), E(fadvise), E(fchmod),
    E(fgetxattr_none), E(getdents_end),
    E(stat_path), E(lstat_path), E(stat_missing), E(statx_path), E(access_path), E(readlink_exe),
    E(readlink_notlink), E(open_close), E(open_missing), E(openat_dir_close), E(getcwd), E(chdir_dot),
    E(mkdir_rmdir), E(create_unlink), E(rename_pair), E(utimensat_now), E(chmod_path),
    E(getxattr_none), E(statfs_path),
    E(lgetxattr_selinux), E(getxattr_acl), E(listxattr_path), E(llistxattr_path), E(flistxattr),
    E(clock_monotonic_call), E(clock_process_cpu), E(clock_thread_cpu), E(gettimeofday_call),
    E(nanosleep_0), E(clock_nanosleep_0), E(timerfd_settime), E(timerfd_gettime), E(getitimer),
    E(times_call),
    E(getppid), E(getuid), E(getpgid), E(getrusage_self), E(getrusage_thread), E(prlimit_get),
    E(sched_getaffinity), E(sched_yield), E(getpriority), E(uname_call), E(sysinfo_call), E(umask_call),
    E(prctl_get_name), E(prctl_set_name), E(getrandom_16), E(capget), E(getgroups), E(getcpu),
    E(wait4_nochild), E(waitid_nochild),
    E(sigprocmask_set), E(sigprocmask_get), E(sigaction_install), E(sigaction_get), E(sigaltstack_get),
    E(sigpending), E(kill_self_0), E(tgkill_self_0), E(sigtimedwait_0), E(signal_self_handled),
    E(mmap_munmap), E(mprotect_toggle), E(madvise_normal), E(brk_0), E(mincore_page), E(munmap_nothing),
    E(poll_1), E(poll_2), E(ppoll_1), E(poll_1_ready), E(select_1), E(pselect_1), E(select_rw),
    E(epoll_wait_0), E(epoll_pwait_0), E(epoll_ctl_mod), E(epoll_ctl_add_del), E(eventfd_write_read),
    E(futex_wake_none), E(futex_wait_changed),
    E(pipe_write_read), E(pipe2_close), E(sock_write_read), E(sock_sendto_recvfrom),
    E(sock_sendmsg_recvmsg), E(sock_sendmmsg_recvmmsg), E(sock_writev_readv), E(dgram_sendto_recvfrom),
    E(recv_nothing), E(recvfrom_addr_nothing), E(getsockopt_type), E(getsockopt_error),
    E(setsockopt_rcvbuf), E(getsockname), E(getpeername), E(accept_nothing), E(socket_close),
    E(socketpair_close), E(shutdown_notconn),
};
static const unsigned count = sizeof cases / sizeof cases[0];

static int usage(void) {
  fprintf(stderr, "usage: call-sweep list | version | <case> <turns>\n");
  return 2;
}

int main(int argc, char **argv) {
  if (argc == 2 && !strcmp(argv[1], "list")) {
    for (unsigned i = 0; i < count; i++) printf("%s\n", cases[i].name);
    return 0;
  }
  if (argc == 2 && !strcmp(argv[1], "version")) {
    printf("%s\n", VERSION);
    return 0;
  }
  if (argc != 3) return usage();
  char *end;
  long n = strtol(argv[2], &end, 10);
  if (*end || n <= 0) return usage();
  for (unsigned i = 0; i < count; i++) {
    if (strcmp(cases[i].name, argv[1])) continue;
    struct sigaction a;
    memset(&a, 0, sizeof a);
    a.sa_handler = nothing;
    sigaction(SIGUSR1, &a, 0);
    setup();
    cases[i].run(n < 1000 ? n : 1000); /* warm run, untimed */
    struct timespec t0, t1;
    clock_gettime(CLOCK_MONOTONIC, &t0);
    cases[i].run(n);
    clock_gettime(CLOCK_MONOTONIC, &t1);
    double ns = ((t1.tv_sec - t0.tv_sec) * 1e9 + (t1.tv_nsec - t0.tv_nsec)) / (double)n;
    printf("SWEEP %s %ld %.1f\n", cases[i].name, n, ns);
    unlink(path);
    unlink(path2);
    return 0;
  }
  fprintf(stderr, "no case %s\n", argv[1]);
  return 2;
}
