# census: user=root compare=output
# More rules of Linux that a user-space kernel must keep in its own code, asked as root:
# a trailing slash after a link, which every call follows whatever its flags say, and after a
# file, which must be refused before an open truncates anything; a signalfd whose new mask takes
# in a signal that already waits; the dump flag and parent-death signal across an exec after a
# change of ID or of capabilities; ordinary and priority-inheriting futex calls on one word;
# the immutable directories of a process and of a thread, and pseudo file system directories
# opened to write, truncate or create; the dd and dc marks that MADV_DONTDUMP and MADV_DONTFORK
# leave in smaps; the signal frame size in the auxiliary vector; and process 1 of a new PID
# namespace, which keeps a blocked signal and takes no default action but SIGKILL's from above.
# Each line is an answer, never a time or an id. The program's mode "show" prints the
# parent-death signal and dump flag of its own process: it is the image the exec checks start,
# once with the effective uid 1000, so the directory and the program are made searchable.
set -u
d=$(mktemp -d /tmp/kernel-rules2-probe.XXXXXX) || exit 1
trap 'rm -rf "$d"' EXIT
chmod 0755 "$d" || exit 1
cat > "$d/p.c" <<'C'
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <linux/capability.h>
#include <linux/futex.h>
#include <linux/openat2.h>
#include <poll.h>
#include <pthread.h>
#include <sched.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/auxv.h>
#include <sys/epoll.h>
#include <sys/mman.h>
#include <sys/prctl.h>
#include <sys/signalfd.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/time.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

#ifndef SYS_openat2
#define SYS_openat2 437
#endif
#ifndef AT_MINSIGSTKSZ
#define AT_MINSIGSTKSZ 51
#endif

static const char *self;

static const char *en(int e)
{
	const char *n = strerrorname_np(e);
	return n ? n : "E?";
}

static void res(const char *prefix, long r)
{
	int e = errno;
	printf("%s%s\n", prefix, r >= 0 ? "ok" : en(e));
}
#define RP(label, call) res(label ": ", (call))

static const char *rs(long r, int e)
{
	return r >= 0 ? "ok" : en(e);
}

static const char *yesno(int b)
{
	return b ? "yes" : "no";
}

/* What an open gave: its errno's name, or the kind of the new descriptor by fstat. */
static const char *K(long fd)
{
	struct stat st;
	if (fd < 0)
		return en(errno);
	int r = fstat((int)fd, &st);
	close((int)fd);
	if (r)
		return "?";
	return S_ISDIR(st.st_mode) ? "a directory" : S_ISLNK(st.st_mode) ? "a link" : "a file";
}

static const char *tdir;
static char pathbuf[8][PATH_MAX];
static int pathnext;

/* The absolute path of a name in the directory of the checks. */
static const char *P(const char *name)
{
	char *b = pathbuf[pathnext++ & 7];
	snprintf(b, sizeof pathbuf[0], "%s/%s", tdir, name);
	return b;
}

static long fsize(void)
{
	struct stat st;
	return stat(P("f"), &st) ? -1 : (long)st.st_size;
}

