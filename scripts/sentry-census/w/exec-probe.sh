# census: user=root compare=output
# How programs start, as shells, build tools, test runners and debuggers start them: each kind of
# ELF program (position-independent or not, static, static and position-independent, with an
# executable stack, through a link, through the dynamic loader itself, through PATH), scripts (an
# interpreter line with arguments, through env, nested to the kernel's depth and past it, with a
# carriage return, a missing or relative interpreter, too long, none at all, an empty file; also
# run by user 1000 through bash, with execute-only files), the loader's refusals (a 32-bit program,
# another machine's, a core file, a truncated file, garbage after the ELF magic, a missing
# interpreter, an object file, a directory, a file without an execute bit), the limits of the
# arguments, fexecve of a memfd and execveat, a program open for writing, what an exec keeps and
# resets, when the image that an exec leaves ends (a lock that only the old image's mapping holds
# is free at the exec, while the new program sleeps and while it works with no wait), the
# personality, a set-user-ID program that a user runs, a noexec mount, a FIFO in the place of a
# program, and the exec's end after a change of a nice value, last of all, since that change stays
# with the sandbox. The sentry loads each program itself, so each line is a rule of its loader.
# Each line is a verdict, an errno name or a count, never an address, a pid or a time; the
# workload's directory, on the root disk, prints as D.
d=$(mktemp -d /var/tmp/exec-probe.XXXXXX) && chmod 0755 "$d" && cd "$d" || exit 2
trap 'cd /; umount "$d/noexec" 2>/dev/null; rm -rf "$d"' EXIT

cat > prog.c <<'C'
#define _GNU_SOURCE
#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/auxv.h>
#include <sys/personality.h>
#include <sys/prctl.h>
#include <sys/time.h>
#include <time.h>
#include <unistd.h>

extern char **environ;
/* 64 MiB of bss: the loader maps it zeroed, also the part that shares a page with the data. */
static char bss[64 << 20];

static int cmdline_args(void) {
  char buf[4096];
  ssize_t r;
  int n = 0, fd = open("/proc/self/cmdline", O_RDONLY);
  if (fd < 0) return -1;
  while ((r = read(fd, buf, sizeof buf)) > 0)
    for (ssize_t i = 0; i < r; i++)
      if (buf[i] == 0) n++;
  close(fd);
  return n;
}

static void first_line(const char *path, char *out, size_t size) {
  int fd = open(path, O_RDONLY);
  ssize_t r = fd < 0 ? -1 : read(fd, out, size - 1);
  if (fd >= 0) close(fd);
  out[r > 0 ? r : 0] = 0;
  out[strcspn(out, "\n")] = 0;
}

/* The execute bit of the [stack] mapping, '?' when there is none. */
static char stack_x(void) {
  char line[512], x = '?';
  FILE *f = fopen("/proc/self/maps", "r");
  while (f && fgets(line, sizeof line, f)) {
    char perms[8] = "";
    if (strstr(line, "[stack]") && sscanf(line, "%*s %7s", perms) == 1) x = perms[2] == 'x' ? 'x' : '-';
  }
  if (f) fclose(f);
  return x;
}

static int bss_zero(void) {
  const volatile char *p = bss;
  for (size_t i = 0; i < 8192; i++)
    if (p[i] || p[sizeof bss - 1 - i]) return 0;
  for (size_t i = 0; i < sizeof bss; i += 4096)
    if (p[i]) return 0;
  return 1;
}

static void show(int argc, char **argv) {
  int env = 0;
  for (char **e = environ; e && *e; e++) env++;
  const char *fn = (const char *)getauxval(AT_EXECFN);
  const char *execfn = !fn ? "none" : argc > 0 && argv[0] && !strcmp(fn, argv[0]) ? "argv[0]" : "other";
  char exe[4096], comm[64];
  ssize_t n = readlink("/proc/self/exe", exe, sizeof exe - 1);
  exe[n > 0 ? n : 0] = 0;
  const char *base = strrchr(exe, '/');
  base = base ? base + 1 : exe;
  first_line("/proc/self/comm", comm, sizeof comm);
  printf("started: argc %d, cmdline args %d, last arg %s, env %d, AT_EXECFN %s, AT_SECURE %lu, AT_PAGESZ %lu, "
         "AT_RANDOM %s, AT_PHDR %s, exe %s, comm %s, bss %s, stack %c\n",
         argc, cmdline_args(), argc > 0 ? argv[argc - 1] : "", env, execfn, getauxval(AT_SECURE),
         getauxval(AT_PAGESZ), getauxval(AT_RANDOM) ? "given" : "none", getauxval(AT_PHDR) ? "given" : "none",
         base, comm, bss_zero() ? "zero" : "set", stack_x());
}

