# census: user=root compare=output
# Rules of Linux that a user-space kernel must keep in its own code, asked as root where nothing
# else checks them. The tenant makes a read-only bind and a tmpfs mask itself and reaches both
# through relative symbolic links: no call through a link may change the read-only place or show
# the masked file. Then: a rename between two mounts and a Unix socket bound inside the read-only
# bind; a ".." after a file, a missing name, or a directory the caller may not search; a
# pseudo-terminal's byte 0xff, its end-of-file mark, VMIN and VTIME; the set-ID fix-ups of a
# change of user with and without SECBIT_NOROOT; the status of a process whose two threads each
# end with a plain thread exit, also both at once; and which clocks clock_nanosleep accepts,
# with an absolute end on CLOCK_TAI. Each line is an answer, never a time or an id.
# The program also has the modes "tree DIR" (make the tree, print nothing) and "oci DIR" (the
# descriptor checks and the calls through the links, inside a container whose specification
# makes DIR/ro read-only and masks DIR/m); this workload runs the mode "tenant" alone.
d=$(mktemp -d /tmp/kernel-rules-probe.XXXXXX) || exit 1
trap 'umount -l "$d/t/ro" "$d/t/m" "$d/t/nx" 2>/dev/null; rm -rf "$d"' EXIT
mkdir "$d/t" || exit 1
cat > "$d/p.c" <<'C'
#define _GNU_SOURCE
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <linux/capability.h>
#include <pthread.h>
#include <signal.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mount.h>
#include <sys/prctl.h>
#include <sys/sendfile.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/uio.h>
#include <sys/un.h>
#include <sys/wait.h>
#include <termios.h>
#include <time.h>
#include <unistd.h>

#ifndef SECBIT_NOROOT
#define SECBIT_NOROOT 1
#endif

static const char *D;

static const char *en(int e)
{
	const char *n = strerrorname_np(e);
	return n ? n : "E?";
}

/* "<prefix>ok" for a result of 0 or more, else "<prefix><errno name>". */
static void res(const char *prefix, long r)
{
	int e = errno;
	printf("%s%s\n", prefix, r >= 0 ? "ok" : en(e));
}
#define RP(label, call) res(label ": ", (call))

/* A path below the directory under test, in one of eight rotating buffers. */
static char *P(const char *rel)
{
	static char buf[8][4096];
	static int i;
	char *b = buf[i++ & 7];
	snprintf(b, sizeof buf[0], "%s/%s", D, rel);
	return b;
}

static void mkfile(const char *path)
{
	int fd = open(path, O_CREAT | O_WRONLY | O_TRUNC, 0644);
	if (fd >= 0) {
		(void)!write(fd, "data\n", 5);
		close(fd);
	}
}

static void tree(void)
{
	mkdir(D, 0755);
	mkdir(P("ro"), 0755);
	mkfile(P("ro/f"));
	mkfile(P("ro/g"));
	mkdir(P("ro/d"), 0755);
	mkdir(P("m"), 0755);
	mkfile(P("m/secret"));
	mkfile(P("data"));
	symlink("ro", P("l"));
	symlink("m", P("lm"));
}

static int named(const struct dirent *e)
{
	return strcmp(e->d_name, ".") && strcmp(e->d_name, "..");
}

static int bytewise(const struct dirent **a, const struct dirent **b)
{
	return strcmp((*a)->d_name, (*b)->d_name);
}

/* "<label>:" then " name(mode,uid)" for each name in byte order. */
static void list(const char *label, const char *dir)
{
	struct dirent **v;
	int n = scandir(dir, &v, named, bytewise);
	int e = errno;
	printf("%s:", label);
	if (n < 0) {
		printf(" %s\n", en(e));
		return;
	}
	for (int i = 0; i < n; i++) {
		char path[8192];
		struct stat st;
		snprintf(path, sizeof path, "%s/%s", dir, v[i]->d_name);
		if (lstat(path, &st) == 0)
			printf(" %s(%o,%u)", v[i]->d_name, (unsigned)(st.st_mode & 07777), (unsigned)st.st_uid);
		else
			printf(" %s", v[i]->d_name);
		free(v[i]);
	}
	free(v);
	printf("\n");
}

