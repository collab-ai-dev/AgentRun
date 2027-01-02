//! A VMM that the bench starts by hand, with a guest of one program and a vsock device.

use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use agentrun_bench::levels::error::{LevelsError, NodeSnafu, Result};
use clap::ValueEnum;
use serde::Serialize;

use crate::initramfs;

/// The port that the guest's program serves.
pub(crate) const PORT: u32 = 5_000;
/// The names of the VMM's files in its own directory.
const SOCKET: &str = "vsock.sock";
const INITRAMFS: &str = "initramfs";
const LOG: &str = "vmm.log";

/// Whose device it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, ValueEnum)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Kind {
    Firecracker,
    CloudHypervisor,
}

/// What a guest is started with.
#[derive(Clone, Debug, clap::Args)]
pub(crate) struct Args {
    /// Whose device it is.
    #[arg(long, value_enum)]
    pub(crate) vmm: Kind,
    /// The VMM of this tree.
    #[arg(long)]
    pub(crate) binary: PathBuf,
    /// The guest's kernel, which takes an initramfs.
    #[arg(long)]
    pub(crate) kernel: PathBuf,
    /// `agentrun-bench-guest`, linked statically: the guest's only program.
    #[arg(long)]
    pub(crate) guest_program: PathBuf,
    /// Where the VMM's directory goes; a short path, since it holds a socket.
    #[arg(long, default_value = "/tmp")]
    pub(crate) work_dir: PathBuf,
    #[arg(long, default_value_t = 2)]
    pub(crate) vcpus: u32,
    #[arg(long, default_value_t = 512)]
    pub(crate) memory_mib: u64,
}

pub(crate) fn failed(what: &str, reason: impl std::fmt::Display) -> LevelsError {
    NodeSnafu {
        what: what.to_owned(),
        reason: reason.to_string(),
    }
    .build()
}

/// The guest's kernel arguments; what follows the two dashes is its program's.
fn boot_args() -> String {
    format!("console=ttyS0 reboot=k panic=1 quiet rdinit=/init -- vsock-serve --port {PORT}")
}

/// The file by which Firecracker boots the guest.
fn firecracker_config(args: &Args) -> serde_json::Value {
    serde_json::json!({
        "boot-source": {
            "kernel_image_path": args.kernel,
            "initrd_path": INITRAMFS,
            "boot_args": boot_args(),
        },
        "drives": [],
        "machine-config": {"vcpu_count": args.vcpus, "mem_size_mib": args.memory_mib},
        "vsock": {"guest_cid": 3, "uds_path": SOCKET},
    })
}

/// The flags by which Cloud Hypervisor boots the guest.
fn cloud_hypervisor_flags(args: &Args) -> Vec<String> {
    let kernel = args.kernel.display().to_string();
    let pairs = [
        ("--kernel", kernel),
        ("--initramfs", INITRAMFS.to_owned()),
        ("--cmdline", boot_args()),
        ("--cpus", format!("boot={}", args.vcpus)),
        ("--memory", format!("size={}M", args.memory_mib)),
        ("--vsock", format!("cid=3,socket={SOCKET}")),
        ("--serial", "tty".to_owned()),
        ("--console", "off".to_owned()),
    ];
    pairs
        .into_iter()
        .flat_map(|(flag, value)| [flag.to_owned(), value])
        .collect()
}

/// A running VMM and its directory, both gone when it is dropped.
#[derive(Debug)]
pub(crate) struct Vmm {
    child: Child,
    dir: tempfile::TempDir,
}