static void kept(void) {
  struct sigaction usr1, usr2;
  struct itimerval it, off = {{0, 0}, {0, 0}};
  sigset_t blocked, pending;
  stack_t ss;
  int fd7 = fcntl(7, F_GETFD) >= 0, fd8 = fcntl(8, F_GETFD) >= 0;
  sigaction(SIGUSR1, NULL, &usr1);
  sigaction(SIGUSR2, NULL, &usr2);
  sigprocmask(SIG_BLOCK, NULL, &blocked);
  sigpending(&pending);
  getitimer(ITIMER_REAL, &it);
  setitimer(ITIMER_REAL, &off, NULL);
  sigaltstack(NULL, &ss);
  int norandom = (personality(0xffffffff) & ADDR_NO_RANDOMIZE) != 0;
  printf("kept: fd 7 %s, fd 8 %s, SIGUSR1 %s, SIGUSR2 %s, SIGINT blocked %s, SIGTERM pending %s, itimer %s, "
         "altstack %s, ADDR_NO_RANDOMIZE %s, no_new_privs %d\n",
         fd7 ? "open" : "closed", fd8 ? "open" : "closed", usr1.sa_handler == SIG_IGN ? "ignored" : "default",
         usr2.sa_handler == SIG_DFL ? "default" : "kept", sigismember(&blocked, SIGINT) ? "yes" : "no",
         sigismember(&pending, SIGTERM) ? "yes" : "no", it.it_value.tv_sec || it.it_value.tv_usec ? "running" : "stopped",
         ss.ss_flags & SS_DISABLE ? "none" : "set", norandom ? "yes" : "no", prctl(PR_GET_NO_NEW_PRIVS, 0, 0, 0, 0));
}

int main(int argc, char **argv) {
  const char *m = argc > 1 ? argv[1] : "";
  if (argc > 1000000) bss[argc % sizeof bss] = 1; /* never: keeps the array writable to the compiler */
  if (!strcmp(m, "show")) show(argc, argv);
  else if (!strcmp(m, "stack")) {
    int here = 0;
    printf("%p\n", (void *)&here);
  } else if (!strcmp(m, "nap")) {
    struct timespec ts = {2, 0};
    nanosleep(&ts, NULL);
  } else if (!strcmp(m, "spin")) {
    struct timespec a, b;
    clock_gettime(CLOCK_MONOTONIC, &a);
    do clock_gettime(CLOCK_MONOTONIC, &b);
    while ((b.tv_sec - a.tv_sec) * 1000000000L + (b.tv_nsec - a.tv_nsec) < 2000000000L);
  } else if (!strcmp(m, "ids")) {
    printf("ids: ruid %d euid %d, AT_SECURE %lu, LD_LIBRARY_PATH %s\n", (int)getuid(), (int)geteuid(),
           getauxval(AT_SECURE), getenv("LD_LIBRARY_PATH") ? "kept" : "dropped");
  } else if (!strcmp(m, "kept")) kept();
  else
    printf("started: argc %d, argv[0] %s\n", argc, argc < 1 || !argv[0] ? "none" : argv[0][0] ? "named" : "empty");
  return 0;
}
C

cat > x.c <<'C'
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/file.h>
#include <sys/mman.h>
#include <sys/personality.h>
#include <sys/prctl.h>
#include <sys/syscall.h>
#include <sys/time.h>
#include <sys/wait.h>
#include <unistd.h>

extern char **environ;
static char *fixed_env[] = {"PATH=/usr/bin:/bin", "A=1", NULL};

static const char *en(int e) {
  const char *n = strerrorname_np(e);
  return n ? n : "unknown";
}

/* Starts path in a child with argv and the fixed environment; a close-on-exec pipe returns the
   errno of a failed exec. After the program's own output: "<label>: ran, status N", "<label>: ran,
   signal N" or "<label>: exec ERRNO". */
