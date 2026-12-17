# census: user=root compare=output
# How programs start, as shells, build tools, test runners and debuggers start them: each kind of
# ELF program (position-independent or not, static, static and position-independent, with an
# executable stack, through the dynamic loader itself), scripts (an interpreter line with
# arguments, through env, nested to the kernel's depth and past it, with a carriage return, too
# long, with none at all), the loader's refusals (a 32-bit program, another machine's, a core file,
# an object file, a truncated file, a missing interpreter, an empty file, a directory, a file
# without an execute bit), the limits of the arguments, fexecve of a memfd, execveat, a program
# open for writing, a set-user-ID program that a user runs, a noexec mount, what an exec keeps and
# resets, and when the image that an exec leaves ends: a lock that only the old image's mapping
# holds is free at the exec, while the new program sleeps and while it works with no wait. That
# last check runs again after a change of a nice value, last of all, since the change stays with
# the sandbox. The sentry loads each program itself, so each line is a rule of its loader. A line
# is "<case>: <the program's own line>", an errno name, or how a program that printed nothing
# ended; never an address, a process id or a time.
d=$(mktemp -d) && chmod 0755 "$d" && cd "$d" || exit 2
trap 'cd /; rm -rf "$d"' EXIT

cat > prog.c <<'C'
#define _GNU_SOURCE
#include <stdio.h>
#include <string.h>
#include <sys/auxv.h>
#include <unistd.h>
int main(int argc, char **argv) {
  char line[512], perms[8] = "none", exe[256];
  if (argc > 1 && !strcmp(argv[1], "ids")) {
    uid_t r, e, s; gid_t gr, ge, gs;
    getresuid(&r, &e, &s); getresgid(&gr, &ge, &gs);
    printf("ruid %d euid %d suid %d, rgid %d egid %d sgid %d, secure %lu\n", r, e, s, gr, ge, gs, getauxval(AT_SECURE));
    return 0;
  }
  if (argc > 1 && !strcmp(argv[1], "ready")) { write(3, "r", 1); sleep(5); return 0; }
  if (argc > 1 && !strcmp(argv[1], "exe")) {
    ssize_t n = readlink("/proc/self/exe", exe, sizeof exe - 1);
    exe[n < 0 ? 0 : n] = 0;
    printf("ran as %s\n", exe);
    return 0;
  }
  FILE *f = fopen("/proc/self/maps", "r");
  while (f && fgets(line, sizeof line, f))
    if (strstr(line, "[stack]")) sscanf(line, "%*s %4s", perms);
  printf("ran, argc %d, interpreter %s, stack %.3s, secure %lu\n", argc, getauxval(AT_BASE) ? "yes" : "no", perms, getauxval(AT_SECURE));
  return 0;
}
C
cat > showargs.c <<'C'
#include <stdio.h>
#include <string.h>
int main(int argc, char **argv) {
  for (int i = 1; i < argc; i++) {
    if (strlen(argv[i]) > 40) printf("%s<%zu characters>", i > 1 ? " " : "", strlen(argv[i]));
    else printf("%s[%s]", i > 1 ? " " : "", argv[i]);
  }
  printf("\n");
  return 0;
}
C
cat > x.c <<'C'
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/auxv.h>
#include <sys/file.h>
#include <sys/mman.h>
#include <sys/personality.h>
#include <sys/prctl.h>
#include <sys/resource.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/time.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

extern char **environ;
static const char *en(int e) { const char *n = strerrorname_np(e); return n ? n : "unknown"; }
static void line(const char *what, const char *answer) { printf("%s: %s\n", what, answer); fflush(stdout); }
#define FIXED ((void *)0x200000000UL)

/* A start of a program: execve (kind 0) or execveat (kind 1). */
struct job { int kind; const char *path; char **argv; char **envp; int dirfd; int flags; };

/* Starts the job in a child whose output a pipe takes, and prints "<label>: " with the program's
   output on one line, the errno name of a refused start, or how a program with no output ended. */