impl Drop for Vmm {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Vmm {
    /// Starts the VMM and its guest.
    pub(crate) fn start(args: &Args) -> Result<Self> {
        let io = |error: io::Error| failed("the start of the VMM", error);
        let dir = tempfile::Builder::new()
            .prefix("vsock-device")
            .tempdir_in(&args.work_dir)
            .map_err(io)?;
        let program = std::fs::read(&args.guest_program).map_err(io)?;
        std::fs::write(dir.path().join(INITRAMFS), initramfs::of(&program)).map_err(io)?;
        let log = File::create(dir.path().join(LOG)).map_err(io)?;
        let mut command = Command::new(&args.binary);
        match args.vmm {
            Kind::Firecracker => {
                let config = firecracker_config(args).to_string();
                std::fs::write(dir.path().join("config.json"), config).map_err(io)?;
                command.args(["--no-api", "--enable-pci", "--config-file", "config.json"]);
            }
            Kind::CloudHypervisor => {
                command.args(cloud_hypervisor_flags(args));
            }
        }
        command
            .current_dir(dir.path())
            .stdin(Stdio::null())
            .stdout(log.try_clone().map_err(io)?)
            .stderr(log);
        Ok(Vmm {
            child: command.spawn().map_err(io)?,
            dir,
        })
    }

    /// The socket on which the host dials the guest's ports.
    pub(crate) fn socket(&self) -> PathBuf {
        self.dir.path().join(SOCKET)
    }

    /// What the VMM and the guest's console said.
    pub(crate) fn log(&self) -> String {
        std::fs::read(self.dir.path().join(LOG))
            .map(|text| String::from_utf8_lossy(&text).into_owned())
            .unwrap_or_default()
    }

    /// Whether the VMM still runs.
    pub(crate) fn runs(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    /// The descriptors that the VMM has open.
    pub(crate) fn descriptors(&self) -> Result<usize> {
        std::fs::read_dir(format!("/proc/{}/fd", self.child.id()))
            .map(Iterator::count)
            .map_err(|error| failed("the VMM's descriptors", error))
    }

    /// Runs `meanwhile` while no thread of the VMM runs: all that it did is there at once when the
    /// VMM goes on.
    pub(crate) fn stopped<T>(&self, meanwhile: impl FnOnce() -> Result<T>) -> Result<T> {
        let what = "the stop of the VMM";
        signal(&self.child, Signal::Stop).map_err(|error| failed(what, error))?;
        let goes_on = GoesOn(&self.child);
        let stat = PathBuf::from(format!("/proc/{}/stat", self.child.id()));
        let deadline = Instant::now() + Duration::from_secs(10);
        while !stands(&stat).map_err(|error| failed(what, error))? {
            if Instant::now() >= deadline {
                return Err(failed(what, "it does not stand after 10 s"));
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        let done = meanwhile();
        drop(goes_on);
        done
    }
}

/// Lets a stopped VMM go on when it is dropped.
struct GoesOn<'a>(&'a Child);

impl Drop for GoesOn<'_> {
    fn drop(&mut self) {
        let _ = signal(self.0, Signal::Continue);
    }
}

#[derive(Clone, Copy)]
enum Signal {
    Stop,
    Continue,
}

/// Only Linux has these VMMs, and the crate names the signals of no other system.
#[cfg(target_os = "linux")]
fn signal(child: &Child, signal: Signal) -> io::Result<()> {
    use rustix::process::{Pid, Signal as Kernel, kill_process};
    let signal = match signal {
        Signal::Stop => Kernel::STOP,
        Signal::Continue => Kernel::CONT,
    };
    Ok(kill_process(Pid::from_child(child), signal)?)
}

#[cfg(not(target_os = "linux"))]
fn signal(_child: &Child, _signal: Signal) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

/// Whether the process of a `/proc/<pid>/stat` is stopped.
fn stands(stat: &Path) -> io::Result<bool> {
    Ok(state(&std::fs::read_to_string(stat)?) == Some('T'))
}

/// The state in the text of a `/proc/<pid>/stat`, behind the name, which may hold anything.
fn state(stat: &str) -> Option<char> {
    stat.rsplit_once(") ")?.1.chars().next()
}

#[cfg(test)]
#[path = "vmm.test.rs"]
mod tests;