static void run(const char *label, const char *path, char *const argv[]) {
  int p[2], e = 0, st = 0;
  if (pipe2(p, O_CLOEXEC) != 0) {
    printf("%s: pipe %s\n", label, en(errno));
    return;
  }
  fflush(stdout);
  pid_t c = fork();
  if (c == 0) {
    close(p[0]);
    execve(path, argv, fixed_env);
    e = errno;
    write(p[1], &e, sizeof e);
    _exit(127);
  }
  close(p[1]);
  ssize_t got = c < 0 ? 0 : read(p[0], &e, sizeof e);
  close(p[0]);
  if (c < 0) {
    printf("%s: fork %s\n", label, en(errno));
    return;
  }
  waitpid(c, &st, 0);
  if (got == sizeof e) printf("%s: exec %s\n", label, en(e));
  else if (WIFSIGNALED(st)) printf("%s: ran, signal %d\n", label, WTERMSIG(st));
  else printf("%s: ran, status %d\n", label, WEXITSTATUS(st));
  fflush(stdout);
}

static char *filled(size_t len, char c) {
  char *s = malloc(len + 1);
  if (!s) exit(1);
  memset(s, c, len);
  s[len] = 0;
  return s;
}

static void args(void) {
  char *one[] = {"/bin/true", filled(131071, 'a'), NULL};
  run("an argument of 128 KiB with its NUL", "/bin/true", one);
  char *longer[] = {"/bin/true", filled(131072, 'a'), NULL};
  run("an argument one byte longer", "/bin/true", longer);
  char **many = calloc(100002, sizeof *many);
  if (!many) exit(1);
  many[0] = "/bin/true";
  for (int i = 1; i <= 100000; i++) many[i] = "x";
  run("100,000 arguments", "/bin/true", many);
  char *b = filled(130999, 'b'), *big[40] = {"/bin/true"};
  for (int i = 1; i <= 38; i++) big[i] = b;
  run("38 arguments of 128 KiB", "/bin/true", big);
  char *none[] = {NULL};
  run("an empty argv", "./dyn", none);
}

static int copy_into(int to, const char *from) {
  char buf[65536];
  ssize_t n;
  int in = open(from, O_RDONLY);
  if (in < 0) return -1;
  while ((n = read(in, buf, sizeof buf)) > 0)
    if (write(to, buf, n) != n) break;
  close(in);
  return n == 0 ? 0 : -1;
}

/* fexecve of a memfd named "prog" filled from a file, in a child, with argv ("memfd", "show"). */
static void fexec(const char *label, const char *from, unsigned flags) {
  int fd = memfd_create("prog", flags), st = 0;
  if (fd < 0 || copy_into(fd, from) != 0) {
    printf("%s: memfd %s\n", label, en(errno));
    return;
  }
  fflush(stdout);
  pid_t c = fork();
  if (c == 0) {
    char *av[] = {"memfd", "show", NULL};
    fexecve(fd, av, environ);
    printf("%s: %s\n", label, en(errno));
    fflush(stdout);
    _exit(127);
  }
  waitpid(c, &st, 0);
  close(fd);
  if (WIFSIGNALED(st)) printf("%s: signal %d\n", label, WTERMSIG(st));
  else printf("%s: status %d\n", label, WEXITSTATUS(st));
  fflush(stdout);
}

/* execveat in a child with argv ("dyn", "show"); the caption first, then on the same line the
   program's own line or the errno name. */
static void at(const char *label, int fd, const char *path, int flags) {
  printf("%s: ", label);
  fflush(stdout);
  pid_t c = fork();
  if (c == 0) {
    char *av[] = {"dyn", "show", NULL};
    syscall(SYS_execveat, fd, path, av, environ, flags);
    printf("%s\n", en(errno));
    fflush(stdout);
    _exit(127);
  }
  waitpid(c, NULL, 0);
}