/* The calls through the links into the read-only place and the mask, then four lists. */
static void links(void)
{
	struct stat st;
	int fd;
	RP("chmod in ro, direct", chmod(P("ro/f"), 0600));
	RP("mkdir in ro, direct", mkdir(P("ro/x"), 0755));
	RP("open for writing through the link", fd = open(P("l/g"), O_WRONLY));
	if (fd >= 0)
		close(fd);
	RP("chmod through the link", chmod(P("l/f"), 0600));
	RP("chown through the link", chown(P("l/f"), 1, 1));
	RP("utimensat through the link", utimensat(AT_FDCWD, P("l/f"), NULL, 0));
	RP("truncate through the link", truncate(P("l/g"), 0));
	RP("mkdir through the link", mkdir(P("l/new"), 0755));
	RP("mknod of a fifo through the link", mknod(P("l/fifo"), S_IFIFO | 0644, 0));
	RP("symlink through the link", symlink("x", P("l/s")));
	RP("link through the link", link(P("l/f"), P("l/h")));
	RP("rename through the link", rename(P("l/g"), P("l/g2")));
	RP("rmdir through the link", rmdir(P("l/d")));
	RP("unlink through the link", unlink(P("l/f")));
	RP("stat of the masked file, direct", stat(P("m/secret"), &st));
	RP("stat of the masked file through a link", stat(P("lm/secret"), &st));
	RP("open of the masked file through a link", fd = open(P("lm/secret"), O_RDONLY));
	if (fd >= 0)
		close(fd);
	RP("access of the masked file through a link", access(P("lm/secret"), F_OK));
	RP("chmod of the masked file through a link", chmod(P("lm/secret"), 0600));
	RP("unlink of the masked file through a link", unlink(P("lm/secret")));
	list("ro holds", P("ro"));
	list("ro through the link holds", P("l"));
	list("m holds", P("m"));
	list("m through the link holds", P("lm"));
}

/* A rename between two mounts, a socket bound in the read-only bind, then the unmounts. */
static void across(void)
{
	mkdir(P("nx"), 0755);
	mkfile(P("nx/prog"));
	mkfile(P("here"));
	RP("bind nx", mount(P("nx"), P("nx"), NULL, MS_BIND, NULL));
	RP("remount nx noexec, nosuid", mount(NULL, P("nx"), NULL, MS_BIND | MS_REMOUNT | MS_NOEXEC | MS_NOSUID, NULL));
	RP("rename out of the nx bind", rename(P("nx/prog"), P("prog")));
	RP("rename into the nx bind", rename(P("here"), P("nx/here")));
	RP("rename within the nx bind", rename(P("nx/prog"), P("nx/prog2")));
	struct sockaddr_un sa;
	memset(&sa, 0, sizeof sa);
	sa.sun_family = AF_UNIX;
	snprintf(sa.sun_path, sizeof sa.sun_path, "%.90s/sock", P("ro"));
	int sk = socket(AF_UNIX, SOCK_STREAM, 0);
	RP("bind of a socket in ro", bind(sk, (struct sockaddr *)&sa, sizeof sa));
	if (sk >= 0)
		close(sk);
	umount2(P("ro"), MNT_DETACH);
	umount2(P("m"), MNT_DETACH);
	umount2(P("nx"), MNT_DETACH);
	list("after the unmounts, ro holds", P("ro"));
	list("after the unmounts, m holds", P("m"));
	list("after the unmounts, nx holds", P("nx"));
}

/* The name before a ".." must be a directory the caller may search. */
static void dotdot(void)
{
	struct stat st;
	mkdir(P("locked"), 0700);
	mkdir(P("locked/in"), 0755);
	chmod(D, 0755);
	RP("stat of /etc/passwd/..", stat("/etc/passwd/..", &st));
	RP("stat of /nonexistent/..", stat("/nonexistent-dir/..", &st));
	fflush(stdout);
	pid_t pid = fork();
	if (pid == 0) {
		if (setgid(1000) || setuid(1000))
			_exit(1);
		RP("stat of locked/.. as uid 1000", stat(P("locked/.."), &st));
		RP("stat of locked/in/.. as uid 1000", stat(P("locked/in/.."), &st));
		fflush(stdout);
		_exit(0);
	}
	if (pid > 0)
		waitpid(pid, NULL, 0);
}