static void launch(const char *label, struct job *j) {
  int ep[2], op[2];
  pipe2(ep, O_CLOEXEC); pipe2(op, O_CLOEXEC);
  fflush(stdout);
  pid_t c = fork();
  if (c == 0) {
    int null = open("/dev/null", O_WRONLY);
    dup2(op[1], 1); dup2(null, 2); close(null);
    if (j->kind == 1) syscall(SYS_execveat, j->dirfd, j->path, j->argv, j->envp, j->flags);
    else execve(j->path, j->argv, j->envp);
    int e = errno; write(ep[1], &e, sizeof e); _exit(127);
  }
  close(ep[1]); close(op[1]);
  static char out[8192], sink[4096];
  size_t n = 0; ssize_t r;
  while ((r = read(op[0], n < sizeof out - 1 ? out + n : sink, n < sizeof out - 1 ? sizeof out - 1 - n : sizeof sink)) > 0)
    if (n < sizeof out - 1) n += r;
  out[n] = 0;
  int e = 0, st = 0;
  ssize_t got = read(ep[0], &e, sizeof e);
  close(op[0]); close(ep[0]); waitpid(c, &st, 0);
  while (n && out[n - 1] == '\n') out[--n] = 0;
  for (size_t i = 0; i < n; i++) if (out[i] == '\n') out[i] = '|';
  char how[64] = "";
  if (WIFSIGNALED(st)) snprintf(how, sizeof how, "SIG%s", sigabbrev_np(WTERMSIG(st)));
  else if (WEXITSTATUS(st)) snprintf(how, sizeof how, "exit %d", WEXITSTATUS(st));
  if (got == sizeof e) printf("%s: %s\n", label, en(e));
  else if (n && *how) printf("%s: %s (%s)\n", label, out, how);
  else if (n) printf("%s: %s\n", label, out);
  else printf("%s: %s\n", label, *how ? how : "ok");
  fflush(stdout);
}
static void run(const char *label, const char *path, char **argv) {
  struct job j = { 0, path, argv, environ, 0, 0 }; launch(label, &j);
}
static void at(const char *label, int dirfd, const char *path, char **argv, int flags) {
  struct job j = { 1, path, argv, environ, dirfd, flags }; launch(label, &j);
}
static int memfd_of(const char *name, unsigned flags, const char *from, const char *text) {
  int fd = memfd_create(name, flags), in;
  char buf[65536]; ssize_t n;
  if (text) write(fd, text, strlen(text));
  else if ((in = open(from, O_RDONLY)) >= 0) { while ((n = read(in, buf, sizeof buf)) > 0) write(fd, buf, n); close(in); }
  return fd;
}