static void busy(void) {
  char *show[] = {"./copy", "show", NULL};
  int w = open("./copy", O_WRONLY | O_CREAT | O_TRUNC, 0755);
  if (w < 0 || copy_into(w, "./static") != 0) {
    printf("copy: %s\n", en(errno));
    return;
  }
  run("an exec of a program open for writing", "./copy", show);
  close(w);
  run("the same exec once it is closed", "./copy", show);

  int s = open("./sleeper", O_WRONLY | O_CREAT | O_TRUNC, 0755), p[2], e = 0;
  if (s < 0 || copy_into(s, "/bin/sleep") != 0 || pipe2(p, O_CLOEXEC) != 0) {
    printf("sleeper: %s\n", en(errno));
    return;
  }
  close(s);
  fflush(stdout);
  pid_t c = fork();
  if (c == 0) {
    char *av[] = {"./sleeper", "30", NULL};
    close(p[0]);
    execve("./sleeper", av, fixed_env);
    e = errno;
    write(p[1], &e, sizeof e);
    _exit(127);
  }
  close(p[1]);
  ssize_t got = read(p[0], &e, sizeof e);
  close(p[0]);
  if (got == sizeof e) {
    printf("an open for writing of a running program: exec %s\n", en(e));
  } else {
    int o = open("./sleeper", O_WRONLY);
    printf("an open for writing of a running program: %s\n", o >= 0 ? "opened" : en(errno));
    if (o >= 0) close(o);
  }
  kill(c, SIGKILL);
  waitpid(c, NULL, 0);
  int o = open("./sleeper", O_WRONLY);
  printf("the same open once it ended: %s\n", o >= 0 ? "opened" : en(errno));
  if (o >= 0) close(o);
  fflush(stdout);
}

static void handler(int sig) { (void)sig; }

static int keep_and_exec(void) {
  int null = open("/dev/null", O_RDWR);
  dup2(null, 7);
  dup3(null, 8, O_CLOEXEC);
  if (null != 7 && null != 8) close(null);
  signal(SIGUSR1, SIG_IGN);
  signal(SIGUSR2, handler);
  sigset_t s;
  sigemptyset(&s);
  sigaddset(&s, SIGINT);
  sigaddset(&s, SIGTERM);
  sigprocmask(SIG_BLOCK, &s, NULL);
  raise(SIGTERM);
  struct itimerval it = {{0, 0}, {30, 0}};
  setitimer(ITIMER_REAL, &it, NULL);
  stack_t ss = {.ss_sp = malloc(65536), .ss_flags = 0, .ss_size = 65536};
  sigaltstack(&ss, NULL);
  personality(ADDR_NO_RANDOMIZE);
  prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0);
  char *av[] = {"./dyn", "kept", NULL};
  fflush(stdout);
  execve("./dyn", av, environ);
  printf("exec: %s\n", en(errno));
  return 1;
}

/* The lock that only the old image's mapping holds: free once that image ends, at the exec. */
static void left(const char *label, const char *mode) {
  int fd = open("lockfile", O_RDWR | O_CREAT | O_TRUNC, 0644), p[2];
  if (fd < 0 || ftruncate(fd, 4096) != 0 || pipe2(p, O_CLOEXEC) != 0) {
    printf("lockfile: %s\n", en(errno));
    return;
  }
  close(fd);
  fflush(stdout);
  pid_t c = fork();
  if (c == 0) {
    char ok = 'n';
    int f = open("lockfile", O_RDWR | O_CLOEXEC);
    if (f >= 0 && flock(f, LOCK_EX | LOCK_NB) == 0) {
      char *m = mmap(NULL, 4096, PROT_READ | PROT_WRITE, MAP_SHARED, f, 0);
      if (m != MAP_FAILED) {
        m[0] = 1;
        ok = 'y';
      }
    }
    write(p[1], &ok, 1);
    if (ok == 'y') execl("./dyn", "dyn", mode, (char *)NULL);
    _exit(1);
  }
  close(p[1]);
  char got = 0;
  read(p[0], &got, 1);
  close(p[0]);
  const char *t = "not taken";
  if (got == 'y') {
    int f = open("lockfile", O_RDONLY);
    t = "held";
    for (int i = 0; i < 60; i++) {
      if (flock(f, LOCK_EX | LOCK_NB) == 0) {
        t = "free";
        flock(f, LOCK_UN);
        break;
      }
      usleep(10000);
    }
    close(f);
  }
  printf("the lock that the old image's mapping held, while the new program %s: %s\n", label, t);
  fflush(stdout);
  kill(c, SIGKILL);
  waitpid(c, NULL, 0);
}

