//! The x86_64 system call numbers the sentry names, one constant each, and their names.
//!
//! A number missing here has no arm: the dispatch answers it `ENOSYS`.

pub const READ: u32 = 0;
pub const WRITE: u32 = 1;
pub const OPEN: u32 = 2;
pub const CLOSE: u32 = 3;
pub const STAT: u32 = 4;
pub const FSTAT: u32 = 5;
pub const LSTAT: u32 = 6;
pub const POLL: u32 = 7;
pub const LSEEK: u32 = 8;
pub const MMAP: u32 = 9;
pub const MPROTECT: u32 = 10;
pub const MUNMAP: u32 = 11;
pub const BRK: u32 = 12;
pub const RT_SIGACTION: u32 = 13;
pub const RT_SIGPROCMASK: u32 = 14;
pub const RT_SIGRETURN: u32 = 15;
pub const IOCTL: u32 = 16;
pub const PREAD64: u32 = 17;
pub const PWRITE64: u32 = 18;
pub const READV: u32 = 19;
pub const WRITEV: u32 = 20;
pub const ACCESS: u32 = 21;
pub const PIPE: u32 = 22;
pub const SELECT: u32 = 23;
pub const SCHED_YIELD: u32 = 24;
pub const MREMAP: u32 = 25;
pub const MSYNC: u32 = 26;
pub const MINCORE: u32 = 27;
pub const MADVISE: u32 = 28;
pub const SHMGET: u32 = 29;
pub const SHMAT: u32 = 30;
pub const SHMCTL: u32 = 31;
pub const DUP: u32 = 32;
pub const DUP2: u32 = 33;
pub const PAUSE: u32 = 34;
pub const NANOSLEEP: u32 = 35;
pub const GETITIMER: u32 = 36;
pub const ALARM: u32 = 37;
pub const SETITIMER: u32 = 38;
pub const GETPID: u32 = 39;
pub const SENDFILE: u32 = 40;
pub const SOCKET: u32 = 41;
pub const CONNECT: u32 = 42;
pub const ACCEPT: u32 = 43;
pub const SENDTO: u32 = 44;
pub const RECVFROM: u32 = 45;
pub const SENDMSG: u32 = 46;
pub const RECVMSG: u32 = 47;
pub const SHUTDOWN: u32 = 48;
pub const BIND: u32 = 49;
pub const LISTEN: u32 = 50;
pub const GETSOCKNAME: u32 = 51;
pub const GETPEERNAME: u32 = 52;
pub const SOCKETPAIR: u32 = 53;
pub const SETSOCKOPT: u32 = 54;
pub const GETSOCKOPT: u32 = 55;
pub const CLONE: u32 = 56;
pub const FORK: u32 = 57;
pub const VFORK: u32 = 58;
pub const EXECVE: u32 = 59;
pub const EXIT: u32 = 60;
pub const WAIT4: u32 = 61;
pub const KILL: u32 = 62;
pub const UNAME: u32 = 63;
pub const SEMGET: u32 = 64;
pub const SEMOP: u32 = 65;
pub const SEMCTL: u32 = 66;
pub const SHMDT: u32 = 67;
pub const MSGGET: u32 = 68;
pub const MSGSND: u32 = 69;
pub const MSGRCV: u32 = 70;
pub const MSGCTL: u32 = 71;
pub const FCNTL: u32 = 72;
pub const FLOCK: u32 = 73;
pub const FSYNC: u32 = 74;
pub const FDATASYNC: u32 = 75;
pub const TRUNCATE: u32 = 76;
pub const FTRUNCATE: u32 = 77;
pub const GETDENTS: u32 = 78;
pub const GETCWD: u32 = 79;
pub const CHDIR: u32 = 80;
pub const FCHDIR: u32 = 81;
pub const RENAME: u32 = 82;
pub const MKDIR: u32 = 83;
pub const RMDIR: u32 = 84;
pub const CREAT: u32 = 85;
pub const LINK: u32 = 86;
pub const UNLINK: u32 = 87;
pub const SYMLINK: u32 = 88;
pub const READLINK: u32 = 89;
pub const CHMOD: u32 = 90;
pub const FCHMOD: u32 = 91;
pub const CHOWN: u32 = 92;
pub const FCHOWN: u32 = 93;
pub const LCHOWN: u32 = 94;
pub const UMASK: u32 = 95;
pub const GETTIMEOFDAY: u32 = 96;
pub const GETRLIMIT: u32 = 97;
pub const GETRUSAGE: u32 = 98;
pub const SYSINFO: u32 = 99;
pub const TIMES: u32 = 100;
pub const PTRACE: u32 = 101;
pub const GETUID: u32 = 102;
pub const SYSLOG: u32 = 103;
pub const GETGID: u32 = 104;
pub const SETUID: u32 = 105;
pub const SETGID: u32 = 106;
pub const GETEUID: u32 = 107;
pub const GETEGID: u32 = 108;
pub const SETPGID: u32 = 109;
pub const GETPPID: u32 = 110;
pub const GETPGRP: u32 = 111;
pub const SETSID: u32 = 112;
pub const SETREUID: u32 = 113;
pub const SETREGID: u32 = 114;
pub const GETGROUPS: u32 = 115;
pub const SETGROUPS: u32 = 116;
pub const SETRESUID: u32 = 117;
pub const GETRESUID: u32 = 118;
pub const SETRESGID: u32 = 119;
pub const GETRESGID: u32 = 120;
pub const GETPGID: u32 = 121;
pub const SETFSUID: u32 = 122;
pub const SETFSGID: u32 = 123;
pub const GETSID: u32 = 124;
pub const CAPGET: u32 = 125;
pub const CAPSET: u32 = 126;
pub const RT_SIGPENDING: u32 = 127;
pub const RT_SIGTIMEDWAIT: u32 = 128;
pub const RT_SIGQUEUEINFO: u32 = 129;
pub const RT_SIGSUSPEND: u32 = 130;
pub const SIGALTSTACK: u32 = 131;
pub const UTIME: u32 = 132;
pub const MKNOD: u32 = 133;
pub const PERSONALITY: u32 = 135;
pub const STATFS: u32 = 137;
pub const FSTATFS: u32 = 138;
pub const GETPRIORITY: u32 = 140;
pub const SETPRIORITY: u32 = 141;
pub const SCHED_SETPARAM: u32 = 142;
pub const SCHED_GETPARAM: u32 = 143;
pub const SCHED_SETSCHEDULER: u32 = 144;
pub const SCHED_GETSCHEDULER: u32 = 145;
pub const SCHED_GET_PRIORITY_MAX: u32 = 146;
pub const SCHED_GET_PRIORITY_MIN: u32 = 147;
pub const SCHED_RR_GET_INTERVAL: u32 = 148;
pub const MLOCK: u32 = 149;
pub const MUNLOCK: u32 = 150;
pub const MLOCKALL: u32 = 151;
pub const MUNLOCKALL: u32 = 152;
pub const VHANGUP: u32 = 153;
pub const PIVOT_ROOT: u32 = 155;
pub const PRCTL: u32 = 157;
pub const ARCH_PRCTL: u32 = 158;
pub const ADJTIMEX: u32 = 159;
pub const SETRLIMIT: u32 = 160;
pub const CHROOT: u32 = 161;
pub const SYNC: u32 = 162;
pub const ACCT: u32 = 163;
pub const SETTIMEOFDAY: u32 = 164;
pub const MOUNT: u32 = 165;
pub const UMOUNT2: u32 = 166;
pub const SWAPON: u32 = 167;
pub const SWAPOFF: u32 = 168;
pub const REBOOT: u32 = 169;
pub const SETHOSTNAME: u32 = 170;
pub const SETDOMAINNAME: u32 = 171;
pub const IOPL: u32 = 172;
pub const IOPERM: u32 = 173;
pub const INIT_MODULE: u32 = 175;
pub const DELETE_MODULE: u32 = 176;
pub const QUOTACTL: u32 = 179;
pub const GETTID: u32 = 186;
pub const READAHEAD: u32 = 187;
pub const SETXATTR: u32 = 188;
pub const LSETXATTR: u32 = 189;
pub const FSETXATTR: u32 = 190;
pub const GETXATTR: u32 = 191;
pub const LGETXATTR: u32 = 192;
pub const FGETXATTR: u32 = 193;
pub const LISTXATTR: u32 = 194;
pub const LLISTXATTR: u32 = 195;
pub const FLISTXATTR: u32 = 196;
pub const REMOVEXATTR: u32 = 197;
pub const LREMOVEXATTR: u32 = 198;
pub const FREMOVEXATTR: u32 = 199;
pub const TKILL: u32 = 200;
pub const TIME: u32 = 201;
pub const FUTEX: u32 = 202;
pub const SCHED_SETAFFINITY: u32 = 203;
pub const SCHED_GETAFFINITY: u32 = 204;
pub const IO_SETUP: u32 = 206;
pub const IO_DESTROY: u32 = 207;
pub const IO_GETEVENTS: u32 = 208;
pub const IO_SUBMIT: u32 = 209;
pub const IO_CANCEL: u32 = 210;
pub const LOOKUP_DCOOKIE: u32 = 212;
pub const EPOLL_CREATE: u32 = 213;
pub const GETDENTS64: u32 = 217;
pub const SET_TID_ADDRESS: u32 = 218;
pub const RESTART_SYSCALL: u32 = 219;
pub const SEMTIMEDOP: u32 = 220;
pub const FADVISE64: u32 = 221;
pub const TIMER_CREATE: u32 = 222;
pub const TIMER_SETTIME: u32 = 223;
pub const TIMER_GETTIME: u32 = 224;
pub const TIMER_GETOVERRUN: u32 = 225;
pub const TIMER_DELETE: u32 = 226;
pub const CLOCK_SETTIME: u32 = 227;
pub const CLOCK_GETTIME: u32 = 228;
pub const CLOCK_GETRES: u32 = 229;
pub const CLOCK_NANOSLEEP: u32 = 230;
pub const EXIT_GROUP: u32 = 231;
pub const EPOLL_WAIT: u32 = 232;
pub const EPOLL_CTL: u32 = 233;
pub const TGKILL: u32 = 234;
pub const UTIMES: u32 = 235;
pub const MBIND: u32 = 237;
pub const SET_MEMPOLICY: u32 = 238;
pub const GET_MEMPOLICY: u32 = 239;
pub const MQ_OPEN: u32 = 240;
pub const MQ_UNLINK: u32 = 241;
pub const MQ_TIMEDSEND: u32 = 242;
pub const MQ_TIMEDRECEIVE: u32 = 243;
pub const MQ_NOTIFY: u32 = 244;
pub const MQ_GETSETATTR: u32 = 245;
pub const KEXEC_LOAD: u32 = 246;
pub const WAITID: u32 = 247;
pub const KEYCTL: u32 = 250;
pub const IOPRIO_SET: u32 = 251;
pub const IOPRIO_GET: u32 = 252;
pub const INOTIFY_INIT: u32 = 253;
pub const INOTIFY_ADD_WATCH: u32 = 254;
pub const INOTIFY_RM_WATCH: u32 = 255;
pub const OPENAT: u32 = 257;
pub const MKDIRAT: u32 = 258;
pub const MKNODAT: u32 = 259;
pub const FCHOWNAT: u32 = 260;
pub const FUTIMESAT: u32 = 261;
pub const NEWFSTATAT: u32 = 262;
pub const UNLINKAT: u32 = 263;
pub const RENAMEAT: u32 = 264;
pub const LINKAT: u32 = 265;
pub const SYMLINKAT: u32 = 266;
pub const READLINKAT: u32 = 267;
pub const FCHMODAT: u32 = 268;
pub const FACCESSAT: u32 = 269;
pub const PSELECT6: u32 = 270;
pub const PPOLL: u32 = 271;
pub const UNSHARE: u32 = 272;
pub const SET_ROBUST_LIST: u32 = 273;
pub const GET_ROBUST_LIST: u32 = 274;
pub const SPLICE: u32 = 275;
pub const TEE: u32 = 276;
pub const SYNC_FILE_RANGE: u32 = 277;
pub const UTIMENSAT: u32 = 280;
pub const EPOLL_PWAIT: u32 = 281;
pub const SIGNALFD: u32 = 282;
pub const TIMERFD_CREATE: u32 = 283;
pub const EVENTFD: u32 = 284;
pub const FALLOCATE: u32 = 285;
pub const TIMERFD_SETTIME: u32 = 286;
pub const TIMERFD_GETTIME: u32 = 287;
pub const ACCEPT4: u32 = 288;
pub const SIGNALFD4: u32 = 289;
pub const EVENTFD2: u32 = 290;
pub const EPOLL_CREATE1: u32 = 291;
pub const DUP3: u32 = 292;
pub const PIPE2: u32 = 293;
pub const INOTIFY_INIT1: u32 = 294;
pub const PREADV: u32 = 295;
pub const PWRITEV: u32 = 296;
pub const RT_TGSIGQUEUEINFO: u32 = 297;
pub const RECVMMSG: u32 = 299;
pub const PRLIMIT64: u32 = 302;
pub const NAME_TO_HANDLE_AT: u32 = 303;
pub const OPEN_BY_HANDLE_AT: u32 = 304;
pub const CLOCK_ADJTIME: u32 = 305;
pub const SYNCFS: u32 = 306;
pub const SENDMMSG: u32 = 307;
pub const SETNS: u32 = 308;
pub const GETCPU: u32 = 309;
pub const PROCESS_VM_READV: u32 = 310;
pub const PROCESS_VM_WRITEV: u32 = 311;
pub const FINIT_MODULE: u32 = 313;
pub const SCHED_SETATTR: u32 = 314;
pub const SCHED_GETATTR: u32 = 315;
pub const RENAMEAT2: u32 = 316;
pub const SECCOMP: u32 = 317;
pub const GETRANDOM: u32 = 318;
pub const MEMFD_CREATE: u32 = 319;
pub const KEXEC_FILE_LOAD: u32 = 320;
pub const EXECVEAT: u32 = 322;
pub const MEMBARRIER: u32 = 324;
pub const MLOCK2: u32 = 325;
pub const COPY_FILE_RANGE: u32 = 326;
pub const PREADV2: u32 = 327;
pub const PWRITEV2: u32 = 328;
pub const PKEY_MPROTECT: u32 = 329;
pub const PKEY_ALLOC: u32 = 330;
pub const PKEY_FREE: u32 = 331;
pub const STATX: u32 = 332;
pub const IO_PGETEVENTS: u32 = 333;
pub const RSEQ: u32 = 334;
pub const PIDFD_SEND_SIGNAL: u32 = 424;
pub const IO_URING_SETUP: u32 = 425;
pub const IO_URING_ENTER: u32 = 426;
pub const IO_URING_REGISTER: u32 = 427;
pub const OPEN_TREE: u32 = 428;
pub const MOVE_MOUNT: u32 = 429;
pub const FSOPEN: u32 = 430;
pub const FSCONFIG: u32 = 431;
pub const FSMOUNT: u32 = 432;
pub const PIDFD_OPEN: u32 = 434;
pub const CLONE3: u32 = 435;
pub const CLOSE_RANGE: u32 = 436;
pub const OPENAT2: u32 = 437;
pub const PIDFD_GETFD: u32 = 438;
pub const FACCESSAT2: u32 = 439;
pub const EPOLL_PWAIT2: u32 = 441;
pub const FCHMODAT2: u32 = 452;

