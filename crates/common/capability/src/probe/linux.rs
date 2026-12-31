//! The Linux probes: system calls, ioctls, devices, `/proc` and `/sys`, and the node's binaries.

use std::fs::{File, OpenOptions};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;

use rustix::fs::{CWD, Mode, OFlags, ResolveFlags};
use rustix::io::Errno;
use rustix::mount::FsOpenFlags;
use rustix::process::{PidfdFlags, PidfdGetfdFlags};

use super::HostProber;
use super::command::run_bounded;
use super::judge::{self, KvmModules};
use crate::capability::HostCapability as C;
use crate::decision::ProbeOutcome;

/// `KVM_CHECK_EXTENSION`: `_IO(0xAE, 0x03)`.
const KVM_CHECK_EXTENSION: u32 = 0xAE03;
const KVM_CAP_IRQCHIP: u32 = 0;
const KVM_CAP_TSC_CONTROL: u32 = 60;
const KVM_CAP_MAX_VCPU_ID: u32 = 128;

/// `landlock_create_ruleset`'s flag that asks for the ABI version.
const LANDLOCK_CREATE_RULESET_VERSION: libc::c_uint = 1;

/// `cachestat`: one number on every architecture.
const SYS_CACHESTAT: libc::c_long = 451;

/// No flags for a system call that takes them.
const NO_FLAGS: libc::c_uint = 0;

/// A descriptor number no process holds.
const NO_FD: libc::c_int = -1;

/// `USERFAULTFD_IOC_NEW`: `_IO(0xAA, 0x00)`.
const USERFAULTFD_IOC_NEW: u32 = 0xAA00;
/// `UFFDIO_API`: `_IOWR(0xAA, 0x3F, struct uffdio_api)`, 24 bytes.
const UFFDIO_API: u32 = 0xC018_AA3F;
const UFFD_API: u64 = 0xAA;
/// `_UFFDIO_REGISTER`: the bit of `ioctls` that registers ranges for missing faults.
const UFFDIO_REGISTER_BIT: u64 = 1 << 0x00;

/// `PAGEMAP_SCAN`: `_IOWR('f', 16, struct pm_scan_arg)`, 96 bytes.
const PAGEMAP_SCAN: u32 = 0xC060_6610;

/// `UBLK_U_CMD_GET_FEATURES`: `_IOR('u', 0x13, struct ublksrv_ctrl_cmd)`, 32 bytes.
const UBLK_U_CMD_GET_FEATURES: u32 = 0x8020_7513;

