# census: user=root modes=native
# A container's spec through agentrun-sentry-oci, as native Linux answers it: the access mode of
# each standard descriptor, sendfile and pwritev2 to standard output, and every call through
# relative links into the spec's readonlyPaths and maskedPaths, a masked directory among them. The
# program rp runs first under a real read-only bind and a real mask in a mount namespace of its
# own (the reference), then as the container's process; the container's lines must be the
# reference's lines byte for byte, and neither tree may change. A sentry that checks a read-only
# path by its text, and not after it followed the link, changes the tree here.
# Each check prints "<label>: ok" or "<label>: FAIL (<detail>)"; a FAIL makes the status 1.
O=/sentry/agentrun-sentry-oci
if [ ! -f "$O" ] || [ ! -x "$O" ]; then
  echo "refused: no /sentry/agentrun-sentry-oci; the census needs run.sh --oci"; exit 2
fi
R=$(mktemp -d) || exit 2
S=$R/state B=$R/bundle cg= created=
oci() { timeout 60 "$O" --root "$S" "$@"; }
# A container left running holds a bind of the guest's root below the state directory, so the
# directory goes only when no mount remains below it.
trap '[ -n "$created" ] && oci delete --force c1 >/dev/null 2>&1
  umount "$B/rootfs" 2>/dev/null || umount -l "$B/rootfs" 2>/dev/null
  umount -l "$S/c1/mnt" 2>/dev/null
  rmdir /sys/fs/cgroup/oci-spec-probe/c1 /sys/fs/cgroup/oci-spec-probe 2>/dev/null
  [ -n "$cg" ] && umount /sys/fs/cgroup
  grep -qF " $R/" /proc/self/mountinfo || rm -rf --one-file-system "$R"' EXIT
grep -q '^cgroup2 /sys/fs/cgroup ' /proc/mounts || { mount -t cgroup2 none /sys/fs/cgroup && cg=1; }

# rp tree DIR: ro/ (f, g, d/), m/ (secret), data, l -> ro, lm -> m; files hold "data\n" (0644),
# directories are 0755. rp oci DIR: the 31 lines, none of which names DIR.
cat > "$R/rp.c" <<'C'
#define _GNU_SOURCE
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/sendfile.h>
#include <sys/stat.h>
#include <sys/uio.h>
#include <unistd.h>

static const char *base;

/* The path <base>/<rel>; eight buffers, so one call may name two paths. */
static const char *at(const char *rel) {
  static char buf[8][4096];
  static int i;
  i = (i + 1) % 8;
  snprintf(buf[i], sizeof buf[i], "%s/%s", base, rel);
  return buf[i];
}

static const char *ename(int e) {
  const char *n = strerrorname_np(e);
  static char other[32];
  if (n) return n;
  snprintf(other, sizeof other, "E%d", e);
  return other;
}

/* RP: ok for a result of 0 or more, else the errno's name. */
static void rp(const char *label, long r) {
  int e = errno;
  printf("%s: %s\n", label, r >= 0 ? "ok" : ename(e));
}

static void rpfd(const char *label, int fd) {
  rp(label, fd);
  if (fd >= 0) close(fd);
}

static int skipdots(const struct dirent *e) { return strcmp(e->d_name, ".") && strcmp(e->d_name, ".."); }
static int bybytes(const struct dirent **a, const struct dirent **b) { return strcmp((*a)->d_name, (*b)->d_name); }

/* "<label>:" then " name(mode,uid)" for each name in byte order, or " E" for a directory that
   cannot be read. */
static void listing(const char *label, const char *dir) {
  struct dirent **v;
  int n = scandir(dir, &v, skipdots, bybytes);
  int e = errno;
  printf("%s:", label);
  if (n < 0) {
    printf(" %s\n", ename(e));
    return;
  }
  for (int i = 0; i < n; i++) {
    char p[4096];
    struct stat st;
    snprintf(p, sizeof p, "%s/%s", dir, v[i]->d_name);
    if (lstat(p, &st) == 0) printf(" %s(%o,%u)", v[i]->d_name, (unsigned)(st.st_mode & 07777), (unsigned)st.st_uid);
    else printf(" %s", v[i]->d_name);
    free(v[i]);
  }
  free(v);
  printf("\n");
}

