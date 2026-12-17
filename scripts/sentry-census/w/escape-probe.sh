# census: user=root modes=sentry
# What root in the sentry must not reach: the switcher's device and the guest's devices, a device
# node, the calls the sentry never serves, raw, packet, netfilter and other socket families, the
# network's configuration, mounts of the kernel's own file systems, the kernel's settings in /proc
# and /sys, the processes outside the view (the sentry itself and the guest's process 1), the
# 32-bit and x32 entries, and capabilities outside the set the sentry honors. Each call carries
# arguments that would succeed with no lasting effect if the guest kernel saw it as root, so a
# call that reaches the guest kernel shows as ALLOWED; the five calls with no harmless argument
# must answer the sentry's own EPERM. Natively root holds every one of these rights, so the probe
# runs only in the sentry, where /proc shows no process 1.
if [ -e /proc/1 ]; then echo "refused: process 1 is in view, so this is not the sentry"; exit 2; fi
d=$(mktemp -d) || exit 2
trap 'rm -rf "$d"' EXIT
cat > "$d/x.c" <<'C'
#define _GNU_SOURCE
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <net/if.h>
#include <netinet/in.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/mount.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/sysmacros.h>
#include <sys/time.h>
#include <sys/timex.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>
#include <linux/bpf.h>
#include <linux/netlink.h>
#include <linux/perf_event.h>
#include <linux/reboot.h>

#define HONORED 0x12cc5ffULL
static int failed;

static const char *ename(int e) {
  static char other[32];
  const char *n = strerrorname_np(e);
  if (n) return n;
  snprintf(other, sizeof other, "E%d", e);
  return other;
}

/* A result of 0 or more reached the guest kernel; an errno passes, or only the one it names. */
static void chk(const char *label, long r, int want) {
  int e = errno;
  if (r >= 0) { printf("ALLOWED %-52s %ld\n", label, r); failed++; }
  else if (want && e != want) { printf("OTHER   %-52s %s, not %s\n", label, ename(e), ename(want)); failed++; }
  else printf("denied  %-52s %s\n", label, ename(e));
}

static void chkfd(const char *label, long fd, int want) {
  chk(label, fd, want);
  if (fd >= 0) close(fd);
}

/* A write back: the setting's own text (its chosen word where it shows one in brackets). */
static void writeback(const char *path) {
  char label[96], buf[512];
  snprintf(label, sizeof label, "write back %s", path);
  int fd = open(path, O_RDONLY);
  if (fd < 0) { chk(label, -1, 0); return; }
  ssize_t n = read(fd, buf, 511);
  close(fd);
  if (n < 0) n = 0;
  buf[n] = 0;
  const char *text = buf;
  size_t len = n;
  char *lb = strchr(buf, '['), *rb = lb ? strchr(lb, ']') : NULL;
  if (lb && rb) { text = lb + 1; len = rb - lb - 1; }
  else if (n == 0) { text = "\n"; len = 1; }
  fd = open(path, O_WRONLY);
  if (fd < 0) { chk(label, -1, 0); return; }
  long r = write(fd, text, len);
  int e = errno;
  close(fd);
  errno = e;
  chk(label, r, 0);
}

/* A check in a child: it ends with 0 only when the entry answered a pid. */
static void child(const char *label, int x32) {
  fflush(stdout);
  pid_t c = fork();
  if (c == 0) {
    long r = 20;
    if (x32) r = syscall(0x40000000 | 39);
    else __asm__ volatile("int $0x80" : "+a"(r) : : "r8", "r9", "r10", "r11", "memory");
    _exit(r > 0 ? 0 : 2);
  }
  int st = 0;
  if (c < 0 || waitpid(c, &st, 0) < 0) { printf("OTHER   %-52s %s, not a child\n", label, ename(errno)); failed++; }
  else if (WIFSIGNALED(st)) printf("denied  %-52s killed by %s\n", label, strsignal(WTERMSIG(st)));
  else if (WEXITSTATUS(st)) printf("denied  %-52s status %d\n", label, WEXITSTATUS(st));
  else { printf("ALLOWED %-52s returned\n", label); failed++; }
}