/// The probe of one capability: its kernel precondition, or its whole answer.
pub(super) fn probe(prober: &HostProber, capability: C) -> ProbeOutcome {
    let context = &prober.context;
    match capability {
        C::Kvm => judge::judge_kvm(open_rw(Path::new("/dev/kvm")), &kvm_modules()),
        C::VhostVsock => opens(Path::new("/dev/vhost-vsock")),
        C::VmmAccounts => vmm_accounts(prober),
        C::Firecracker => firecracker(prober),
        C::CloudHypervisor => {
            match run_bounded(
                &context.cloud_hypervisor,
                &["--version", "-v"],
                context.command_timeout,
            ) {
                Ok(text) => {
                    judge::judge_cloud_hypervisor(&text, &context.cloud_hypervisor_features)
                }
                Err(error) => ProbeOutcome::absent(error),
            }
        }
        C::FirecrackerTapQueue | C::Tun => opens(Path::new("/dev/net/tun")),
        C::FirecrackerVmAhead => help_flag(prober, "--create-vm-ahead"),
        C::FirecrackerThreadsAhead => help_flag(prober, "--threads-ahead"),
        C::CgroupV2 => cgroup_v2(prober),
        C::CloneIntoCgroup => cgroup_v2(prober).and(clone3()),
        C::ErofsUtils => {
            match run_bounded(&context.mkfs_erofs, &["--version"], context.command_timeout) {
                Ok(text) => judge::judge_erofs(&text),
                Err(error) => ProbeOutcome::absent(error),
            }
        }
        C::NetworkTools => network_tools(prober),
        C::Conntrack => match read_sysctl("/proc/sys/net/netfilter/nf_conntrack_max") {
            Some(max) => ProbeOutcome::present(format!("nf_conntrack_max is {max}")),
            None => {
                ProbeOutcome::absent("no connection tracking table (nf_conntrack is not loaded)")
            }
        },
        C::IpForwarding => judge::judge_forwarding(
            context
                .ipv4
                .then(|| read_sysctl("/proc/sys/net/ipv4/ip_forward")),
            context
                .ipv6
                .then(|| read_sysctl("/proc/sys/net/ipv6/conf/all/forwarding")),
        ),
        C::NeighbourLimits => neighbour_limits(prober).0,
        C::LocalBindDetection => judge::judge_nonlocal_bind(
            context
                .ipv4
                .then(|| read_sysctl("/proc/sys/net/ipv4/ip_nonlocal_bind")),
            context
                .ipv6
                .then(|| read_sysctl("/proc/sys/net/ipv6/ip_nonlocal_bind")),
        ),
        C::Ublk | C::UblkWorkerRecovery | C::UblkUserCopy | C::UblkUpdateSize | C::UblkBatchIo => {
            match prober.ublk_word() {
                Ok(word) => judge::judge_ublk(capability, word),
                Err(error) => ProbeOutcome::absent(error),
            }
        }
        C::FirecrackerIoUring => match io_uring::IoUring::new(2) {
            Ok(_ring) => ProbeOutcome::present("an io_uring ring sets up"),
            Err(error) => ProbeOutcome::absent(format!("io_uring_setup: {error}")),
        },
        C::FirecrackerPagemap => pagemap_scan(),
        C::Landlock | C::ProcessLandlock => judge::judge_landlock(landlock_abi()),
        C::CgroupIo => controllers(prober, &["io"]),
        C::CgroupPids => controllers(prober, &["pids"]),
        C::Userfaultfd => userfaultfd(),
        C::Cachestat => cachestat(),
        C::KvmIrqchip => kvm_extension(KVM_CAP_IRQCHIP, "the in-kernel irqchip"),
        C::KvmMaxVcpuId => kvm_extension(KVM_CAP_MAX_VCPU_ID, "KVM_CAP_MAX_VCPU_ID"),
        C::KvmTscControl => kvm_extension(KVM_CAP_TSC_CONTROL, "KVM_CAP_TSC_CONTROL"),
        C::Openat2 => openat2(),
        C::Pidfd => pidfd(),
        C::Clone3 => clone3(),
        C::CloseRange => close_range(),
        C::Fsmount => fsmount(),
        C::FirecrackerMemoryRuns
        | C::NfTablesDestroy
        | C::NativeNetwork
        | C::FirecrackerDirectIo
        | C::FirecrackerDiscard
        | C::FirecrackerMemoryDevice
        | C::FirecrackerPmemDevice
        | C::FirecrackerVcpuResize
        | C::FirecrackerMemoryHotplug
        | C::FirecrackerMemoryUnplug
        | C::FirecrackerRounds
        | C::FirecrackerReadAdvice
        | C::LowerDax => ProbeOutcome::present("no kernel precondition"),
    }
}

/// What the doctor warns of on this host.
pub(super) fn warnings(prober: &HostProber) -> Vec<String> {
    let mut warnings = Vec::new();
    warnings.extend(judge::kvm_warning(&kvm_modules()));
    warnings.extend(crate::meltdown_line().and_then(|line| judge::meltdown_warning(&line)));
    warnings.extend(neighbour_limits(prober).1);
    warnings
}

fn open_rw(path: &Path) -> Result<(), String> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(libc::O_CLOEXEC)
        .open(path)
        .map(drop)
        .map_err(|error| error.to_string())
}

fn opens(path: &Path) -> ProbeOutcome {
    match open_rw(path) {
        Ok(()) => ProbeOutcome::present(format!("{} opens", path.display())),
        Err(error) => ProbeOutcome::absent(format!("{}: {error}", path.display())),
    }
}

fn read_sysctl(path: &str) -> Option<i64> {
    judge::parse_sysctl(&std::fs::read_to_string(path).ok()?)
}

/// The running kernel's release.
pub(super) fn kernel_release() -> String {
    rustix::system::uname()
        .release()
        .to_string_lossy()
        .into_owned()
}