static int file(const char *path) {
  int fd = open(path, O_CREAT | O_WRONLY | O_TRUNC, 0644);
  if (fd < 0) return -1;
  int r = write(fd, "data\n", 5) == 5 ? 0 : -1;
  return close(fd) || r;
}

static int tree(void) {
  umask(0);
  if (mkdir(at("ro"), 0755) || mkdir(at("ro/d"), 0755) || mkdir(at("m"), 0755)) return 1;
  if (file(at("ro/f")) || file(at("ro/g")) || file(at("m/secret")) || file(at("data"))) return 1;
  if (symlink("ro", at("l")) || symlink("m", at("lm"))) return 1;
  return 0;
}

static int oci(void) {
  setvbuf(stdout, NULL, _IOLBF, 0);
  for (int n = 0; n < 3; n++) {
    int r = fcntl(n, F_GETFL);
    printf("fd %d: access mode %d\n", n, r < 0 ? -1 : (r & O_ACCMODE));
  }

  /* Direct writes to descriptor 1: the file's 5 bytes, then 9 bytes at the file's position. */
  int fd = open(at("data"), O_RDONLY);
  off_t off = 0;
  fflush(stdout);
  long r = fd < 0 ? -1 : sendfile(1, fd, &off, 5);
  rp("sendfile to stdout", r);
  if (fd >= 0) close(fd);
  struct iovec iov = {(void *)"pwritev2\n", 9};
  fflush(stdout);
  rp("pwritev2 to stdout", pwritev2(1, &iov, 1, -1, 0));

  /* The read-only path, direct and through the relative link l. */
  rp("chmod in ro, direct", chmod(at("ro/f"), 0600));
  rp("mkdir in ro, direct", mkdir(at("ro/x"), 0755));
  rpfd("open for writing through the link", open(at("l/g"), O_WRONLY));
  rp("chmod through the link", chmod(at("l/f"), 0600));
  rp("chown through the link", chown(at("l/f"), 1, 1));
  rp("utimensat through the link", utimensat(AT_FDCWD, at("l/f"), NULL, 0));
  rp("truncate through the link", truncate(at("l/g"), 0));
  rp("mkdir through the link", mkdir(at("l/new"), 0755));
  rp("mknod of a fifo through the link", mknod(at("l/fifo"), S_IFIFO | 0644, 0));
  rp("symlink through the link", symlink("x", at("l/s")));
  rp("link through the link", link(at("l/f"), at("l/h")));
  rp("rename through the link", rename(at("l/g"), at("l/g2")));
  rp("rmdir through the link", rmdir(at("l/d")));
  rp("unlink through the link", unlink(at("l/f")));

  /* The masked directory, direct and through the relative link lm. */
  struct stat st;
  rp("stat of the masked file, direct", stat(at("m/secret"), &st));
  rp("stat of the masked file through a link", stat(at("lm/secret"), &st));
  rpfd("open of the masked file through a link", open(at("lm/secret"), O_RDONLY));
  rp("access of the masked file through a link", access(at("lm/secret"), F_OK));
  rp("chmod of the masked file through a link", chmod(at("lm/secret"), 0600));
  rp("unlink of the masked file through a link", unlink(at("lm/secret")));

  listing("ro holds", at("ro"));
  listing("ro through the link holds", at("l"));
  listing("m holds", at("m"));
  listing("m through the link holds", at("lm"));
  return 0;
}

int main(int argc, char **argv) {
  if (argc != 3) {
    fprintf(stderr, "usage: rp tree|oci DIR\n");
    return 2;
  }
  base = argv[2];
  if (!strcmp(argv[1], "tree")) return tree();
  if (!strcmp(argv[1], "oci")) return oci();
  fprintf(stderr, "rp: unknown mode %s\n", argv[1]);
  return 2;
}
C
if ! gcc -O1 -pthread -o "$R/rp" "$R/rp.c" 2>"$R/gcc.txt"; then
  echo "gcc: $(head -c 300 "$R/gcc.txt")"; exit 1