static void slash(void)
{
	struct stat st;
	const char *k;
	mkdir(P("d"), 0755);
	int fd = open(P("f"), O_CREAT | O_WRONLY, 0644);
	if (fd >= 0) {
		(void)!write(fd, "data\n", 5);
		close(fd);
	}
	(void)!symlink("d", P("link"));
	(void)!symlink("f", P("flink"));
	printf("slash: link, O_DIRECTORY|O_NOFOLLOW: %s\n", K(open(P("link"), O_RDONLY | O_DIRECTORY | O_NOFOLLOW)));
	printf("slash: link, O_NOFOLLOW: %s\n", K(open(P("link"), O_RDONLY | O_NOFOLLOW)));
	printf("slash: link/, O_DIRECTORY|O_NOFOLLOW: %s\n", K(open(P("link/"), O_RDONLY | O_DIRECTORY | O_NOFOLLOW)));
	printf("slash: link/, O_NOFOLLOW: %s\n", K(open(P("link/"), O_RDONLY | O_NOFOLLOW)));
	printf("slash: link/, O_PATH|O_NOFOLLOW: %s\n", K(open(P("link/"), O_PATH | O_NOFOLLOW)));
	printf("slash: link/, O_DIRECTORY: %s\n", K(open(P("link/"), O_RDONLY | O_DIRECTORY)));
	k = K(open(P("f/"), O_WRONLY | O_TRUNC));
	printf("slash: f/, O_WRONLY|O_TRUNC: %s, size %ld\n", k, fsize());
	printf("slash: f/, O_RDONLY: %s\n", K(open(P("f/"), O_RDONLY)));
	k = K(open(P("flink/"), O_WRONLY | O_TRUNC));
	printf("slash: flink/, O_WRONLY|O_TRUNC: %s, size %ld\n", k, fsize());
	printf("slash: f/, O_CREAT: %s\n", K(open(P("f/"), O_CREAT | O_WRONLY, 0644)));
	struct open_how how;
	memset(&how, 0, sizeof how);
	how.flags = O_WRONLY | O_TRUNC;
	how.resolve = RESOLVE_NO_MAGICLINKS;
	k = K(syscall(SYS_openat2, AT_FDCWD, P("f/"), &how, sizeof how));
	printf("slash: f/, openat2 O_TRUNC under a scope: %s, size %ld\n", k, fsize());
	RP("slash: lchown link/", lchown(P("link/"), 1234, 1234));
	long du = stat(P("d"), &st) ? -1 : (long)st.st_uid;
	long lu = lstat(P("link"), &st) ? -1 : (long)st.st_uid;
	printf("slash: the directory's owner %ld, the link's %ld\n", du, lu);
	struct timespec tm[2] = { { 1000, 0 }, { 2000, 0 } };
	RP("slash: utimensat link/ with no follow", utimensat(AT_FDCWD, P("link/"), tm, AT_SYMLINK_NOFOLLOW));
	long dm = stat(P("d"), &st) ? -1 : (long)st.st_mtime;
	int lc = lstat(P("link"), &st) == 0 && st.st_mtime == 2000;
	printf("slash: the directory's mtime %ld, the link's changed %s\n", dm, yesno(lc));
	char b[64];
	RP("slash: readlink link/", readlink(P("link/"), b, sizeof b));
	RP("slash: readlink flink/", readlink(P("flink/"), b, sizeof b));
	RP("slash: access link/ with no follow", faccessat(AT_FDCWD, P("link/"), X_OK, AT_SYMLINK_NOFOLLOW));
	RP("slash: chmod flink/", chmod(P("flink/"), 0600));
}

/* poll for POLLIN and epoll_wait for one event, both with the timeout 0. */
static void waits(const char *label, int fd, int ep)
{
	struct pollfd p = { .fd = fd, .events = POLLIN };
	struct epoll_event ev;
	int a = poll(&p, 1, 0);
	int b = epoll_wait(ep, &ev, 1, 0);
	printf("%s: poll %d, epoll %d\n", label, a, b);
}

static void signalfds(void)
{
	sigset_t both, one, two;
	sigemptyset(&both);
	sigaddset(&both, SIGUSR1);
	sigaddset(&both, SIGUSR2);
	sigemptyset(&one);
	sigaddset(&one, SIGUSR1);
	sigemptyset(&two);
	sigaddset(&two, SIGUSR2);
	sigprocmask(SIG_BLOCK, &both, NULL);
	int fd = signalfd(-1, &one, SFD_NONBLOCK);
	int ep = epoll_create1(0);
	struct epoll_event ev = { .events = EPOLLIN, .data.fd = fd };
	epoll_ctl(ep, EPOLL_CTL_ADD, fd, &ev);
	raise(SIGUSR2);
	waits("signalfd: a signal outside the mask", fd, ep);
	printf("signalfd: the mask changes: %s\n", fd >= 0 && signalfd(fd, &two, 0) == fd ? "ok" : "failed");
	waits("signalfd: the signal is in the mask", fd, ep);
	struct signalfd_siginfo si;
	memset(&si, 0, sizeof si);
	long r = read(fd, &si, sizeof si);
	int e = errno;
	printf("signalfd: read: %s, signal USR2 %s\n", rs(r, e), yesno(r == (long)sizeof si && si.ssi_signo == SIGUSR2));
	waits("signalfd: after the read", fd, ep);
	close(ep);
	close(fd);
	sigprocmask(SIG_UNBLOCK, &both, NULL);
}

