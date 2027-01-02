//! A sandboxed process: bubblewrap of the tools drive, started as the process's user.
//!
//! The process has namespaces of its own, no capability and the filter of a hardened one. It sees
//! the guest's root read-only, with a `/run` and a `/tmp` of its own, and a workspace where it
//! names one. bubblewrap gets the process's environment as its own and hands it on, and reads its
//! options from a descriptor: a command line is for every user of the guest to read.

use std::path::Path;

use agentrun_guest_wire::operations::SandboxNetwork;

/// bubblewrap beside the agent of the tools drive.
pub const DRIVE_BUBBLEWRAP: &str = "/run/agentrun-tools/bin/bwrap";

/// Where a process finds its workspace.
pub const WORKSPACE: &str = "/workspace";

/// What of the root the process gets anew, and so not from the guest.
const OWN: [&str; 4] = ["proc", "dev", "run", "tmp"];

/// What a sandbox is made of.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Asked<'a> {
    pub network: SandboxNetwork,
    /// Where the guest has the workspace that the process works in.
    pub workspace: Option<&'a str>,
    /// Whether the process has a terminal, whose session it then stays in.
    pub pty: bool,
    pub directory: &'a str,
}

/// An entry of the guest's root.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Entry {
    /// A directory or a file.
    Place(String),
    Link {
        name: String,
        target: String,
    },
}

/// The entries of the directory `root` in the order of their names. One whose name or target is no
/// UTF-8 is left out: bubblewrap is told of each as text.
fn entries(root: &Path) -> std::io::Result<Vec<Entry>> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(root)? {
        let entry = entry?;
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if !entry.file_type()?.is_symlink() {
            found.push(Entry::Place(name));
            continue;
        }
        if let Ok(target) = std::fs::read_link(entry.path())?
            .into_os_string()
            .into_string()
        {
            found.push(Entry::Link { name, target });
        }
    }
    found.sort_by(|a, b| a.name().cmp(b.name()));
    Ok(found)
}

impl Entry {
    fn name(&self) -> &str {
        match self {
            Entry::Place(name) | Entry::Link { name, .. } => name,
        }
    }
}

/// bubblewrap's options for `asked`. It reads the filter from the descriptor `filter` and writes
/// to `status` how the command ended. `root` has the guest's root where there is a workspace.
fn options(asked: &Asked<'_>, filter: i32, status: i32, root: &[Entry]) -> Vec<String> {
    let mut options: Vec<String> = Vec::new();
    let mut add = |words: &[&str]| options.extend(words.iter().map(|word| (*word).to_owned()));
    add(&["--unshare-user", "--disable-userns", "--unshare-pid"]);
    add(&["--unshare-ipc", "--unshare-uts", "--unshare-cgroup"]);
    if asked.network == SandboxNetwork::Private {
        add(&["--unshare-net"]);
    }
    add(&["--die-with-parent"]);
    if !asked.pty {
        add(&["--new-session"]);
    }
    add(&["--cap-drop", "ALL"]);
    if asked.workspace.is_none() {
        add(&["--ro-bind", "/", "/"]);
    } else {
        // The image may have no directory for the workspace, and its root takes none: the root is
        // bubblewrap's own, with everything of the guest's in it.
        for entry in root {
            let place = format!("/{}", entry.name());
            if OWN.contains(&entry.name()) || place == WORKSPACE {
                continue;
            }
            match entry {
                // One that went since is no fault.
                Entry::Place(_) => add(&["--ro-bind-try", &place, &place]),
                Entry::Link { target, .. } => add(&["--symlink", target, &place]),
            }
        }
    }
    add(&["--proc", "/proc", "--dev", "/dev", "--tmpfs", "/run"]);
    add(&["--perms", "1777", "--tmpfs", "/tmp"]);
    if let Some(view) = asked.workspace {
        add(&["--bind", view, WORKSPACE, "--remount-ro", "/"]);
    }
    add(&["--seccomp", &filter.to_string()]);
    add(&["--json-status-fd", &status.to_string()]);
    add(&["--chdir", asked.directory]);
    options
}