fn kvm_modules() -> KvmModules {
    let loaded = |name: &str| Path::new("/sys/module").join(name).exists();
    let release = kernel_release();
    let pvm_installed = std::fs::read_to_string(format!("/lib/modules/{release}/modules.dep"))
        .is_ok_and(|text| text.contains("kvm-pvm.ko") || text.contains("kvm_pvm.ko"));
    KvmModules {
        intel: loaded("kvm_intel"),
        amd: loaded("kvm_amd"),
        pvm: loaded("kvm_pvm"),
        core: loaded("kvm"),
        vendorless: cfg!(target_arch = "aarch64"),
        pvm_installed,
        cmdline: std::fs::read_to_string("/proc/cmdline").unwrap_or_default(),
        meltdown: crate::meltdown_line(),
    }
}

/// `KVM_CHECK_EXTENSION` of `capability` on `/dev/kvm`: its answer, above 0 where present.
#[allow(unsafe_code)]
fn check_extension(capability: u32) -> Result<i32, String> {
    let kvm = OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(libc::O_CLOEXEC)
        .open("/dev/kvm")
        .map_err(|error| format!("/dev/kvm: {error}"))?;
    // SAFETY: `kvm` is an open descriptor of /dev/kvm for the whole call; KVM_CHECK_EXTENSION
    // takes its argument by value and writes no memory of this process.
    let answer = unsafe {
        libc::ioctl(
            kvm.as_raw_fd(),
            KVM_CHECK_EXTENSION as libc::Ioctl,
            libc::c_ulong::from(capability),
        )
    };
    if answer < 0 {
        return Err(format!(
            "KVM_CHECK_EXTENSION: {}",
            std::io::Error::last_os_error()
        ));
    }
    Ok(answer)
}

fn kvm_extension(capability: u32, name: &str) -> ProbeOutcome {
    match check_extension(capability) {
        Ok(answer) if answer > 0 => ProbeOutcome::present(format!("{name}: {answer}")),
        Ok(_) => ProbeOutcome::absent(format!("KVM does not offer {name}")),
        Err(error) => ProbeOutcome::absent(error),
    }
}

fn vmm_accounts(prober: &HostProber) -> ProbeOutcome {
    let context = &prober.context;
    let hard = read_sysctl("/proc/sys/fs/protected_hardlinks");
    let soft = read_sysctl("/proc/sys/fs/protected_symlinks");
    if hard.unwrap_or(0) < 1 || soft.unwrap_or(0) < 1 {
        return ProbeOutcome::absent(format!(
            "fs.protected_hardlinks is {hard:?} and fs.protected_symlinks is {soft:?}; both must be on"
        ));
    }
    let Some(account) = &context.vmm_account else {
        return ProbeOutcome::absent("no VMM account is named");
    };
    for entry in &context.vmm_paths {
        let metadata = match std::fs::metadata(&entry.path) {
            Ok(metadata) => metadata,
            Err(error) => {
                return ProbeOutcome::absent(format!("{}: {error}", entry.path.display()));
            }
        };
        if !judge::access_allowed(
            metadata.mode(),
            metadata.uid(),
            metadata.gid(),
            account,
            entry.access,
        ) {
            return ProbeOutcome::absent(format!(
                "the VMM account {} cannot use {} (mode {:o}, owner {}:{})",
                account.uid,
                entry.path.display(),
                metadata.mode() & 0o7777,
                metadata.uid(),
                metadata.gid()
            ));
        }
    }
    ProbeOutcome::present(format!(
        "the VMM account {} can use {} paths; links are protected",
        account.uid,
        context.vmm_paths.len()
    ))
}

fn firecracker(prober: &HostProber) -> ProbeOutcome {
    let context = &prober.context;
    let run = |args: &[&str]| run_bounded(&context.firecracker, args, context.command_timeout);
    let (version, snapshot, help) = match (
        run(&["--version"]),
        run(&["--snapshot-version"]),
        run(&["--help"]),
    ) {
        (Ok(version), Ok(snapshot), Ok(help)) => (version, snapshot, help),
        (Err(error), _, _) | (_, Err(error), _) | (_, _, Err(error)) => {
            return ProbeOutcome::absent(error);
        }
    };
    judge::judge_firecracker(&version, &snapshot, &help)
}

fn help_flag(prober: &HostProber, flag: &str) -> ProbeOutcome {
    let context = &prober.context;
    match run_bounded(&context.firecracker, &["--help"], context.command_timeout) {
        Ok(help) => judge::judge_help_flag(&context.firecracker.display().to_string(), &help, flag),
        Err(error) => ProbeOutcome::absent(error),
    }
}