static void show(void)
{
	int sig = -1;
	prctl(PR_GET_PDEATHSIG, &sig);
	printf("pdeathsig %d dumpable %s", sig, yesno(prctl(PR_GET_DUMPABLE) == 1));
}

/* A child prepares, sets the parent-death signal, prints the first half and execs "show". */
static void exec_case(const char *what, int prep)
{
	fflush(stdout);
	pid_t pid = fork();
	if (pid == 0) {
		if (prep == 1 && setresuid(-1, 1000, -1))
			_exit(90);
		if (prep == 2) {
			struct __user_cap_header_struct h = { _LINUX_CAPABILITY_VERSION_3, 0 };
			struct __user_cap_data_struct c[2];
			memset(c, 0, sizeof c);
			if (syscall(SYS_capset, &h, c))
				_exit(91);
		}
		if (prep == 3)
			prctl(PR_SET_DUMPABLE, 0);
		prctl(PR_SET_PDEATHSIG, SIGTERM);
		printf("exec: %s: before: ", what);
		show();
		printf("; after: ");
		fflush(stdout);
		execl(self, self, "show", (char *)NULL);
		printf("\n");
		fflush(stdout);
		_exit(92);
	}
	int st = -1;
	if (pid > 0)
		waitpid(pid, &st, 0);
	if (st != 0)
		printf("child status 0x%x\n", (unsigned)st);
}

static void execs(void)
{
	exec_case("a plain exec", 0);
	exec_case("an effective user that is not the real one", 1);
	exec_case("root with no capability, which the exec gives back", 2);
	exec_case("a process that made itself not dumpable", 3);
}

static uint32_t word, other;

struct call {
	int op;
	long r;
	int e;
	pid_t tid;
};

/* A second thread's raw futex call on the word, with its current value and zeros for the rest. */
static void *caller(void *a)
{
	struct call *c = a;
	c->tid = gettid();
	c->r = syscall(SYS_futex, &word, c->op, __atomic_load_n(&word, __ATOMIC_SEQ_CST), NULL, NULL, 0);
	c->e = errno;
	return NULL;
}

static int start(pthread_t *t, struct call *c)
{
	if (pthread_create(t, NULL, caller, c) == 0)
		return 1;
	c->r = -1;
	c->e = EAGAIN;
	return 0;
}

/* Wait at most a few seconds for a thread, so a lost wake-up costs time, not the run. */
static void reap(pthread_t t, int started, struct call *c)
{
	struct timespec ts;
	if (!started)
		return;
	clock_gettime(CLOCK_REALTIME, &ts);
	ts.tv_sec += 5;
	if (pthread_timedjoin_np(t, NULL, &ts)) {
		pthread_detach(t);
		c->r = -1;
		c->e = ETIMEDOUT;
	}
}

static long fx(int op, uint32_t val, long val2, uint32_t *word2, uint32_t val3)
{
	return syscall(SYS_futex, &word, op, val, val2, word2, val3);
}