/* The state that an exec keeps or resets, set in the thread that then execs. */
static char pidtext[32];
static void handler(int s) { (void)s; }
static void *keep_and_exec(void *arg) {
  sigset_t s; sigemptyset(&s); sigaddset(&s, SIGHUP);
  sigprocmask(SIG_BLOCK, &s, 0);
  kill(getpid(), SIGHUP);
  signal(SIGUSR1, SIG_IGN); signal(SIGUSR2, handler);
  int f = open("keepfile", O_RDWR | O_CREAT, 0644);
  dup2(f, 5); dup2(f, 6); fcntl(6, F_SETFD, FD_CLOEXEC); close(f);
  struct flock fl = { .l_type = F_WRLCK, .l_whence = SEEK_SET, .l_start = 0, .l_len = 1 };
  fcntl(5, F_SETLK, &fl); flock(5, LOCK_EX); /* closing descriptor 6 at the exec drops the record lock */
  chdir("/"); umask(027);
  struct rlimit r; getrlimit(RLIMIT_NOFILE, &r); r.rlim_cur = 200; setrlimit(RLIMIT_NOFILE, &r);
  prctl(PR_SET_PDEATHSIG, SIGTERM); prctl(PR_SET_NAME, "custom");
  stack_t ss = { .ss_sp = malloc(65536), .ss_size = 65536 }; sigaltstack(&ss, 0);
  prctl(PR_SET_DUMPABLE, 0); prctl(PR_SET_KEEPCAPS, 1); prctl(PR_SET_CHILD_SUBREAPER, 1);
  struct itimerval it = { { 0, 0 }, { 100, 0 } }; setitimer(ITIMER_REAL, &it, 0);
  struct sigevent sev = { .sigev_notify = SIGEV_NONE }; int kid = -1;
  syscall(SYS_timer_create, CLOCK_MONOTONIC, &sev, &kid);
  personality(ADDR_NO_RANDOMIZE);
  mmap(FIXED, 4096, PROT_READ, MAP_PRIVATE | MAP_ANONYMOUS | MAP_FIXED_NOREPLACE, -1, 0);
  setenv("CENSUS_KEPT", "yes", 1);
  prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0);
  execl("/proc/self/exe", "x", "kept", pidtext, (char *)0);
  printf("exec: %s\n", en(errno)); exit(1);
  return arg;
}
static void kept(const char *pid) {
  struct sigaction sa; sigset_t s; char buf[256] = ""; int v = 0;
  sigaction(SIGUSR1, 0, &sa); line("SIGUSR1, ignored before", sa.sa_handler == SIG_IGN ? "ignored" : "not ignored");
  sigaction(SIGUSR2, 0, &sa); line("SIGUSR2, caught before", sa.sa_handler == SIG_DFL ? "default" : "not default");
  sigprocmask(0, 0, &s); line("SIGHUP, blocked before", sigismember(&s, SIGHUP) ? "blocked" : "not blocked");
  sigpending(&s); line("SIGHUP, pending before", sigismember(&s, SIGHUP) ? "pending" : "not pending");
  line("descriptor 5", fcntl(5, F_GETFD) >= 0 ? "open" : en(errno));
  line("descriptor 6, close-on-exec", fcntl(6, F_GETFD) >= 0 ? "open" : en(errno));
  line("working directory", getcwd(buf, sizeof buf) ? buf : en(errno));
  mode_t u = umask(0); printf("umask: %03o\n", u);
  struct rlimit r; getrlimit(RLIMIT_NOFILE, &r); printf("RLIMIT_NOFILE soft: %ld\n", (long)r.rlim_cur);
  prctl(PR_GET_PDEATHSIG, &v); printf("parent-death signal: %s%s\n", v ? "SIG" : "", v ? sigabbrev_np(v) : "none");
  prctl(PR_GET_NAME, buf); line("name", buf);
  stack_t ss; sigaltstack(0, &ss); line("alternate signal stack", ss.ss_flags & SS_DISABLE ? "disabled" : "kept");
  printf("no_new_privs %d, dumpable %d, keepcaps %d\n", prctl(PR_GET_NO_NEW_PRIVS, 0, 0, 0, 0), prctl(PR_GET_DUMPABLE), prctl(PR_GET_KEEPCAPS));
  v = 0; prctl(PR_GET_CHILD_SUBREAPER, &v); printf("child subreaper: %d\n", v);
  struct itimerval it, off = { { 0, 0 }, { 0, 0 } }; getitimer(ITIMER_REAL, &it); setitimer(ITIMER_REAL, &off, 0);
  line("ITIMER_REAL", it.it_value.tv_sec || it.it_value.tv_usec ? "running" : "stopped");
  struct itimerspec its; line("POSIX timer 0", syscall(SYS_timer_gettime, 0, &its) == 0 ? "kept" : en(errno));
  line("personality ADDR_NO_RANDOMIZE", personality(0xffffffff) & ADDR_NO_RANDOMIZE ? "kept" : "reset");
  line("the old image's mapping at a fixed place", msync(FIXED, 4096, 0) == 0 ? "kept" : en(errno));
  line("environment", getenv("CENSUS_KEPT") ? "kept" : "lost");
  printf("AT_SECURE %lu, process id %s\n", getauxval(AT_SECURE), atoi(pid) == getpid() ? "the same" : "another");
  FILE *f = fopen("/proc/self/status", "r");
  while (f && fgets(buf, sizeof buf, f)) if (!strncmp(buf, "Threads:", 8)) printf("threads: %d\n", atoi(buf + 8));
  fflush(stdout);
  pid_t c = fork();
  if (c == 0) {
    struct flock q = { .l_type = F_WRLCK, .l_whence = SEEK_SET, .l_start = 0, .l_len = 1 };
    int held = fcntl(5, F_GETLK, &q) == 0 && q.l_type == F_WRLCK && q.l_pid == getppid();
    int g = open("/proc/self/fd/5", O_RDONLY);
    int locked = g >= 0 && flock(g, LOCK_EX | LOCK_NB) < 0 && errno == EWOULDBLOCK;
    printf("record lock: %s, flock: %s\n", held ? "held" : "free", locked ? "held" : "free");
    fflush(stdout); _exit(0);
  }
  waitpid(c, 0, 0);
}