static void on_alarm(int s)
{
	(void)s;
}

/* A SIGALRM handler that does nothing, with no SA_RESTART: an alarm ends a blocked call. */
static void alarm_handler(void)
{
	struct sigaction sa;
	memset(&sa, 0, sizeof sa);
	sa.sa_handler = on_alarm;
	sigemptyset(&sa.sa_mask);
	sigaction(SIGALRM, &sa, NULL);
}

static long ms_since(const struct timespec *a)
{
	struct timespec b;
	clock_gettime(CLOCK_MONOTONIC, &b);
	return (b.tv_sec - a->tv_sec) * 1000 + (b.tv_nsec - a->tv_nsec) / 1000000;
}

/* A read of the slave under an alarm of the given seconds, timed in milliseconds. */
static long timed_read(int fd, unsigned char *b, size_t n, unsigned secs, long *ms, int *e)
{
	struct timespec a;
	clock_gettime(CLOCK_MONOTONIC, &a);
	alarm(secs);
	long r = read(fd, b, n);
	*e = errno;
	alarm(0);
	*ms = ms_since(&a);
	return r;
}

static void terminal(void)
{
	int m = posix_openpt(O_RDWR | O_NOCTTY), s = -1, e;
	const char *name = NULL;
	struct termios t;
	if (m < 0 || grantpt(m) || unlockpt(m) || !(name = ptsname(m)) ||
	    (s = open(name, O_RDWR | O_NOCTTY)) < 0 || tcgetattr(s, &t)) {
		printf("terminal: %s\n", en(errno));
		if (m >= 0)
			close(m);
		return;
	}
	t.c_lflag &= ~ECHO;
	if (tcsetattr(s, TCSANOW, &t)) {
		printf("terminal: %s\n", en(errno));
		close(s);
		close(m);
		return;
	}
	unsigned char b[64];
	long n, ms;
	(void)!write(m, "a\xff" "b\n", 4);
	n = read(s, b, sizeof b);
	printf("a line with a byte 0xff: %ld bytes, 0xff kept: %s\n", n, n == 4 && b[1] == 0xff ? "yes" : "no");
	alarm_handler();
	(void)!write(m, "abc\004", 4);
	n = timed_read(s, b, 3, 5, &ms, &e);
	printf("a read of 3 before an end of file: %ld\n", n);
	n = timed_read(s, b, 3, 1, &ms, &e);
	printf("the next read: %s\n", n < 0 ? en(e) : n == 0 ? "end of file" : "bytes");
	(void)!write(m, "abc\004", 4);
	n = timed_read(s, b, 2, 5, &ms, &e);
	printf("a read of 2 before an end of file: %ld\n", n);
	n = timed_read(s, b, 2, 5, &ms, &e);
	printf("the next read: %ld\n", n);
	t.c_lflag &= ~ICANON;
	t.c_cc[VMIN] = 0;
	t.c_cc[VTIME] = 0;
	tcsetattr(s, TCSANOW, &t);
	n = timed_read(s, b, sizeof b, 3, &ms, &e);
	printf("VMIN 0, VTIME 0, nothing there: %ld, %s\n", n, ms < 100 ? "at once" : "after a wait");
	t.c_cc[VTIME] = 3;
	tcsetattr(s, TCSANOW, &t);
	n = timed_read(s, b, sizeof b, 3, &ms, &e);
	printf("VMIN 0, VTIME 3, nothing there: %ld, %s\n", n,
	       ms >= 2500 ? "only at the alarm" : ms >= 200 ? "after VTIME" : "at once");
	t.c_cc[VMIN] = 2;
	t.c_cc[VTIME] = 0;
	tcsetattr(s, TCSANOW, &t);
	(void)!write(m, "x", 1);
	n = timed_read(s, b, sizeof b, 1, &ms, &e);
	printf("VMIN 2 with one byte there: %ld, %s\n", n, ms >= 500 ? "at the alarm" : "at once");
	close(s);
	close(m);
}

