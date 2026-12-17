# census: user=root compare=output
# The ends of a process that its threads race, 200 rounds of each kind: two exit_group calls at
# once give one of their codes; an exit_group beside a thread's own exit gives the group's code;
# two execve calls at once run one image once; an execve beside threads blocked in a read ends
# them and runs the image. Each line says whether every round kept its rule, never a count. As
# "image a" the program returns 41, as "image" with any other word 42.
d=$(mktemp -d /tmp/race-probe.XXXXXX) || exit 1
trap 'rm -rf "$d"' EXIT
cat > "$d/p.c" <<'C'
#define _GNU_SOURCE
#include <pthread.h>
#include <stdio.h>
#include <string.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <unistd.h>

static pthread_barrier_t bar;
static int pfd[2];
static const char *self;

static void *group3(void *a) { pthread_barrier_wait(&bar); syscall(SYS_exit_group, 3); return a; }
static void *group5(void *a) { pthread_barrier_wait(&bar); syscall(SYS_exit_group, 5); return a; }
static void *thread9(void *a) { pthread_barrier_wait(&bar); syscall(SYS_exit, 9); return a; }

static void *exec_a(void *a)
{
	pthread_barrier_wait(&bar);
	execl(self, self, "image", "a", (char *)NULL);
	syscall(SYS_exit_group, 97);
	return a;
}

static void *reader(void *a)
{
	char c;
	pthread_barrier_wait(&bar);
	(void)!read(pfd[0], &c, 1);
	return a;
}

/* One round: a child of three threads meets at a barrier; its exit code or 128 + signal. */
static int round_of(void *(*t1)(void *), void *(*t2)(void *), int exec_b)
{
	fflush(stdout);
	pid_t pid = fork();
	if (pid == 0) {
		pthread_t a, b;
		alarm(30); /* a round that never ends shows as a status outside its rule */
		if (pipe(pfd) || pthread_barrier_init(&bar, NULL, 3) || pthread_create(&a, NULL, t1, NULL) ||
		    pthread_create(&b, NULL, t2, NULL))
			_exit(96);
		pthread_barrier_wait(&bar);
		if (exec_b) {
			execl(self, self, "image", "b", (char *)NULL);
			_exit(98);
		}
		for (;;)
			pause();
	}
	int st;
	if (pid < 0 || waitpid(pid, &st, 0) != pid)
		return -1;
	return WIFEXITED(st) ? WEXITSTATUS(st) : WIFSIGNALED(st) ? 128 + WTERMSIG(st) : -1;
}

int main(int argc, char **argv)
{
	if (argc >= 2 && !strcmp(argv[1], "image"))
		return argc >= 3 && !strcmp(argv[2], "a") ? 41 : 42;
	setvbuf(stdout, NULL, _IOLBF, 0);
	self = argv[0];
	int ok1 = 1, ok2 = 1, ok3 = 1, ok4 = 1, bad = 0, s;
	for (int i = 0; i < 200; i++) {
		s = round_of(group3, group5, 0);
		if (s != 3 && s != 5)
			ok1 = 0, bad = s;
		if (round_of(group3, thread9, 0) != 3)
			ok2 = 0;
		s = round_of(exec_a, reader, 1);
		if (s != 41 && s != 42)
			ok3 = 0, bad = s;
		if (round_of(reader, reader, 1) != 42)
			ok4 = 0;
	}
	printf("two exit_group: one of their codes   %s\n", ok1 ? "yes" : "NO");
	printf("exit_group beside exit: group's code  %s\n", ok2 ? "yes" : "NO");
	printf("two execve: one image's status        %s\n", ok3 ? "yes" : "NO");
	printf("execve beside blocked reads           %s\n", ok4 ? "yes" : "NO");
	if (!ok1 || !ok3)
		printf("a status outside the rule            %d\n", bad);
	return 0;
}
C
if ! gcc -w -O1 -pthread -o "$d/p" "$d/p.c" 2>"$d/gcc.txt"; then
	printf 'gcc: %s\n' "$(head -c 300 "$d/gcc.txt")"
	exit 1
fi
"$d/p"