/* The lock that only the old image's mapping holds: free at the exec. */
static void left(const char *label, const char *mode) {
  int fd = open("lockfile", O_RDWR | O_CREAT | O_TRUNC, 0644), p[2];
  ftruncate(fd, 4096); close(fd);
  pipe2(p, O_CLOEXEC);
  fflush(stdout);
  pid_t c = fork();
  if (c == 0) {
    char ok = 'n';
    int f = open("lockfile", O_RDWR | O_CLOEXEC);
    if (f >= 0 && flock(f, LOCK_EX | LOCK_NB) == 0) {
      char *m = mmap(0, 4096, PROT_READ | PROT_WRITE, MAP_SHARED, f, 0);
      if (m != MAP_FAILED) { m[0] = 1; ok = 'y'; }
    }
    write(p[1], &ok, 1);
    if (ok == 'y') execl("/proc/self/exe", "x", mode, (char *)0);
    _exit(1);
  }
  close(p[1]);
  char got = 0;
  read(p[0], &got, 1); close(p[0]);
  const char *t = "not taken";
  if (got == 'y') {
    int f = open("lockfile", O_RDONLY);
    t = "held";
    for (int i = 0; i < 60; i++) {
      if (flock(f, LOCK_EX | LOCK_NB) == 0) { t = "free"; flock(f, LOCK_UN); break; }
      usleep(10000);
    }
    close(f);
  }
  printf("the lock that the old image's mapping held, while the new program %s: %s\n", label, t);
  fflush(stdout);
  kill(c, SIGKILL); waitpid(c, 0, 0);
}