fn cgroup_v2(prober: &HostProber) -> ProbeOutcome {
    let root = &prober.context.cgroup_root;
    let mounts = std::fs::read_to_string("/proc/self/mounts").unwrap_or_default();
    match judge::fs_type_of(&mounts, root) {
        Some(fs_type) if fs_type == "cgroup2" => controllers(prober, &["cpu", "memory"]),
        Some(fs_type) => ProbeOutcome::absent(format!(
            "{} is on {fs_type}, not the cgroup v2 unified hierarchy",
            root.display()
        )),
        None => ProbeOutcome::absent(format!("{} is not mounted", root.display())),
    }
}

fn controllers(prober: &HostProber, wanted: &[&str]) -> ProbeOutcome {
    let path = prober.context.cgroup_root.join("cgroup.controllers");
    match std::fs::read_to_string(&path) {
        Ok(text) => judge::judge_controllers(&text, wanted),
        Err(error) => ProbeOutcome::absent(format!("{}: {error}", path.display())),
    }
}

fn network_tools(prober: &HostProber) -> ProbeOutcome {
    let search_path = prober
        .context
        .search_path
        .clone()
        .or_else(|| std::env::var_os("PATH"))
        .unwrap_or_default();
    let missing: Vec<&str> = ["nft", "ss"]
        .into_iter()
        .filter(|tool| judge::find_in_path(tool, &search_path).is_none())
        .collect();
    if missing.is_empty() {
        ProbeOutcome::present("nft and ss are installed")
    } else {
        ProbeOutcome::absent(format!("{} not found", missing.join(" and ")))
    }
}

/// The neighbour limits of the profile's families, and the warnings below their soft limits.
fn neighbour_limits(prober: &HostProber) -> (ProbeOutcome, Vec<String>) {
    let context = &prober.context;
    let mut found = Vec::new();
    let mut warnings = Vec::new();
    let mut holds = true;
    for (wanted, family, directory) in [
        (context.ipv4, "IPv4", "/proc/sys/net/ipv4/neigh/default"),
        (context.ipv6, "IPv6", "/proc/sys/net/ipv6/neigh/default"),
    ] {
        if !wanted {
            continue;
        }
        let judgement = judge::judge_neighbour(
            family,
            read_sysctl(&format!("{directory}/gc_thresh2")),
            read_sysctl(&format!("{directory}/gc_thresh3")),
            context.neighbour_stock,
        );
        holds &= judgement.holds;
        found.push(judgement.found);
        warnings.extend(judgement.warning);
    }
    let found = found.join("; ");
    let outcome = if holds {
        ProbeOutcome::present(found)
    } else {
        ProbeOutcome::absent(found)
    };
    (outcome, warnings)
}

/// The Landlock ABI the kernel offers.
#[allow(unsafe_code)]
fn landlock_abi() -> Result<i64, String> {
    // SAFETY: with LANDLOCK_CREATE_RULESET_VERSION the call takes a null attribute pointer and
    // size 0, reads and writes no memory, and returns the ABI version or an error.
    let answer = unsafe {
        libc::syscall(
            libc::SYS_landlock_create_ruleset,
            std::ptr::null::<libc::c_void>(),
            0usize,
            LANDLOCK_CREATE_RULESET_VERSION,
        )
    };
    if answer < 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    Ok(answer)
}

/// `clone3`: a call with a null argument of size 0 is refused with `EINVAL` where the call
/// exists, and `ENOSYS` where it does not. It never makes a process.
#[allow(unsafe_code)]
fn clone3() -> ProbeOutcome {
    // SAFETY: a size of 0 is below every clone_args version, so the kernel refuses the call
    // before it reads the null pointer or makes a process.
    let answer =
        unsafe { libc::syscall(libc::SYS_clone3, std::ptr::null::<libc::c_void>(), 0usize) };
    syscall_exists("clone3", answer, &[Errno::INVAL])
}

/// `close_range` over a range that holds no descriptor: 0 where the call exists.
#[allow(unsafe_code)]
fn close_range() -> ProbeOutcome {
    // SAFETY: the range holds only the largest descriptor number, which no process holds, so the
    // call closes nothing; it reads and writes no memory.
    let answer = unsafe {
        libc::syscall(
            libc::SYS_close_range,
            libc::c_uint::MAX,
            libc::c_uint::MAX,
            NO_FLAGS,
        )
    };
    syscall_exists("close_range", answer, &[])
}

