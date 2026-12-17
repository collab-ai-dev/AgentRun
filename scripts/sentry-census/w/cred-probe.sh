# census: user=root compare=output
# The capability rules beside the set-ID fix-ups, as root, each case in a child of its own that
# starts with root's sets: KEEP_CAPS, SECBIT_NO_SETUID_FIXUP, a saved uid of root, setfsuid, the
# ambient set across setuid and exec, no_new_privs against a set-user-ID program, capset beyond
# the permitted set, the bounding set at exec, and setgroups as a user. A set prints as a word
# (none, some, or full where it holds CAP_DAC_OVERRIDE), never as a mask. The second program is
# set-user-ID root and prints its effective uid; uid 1000 must be able to run both programs.
d=$(mktemp -d /tmp/cred-probe.XXXXXX) || exit 1
trap 'rm -rf "$d"' EXIT
cat > "$d/p.c" <<'C'
#define _GNU_SOURCE
#include <errno.h>
#include <grp.h>
#include <linux/capability.h>
#include <stdio.h>
#include <string.h>
#include <sys/fsuid.h>
#include <sys/prctl.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <unistd.h>

#ifndef SECBIT_NO_SETUID_FIXUP
#define SECBIT_NO_SETUID_FIXUP (1 << 2)
#endif

static const char *self, *second;

static const char *en(int e) { const char *n = strerrorname_np(e); return n ? n : "E?"; }

/* A raw capget (set 0) or capset (set 1) of version 3 for the caller. */
static long caps(int set, struct __user_cap_data_struct *c)
{
	struct __user_cap_header_struct h = { _LINUX_CAPABILITY_VERSION_3, 0 };
	if (!set)
		memset(c, 0, 2 * sizeof *c);
	return syscall(set ? SYS_capset : SYS_capget, &h, c);
}

static const char *word(unsigned lo, unsigned hi) { return !(lo | hi) ? "none" : (lo & 1u << CAP_DAC_OVERRIDE) ? "full" : "some"; }

/* Each line: the label padded to 30 columns, one space, then the answer. */
static void sets(const char *l)
{
	struct __user_cap_data_struct c[2];
	long r = caps(0, c);
	int e = errno;
	if (r) {
		printf("%-30s capget %s\n", l, en(e));
		return;
	}
	printf("%-30s uid %u/%u eff %s prm %s inh %s amb %d\n", l, (unsigned)getuid(), (unsigned)geteuid(),
	       word(c[0].effective, c[1].effective), word(c[0].permitted, c[1].permitted),
	       (c[0].inheritable | c[1].inheritable) ? "some" : "none",
	       prctl(PR_CAP_AMBIENT, PR_CAP_AMBIENT_IS_SET, CAP_NET_BIND_SERVICE, 0, 0));
}

static void result(const char *l, long r) { int e = errno; printf("%-30s %s\n", l, r >= 0 ? "ok" : en(e)); }
static void number(const char *l, long n) { printf("%-30s %ld\n", l, n); }
static long raise_ambient(void) { return prctl(PR_CAP_AMBIENT, PR_CAP_AMBIENT_RAISE, CAP_NET_BIND_SERVICE, 0, 0); }
static void to_user(int keepcaps, int group) { if (keepcaps) prctl(PR_SET_KEEPCAPS, 1); if (group) setgid(1000); setuid(1000); }

/* Add a capability to the inheritable set, or to the effective set, with a raw capget and capset. */
static long add(int effective, int cap)
{
	struct __user_cap_data_struct c[2];
	if (caps(0, c))
		return -1;
	*(effective ? &c[cap / 32].effective : &c[cap / 32].inheritable) |= 1u << (cap % 32);
	return caps(1, c);
}

/* A child that starts a program and waits for it; a failed exec prints its errno after the label. */
static void exec_child(const char *prog, const char *a1, const char *a2)
{
	fflush(stdout);
	pid_t pid = fork();
	if (pid == 0) {
		execl(prog, prog, a1, a2, (char *)NULL);
		printf("%-30s exec %s\n", a2 ? a2 : a1, en(errno));
		fflush(stdout);
		_exit(127);
	}
	if (pid > 0)
		waitpid(pid, NULL, 0);
}

static void one(int i)
{
	gid_t g = 0;
	switch (i) {
	case 0: setuid(1000); sets("setuid"); break;
	case 1: to_user(1, 0); sets("keepcaps setuid"); number("keepcaps after", prctl(PR_GET_KEEPCAPS)); break;
	case 2: prctl(PR_SET_SECUREBITS, SECBIT_NO_SETUID_FIXUP); setuid(1000); sets("no_setuid_fixup setuid"); break;
	case 3: seteuid(1000); sets("seteuid 1000"); seteuid(0); sets("seteuid back 0"); break;
	case 4: setresuid(1000, 1000, 0); sets("setresuid saved 0");
		result("setresuid back", setresuid(-1, 0, -1)); sets("after back"); break;
	case 5: setfsuid(1000); sets("setfsuid 1000"); setfsuid(0); sets("setfsuid back 0"); break;
	case 6: add(0, CAP_NET_BIND_SERVICE); result("ambient raise", raise_ambient()); sets("ambient raised");
		to_user(1, 0); sets("ambient after setuid"); break;
	case 7: to_user(1, 0); add(0, CAP_NET_BIND_SERVICE); result("user ambient raise", raise_ambient());
		exec_child(self, "show", "user exec with ambient"); break;
	case 8: to_user(0, 1); prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0); exec_child(second, "nnp setuid program", NULL); break;
	case 9: to_user(0, 1); exec_child(second, "user setuid program", NULL); break;
	case 10: setuid(1000); result("capset above permitted", add(1, CAP_SYS_ADMIN)); break;
	case 11: result("capbset drop net_raw", prctl(PR_CAPBSET_DROP, CAP_NET_RAW, 0, 0, 0));
		number("capbset read net_raw", prctl(PR_CAPBSET_READ, CAP_NET_RAW, 0, 0, 0));
		exec_child(self, "show", "root exec after bset drop"); break;
	case 12: setuid(1000); result("user setgroups", setgroups(1, &g)); break;
	}
}

int main(int argc, char **argv)
{
	setvbuf(stdout, NULL, _IOLBF, 0);
	if (argc == 3 && !strcmp(argv[1], "show")) {
		sets(argv[2]);
		return 0;
	}
	if (argc != 2)
		return 2;
	self = argv[0];
	second = argv[1];
	for (int i = 0; i < 13; i++) {
		fflush(stdout);
		pid_t pid = fork();
		if (pid == 0) {
			one(i);
			fflush(stdout);
			_exit(0);
		}
		if (pid > 0)
			waitpid(pid, NULL, 0);
	}
	return 0;
}
C
cat > "$d/s.c" <<'C'
#include <stdio.h>
#include <unistd.h>
int main(int argc, char **argv)
{
	printf("%-30s euid %u\n", argc > 1 ? argv[1] : "", (unsigned)geteuid());
	return 0;
}
C
for x in p s; do
	if ! gcc -w -O1 -o "$d/$x" "$d/$x.c" 2>"$d/gcc.txt"; then
		printf 'gcc: %s\n' "$(head -c 300 "$d/gcc.txt")"
		exit 1
	fi
done
chmod 4755 "$d/s" && chmod 0755 "$d" "$d/p" || exit 1
"$d/p" "$d/s"