int main(int argc, char **argv) {
  const char *m = argc > 1 ? argv[1] : "";
  if (!strcmp(m, "run") && argc > 2) {
    char *av[] = {argv[2], "a", "b", NULL};
    run("exec", argv[2], av);
  } else if (!strcmp(m, "args")) {
    args();
  } else if (!strcmp(m, "memfd")) {
    fexec("fexecve of a program in a close-on-exec memfd", "./static", MFD_CLOEXEC);
    fexec("fexecve of a script in a memfd", "./script-sh", 0);
    fexec("fexecve of a script in a close-on-exec memfd", "./script-sh", MFD_CLOEXEC);
  } else if (!strcmp(m, "at")) {
    int dir = open(".", O_PATH | O_DIRECTORY), prog = open("./dyn", O_PATH);
    at("execveat of a name below a directory", dir, "dyn", 0);
    at("execveat AT_EMPTY_PATH of an O_PATH descriptor", prog, "", AT_EMPTY_PATH);
    at("execveat AT_SYMLINK_NOFOLLOW of a link", dir, "link", AT_SYMLINK_NOFOLLOW);
    at("execveat of an empty name without AT_EMPTY_PATH", prog, "", 0);
  } else if (!strcmp(m, "busy")) {
    busy();
  } else if (!strcmp(m, "kept")) {
    return keep_and_exec();
  } else if (!strcmp(m, "left")) {
    left("sleeps", "nap");
    left("works", "spin");
  } else {
    fprintf(stderr, "unknown mode %s\n", m);
    return 2;
  }
  return 0;
}
C

if ! { gcc -w -O1 -o dyn prog.c && gcc -w -O1 -no-pie -o nopie prog.c && gcc -w -O1 -static -o static prog.c &&
  gcc -w -O1 -static-pie -o static-pie prog.c && gcc -w -O1 -z execstack -o execstack prog.c &&
  gcc -w -c -o object.o prog.c && gcc -w -O1 -o x x.c; } > build.log 2>&1; then
  cat build.log
  exit 2
fi
ln -s dyn link

# The scripts, each started with the arguments "a b".
printf '#!/bin/sh\necho "sh: $0 $#: $*"\n' > script-sh
printf '#!/bin/sh -e -u\necho "the interpreter line gives one argument: $-"\n' > script-arg
printf '#!/usr/bin/env python3\nimport sys\nprint("env python3:", *sys.argv[1:])\n' > script-env
printf '#!%s/script-sh\n' "$d" > nested1
for i in 2 3 4 5 6; do printf '#!%s/nested%d\n' "$d" $((i - 1)) > "nested$i"; done
printf '#!/bin/sh\r\necho crlf\r\n' > script-crlf
printf '#!/no/such/interpreter\n' > script-missing
printf '#!sh\necho relative\n' > script-relative
printf '#!/bin/sh%300s-e\necho long\n' '' > script-long
printf '#!/%s\n' "$(printf '%300s' '' | tr ' ' a)" > script-long-path
printf 'echo "no interpreter line: $0"\n' > script-none
printf '#!/bin/sh\necho unreadable\n' > script-unreadable
: > empty
chmod 0755 script-* nested? empty && chmod 0711 script-unreadable || exit 2
cp dyn unreadable-elf && chmod 0711 unreadable-elf || exit 2

# The loader's refusals.
python3 - <<'PY' || exit 2
import os
import struct


def write(name, data):
    with open(name, "wb") as f:
        f.write(data)
    os.chmod(name, 0o755)


# ELF32 ET_EXEC for machine 3: one PT_LOAD at 0x8048000 of 0x60 bytes, flags 5, entry after the headers.
header = struct.pack("<16sHHIIIIIHHHHHH", b"\x7fELF\x01\x01\x01", 2, 3, 1, 0x8048054, 52, 0, 0, 52, 32, 1, 0, 0, 0)
phdr = struct.pack("<IIIIIIII", 1, 0, 0x8048000, 0x8048000, 0x60, 0x60, 5, 0x1000)
write("elf32", header + phdr + b"\xcc" * 16)


def elf64(machine, kind):
    header = struct.pack("<16sHHIQQQIHHHHHH", b"\x7fELF\x02\x01\x01", kind, machine, 1, 0x400078, 64, 0, 0, 64, 56, 1, 0, 0, 0)
    phdr = struct.pack("<IIQQQQQQ", 1, 5, 0, 0x400000, 0x400000, 0x80, 0x80, 0x1000)
    return header + phdr + b"\xcc" * 16


write("aarch64", elf64(183, 2))
write("core", elf64(62, 4))
dyn = open("dyn", "rb").read()
write("truncated", dyn[:100])
write("garbage", b"\x7fELF" + b"\xff" * 60)
interp = b"/lib64/ld-linux-x86-64.so.2"
if interp not in dyn:
    raise SystemExit("no interpreter string in dyn")