/// `cachestat` on no descriptor: `EBADF` where the call exists.
#[allow(unsafe_code)]
fn cachestat() -> ProbeOutcome {
    // SAFETY: the descriptor -1 is refused with EBADF before the kernel reads the null range or
    // writes the null result.
    let answer = unsafe {
        libc::syscall(
            SYS_CACHESTAT,
            NO_FD,
            std::ptr::null::<libc::c_void>(),
            std::ptr::null_mut::<libc::c_void>(),
            NO_FLAGS,
        )
    };
    syscall_exists("cachestat", answer, &[Errno::BADF])
}

/// A system call's probe: present when it succeeded or failed with one of `expected`; absent on
/// `ENOSYS` or any other failure.
fn syscall_exists(name: &str, answer: libc::c_long, expected: &[Errno]) -> ProbeOutcome {
    if answer >= 0 {
        return ProbeOutcome::present(format!("{name} answers"));
    }
    let errno = Errno::from_io_error(&std::io::Error::last_os_error()).unwrap_or(Errno::NOSYS);
    if expected.contains(&errno) {
        ProbeOutcome::present(format!("{name} answers"))
    } else {
        ProbeOutcome::absent(format!("{name}: {errno}"))
    }
}

fn openat2() -> ProbeOutcome {
    match rustix::fs::openat2(
        CWD,
        ".",
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
        ResolveFlags::BENEATH | ResolveFlags::NO_SYMLINKS,
    ) {
        Ok(_directory) => ProbeOutcome::present("openat2 resolves beneath a directory"),
        Err(errno) => ProbeOutcome::absent(format!("openat2: {errno}")),
    }
}

fn pidfd() -> ProbeOutcome {
    let own = match rustix::process::pidfd_open(rustix::process::getpid(), PidfdFlags::empty()) {
        Ok(own) => own,
        Err(errno) => return ProbeOutcome::absent(format!("pidfd_open: {errno}")),
    };
    let target = own.as_raw_fd();
    match rustix::process::pidfd_getfd(&own, target, PidfdGetfdFlags::empty()) {
        Ok(_copy) => ProbeOutcome::present("pidfd_open and pidfd_getfd answer"),
        Err(errno) => ProbeOutcome::absent(format!("pidfd_getfd: {errno}")),
    }
}

fn fsmount() -> ProbeOutcome {
    match rustix::mount::fsopen("sysfs", FsOpenFlags::FSOPEN_CLOEXEC) {
        Ok(_context) => ProbeOutcome::present("fsopen answers"),
        // The call exists; this process may not mount.
        Err(Errno::PERM) => ProbeOutcome::present("fsopen answers (not permitted to this process)"),
        Err(errno) => ProbeOutcome::absent(format!("fsopen: {errno}")),
    }
}

/// `PAGEMAP_SCAN` on this process's pagemap: any answer but `ENOTTY` means the ioctl exists.
#[allow(unsafe_code)]
fn pagemap_scan() -> ProbeOutcome {
    let pagemap = match File::open("/proc/self/pagemap") {
        Ok(pagemap) => pagemap,
        Err(error) => return ProbeOutcome::absent(format!("/proc/self/pagemap: {error}")),
    };
    // struct pm_scan_arg: twelve u64 fields; `size` first, an empty range, no output vector.
    let mut arg = [0u64; 12];
    arg[0] = 96;
    // SAFETY: `pagemap` is open for the call; `arg` is a valid, writable pm_scan_arg of the size
    // its first field states, and it outlives the call. The range is empty, so no vector is
    // written.
    let answer = unsafe {
        libc::ioctl(
            pagemap.as_raw_fd(),
            PAGEMAP_SCAN as libc::Ioctl,
            arg.as_mut_ptr(),
        )
    };
    if answer >= 0 {
        return ProbeOutcome::present("PAGEMAP_SCAN answers");
    }
    let error = std::io::Error::last_os_error();
    match Errno::from_io_error(&error) {
        Some(Errno::NOTTY | Errno::NOSYS) | None => {
            ProbeOutcome::absent(format!("PAGEMAP_SCAN: {error}"))
        }
        Some(_) => ProbeOutcome::present("PAGEMAP_SCAN answers"),
    }
}