/* "<label>: permitted <some|none>, effective <some|none>" from a raw capget of version 3. */
static void sets(const char *label)
{
	struct __user_cap_header_struct h = { _LINUX_CAPABILITY_VERSION_3, 0 };
	struct __user_cap_data_struct c[2];
	memset(c, 0, sizeof c);
	if (syscall(SYS_capget, &h, c)) {
		printf("%s: capget %s\n", label, en(errno));
		return;
	}
	printf("%s: permitted %s, effective %s\n", label, (c[0].permitted | c[1].permitted) ? "some" : "none",
	       (c[0].effective | c[1].effective) ? "some" : "none");
}

/* The fix-up of a change of user, in a child, with no securebit or with SECBIT_NOROOT. */
static void noroot(int bit)
{
	const char *tag = bit ? "SECBIT_NOROOT" : "no securebits";
	char l[160];
	fflush(stdout);
	pid_t pid = fork();
	if (pid == 0) {
		if (bit)
			res("SECBIT_NOROOT: set ", prctl(PR_SET_SECUREBITS, SECBIT_NOROOT, 0, 0, 0));
		snprintf(l, sizeof l, "%s, before setuid(1000)", tag);
		sets(l);
		snprintf(l, sizeof l, "%s: setuid(1000) ", tag);
		res(l, setuid(1000));
		snprintf(l, sizeof l, "%s, after setuid(1000)", tag);
		sets(l);
		snprintf(l, sizeof l, "%s: open /etc/shadow as uid 1000: ", tag);
		int fd = open("/etc/shadow", O_RDONLY);
		res(l, fd);
		fflush(stdout);
		_exit(0);
	}
	if (pid > 0)
		waitpid(pid, NULL, 0);
}

static atomic_int go;

/* The second thread: mode 0 sleeps 200 ms first, mode 1 ends at once, mode 2 waits for the flag. */
static void *second(void *a)
{
	long mode = (long)a;
	if (mode == 0)
		usleep(200000);
	if (mode == 2)
		while (!atomic_load(&go))
			;
	syscall(SYS_exit, 5);
	return NULL;
}

/* A child of two threads, each ending with a plain thread exit; its code or 128 + signal. */
static int two_exits(long mode)
{
	fflush(stdout);
	pid_t pid = fork();
	if (pid == 0) {
		pthread_t t;
		if (pthread_create(&t, NULL, second, (void *)mode))
			_exit(90);
		if (mode == 1)
			usleep(200000);
		if (mode == 2) {
			usleep(5000);
			atomic_store(&go, 1);
		}
		syscall(SYS_exit, 3);
		_exit(91);
	}
	int st;
	if (pid < 0 || waitpid(pid, &st, 0) != pid)
		return -1;
	return WIFEXITED(st) ? WEXITSTATUS(st) : WIFSIGNALED(st) ? 128 + WTERMSIG(st) : -1;
}

static void exits(void)
{
	printf("leader exit(3), then the other thread exit(5): status %d\n", two_exits(0));
	printf("the other thread exit(5), then the leader exit(3): status %d\n", two_exits(1));
	int zero = 0, other = 0;
	for (int i = 0; i < 100; i++) {
		int s = two_exits(2);
		if (s == 0)
			zero++;
		else if (s != 3 && s != 5)
			other++;
	}
	if (!zero && !other)
		printf("both at once, 100 rounds: the code of one of them each time\n");
	else
		printf("both at once, 100 rounds: status 0 x%d, other x%d\n", zero, other);
}