/// How the command ended, from what bubblewrap wrote to its status descriptor: one JSON document a
/// line. None where the command never ran.
fn reported(status: &str) -> Option<i64> {
    #[derive(serde::Deserialize)]
    struct Line {
        #[serde(rename = "exit-code")]
        exit_code: Option<i64>,
    }
    (status.lines())
        .filter_map(|line| serde_json::from_str::<Line>(line).ok())
        .find_map(|line| line.exit_code)
}

#[cfg(target_os = "linux")]
pub(crate) use linux::{Status, wrap};

#[cfg(target_os = "linux")]
mod linux {
    use std::io::{Read as _, Result, Seek as _, Write as _};
    use std::os::fd::{AsRawFd as _, OwnedFd};
    use std::path::Path;

    use rustix::fs::{MemfdFlags, memfd_create};

    use super::{Asked, entries, options, reported};

    /// The most of what bubblewrap writes to its status descriptor that is read: two short lines.
    const STATUS_MOST: u64 = 8 << 10;

    /// The read side of bubblewrap's status descriptor.
    #[derive(Debug)]
    pub(crate) struct Status(std::fs::File);

    impl Status {
        /// How the command ended; none where it never ran. Asked once bubblewrap ended, which
        /// wrote everything by then.
        pub(crate) fn command_ended(self) -> Option<i64> {
            let mut text = Vec::new();
            // The read would wait only for somebody who still holds the other side, and nobody is
            // waited for: what was read until then counts.
            let _ = self.0.take(STATUS_MOST).read_to_end(&mut text);
            reported(&String::from_utf8_lossy(&text))
        }
    }

    /// A command as bubblewrap runs it.
    pub(crate) struct Wrapped {
        pub argv: Vec<String>,
        /// What bubblewrap reads and writes, by the numbers that its options name.
        pub kept: Vec<OwnedFd>,
        pub status: Status,
    }

    /// Puts `command` into the sandbox of `asked`, which `bubblewrap` makes.
    pub(crate) fn wrap(
        bubblewrap: &Path,
        asked: &Asked<'_>,
        command: Vec<String>,
    ) -> Result<Wrapped> {
        let (read, written) = rustix::pipe::pipe_with(
            rustix::pipe::PipeFlags::CLOEXEC | rustix::pipe::PipeFlags::NONBLOCK,
        )?;
        let written = placed(written)?;
        let filter = placed(held("agentrun-filter", &crate::confine::filter_bytes())?)?;
        let root = match asked.workspace {
            Some(_) => entries(Path::new("/"))?,
            None => Vec::new(),
        };
        let options = options(asked, filter.as_raw_fd(), written.as_raw_fd(), &root);
        let mut text = Vec::new();
        for option in options {
            text.extend_from_slice(option.as_bytes());
            text.push(0);
        }
        let options = placed(held("agentrun-options", &text)?)?;
        let mut argv = vec![
            bubblewrap.to_string_lossy().into_owned(),
            "--args".to_owned(),
            options.as_raw_fd().to_string(),
            "--".to_owned(),
        ];
        argv.extend(command);
        Ok(Wrapped {
            argv,
            kept: vec![options, filter, written],
            status: Status(read.into()),
        })
    }

    /// A descriptor that reads `content` from its start.
    fn held(name: &str, content: &[u8]) -> Result<OwnedFd> {
        let mut file = std::fs::File::from(memfd_create(name, MemfdFlags::CLOEXEC)?);
        file.write_all(content)?;
        file.rewind()?;
        Ok(file.into())
    }

    /// `fd` above the places of a process's input, output and errors, which the child fills.
    fn placed(fd: OwnedFd) -> Result<OwnedFd> {
        if fd.as_raw_fd() > 2 {
            return Ok(fd);
        }
        Ok(rustix::io::fcntl_dupfd_cloexec(&fd, 3)?)
    }
}

#[cfg(test)]
#[path = "bubble.test.rs"]
mod tests;