static void futexes(const char *kind, int flag)
{
	uint32_t me = (uint32_t)gettid();
	pthread_t ta, tb, tc;
	struct call a = { FUTEX_WAIT | flag }, b = { FUTEX_TRYLOCK_PI | flag }, c = { FUTEX_LOCK_PI | flag };
	long r;
	int e;

	__atomic_store_n(&word, me, __ATOMIC_SEQ_CST);
	int has_a = start(&ta, &a);
	usleep(300000);
	int has_b = start(&tb, &b);
	reap(tb, has_b, &b);
	printf("futex %s: trylock_pi of a word with an ordinary waiter: %s\n", kind, rs(b.r, b.e));
	r = fx(FUTEX_UNLOCK_PI | flag, 0, 0, NULL, 0);
	e = errno;
	printf("futex %s: unlock_pi of it: %s, the word stays: %s\n", kind, rs(r, e), yesno(word == me));
	r = fx(FUTEX_WAKE | flag, 1, 0, NULL, 0);
	printf("futex %s: wake: %ld\n", kind, r);
	reap(ta, has_a, &a);
	r = fx(FUTEX_UNLOCK_PI | flag, 0, 0, NULL, 0);
	e = errno;
	printf("futex %s: unlock_pi with no waiter: %s, the word is free: %s\n", kind, rs(r, e), yesno(word == 0));

	__atomic_store_n(&word, me, __ATOMIC_SEQ_CST);
	int has_c = start(&tc, &c);
	usleep(300000);
	r = fx(FUTEX_WAKE | flag, 1, 0, NULL, 0);
	e = errno;
	printf("futex %s: wake of a word with a PI waiter: %s\n", kind, rs(r, e));
	r = fx(FUTEX_WAKE_BITSET | flag, 1, 0, NULL, 2);
	e = errno;
	printf("futex %s: wake_bitset of it: %s\n", kind, rs(r, e));
	r = fx(FUTEX_REQUEUE | flag, 0, 1, &other, 0);
	e = errno;
	printf("futex %s: requeue of it: %s\n", kind, rs(r, e));
	r = fx(FUTEX_UNLOCK_PI | flag, 0, 0, NULL, 0);
	e = errno;
	printf("futex %s: unlock_pi of it: %s\n", kind, rs(r, e));
	reap(tc, has_c, &c);
	printf("futex %s: the waiter's lock_pi: %s, the word names it: %s\n", kind, rs(c.r, c.e),
	       yesno(has_c && (word & FUTEX_TID_MASK) == (uint32_t)c.tid));
	__atomic_store_n(&word, 0, __ATOMIC_SEQ_CST);
}

/* Five lines for one directory of a process or a thread. */
static void proc_dir(const char *name, const char *path)
{
	static const int flags[4] = { O_WRONLY, O_RDWR, O_RDONLY | O_TRUNC, O_CREAT | O_RDONLY };
	long a = access(path, R_OK | X_OK);
	int ea = errno;
	long w = access(path, W_OK);
	int ew = errno;
	printf("proc: %s: access to read and search %s, to write %s\n", name, rs(a, ea), rs(w, ew));
	for (int i = 0; i < 4; i++) {
		int fd = open(path, flags[i], 0600);
		int e = errno;
		printf("proc: %s: open with flags %#o: %s\n", name, (unsigned)flags[i], rs(fd, e));
		if (fd >= 0)
			close(fd);
	}
}

static void procs(void)
{
	static const char *trees[5] = { "/proc", "/proc/sys", "/sys", "/dev", "/dev/pts" };
	char task[64];
	snprintf(task, sizeof task, "/proc/self/task/%d", (int)gettid());
	proc_dir("/proc/self", "/proc/self");
	proc_dir("/proc/thread-self", "/proc/thread-self");
	proc_dir("/proc/self/task/<tid>", task);
	for (int i = 0; i < 5; i++) {
		int a = open(trees[i], O_RDONLY | O_TRUNC);
		int ea = errno;
		if (a >= 0)
			close(a);
		int b = open(trees[i], O_CREAT | O_RDONLY, 0600);
		int eb = errno;
		if (b >= 0)
			close(b);
		printf("proc: %s: open to truncate %s, to make %s\n", trees[i], rs(a, ea), rs(b, eb));
	}
	fflush(stdout);
	pid_t pid = fork();
	if (pid == 0) {
		if (setresgid(1000, 1000, 1000) || setresuid(1000, 1000, 1000))
			_exit(1);
		RP("proc: a user's rename out of /proc/self", rename("/proc/self/status", "/proc/version"));
		RP("proc: a user's unlink in /proc/self", unlink("/proc/self/status"));
		RP("proc: a user's access to write /proc/self", access("/proc/self", W_OK));
		RP("proc: a user's rmdir in /proc/sys", rmdir("/proc/sys/kernel"));
		fflush(stdout);
		_exit(0);
	}
	if (pid > 0)
		waitpid(pid, NULL, 0);
}