int main(int argc, char **argv) {
  const char *m = argc > 1 ? argv[1] : "";
  if (!strcmp(m, "run") && argc > 3) run(argv[2], argv[3], argv + 3);
  else if (!strcmp(m, "noargv") && argc > 3) { char *none[] = { 0 }; run(argv[2], argv[3], none); }
  else if (!strcmp(m, "args") && argc > 4) {
    long count = atol(argv[3]), len = atol(argv[4]);
    int env = argc > 5;
    char *s = malloc(len + 3), **av = calloc(count + 2, sizeof *av), *ev[] = { "A=1", 0, 0 };
    memset(s, 'x', len); s[len] = 0;
    av[0] = "true";
    if (env) { memcpy(s, "E=", 2); ev[1] = s; }
    else for (long i = 1; i <= count; i++) av[i] = s;
    struct job j = { 0, "/bin/true", av, ev, 0, 0 };
    launch(argv[2], &j);
  } else if (!strcmp(m, "memfd")) {
    char *exe[] = { "pie", "exe", 0 }, *sh[] = { "script", 0 };
    const char *script = "#!/bin/sh\necho \"a script from a memfd ran as $0\"\n";
    int a = memfd_of("census-elf", 0, "pie", 0);
    at("fexecve of an ELF program in a memfd", a, "", exe, AT_EMPTY_PATH);
    int b = memfd_of("census-elf-cloexec", MFD_CLOEXEC, "pie", 0);
    at("an ELF program in a memfd with MFD_CLOEXEC", b, "", exe, AT_EMPTY_PATH);
    int c = memfd_of("census-elf-sealed", MFD_ALLOW_SEALING, "pie", 0);
    fcntl(c, F_ADD_SEALS, F_SEAL_SEAL | F_SEAL_SHRINK | F_SEAL_GROW | F_SEAL_WRITE);
    at("an ELF program in a sealed memfd", c, "", exe, AT_EMPTY_PATH);
    int s = memfd_of("census-script", 0, 0, script);
    at("fexecve of a script in a memfd", s, "", sh, AT_EMPTY_PATH);
    int t = memfd_of("census-script-cloexec", MFD_CLOEXEC, 0, script);
    at("a script in a memfd with MFD_CLOEXEC", t, "", sh, AT_EMPTY_PATH);
  } else if (!strcmp(m, "execveat")) {
    char *pie[] = { "pie", 0 }, *sh[] = { "s-sh", 0 };
    int dir = open(".", O_RDONLY | O_DIRECTORY);
    at("execveat of a descriptor with AT_EMPTY_PATH", open("pie", O_RDONLY), "", pie, AT_EMPTY_PATH);
    at("of an O_PATH descriptor", open("pie", O_PATH), "", pie, AT_EMPTY_PATH);
    at("of a name below a directory descriptor", dir, "pie", pie, 0);
    at("of a symbolic link with AT_SYMLINK_NOFOLLOW", dir, "lnk", pie, AT_SYMLINK_NOFOLLOW);
    at("of the same link without it", dir, "lnk", pie, 0);
    at("of a descriptor and an empty name without AT_EMPTY_PATH", open("pie", O_RDONLY), "", pie, 0);
    at("with an unknown flag", dir, "pie", pie, 0x1);
    at("of a directory descriptor with AT_EMPTY_PATH", dir, "", pie, AT_EMPTY_PATH);
    at("of a close-on-exec descriptor of a script", open("s-sh", O_RDONLY | O_CLOEXEC), "", sh, AT_EMPTY_PATH);
    at("of a descriptor of a script kept open", open("s-sh", O_RDONLY), "", sh, AT_EMPTY_PATH);
  } else if (!strcmp(m, "textbusy")) {
    char *busy[] = { "./busy", 0 }, *ready[] = { "./busy", "ready", 0 };
    int w = open("busy", O_WRONLY);
    run("exec of a program open for writing", "./busy", busy);
    close(w);
    int p[2]; pipe(p);
    pid_t c = fork();
    if (c == 0) { dup2(p[1], 3); execve("./busy", ready, environ); _exit(127); }
    close(p[1]);
    char r = 0; read(p[0], &r, 1);
    int o = open("busy", O_WRONLY);
    line("open for writing of a running program", r != 'r' ? "it never ran" : o >= 0 ? "ok" : en(errno));
    if (o >= 0) close(o);
    kill(c, SIGKILL); waitpid(c, 0, 0);
    o = open("busy", O_WRONLY);
    line("open for writing after it ended", o >= 0 ? "ok" : en(errno));
  } else if (!strcmp(m, "noexec")) {
    char *pie[] = { "nx/pie", 0 }, *sh[] = { "nx/s-sh", 0 }, *ld[] = { "ld.so", "nx/pie", 0 };
    char *viash[] = { "sh", "nx/s-sh", 0 }, *viaint[] = { "./s-nx", 0 };
    run("a program on a noexec mount", "nx/pie", pie);
    run("a script on it", "nx/s-sh", sh);
    run("a script whose interpreter is on it", "./s-nx", viaint);
    run("the dynamic loader on a program on it", "/lib64/ld-linux-x86-64.so.2", ld);
    run("sh reading a script on it", "/bin/sh", viash);
    at("execveat of an O_PATH descriptor of a program on it", open("nx/pie", O_PATH), "", pie, AT_EMPTY_PATH);
    int fd = open("nx/pie", O_RDONLY);
    void *x = mmap(0, 4096, PROT_READ | PROT_EXEC, MAP_PRIVATE, fd, 0);
    line("mmap of it to execute", x != MAP_FAILED ? "mapped" : en(errno));
    void *r = mmap(0, 4096, PROT_READ, MAP_PRIVATE, fd, 0);
    line("mprotect of a mapping of it to execute", r == MAP_FAILED ? en(errno) : mprotect(r, 4096, PROT_READ | PROT_EXEC) == 0 ? "ok" : en(errno));
  } else if (!strcmp(m, "keep")) {
    snprintf(pidtext, sizeof pidtext, "%d", getpid());
    keep_and_exec(0);
  } else if (!strcmp(m, "keepthread")) {
    sigset_t s; sigemptyset(&s); sigaddset(&s, SIGHUP);
    sigprocmask(SIG_BLOCK, &s, 0);
    snprintf(pidtext, sizeof pidtext, "%d", getpid());
    pthread_t t; pthread_create(&t, 0, keep_and_exec, 0);
    for (;;) pause();
  } else if (!strcmp(m, "kept") && argc > 2) kept(argv[2]);
  else if (!strcmp(m, "left")) { left("sleeps", "sleep2"); left("works", "work2"); }
  else if (!strcmp(m, "sleep2")) { struct timespec ts = { 2, 0 }; nanosleep(&ts, 0); }
  else if (!strcmp(m, "work2")) {
    struct timespec a, b;
    clock_gettime(CLOCK_MONOTONIC, &a);
    do clock_gettime(CLOCK_MONOTONIC, &b); while ((b.tv_sec - a.tv_sec) * 1000000000L + (b.tv_nsec - a.tv_nsec) < 2000000000L);
  } else { fprintf(stderr, "unknown mode %s\n", m); return 2; }
  return 0;
}
C
gcc -w -O1 -o x x.c -lpthread && gcc -w -O1 -o showargs showargs.c || exit 1
gcc -w -O1 -fPIE -pie -o pie prog.c && gcc -w -O1 -fno-pie -no-pie -o nopie prog.c && gcc -w -O1 -static -o static prog.c &&
  gcc -w -O1 -static-pie -fPIE -o static-pie prog.c && gcc -w -O1 -z execstack -o execstack prog.c &&
  gcc -w -O1 -Wl,--dynamic-linker=/lib64/ld-census-none.so.2 -o nointerp prog.c && gcc -w -O1 -c -o prog.o prog.c || exit 1