write("missing-interp", dyn.replace(interp, b"/lib64/ld-linux-x86-64.so.9", 1))
PY
chmod 0755 object.o && mkdir -m 0755 adir && cp dyn no-x-bit && chmod 0644 no-x-bit || exit 2

probe() {
  echo "== ELF programs"
  for p in dyn nopie static static-pie execstack link; do
    printf '%-10s' "$p"
    "./$p" show a "b c"
  done
  printf '%-10s' "ld.so"
  /lib64/ld-linux-x86-64.so.2 ./dyn show
  printf '%-10s' "PATH"
  PATH="$d:$PATH" dyn show

  echo "== scripts"
  for s in script-sh script-arg script-env nested1 nested4 nested5 nested6 script-crlf script-missing \
    script-relative script-long script-long-path script-none empty; do
    printf '%-17s' "$s"
    ./x run "./$s"
  done
  for s in script-sh nested6 script-crlf script-missing script-none empty unreadable-elf script-unreadable; do
    out=$(setpriv --reuid=1000 --regid=1000 --clear-groups bash -c "./$s a b" 2>&1)
    st=$?
    first=$(printf '%s\n' "$out" | head -n 1 | sed -E 's/^(bash: line [0-9]+: |\/bin\/sh: [0-9]+: )//')
    printf '%-17s bash status %d: %s\n' "$s" "$st" "$first"
  done

  echo "== the loader's refusals"
  for f in elf32 aarch64 core truncated garbage missing-interp object.o adir no-x-bit; do
    printf '%-15s' "$f"
    ./x run "./$f"
  done

  echo "== arguments"
  ./x args

  echo "== fexecve and execveat"
  ./x memfd
  ./x at

  echo "== a program open for writing"
  ./x busy

  echo "== what an exec keeps"
  ./x kept

  echo "== what an exec leaves"
  ./x left

  echo "== the personality"
  a=$(setarch -R ./dyn stack)
  b=$(setarch -R ./dyn stack)
  if [ -n "$a" ] && [ "$a" = "$b" ]; then
    echo "ADDR_NO_RANDOMIZE: two runs place the stack alike"
  else
    echo "ADDR_NO_RANDOMIZE: two runs place the stack apart"
  fi
  a=$(./dyn stack)
  b=$(./dyn stack)
  if [ -n "$a" ] && [ "$a" = "$b" ]; then
    echo "by default: two runs place the stack alike"
  else
    echo "by default: two runs place the stack apart"
  fi
  if (ulimit -s unlimited && ./dyn show > /dev/null); then
    echo "an unlimited stack: runs"
  else
    echo "an unlimited stack: fails"
  fi

  echo "== set-user-ID"
  cp dyn suid && chown root:root suid && chmod 4755 suid && cp dyn plain
  for how in "./suid" "./plain" "--no-new-privs ./suid"; do
    printf '%-22s' "$how"
    # shellcheck disable=SC2086 # the option and the program are two words
    LD_LIBRARY_PATH=/nonexistent setpriv --reuid=1000 --regid=1000 --clear-groups $how ids
  done

  echo "== a noexec mount"
  # No unshare: the mount lands in the run's own mount namespace, the guest's natively.
  { mkdir noexec && mount -t tmpfs -o noexec none noexec && cp dyn script-sh noexec/ &&
    chmod 0755 noexec/dyn noexec/script-sh; } || echo "mount: failed"
  printf '%-15s' "an ELF program"
  ./x run ./noexec/dyn
  printf '%-15s' "a script"
  ./x run ./noexec/script-sh
  printf '%-15s' "through sh"
  sh ./noexec/script-sh a
  printf '%-15s' "mmap PROT_EXEC"
  python3 -c '
import mmap
import os

fd = os.open("noexec/dyn", os.O_RDONLY)
try:
    mmap.mmap(fd, 4096, prot=mmap.PROT_READ | mmap.PROT_EXEC)
    print("mapped")
except OSError as e:
    print(e.strerror)
'

  echo "== a FIFO in the place of a program is refused at once"
  mkfifo -m 0755 fifo
  timeout 5 ./fifo
  echo "status $?"

  echo "== the next command runs"
  id -u
  echo alive

  echo "== what an exec leaves after a change of a nice value"
  nice -n 3 ./x left
}

probe 2>&1 | sed "s|$d|D|g"