static char sbuf[1 << 20];

/* Whether the VmFlags line of the mapping that holds the page names the two letters; "?" else. */
static const char *mark(const void *page, const char *two)
{
	int fd = open("/proc/self/smaps", O_RDONLY);
	if (fd < 0)
		return "?";
	size_t n = 0;
	ssize_t r;
	while (n < sizeof sbuf - 1 && (r = read(fd, sbuf + n, sizeof sbuf - 1 - n)) > 0)
		n += (size_t)r;
	close(fd);
	sbuf[n] = 0;
	char key[8];
	snprintf(key, sizeof key, " %s ", two);
	unsigned long at = (unsigned long)page;
	int in = 0;
	for (char *line = sbuf; line && *line;) {
		char *end = strchr(line, '\n');
		unsigned long lo, hi;
		char c;
		if (end)
			*end = 0;
		if (sscanf(line, "%lx-%lx %c", &lo, &hi, &c) == 3)
			in = lo <= at && at < hi;
		else if (in && !strncmp(line, "VmFlags:", 8))
			return strstr(line, key) ? "yes" : "no";
		line = end ? end + 1 : NULL;
	}
	return "?";
}

static void smaps(void)
{
	long ps = sysconf(_SC_PAGESIZE), r;
	int e;
	char *p = mmap(NULL, 3 * ps, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
	char *first = p, *mid = p + ps, *last = p + 2 * ps;
	printf("smaps: a new mapping: dd %s, dc %s\n", mark(mid, "dd"), mark(mid, "dc"));
	RP("smaps: MADV_DONTDUMP of its middle page", madvise(mid, ps, MADV_DONTDUMP));
	printf("smaps: the middle page: dd %s; the first: dd %s; the last: dd %s\n", mark(mid, "dd"),
	       mark(first, "dd"), mark(last, "dd"));
	r = madvise(mid, ps, MADV_DONTFORK);
	e = errno;
	printf("smaps: MADV_DONTFORK of it: %s, dc %s, dd %s\n", rs(r, e), mark(mid, "dc"), mark(mid, "dd"));
	madvise(first, ps, MADV_DONTDUMP);
	fflush(stdout);
	pid_t pid = fork();
	if (pid == 0) {
		printf("smaps: a fork's child: the first page dd %s, the middle page dd %s\n", mark(first, "dd"),
		       mark(mid, "dd"));
		fflush(stdout);
		_exit(0);
	}
	if (pid > 0)
		waitpid(pid, NULL, 0);
	r = madvise(mid, ps, MADV_DODUMP);
	e = errno;
	printf("smaps: MADV_DODUMP: %s, dd %s\n", rs(r, e), mark(mid, "dd"));
	r = madvise(mid, ps, MADV_DOFORK);
	e = errno;
	printf("smaps: MADV_DOFORK: %s, dc %s\n", rs(r, e), mark(mid, "dc"));
	if (p != MAP_FAILED)
		munmap(p, 3 * ps);
}

/* Process 1 of the new PID namespace: the first ten rows, then a byte to the parent. */
static void init_child(int w)
{
	sigset_t term, old, pend;
	sigemptyset(&term);
	sigaddset(&term, SIGTERM);
	sigprocmask(SIG_BLOCK, &term, &old);
	RP("init: kill of itself with a blocked SIGTERM", kill(getpid(), SIGTERM));
	sigemptyset(&pend);
	sigpending(&pend);
	printf("init: the blocked SIGTERM waits: %s\n", yesno(sigismember(&pend, SIGTERM) == 1));
	struct timespec zero = { 0, 0 };
	printf("init: sigtimedwait takes signal %d\n", sigtimedwait(&term, NULL, &zero));
	kill(getpid(), SIGTERM);
	sigprocmask(SIG_SETMASK, &old, NULL);
	printf("init: lives after a blocked SIGTERM is let through\n");
	RP("init: raise of an unhandled SIGTERM", raise(SIGTERM));
	RP("init: tgkill of an unhandled SIGKILL", syscall(SYS_tgkill, getpid(), getpid(), SIGKILL));
	int q[2];
	long r = -1;
	int e = EBADF;
	if (pipe(q) == 0) {
		close(q[0]);
		r = write(q[1], "x", 1);
		e = errno;
		close(q[1]);
	}
	printf("init: write to a closed pipe: %s\n", rs(r, e));
	struct itimerval it = { { 0, 0 }, { 0, 10000 } };
	setitimer(ITIMER_REAL, &it, NULL);
	usleep(100000);
	printf("init: lives after an unhandled SIGALRM\n");
	RP("init: raise of an unhandled SIGTSTP", raise(SIGTSTP));
	printf("init: runs after it\n");
	fflush(stdout);
	(void)!write(w, "x", 1);
	for (;;)
		pause();
}

static void init(void)
{
	int p[2] = { -1, -1 };
	if (pipe(p) < 0)
		p[0] = p[1] = -1;
	if (unshare(CLONE_NEWPID)) {
		printf("init: unshare: %s\n", en(errno));
		return;
	}
	fflush(stdout);
	pid_t pid = fork();
	if (pid == 0) {
		close(p[0]);
		init_child(p[1]);
	}
	close(p[1]);
	if (pid < 0) {
		printf("init: fork: %s\n", en(errno));
		return;
	}
	char c;
	(void)!read(p[0], &c, 1);
	close(p[0]);
	kill(pid, SIGTERM);
	usleep(100000);
	int st = 0;
	pid_t w = waitpid(pid, &st, WNOHANG);
	printf("init: lives after an unhandled SIGTERM from above: %s\n", yesno(w == 0));
	if (w != pid) {
		kill(pid, SIGKILL);
		w = waitpid(pid, &st, 0);
	}
	printf("init: SIGKILL from above ends it by signal %d\n", w == pid && WIFSIGNALED(st) ? WTERMSIG(st) : 0);
}

int main(int argc, char **argv)
{
	setvbuf(stdout, NULL, _IOLBF, 0);
	if (argc == 2 && !strcmp(argv[1], "show")) {
		show();
		printf("\n");
		return 0;
	}
	if (argc != 3 || strcmp(argv[1], "all")) {
		fprintf(stderr, "usage: %s all DIR | show\n", argv[0]);
		return 2;
	}
	self = realpath(argv[0], NULL);
	if (!self)
		self = argv[0];
	umask(022);
	tdir = argv[2];
	slash();
	signalfds();
	execs();
	futexes("private", FUTEX_PRIVATE_FLAG);
	futexes("shared", 0);
	procs();
	smaps();
	printf("auxv: AT_MINSIGSTKSZ %lu\n", getauxval(AT_MINSIGSTKSZ));
	init();
	return 0;
}
C
if ! gcc -O1 -pthread -o "$d/p" "$d/p.c" 2>"$d/gcc.txt"; then
	printf 'gcc: %s\n' "$(head -c 400 "$d/gcc.txt")"
	exit 1
fi
chmod 0755 "$d/p" || exit 1
mkdir "$d/t" || exit 1
"$d/p" all "$d/t"