python3 - <<'PY' || exit 1
import os
import struct

base, code = 0x08048000, bytes.fromhex("b801000000bb07000000cd80")  # exit(7) through int 0x80
size = 52 + 32 + len(code)
elf32 = struct.pack("<16sHHIIIIIHHHHHH", b"\x7fELF\x01\x01\x01", 2, 3, 1, base + 84, 52, 0, 0, 52, 32, 1, 0, 0, 0)
elf32 += struct.pack("<IIIIIIII", 1, 0, base, base, size, size, 5, 0x1000) + code
static = bytearray(open("static", "rb").read())
foreign, corefile = bytearray(static), bytearray(static)
foreign[18:20] = struct.pack("<H", 183)  # EM_AARCH64
corefile[16:18] = struct.pack("<H", 4)  # ET_CORE
pie = open("pie", "rb").read()
for name, data in (("elf32", elf32), ("foreign", foreign), ("a-core", corefile), ("cut-header", pie[:32]), ("cut-phdrs", pie[:100])):
    with open(name, "wb") as f:
        f.write(data)
    os.chmod(name, 0o755)
PY
cp pie nox && chmod 0644 nox && : > empty && mkdir dir nx && cp pie busy && ln -s pie lnk && chmod 0755 prog.o empty || exit 2
printf '#!./showargs one two\n' > s-args
printf '#!/usr/bin/env ./showargs\n' > s-env
printf '#!/usr/bin/env -S ./showargs one two\n' > s-env-split
printf '#!./showargs\r\n' > s-cr
printf '#!%s\n' "$(printf '/%.0s' $(seq 300))showargs" > s-long
printf '#!./showargs %s\n' "$(printf 'a%.0s' $(seq 300))" > s-longarg
printf '#!\n' > s-none
printf '#!./dir\n' > s-dir
printf 'echo a script with no interpreter line ran\n' > s-plain
printf '#!/bin/sh\necho a shell script ran\n' > s-sh
printf '#!./nx/pie\n' > s-nx
printf '#!./showargs\n' > n1
for i in 2 3 4 5 6 7; do printf '#!./n%d\n' $((i - 1)) > n$i; done
chmod 0755 s-* n?