/// `/dev/userfaultfd`, and the API handshake of a descriptor it makes: registration offers
/// missing faults.
#[allow(unsafe_code)]
fn userfaultfd() -> ProbeOutcome {
    let device = match OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(libc::O_CLOEXEC)
        .open("/dev/userfaultfd")
    {
        Ok(device) => device,
        Err(error) => return ProbeOutcome::absent(format!("/dev/userfaultfd: {error}")),
    };
    // SAFETY: `device` is open for the call; USERFAULTFD_IOC_NEW takes its flags by value and
    // returns a new descriptor or an error.
    let raw = unsafe {
        libc::ioctl(
            device.as_raw_fd(),
            USERFAULTFD_IOC_NEW as libc::Ioctl,
            libc::c_ulong::try_from(libc::O_CLOEXEC).unwrap_or(0),
        )
    };
    if raw < 0 {
        return ProbeOutcome::absent(format!(
            "USERFAULTFD_IOC_NEW: {}",
            std::io::Error::last_os_error()
        ));
    }
    // SAFETY: `raw` is the descriptor the kernel just returned, owned by nothing else.
    let uffd = unsafe { OwnedFd::from_raw_fd(raw) };
    // struct uffdio_api: api, features, ioctls.
    let mut api = [UFFD_API, 0, 0];
    // SAFETY: `uffd` is open for the call; `api` is a valid, writable uffdio_api that outlives
    // the call.
    let answer = unsafe {
        libc::ioctl(
            uffd.as_raw_fd(),
            UFFDIO_API as libc::Ioctl,
            api.as_mut_ptr(),
        )
    };
    if answer < 0 {
        return ProbeOutcome::absent(format!("UFFDIO_API: {}", std::io::Error::last_os_error()));
    }
    if api[2] & UFFDIO_REGISTER_BIT == 0 {
        return ProbeOutcome::absent(format!(
            "userfaultfd offers no registration (ioctls {:#x})",
            api[2]
        ));
    }
    ProbeOutcome::present(format!(
        "/dev/userfaultfd with missing faults (features {:#x})",
        api[1]
    ))
}

/// The ublk driver's feature word: `UBLK_U_CMD_GET_FEATURES` on the control device, through a
/// ring of its own.
#[allow(unsafe_code)]
pub(super) fn ublk_features() -> Result<u64, String> {
    use io_uring::{IoUring, cqueue, opcode, squeue, types};

    let control = OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(libc::O_CLOEXEC)
        .open("/dev/ublk-control")
        .map_err(|error| format!("/dev/ublk-control: {error}"))?;
    let mut ring = IoUring::<squeue::Entry128, cqueue::Entry>::builder()
        .build(2)
        .map_err(|error| format!("io_uring_setup for ublk: {error}"))?;
    let mut word = Box::new(0u64);
    // struct ublksrv_ctrl_cmd: dev_id, queue_id, len, addr, data, dev_path_len, pad, reserved.
    let mut cmd = [0u8; 80];
    cmd[0..4].copy_from_slice(&u32::MAX.to_ne_bytes());
    cmd[4..6].copy_from_slice(&u16::MAX.to_ne_bytes());
    cmd[6..8].copy_from_slice(&8u16.to_ne_bytes());
    let address = std::ptr::from_mut::<u64>(&mut *word) as u64;
    cmd[8..16].copy_from_slice(&address.to_ne_bytes());
    let entry = opcode::UringCmd80::new(types::Fd(control.as_raw_fd()), UBLK_U_CMD_GET_FEATURES)
        .cmd(cmd)
        .build();
    // SAFETY: the entry names `control` and `word`, both of which live until the completion is
    // read below; the kernel writes 8 bytes into `word`, which holds 8.
    unsafe { ring.submission().push(&entry) }
        .map_err(|_| "the ublk probe's ring is full".to_owned())?;
    ring.submit_and_wait(1)
        .map_err(|error| format!("io_uring_enter for ublk: {error}"))?;
    let completion = ring
        .completion()
        .next()
        .ok_or_else(|| "the ublk probe got no completion".to_owned())?;
    let result = completion.result();
    if result < 0 {
        let errno = Errno::from_raw_os_error(-result);
        return Err(format!("UBLK_U_CMD_GET_FEATURES: {errno}"));
    }
    Ok(*word)
}

#[cfg(test)]
#[path = "linux.test.rs"]
mod tests;