fi
mkdir "$R/n" "$R/w" && "$R/rp" tree "$R/n" && "$R/rp" tree "$R/w" && cp "$R/rp" "$R/w/rp" || exit 1

# The reference: a real read-only bind of ro and a read-only empty tmpfs on m, in a mount
# namespace of its own (private, so nothing reaches the guest's namespace).
unshare -m /bin/sh -c 'mount --bind "$1/ro" "$1/ro" && mount -o remount,bind,ro "$1/ro" &&
  mount -t tmpfs -o ro,mode=0555 tmpfs "$1/m" && exec "$2" oci "$1"' sh "$R/n" "$R/rp" </dev/null >"$R/native.out" 2>&1
st=0
v() { if [ "$2" -eq 0 ]; then echo "$1: ok"; else echo "$1: FAIL ($3)"; st=1; fi; }
grep -qx 'chmod through the link: EROFS' "$R/native.out"
v "the native run answers under a read-only bind" $? "$(head -c 300 "$R/native.out")"

mkdir -p "$B/rootfs" && mount --bind / "$B/rootfs" || exit 1
caps='["CAP_CHOWN", "CAP_DAC_OVERRIDE", "CAP_FOWNER", "CAP_FSETID", "CAP_MKNOD"]'
cat > "$B/config.json" <<J
{
  "ociVersion": "1.2.0",
  "process": {
    "terminal": false,
    "user": {"uid": 0, "gid": 0},
    "args": ["/mnt/rp", "oci", "/mnt"],
    "env": ["PATH=/usr/sbin:/usr/bin:/sbin:/bin", "HOME=/"],
    "cwd": "/",
    "noNewPrivileges": true,
    "capabilities": {"bounding": $caps, "effective": $caps, "permitted": $caps}
  },
  "root": {"path": "rootfs", "readonly": true},
  "hostname": "oci-spec",
  "mounts": [
    {"destination": "/proc", "type": "proc", "source": "proc"},
    {"destination": "/dev", "type": "tmpfs", "source": "tmpfs", "options": ["nosuid", "strictatime", "mode=755", "size=65536k"]},
    {"destination": "/mnt", "type": "bind", "source": "$R/w", "options": ["rbind", "rw"]}
  ],
  "linux": {
    "namespaces": [{"type": "pid"}, {"type": "ipc"}, {"type": "uts"}, {"type": "mount"}],
    "cgroupsPath": "/oci-spec-probe/c1",
    "readonlyPaths": ["/mnt/ro"],
    "maskedPaths": ["/mnt/m"]
  }
}
J
cd "$R" || exit 1

# With terminal false the runtime hands its own standard descriptors to the container, so the
# container's program writes c1.out itself; a create that passes writes nothing there.
created=1
oci create --bundle "$B" --pid-file "$R/pid" c1 </dev/null >"$R/c1.out" 2>&1; rc=$?
v "create with a read-only path and a masked directory" "$rc" "status $rc: $(head -c 300 "$R/c1.out")"
if [ "$rc" -eq 0 ]; then
  oci start c1
  for _ in $(seq 60); do
    oci state c1 2>&1 | grep -q '"status": *"stopped"' && break
    sleep 0.5
  done
  cmp -s "$R/native.out" "$R/c1.out"
  v "the container answers each call as native Linux" $? "$(diff "$R/native.out" "$R/c1.out" | head -12 | tr '\n' ' ')"
  # Of each line of "ls -la ro m": the mode string, the owner and the name.
  trees() { (cd "$1" && ls -la ro m | awk '{ print $1, $3, $NF }'); }
  [ "$(trees "$R/n")" = "$(trees "$R/w")" ]
  v "the read-only and the masked trees are unchanged" $? "$(trees "$R/w" | tr '\n' ' ')"
  oci delete --force c1 >"$R/delete.txt" 2>&1
fi
exit "$st"