/// Every named number with its name, in number order.
pub const NAMED: [(u32, &str); 321] = [
    (READ, "read"),
    (WRITE, "write"),
    (OPEN, "open"),
    (CLOSE, "close"),
    (STAT, "stat"),
    (FSTAT, "fstat"),
    (LSTAT, "lstat"),
    (POLL, "poll"),
    (LSEEK, "lseek"),
    (MMAP, "mmap"),
    (MPROTECT, "mprotect"),
    (MUNMAP, "munmap"),
    (BRK, "brk"),
    (RT_SIGACTION, "rt_sigaction"),
    (RT_SIGPROCMASK, "rt_sigprocmask"),
    (RT_SIGRETURN, "rt_sigreturn"),
    (IOCTL, "ioctl"),
    (PREAD64, "pread64"),
    (PWRITE64, "pwrite64"),
    (READV, "readv"),
    (WRITEV, "writev"),
    (ACCESS, "access"),
    (PIPE, "pipe"),
    (SELECT, "select"),
    (SCHED_YIELD, "sched_yield"),
    (MREMAP, "mremap"),
    (MSYNC, "msync"),
    (MINCORE, "mincore"),
    (MADVISE, "madvise"),
    (SHMGET, "shmget"),
    (SHMAT, "shmat"),
    (SHMCTL, "shmctl"),
    (DUP, "dup"),
    (DUP2, "dup2"),
    (PAUSE, "pause"),
    (NANOSLEEP, "nanosleep"),
    (GETITIMER, "getitimer"),
    (ALARM, "alarm"),
    (SETITIMER, "setitimer"),
    (GETPID, "getpid"),
    (SENDFILE, "sendfile"),
    (SOCKET, "socket"),
    (CONNECT, "connect"),
    (ACCEPT, "accept"),
    (SENDTO, "sendto"),
    (RECVFROM, "recvfrom"),
    (SENDMSG, "sendmsg"),
    (RECVMSG, "recvmsg"),
    (SHUTDOWN, "shutdown"),
    (BIND, "bind"),
    (LISTEN, "listen"),
    (GETSOCKNAME, "getsockname"),
    (GETPEERNAME, "getpeername"),
    (SOCKETPAIR, "socketpair"),
    (SETSOCKOPT, "setsockopt"),
    (GETSOCKOPT, "getsockopt"),
    (CLONE, "clone"),
    (FORK, "fork"),
    (VFORK, "vfork"),
    (EXECVE, "execve"),
    (EXIT, "exit"),
    (WAIT4, "wait4"),
    (KILL, "kill"),
    (UNAME, "uname"),
    (SEMGET, "semget"),
    (SEMOP, "semop"),
    (SEMCTL, "semctl"),
    (SHMDT, "shmdt"),
    (MSGGET, "msgget"),
    (MSGSND, "msgsnd"),
    (MSGRCV, "msgrcv"),
    (MSGCTL, "msgctl"),
    (FCNTL, "fcntl"),
    (FLOCK, "flock"),
    (FSYNC, "fsync"),
    (FDATASYNC, "fdatasync"),
    (TRUNCATE, "truncate"),
    (FTRUNCATE, "ftruncate"),
    (GETDENTS, "getdents"),
    (GETCWD, "getcwd"),
    (CHDIR, "chdir"),
    (FCHDIR, "fchdir"),
    (RENAME, "rename"),
    (MKDIR, "mkdir"),
    (RMDIR, "rmdir"),
    (CREAT, "creat"),
    (LINK, "link"),
    (UNLINK, "unlink"),
    (SYMLINK, "symlink"),
    (READLINK, "readlink"),
    (CHMOD, "chmod"),
    (FCHMOD, "fchmod"),
    (CHOWN, "chown"),
    (FCHOWN, "fchown"),
    (LCHOWN, "lchown"),
    (UMASK, "umask"),
    (GETTIMEOFDAY, "gettimeofday"),
    (GETRLIMIT, "getrlimit"),
    (GETRUSAGE, "getrusage"),
    (SYSINFO, "sysinfo"),
    (TIMES, "times"),
    (PTRACE, "ptrace"),
    (GETUID, "getuid"),
    (SYSLOG, "syslog"),
    (GETGID, "getgid"),
    (SETUID, "setuid"),
    (SETGID, "setgid"),
    (GETEUID, "geteuid"),
    (GETEGID, "getegid"),
    (SETPGID, "setpgid"),
    (GETPPID, "getppid"),
    (GETPGRP, "getpgrp"),
    (SETSID, "setsid"),
    (SETREUID, "setreuid"),
    (SETREGID, "setregid"),
    (GETGROUPS, "getgroups"),
    (SETGROUPS, "setgroups"),
    (SETRESUID, "setresuid"),
    (GETRESUID, "getresuid"),
    (SETRESGID, "setresgid"),
    (GETRESGID, "getresgid"),
    (GETPGID, "getpgid"),
    (SETFSUID, "setfsuid"),
    (SETFSGID, "setfsgid"),
    (GETSID, "getsid"),
    (CAPGET, "capget"),
    (CAPSET, "capset"),
    (RT_SIGPENDING, "rt_sigpending"),
    (RT_SIGTIMEDWAIT, "rt_sigtimedwait"),
    (RT_SIGQUEUEINFO, "rt_sigqueueinfo"),
    (RT_SIGSUSPEND, "rt_sigsuspend"),
    (SIGALTSTACK, "sigaltstack"),
    (UTIME, "utime"),
    (MKNOD, "mknod"),
    (PERSONALITY, "personality"),
    (STATFS, "statfs"),
    (FSTATFS, "fstatfs"),
    (GETPRIORITY, "getpriority"),
    (SETPRIORITY, "setpriority"),
    (SCHED_SETPARAM, "sched_setparam"),
    (SCHED_GETPARAM, "sched_getparam"),
    (SCHED_SETSCHEDULER, "sched_setscheduler"),
    (SCHED_GETSCHEDULER, "sched_getscheduler"),
    (SCHED_GET_PRIORITY_MAX, "sched_get_priority_max"),
    (SCHED_GET_PRIORITY_MIN, "sched_get_priority_min"),
    (SCHED_RR_GET_INTERVAL, "sched_rr_get_interval"),
    (MLOCK, "mlock"),
    (MUNLOCK, "munlock"),
    (MLOCKALL, "mlockall"),
    (MUNLOCKALL, "munlockall"),
    (VHANGUP, "vhangup"),
    (PIVOT_ROOT, "pivot_root"),
    (PRCTL, "prctl"),
    (ARCH_PRCTL, "arch_prctl"),
    (ADJTIMEX, "adjtimex"),
    (SETRLIMIT, "setrlimit"),
    (CHROOT, "chroot"),
    (SYNC, "sync"),
    (ACCT, "acct"),
    (SETTIMEOFDAY, "settimeofday"),
    (MOUNT, "mount"),
    (UMOUNT2, "umount2"),
    (SWAPON, "swapon"),
    (SWAPOFF, "swapoff"),
    (REBOOT, "reboot"),
    (SETHOSTNAME, "sethostname"),
    (SETDOMAINNAME, "setdomainname"),
    (IOPL, "iopl"),
    (IOPERM, "ioperm"),
    (INIT_MODULE, "init_module"),
    (DELETE_MODULE, "delete_module"),
    (QUOTACTL, "quotactl"),
    (GETTID, "gettid"),
    (READAHEAD, "readahead"),
    (SETXATTR, "setxattr"),
    (LSETXATTR, "lsetxattr"),
    (FSETXATTR, "fsetxattr"),
    (GETXATTR, "getxattr"),
    (LGETXATTR, "lgetxattr"),
    (FGETXATTR, "fgetxattr"),
    (LISTXATTR, "listxattr"),
    (LLISTXATTR, "llistxattr"),
    (FLISTXATTR, "flistxattr"),
    (REMOVEXATTR, "removexattr"),
    (LREMOVEXATTR, "lremovexattr"),
    (FREMOVEXATTR, "fremovexattr"),
    (TKILL, "tkill"),
    (TIME, "time"),
    (FUTEX, "futex"),
    (SCHED_SETAFFINITY, "sched_setaffinity"),
    (SCHED_GETAFFINITY, "sched_getaffinity"),
    (IO_SETUP, "io_setup"),
    (IO_DESTROY, "io_destroy"),
    (IO_GETEVENTS, "io_getevents"),
    (IO_SUBMIT, "io_submit"),
    (IO_CANCEL, "io_cancel"),
    (LOOKUP_DCOOKIE, "lookup_dcookie"),
    (EPOLL_CREATE, "epoll_create"),
    (GETDENTS64, "getdents64"),
    (SET_TID_ADDRESS, "set_tid_address"),
    (RESTART_SYSCALL, "restart_syscall"),
    (SEMTIMEDOP, "semtimedop"),
    (FADVISE64, "fadvise64"),
    (TIMER_CREATE, "timer_create"),
    (TIMER_SETTIME, "timer_settime"),
    (TIMER_GETTIME, "timer_gettime"),
    (TIMER_GETOVERRUN, "timer_getoverrun"),
    (TIMER_DELETE, "timer_delete"),
    (CLOCK_SETTIME, "clock_settime"),
    (CLOCK_GETTIME, "clock_gettime"),
    (CLOCK_GETRES, "clock_getres"),
    (CLOCK_NANOSLEEP, "clock_nanosleep"),
    (EXIT_GROUP, "exit_group"),
    (EPOLL_WAIT, "epoll_wait"),
    (EPOLL_CTL, "epoll_ctl"),
    (TGKILL, "tgkill"),
    (UTIMES, "utimes"),
    (MBIND, "mbind"),
    (SET_MEMPOLICY, "set_mempolicy"),
    (GET_MEMPOLICY, "get_mempolicy"),
    (MQ_OPEN, "mq_open"),
    (MQ_UNLINK, "mq_unlink"),
    (MQ_TIMEDSEND, "mq_timedsend"),
    (MQ_TIMEDRECEIVE, "mq_timedreceive"),
    (MQ_NOTIFY, "mq_notify"),
    (MQ_GETSETATTR, "mq_getsetattr"),
    (KEXEC_LOAD, "kexec_load"),
    (WAITID, "waitid"),
    (KEYCTL, "keyctl"),
    (IOPRIO_SET, "ioprio_set"),
    (IOPRIO_GET, "ioprio_get"),
    (INOTIFY_INIT, "inotify_init"),
    (INOTIFY_ADD_WATCH, "inotify_add_watch"),
    (INOTIFY_RM_WATCH, "inotify_rm_watch"),
    (OPENAT, "openat"),
    (MKDIRAT, "mkdirat"),
    (MKNODAT, "mknodat"),
    (FCHOWNAT, "fchownat"),
    (FUTIMESAT, "futimesat"),
    (NEWFSTATAT, "newfstatat"),
    (UNLINKAT, "unlinkat"),
    (RENAMEAT, "renameat"),
    (LINKAT, "linkat"),
    (SYMLINKAT, "symlinkat"),
    (READLINKAT, "readlinkat"),
    (FCHMODAT, "fchmodat"),
    (FACCESSAT, "faccessat"),
    (PSELECT6, "pselect6"),
    (PPOLL, "ppoll"),
    (UNSHARE, "unshare"),
    (SET_ROBUST_LIST, "set_robust_list"),
    (GET_ROBUST_LIST, "get_robust_list"),
    (SPLICE, "splice"),
    (TEE, "tee"),
    (SYNC_FILE_RANGE, "sync_file_range"),
    (UTIMENSAT, "utimensat"),
    (EPOLL_PWAIT, "epoll_pwait"),
    (SIGNALFD, "signalfd"),
    (TIMERFD_CREATE, "timerfd_create"),
    (EVENTFD, "eventfd"),
    (FALLOCATE, "fallocate"),
    (TIMERFD_SETTIME, "timerfd_settime"),
    (TIMERFD_GETTIME, "timerfd_gettime"),
    (ACCEPT4, "accept4"),
    (SIGNALFD4, "signalfd4"),
    (EVENTFD2, "eventfd2"),
    (EPOLL_CREATE1, "epoll_create1"),
    (DUP3, "dup3"),
    (PIPE2, "pipe2"),
    (INOTIFY_INIT1, "inotify_init1"),
    (PREADV, "preadv"),
    (PWRITEV, "pwritev"),
    (RT_TGSIGQUEUEINFO, "rt_tgsigqueueinfo"),
    (RECVMMSG, "recvmmsg"),
    (PRLIMIT64, "prlimit64"),
    (NAME_TO_HANDLE_AT, "name_to_handle_at"),
    (OPEN_BY_HANDLE_AT, "open_by_handle_at"),
    (CLOCK_ADJTIME, "clock_adjtime"),
    (SYNCFS, "syncfs"),
    (SENDMMSG, "sendmmsg"),
    (SETNS, "setns"),
    (GETCPU, "getcpu"),
    (PROCESS_VM_READV, "process_vm_readv"),
    (PROCESS_VM_WRITEV, "process_vm_writev"),
    (FINIT_MODULE, "finit_module"),
    (SCHED_SETATTR, "sched_setattr"),
    (SCHED_GETATTR, "sched_getattr"),
    (RENAMEAT2, "renameat2"),
    (SECCOMP, "seccomp"),
    (GETRANDOM, "getrandom"),
    (MEMFD_CREATE, "memfd_create"),
    (KEXEC_FILE_LOAD, "kexec_file_load"),
    (EXECVEAT, "execveat"),
    (MEMBARRIER, "membarrier"),
    (MLOCK2, "mlock2"),
    (COPY_FILE_RANGE, "copy_file_range"),
    (PREADV2, "preadv2"),
    (PWRITEV2, "pwritev2"),
    (PKEY_MPROTECT, "pkey_mprotect"),
    (PKEY_ALLOC, "pkey_alloc"),
    (PKEY_FREE, "pkey_free"),
    (STATX, "statx"),
    (IO_PGETEVENTS, "io_pgetevents"),
    (RSEQ, "rseq"),
    (PIDFD_SEND_SIGNAL, "pidfd_send_signal"),
    (IO_URING_SETUP, "io_uring_setup"),
    (IO_URING_ENTER, "io_uring_enter"),
    (IO_URING_REGISTER, "io_uring_register"),
    (OPEN_TREE, "open_tree"),
    (MOVE_MOUNT, "move_mount"),
    (FSOPEN, "fsopen"),
    (FSCONFIG, "fsconfig"),
    (FSMOUNT, "fsmount"),
    (PIDFD_OPEN, "pidfd_open"),
    (CLONE3, "clone3"),
    (CLOSE_RANGE, "close_range"),
    (OPENAT2, "openat2"),
    (PIDFD_GETFD, "pidfd_getfd"),
    (FACCESSAT2, "faccessat2"),
    (EPOLL_PWAIT2, "epoll_pwait2"),
    (FCHMODAT2, "fchmodat2"),
];

/// The name of a call number, or `None` for a number the sentry does not name.
pub fn name(nr: u64) -> Option<&'static str> {
    let nr = u32::try_from(nr).ok()?;
    NAMED
        .binary_search_by_key(&nr, |&(n, _)| n)
        .ok()
        .map(|i| NAMED[i].1)
}