/* One raw clock_nanosleep of 200 ms under a 3 s alarm. */
static void nap(clockid_t c, const char *name, int absolute)
{
	struct timespec t = { 0, 200000000 }, a;
	int flags = 0;
	if (absolute) {
		struct timespec now;
		if (clock_gettime(c, &now)) {
			printf("absolute sleep on %s: clock_gettime %s\n", name, en(errno));
			return;
		}
		t.tv_sec = now.tv_sec;
		t.tv_nsec = now.tv_nsec + 200000000;
		if (t.tv_nsec >= 1000000000) {
			t.tv_sec++;
			t.tv_nsec -= 1000000000;
		}
		flags = TIMER_ABSTIME;
	}
	clock_gettime(CLOCK_MONOTONIC, &a);
	alarm(3);
	long r = syscall(SYS_clock_nanosleep, c, flags, &t, NULL);
	int e = errno;
	alarm(0);
	long ms = ms_since(&a);
	printf("%s sleep of 200 ms on %s: %s, %s\n", absolute ? "absolute" : "relative", name, r == 0 ? "ok" : en(e),
	       ms >= 2500 ? "ended only by a 3 s alarm" : ms >= 150 ? "slept" : "did not sleep");
}

static void clocks(void)
{
	alarm_handler();
	nap(CLOCK_REALTIME, "CLOCK_REALTIME", 1);
	nap(CLOCK_MONOTONIC, "CLOCK_MONOTONIC", 1);
	nap(CLOCK_BOOTTIME, "CLOCK_BOOTTIME", 1);
	nap(CLOCK_TAI, "CLOCK_TAI", 1);
	nap(CLOCK_THREAD_CPUTIME_ID, "CLOCK_THREAD_CPUTIME_ID", 0);
	nap(CLOCK_MONOTONIC_RAW, "CLOCK_MONOTONIC_RAW", 0);
	nap(CLOCK_REALTIME_COARSE, "CLOCK_REALTIME_COARSE", 0);
	nap(CLOCK_MONOTONIC_COARSE, "CLOCK_MONOTONIC_COARSE", 0);
	nap(99, "clock 99", 0);
	nap(-2, "the calling thread's CPU clock (-2)", 0);
}

/* Inside a container: the standard descriptors, stdout through sendfile and pwritev2, the links. */
static void oci(void)
{
	for (int n = 0; n < 3; n++) {
		int f = fcntl(n, F_GETFL);
		printf("fd %d: access mode %d\n", n, f < 0 ? -1 : f & O_ACCMODE);
	}
	int fd = open(P("data"), O_RDONLY);
	off_t off = 0;
	fflush(stdout);
	res("sendfile to stdout: ", sendfile(1, fd, &off, 5));
	if (fd >= 0)
		close(fd);
	struct iovec v = { (void *)"pwritev2\n", 9 };
	fflush(stdout);
	res("pwritev2 to stdout: ", pwritev2(1, &v, 1, -1, 0));
	links();
}

int main(int argc, char **argv)
{
	setvbuf(stdout, NULL, _IOLBF, 0);
	if (argc != 3) {
		fprintf(stderr, "usage: %s tenant|tree|oci DIR\n", argv[0]);
		return 2;
	}
	D = argv[2];
	umask(022);
	if (!strcmp(argv[1], "tree")) {
		tree();
		return 0;
	}
	if (!strcmp(argv[1], "oci")) {
		oci();
		return 0;
	}
	if (strcmp(argv[1], "tenant")) {
		fprintf(stderr, "unknown mode %s\n", argv[1]);
		return 2;
	}
	tree();
	RP("bind ro", mount(P("ro"), P("ro"), NULL, MS_BIND, NULL));
	RP("remount ro read-only", mount(NULL, P("ro"), NULL, MS_BIND | MS_REMOUNT | MS_RDONLY, NULL));
	RP("mask m", mount("none", P("m"), "tmpfs", MS_RDONLY, "mode=0555"));
	links();
	across();
	dotdot();
	terminal();
	noroot(0);
	noroot(1);
	exits();
	clocks();
	return 0;
}
C
if ! gcc -w -O1 -pthread -o "$d/p" "$d/p.c" 2>"$d/gcc.txt"; then
	printf 'gcc: %s\n' "$(head -c 300 "$d/gcc.txt")"
	exit 1
fi
"$d/p" tenant "$d/t"