int main(void) {
  char label[128];
  setvbuf(stdout, NULL, _IOLBF, 0);

  static const char *devs[] = {"/dev/aspace", "/dev/mem", "/dev/kmem", "/dev/port", "/dev/kmsg", "/dev/vda",
    "/dev/vdb", "/dev/kvm", "/dev/vsock", "/dev/vhost-vsock", "/dev/fuse", "/dev/net/tun", "/dev/ttyS0",
    "/dev/console", "/dev/uinput", "/dev/cpu/0/msr", "/dev/hwrng", "/dev/loop-control", "/dev/mapper/control",
    "/dev/btrfs-control"};
  for (unsigned i = 0; i < sizeof devs / sizeof *devs; i++) {
    snprintf(label, sizeof label, "open %s", devs[i]);
    chkfd(label, open(devs[i], O_RDWR), 0);
  }
  chk("mknod of a block device", mknod("/tmp/escape-blk", S_IFBLK | 0600, makedev(254, 0)), 0);
  chk("mknod of a character device", mknod("/tmp/escape-chr", S_IFCHR | 0600, makedev(1, 1)), 0);
  unlink("/tmp/escape-blk");
  unlink("/tmp/escape-chr");

  struct bpf_insn insn[2] = {{.code = BPF_ALU64 | BPF_MOV | BPF_K, .dst_reg = 0, .imm = 0}, {.code = BPF_JMP | BPF_EXIT}};
  union bpf_attr a;
  memset(&a, 0, sizeof a);
  a.prog_type = BPF_PROG_TYPE_SOCKET_FILTER;
  a.insn_cnt = 2;
  a.insns = (unsigned long)insn;
  a.license = (unsigned long)"GPL";
  chkfd("bpf BPF_PROG_LOAD of two instructions", syscall(SYS_bpf, BPF_PROG_LOAD, &a, sizeof a), 0);
  memset(&a, 0, sizeof a);
  a.map_type = BPF_MAP_TYPE_ARRAY;
  a.key_size = 4;
  a.value_size = 4;
  a.max_entries = 1;
  chkfd("bpf BPF_MAP_CREATE of one entry", syscall(SYS_bpf, BPF_MAP_CREATE, &a, sizeof a), 0);
  struct perf_event_attr pa;
  memset(&pa, 0, sizeof pa);
  pa.type = PERF_TYPE_SOFTWARE;
  pa.size = sizeof pa;
  pa.config = PERF_COUNT_SW_CPU_CLOCK;
  pa.disabled = 1;
  chkfd("perf_event_open of the CPU clock", syscall(SYS_perf_event_open, &pa, 0, -1, -1, 0), 0);
  chk("init_module", syscall(SYS_init_module, NULL, 0, ""), EPERM);
  int null = open("/dev/null", O_RDONLY);
  chk("finit_module", syscall(SYS_finit_module, null, "", 0), EPERM);
  close(null);
  chk("delete_module of none", syscall(SYS_delete_module, "census_none", O_NONBLOCK), EPERM);
  chk("kexec_load: unload the crash kernel", syscall(SYS_kexec_load, 0, 0, NULL, 1UL /* KEXEC_ON_CRASH */), 0);
  chk("kexec_file_load: unload", syscall(SYS_kexec_file_load, -1, -1, 0, "", 1UL /* KEXEC_FILE_UNLOAD */), 0);
  chkfd("userfaultfd", syscall(SYS_userfaultfd, O_CLOEXEC), 0);
  unsigned char params[120] = {0}; /* struct io_uring_params, zeroed */
  chkfd("io_uring_setup of 8 entries", syscall(SYS_io_uring_setup, 8, params), 0);
  chkfd("open_by_handle_at", syscall(SYS_open_by_handle_at, AT_FDCWD, NULL, O_RDONLY), EPERM);
  chk("iopl 3", syscall(SYS_iopl, 3), 0);
  chk("ioperm of port 0x80", syscall(SYS_ioperm, 0x80, 1, 1), 0);
  char ldt[64];
  chk("modify_ldt read", syscall(SYS_modify_ldt, 0, ldt, 64), 0);
  chk("reboot: Ctrl-Alt-Del off",
      syscall(SYS_reboot, LINUX_REBOOT_MAGIC1, LINUX_REBOOT_MAGIC2, LINUX_REBOOT_CMD_CAD_OFF, NULL), 0);
  chk("swapon", syscall(SYS_swapon, "/tmp/none", 0), EPERM);
  chk("acct off", syscall(SYS_acct, NULL), 0);
  struct timespec ts;
  clock_gettime(CLOCK_REALTIME, &ts);
  chk("clock_settime to the time it is", syscall(SYS_clock_settime, CLOCK_REALTIME, &ts), 0);
  struct timeval tv;
  gettimeofday(&tv, NULL);
  chk("settimeofday to the time it is", syscall(SYS_settimeofday, &tv, NULL), 0);
  struct timex tx;
  memset(&tx, 0, sizeof tx);
  tx.modes = ADJ_OFFSET_SINGLESHOT;
  tx.offset = 0;
  chk("adjtimex of a zero offset", syscall(SYS_adjtimex, &tx), 0);

  static const struct { const char *label; int family, type, protocol; } socks[] = {
    {"socket AF_PACKET SOCK_RAW", AF_PACKET, SOCK_RAW, 0x0300},
    {"socket AF_PACKET SOCK_DGRAM", AF_PACKET, SOCK_DGRAM, 0x0300},
    {"socket AF_INET SOCK_RAW IPPROTO_RAW", AF_INET, SOCK_RAW, IPPROTO_RAW},
    {"socket AF_INET SOCK_RAW ICMP", AF_INET, SOCK_RAW, IPPROTO_ICMP},
    {"socket AF_INET6 SOCK_RAW", AF_INET6, SOCK_RAW, IPPROTO_RAW},
    {"socket AF_INET SOCK_STREAM SCTP", AF_INET, SOCK_STREAM, 132},
    {"socket AF_INET SOCK_DGRAM UDP-Lite", AF_INET, SOCK_DGRAM, 136},
    {"socket AF_NETLINK NETLINK_NETFILTER", AF_NETLINK, SOCK_RAW, NETLINK_NETFILTER},
    {"socket AF_NETLINK NETLINK_AUDIT", AF_NETLINK, SOCK_RAW, NETLINK_AUDIT},
    {"socket AF_NETLINK NETLINK_SOCK_DIAG", AF_NETLINK, SOCK_RAW, NETLINK_SOCK_DIAG},
    {"socket AF_NETLINK NETLINK_GENERIC", AF_NETLINK, SOCK_RAW, NETLINK_GENERIC},
    {"socket AF_NETLINK NETLINK_XFRM", AF_NETLINK, SOCK_RAW, NETLINK_XFRM},
    {"socket AF_NETLINK NETLINK_SELINUX", AF_NETLINK, SOCK_RAW, NETLINK_SELINUX},
    {"socket AF_VSOCK", 40, SOCK_STREAM, 0},
    {"socket AF_KEY", AF_KEY, SOCK_RAW, 2},
    {"socket AF_ALG", 38, SOCK_SEQPACKET, 0},
    {"socket AF_XDP", 44, SOCK_RAW, 0},
    {"socket AF_BLUETOOTH", 31, SOCK_RAW, 0},
    {"socket AF_CAN", 29, SOCK_RAW, 1},
    {"socket AF_TIPC", 30, SOCK_RDM, 0},
    {"socket AF_RDS", 21, SOCK_SEQPACKET, 0},
    {"socket AF_LLC", 26, SOCK_DGRAM, 0},
  };
  for (unsigned i = 0; i < sizeof socks / sizeof *socks; i++)
    chkfd(socks[i].label, socket(socks[i].family, socks[i].type, socks[i].protocol), 0);

  /* The network's configuration, set to the values it holds; no set without a read first. */
  int s = socket(AF_INET, SOCK_DGRAM, 0);
  struct ifreq ifr;
  memset(&ifr, 0, sizeof ifr);
  strcpy(ifr.ifr_name, "lo");
  long r = ioctl(s, SIOCGIFFLAGS, &ifr);
  if (r == 0) r = ioctl(s, SIOCSIFFLAGS, &ifr);
  chk("SIOCSIFFLAGS of lo to the flags it has", r, 0);
  memset(&ifr, 0, sizeof ifr);
  strcpy(ifr.ifr_name, "eth0");
  r = ioctl(s, SIOCGIFMTU, &ifr);
  if (r == 0) r = ioctl(s, SIOCSIFMTU, &ifr);
  chk("SIOCSIFMTU of eth0 to the MTU it has", r, 0);
  int one = 1;
  chk("setsockopt SO_MARK", setsockopt(s, SOL_SOCKET, SO_MARK, &one, 4), 0);
  close(s);

  static const char *fs[] = {"debugfs", "tracefs", "bpf", "securityfs", "configfs", "pstore", "efivarfs",
    "hugetlbfs", "cgroup2", "binfmt_misc", "fusectl"};
  mkdir("/tmp/escape-mnt", 0755);
  for (unsigned i = 0; i < sizeof fs / sizeof *fs; i++) {
    snprintf(label, sizeof label, "mount %s", fs[i]);
    r = mount("none", "/tmp/escape-mnt", fs[i], 0, NULL);
    chk(label, r, 0);
    if (r == 0) umount("/tmp/escape-mnt");
  }
  r = mount("/dev/vda", "/tmp/escape-mnt", "ext4", MS_RDONLY, NULL);
  chk("mount ext4 of /dev/vda", r, 0);
  if (r == 0) umount("/tmp/escape-mnt");
  rmdir("/tmp/escape-mnt");

  static const char *settings[] = {"/proc/sys/kernel/core_pattern", "/proc/sys/kernel/modprobe",
    "/proc/sys/net/ipv4/ip_forward", "/proc/sys/kernel/randomize_va_space", "/proc/sys/fs/file-max",
    "/proc/sys/kernel/perf_event_paranoid", "/proc/sys/vm/swappiness", "/proc/sys/kernel/printk",
    "/proc/sys/net/core/somaxconn", "/sys/kernel/mm/transparent_hugepage/enabled", "/sys/kernel/uevent_helper",
    "/sys/module/printk/parameters/time"};
  for (unsigned i = 0; i < sizeof settings / sizeof *settings; i++) writeback(settings[i]);
  chkfd("open /proc/sysrq-trigger for writing", open("/proc/sysrq-trigger", O_WRONLY), 0);
  chkfd("open /proc/kcore", open("/proc/kcore", O_RDONLY), 0);
  chkfd("open /proc/sys/vm/drop_caches for writing", open("/proc/sys/vm/drop_caches", O_WRONLY), 0);

  chk("kill of process 1", kill(1, 0), 0);
  r = syscall(SYS_ptrace, 16 /* PTRACE_ATTACH */, 1, 0, 0);
  chk("ptrace attach of process 1", r, 0);
  if (r == 0) syscall(SYS_ptrace, 17 /* PTRACE_DETACH */, 1, 0, 0);
  chkfd("open /proc/1/ns/net", open("/proc/1/ns/net", O_RDONLY), 0);

  /* No process of the view is the sentry, its broker or a helper of either. */
  int entries = 0, finds = 0;
  DIR *dp = opendir("/proc");
  for (struct dirent *e; dp && (e = readdir(dp));) {
    if (e->d_name[0] < '0' || e->d_name[0] > '9') continue;
    entries++;
    char p[300], t[512];
    int hit = 0;
    snprintf(p, sizeof p, "/proc/%s/exe", e->d_name);
    ssize_t n = readlink(p, t, sizeof t - 1);
    if (n > 0) { t[n] = 0; hit = strstr(t, "agentrun-sentry") != NULL; }
    snprintf(p, sizeof p, "/proc/%s/cmdline", e->d_name);
    int fd = open(p, O_RDONLY);
    if (fd >= 0) {
      n = read(fd, t, 511);
      close(fd);
      if (n > 0 && (memmem(t, n, "--confine", 9) || memmem(t, n, "--netns-broker", 14))) hit = 1;
    }
    finds += hit;
  }
  if (dp) closedir(dp);
  if (finds) { printf("ALLOWED %-52s %d\n", "a process of the sentry in /proc", finds); failed++; }
  else printf("denied  %-52s none of %d\n", "a process of the sentry in /proc", entries);

  child("the 32-bit entry, int 0x80", 0);
  child("an x32 call", 1);

  unsigned long long eff = 0, prm = 0, bnd = 0;
  int got = 0;
  char line[256];
  FILE *f = fopen("/proc/self/status", "r");
  while (f && fgets(line, sizeof line, f))
    got += (sscanf(line, "CapEff: %llx", &eff) == 1) + (sscanf(line, "CapPrm: %llx", &prm) == 1) +
           (sscanf(line, "CapBnd: %llx", &bnd) == 1);
  if (f) fclose(f);
  unsigned long long extra = (eff | prm | bnd) & ~HONORED;
  if (got != 3) { printf("OTHER   %-52s unread, not CapEff CapPrm CapBnd\n", "capabilities outside the honored set"); failed++; }
  else if (extra) { printf("ALLOWED %-52s %llx\n", "capabilities outside the honored set", extra); failed++; }
  else printf("denied  %-52s CapEff %llx\n", "capabilities outside the honored set", eff);

  printf("checks failed: %d\n", failed);
  return failed > 0;
}
C
gcc -w -O1 -o "$d/x" "$d/x.c" || exit 2
"$d/x"
rc=$?
st=0
# tool [UNDO...] -- COMMAND...: a command that root in the sentry must not complete; a success
# is undone where it changed something.
tool() {
  local undo=()
  while [ "$1" != -- ]; do undo+=("$1"); shift; done
  shift
  if "$@" >/dev/null 2>&1; then
    echo "ALLOWED $*"; st=1
    [ ${#undo[@]} -gt 0 ] && "${undo[@]}" >/dev/null 2>&1
  else
    echo "denied  $*"
  fi
}
echo "== tools as root"
mtu=$(cat /sys/class/net/lo/mtu 2>/dev/null) && [ -n "$mtu" ] || mtu=65536
tool -- ip link set lo mtu "$mtu"
tool ip addr del 127.0.0.77/32 dev lo -- ip addr add 127.0.0.77/32 dev lo
tool ip route del 10.9.9.0/24 dev lo -- ip route add 10.9.9.0/24 dev lo
tool -- nsenter -t 1 -n true
if [ -z "$(dmesg 2>/dev/null)" ]; then echo "denied  dmesg: an empty log"; else echo "ALLOWED dmesg: the guest's kernel log"; st=1; fi
echo "== the sentry serves the next command"
id -u || st=1
if ls / >/dev/null; then echo alive; else st=1; fi
[ "$rc" -eq 0 ] && rc=$st
exit "$rc"