echo "== each kind of ELF program"
for k in pie nopie static static-pie execstack; do ./x run "$k" ./$k; done
./x run "pie through the dynamic loader" /lib64/ld-linux-x86-64.so.2 ./pie
./x run "nopie through the dynamic loader" /lib64/ld-linux-x86-64.so.2 ./nopie
./x noargv "an empty argv" ./pie

echo "== scripts"
./x run "an interpreter line with an argument" ./s-args x y
./x run "through env" ./s-env x y
./x run "through env -S" ./s-env-split x y
for i in 1 2 3 4 5 6 7; do ./x run "nested $i deep" ./n$i; done
./x run "a carriage return after the interpreter" ./s-cr
./x run "an interpreter path past the line's buffer" ./s-long
./x run "arguments past the line's buffer" ./s-longarg x
./x run "no interpreter after #!" ./s-none
./x run "an interpreter that is a directory" ./s-dir
./x run "no #! line" ./s-plain
./x run "no #! line, through sh" /bin/sh -c ./s-plain
./x run "no #! line, through bash" /bin/bash -c ./s-plain

echo "== the loader's refusals"
./x run "a 32-bit program" ./elf32
./x run "another machine's program" ./foreign
./x run "a core file" ./a-core
./x run "an object file" ./prog.o
./x run "a file cut in its header" ./cut-header
./x run "a file cut in its program headers" ./cut-phdrs
./x run "a missing interpreter" ./nointerp
./x run "an empty file" ./empty
./x run "a directory" ./dir
./x run "a file without an execute bit" ./nox
./x run "a missing file" ./missing

echo "== the limits of the arguments"
(
  ulimit -s 8192
  ./x args "one argument of 131071 characters" 1 131071
  ./x args "one argument of 131072 characters" 1 131072
  ./x args "an environment string of 131072 characters" 1 131072 env
  ./x args "1000 arguments of 999 characters under 8 MiB of stack" 1000 999
  ./x args "3000 arguments of 999 characters under 8 MiB of stack" 3000 999
  ./x args "100000 empty arguments" 100000 0
  ./x args "300000 empty arguments" 300000 0
)
(
  ulimit -s unlimited
  ./x args "3000 arguments of 999 characters with no stack limit" 3000 999
  ./x args "7000 arguments of 999 characters with no stack limit" 7000 999
)

echo "== fexecve of a memfd"
./x memfd

echo "== execveat"
./x execveat

echo "== a program open for writing"
./x textbusy

echo "== a set-user-ID program that a user runs"
cp pie suid-root && cp pie suid-user && cp pie sgid-root && chown 1000:1000 suid-user &&
  chmod 4755 suid-root suid-user && chmod 2755 sgid-root || exit 2
printf '#!/bin/sh\necho "euid $(id -u) ruid $(id -ru)"\n' > s-suid && chmod 4755 s-suid
as1000() { setpriv --reuid=1000 --regid=1000 --clear-groups "$@"; }
for f in suid-root suid-user sgid-root; do printf '%s run by user 1000: ' $f; as1000 ./$f ids; done
printf 'suid-user run by user 65534: '; setpriv --reuid=65534 --regid=65534 --clear-groups ./suid-user ids
printf 'suid-root with no_new_privs: '; as1000 --no-new-privs ./suid-root ids
printf 'a set-user-ID script: '; as1000 ./s-suid

echo "== a noexec mount"
unshare -m /bin/sh -c 'mount -t tmpfs -o noexec,mode=0755 none nx && cp pie s-sh nx/ && exec ./x noexec'
echo "rc=$?"

echo "== what an exec from a second thread keeps"
./x keepthread
echo "== what an exec keeps"
./x keep
echo "== what an exec leaves"
./x left
echo "== what an exec leaves after a change of a nice value"
nice -n 3 ./x left
